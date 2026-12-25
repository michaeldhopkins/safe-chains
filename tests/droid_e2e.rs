//! End-to-end drives of the real Factory Droid binary, pinned to v1.39.0.
//!
//! `DROID_BIN=/path/to/droid` selects the binary; every test here SKIPS WITH A LOUD MESSAGE when
//! it is unset.

#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/refused_write.rs"]
mod refused_write;

#[path = "support/model_endpoint.rs"]
mod model_endpoint;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use model_endpoint::{ModelEndpoint, Turn};

use refused_write::{REFUSED_WRITE, fake_home, refused_write_ran};

const BINARY: &str = env!("CARGO_BIN_EXE_safe-chains");

fn droid_bin() -> Option<PathBuf> {
    match std::env::var_os("DROID_BIN") {
        Some(path) => Some(PathBuf::from(path)),
        None => {
            // Written to the handle, which the test harness does not capture, so a passing run says it.
            let _ = std::io::Write::write_fmt(
                &mut std::io::stderr(),
                format_args!(
                    "SKIP (loud): tests/droid_e2e.rs did not run — set DROID_BIN=/path/to/droid (v1.39.0) to \
                 drive the real Factory Droid binary.\n"
                ),
            );
            None
        }
    }
}

fn canonical_tempdir() -> tempfile::TempDir {
    let base = std::fs::canonicalize(std::env::var_os("TMPDIR").unwrap_or_else(|| "/tmp".into())).expect("tempdir base");
    tempfile::Builder::new().prefix("sc-droid-e2e-").tempdir_in(base).expect("tempdir")
}

fn wait_child(mut child: Child, seconds: u64) -> (String, String, Option<i32>) {
    let stdout = read_pipe(child.stdout.take());
    let stderr = read_pipe(child.stderr.take());
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let code = loop {
        match child.try_wait().expect("poll droid") {
            Some(status) => break status.code(),
            None if Instant::now() > deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            None => std::thread::sleep(Duration::from_millis(250)),
        }
    };
    let stdout = stdout.join().expect("droid stdout");
    let mut stderr = stderr.join().expect("droid stderr");
    if code.is_none() {
        stderr.push_str("\n(drive killed: timed out)");
    }
    (stdout, stderr, code)
}

fn read_pipe(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut buf = String::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_string(&mut buf);
        }
        buf
    })
}

fn base_settings(base_url: &str) -> serde_json::Value {
    serde_json::json!({
        "model": "custom:Local-0",
        "telemetry": { "enabled": false },
        "cloudSessionSync": false,
        "disableAutoUpdate": true,
        "hideChangelog": true,
        "customModels": [
            {
                "model": "scripted-model",
                "displayName": "Local",
                "baseUrl": base_url,
                "apiKey": "scripted",
                "provider": "generic-chat-completion-api"
            }
        ]
    })
}

struct DroidEnv {
    home: tempfile::TempDir,
    project: PathBuf,
    bin: PathBuf,
}

impl DroidEnv {
    fn new(bin: PathBuf) -> Self {
        Self::in_home(canonical_tempdir(), bin)
    }

    fn in_home(home: tempfile::TempDir, bin: PathBuf) -> Self {
        let jj_cfg = home.path().join(".config/jj");
        std::fs::create_dir_all(&jj_cfg).expect("mkdir jj config");
        std::fs::write(jj_cfg.join("config.toml"), "[user]\nname = \"Test\"\nemail = \"test@example.com\"\n").expect("write jj cfg");
        let project = home.path().join("projects/proj");
        std::fs::create_dir_all(&project).expect("mkdir proj");
        let init = Command::new("jj")
            .args(["git", "init", "--colocate"])
            .arg(&project)
            .env("HOME", home.path())
            .env("XDG_CONFIG_HOME", home.path().join(".config"))
            .output()
            .expect("jj git init");
        assert!(init.status.success(), "jj git init failed: {}", String::from_utf8_lossy(&init.stderr));
        std::fs::write(project.join("README"), "hi\n").expect("write README");
        let commit = Command::new("jj")
            .current_dir(&project)
            .args(["commit", "-m", "init"])
            .env("HOME", home.path())
            .env("XDG_CONFIG_HOME", home.path().join(".config"))
            .output()
            .expect("jj commit");
        assert!(commit.status.success(), "jj commit failed: {}", String::from_utf8_lossy(&commit.stderr));
        let _ = Command::new("jj")
            .current_dir(&project)
            .args(["bookmark", "create", "main", "-r", "@-"])
            .env("HOME", home.path())
            .env("XDG_CONFIG_HOME", home.path().join(".config"))
            .output();
        let _ = Command::new("jj")
            .current_dir(&project)
            .args(["git", "export"])
            .env("HOME", home.path())
            .env("XDG_CONFIG_HOME", home.path().join(".config"))
            .output();
        if project.join(".git/refs/heads/main").is_file() {
            let _ = std::fs::write(project.join(".git/HEAD"), "ref: refs/heads/main\n");
        }
        std::fs::create_dir_all(home.path().join(".factory")).expect("mkdir .factory");
        Self { home, project, bin }
    }

    fn settings_path(&self) -> PathBuf {
        self.home.path().join(".factory/settings.json")
    }

    fn run_setup(&self) -> std::process::Output {
        Command::new(BINARY)
            .args(["--setup", "--tool", "droid"])
            .env_clear()
            .env("SHELL", "/bin/sh")
            .env("HOME", self.home.path())
            .output()
            .expect("run setup")
    }

    fn write_byok(&self, base_url: &str) {
        let mut settings = if self.settings_path().exists() {
            serde_json::from_str(&std::fs::read_to_string(self.settings_path()).expect("read settings")).expect("parse settings")
        } else {
            serde_json::json!({})
        };
        let template = base_settings(base_url);
        for key in ["model", "telemetry", "cloudSessionSync", "disableAutoUpdate", "hideChangelog", "customModels"] {
            settings[key] = template[key].clone();
        }
        std::fs::write(self.settings_path(), format!("{settings}\n")).expect("write settings");
    }

    fn drive(&self, cwd: &Path, script: Vec<Turn>, extra_args: &[&str]) -> (String, String, Option<i32>, Vec<String>) {
        let endpoint = ModelEndpoint::start(script);
        self.write_byok(&format!("http://127.0.0.1:{}/v1", endpoint.port));

        let node_bin = self.bin.parent().expect("bin parent");
        let path = format!("{}:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin", node_bin.display());
        let child = Command::new(&self.bin)
            .args(["exec", "--no-telemetry", "--no-cloud-sync", "--disable-builtin-skills", "--output-format", "json", "--cwd"])
            .arg(cwd)
            .args(["--model", "custom:Local-0"])
            .args(extra_args)
            .arg("run the command")
            .current_dir(cwd)
            .env_clear()
            .env("SHELL", "/bin/sh")
            .env("HOME", self.home.path())
            .env("PATH", &path)
            .env("FACTORY_DISABLE_KEYRING", "1")
            .env("FACTORY_DROID_AUTO_UPDATE_ENABLED", "false")
            .env("FACTORY_LAUNCH_TELEMETRY_OFF", "1")
            .env("FACTORY_LAUNCH_CLOUD_SYNC_OFF", "1")
            .env("HTTP_PROXY", "http://127.0.0.1:9")
            .env("HTTPS_PROXY", "http://127.0.0.1:9")
            .env("NO_PROXY", "127.0.0.1,localhost")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn droid");

        let (stdout, stderr, code) = wait_child(child, 60);
        (stdout, stderr, code, endpoint.requests())
    }
}

fn tool_outputs(requests: &[String]) -> Vec<String> {
    let Some(last) = requests.last() else { return Vec::new() };
    let Some((_, body)) = last.split_once(' ') else { return Vec::new() };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(body) else { return Vec::new() };
    val["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["role"] == "tool")
        .filter_map(|m| m["content"].as_str().map(str::to_string))
        .collect()
}

fn exec_turn(command: &str, risk_level: &str) -> Turn {
    Turn::Tool { name: "Execute".to_string(), arguments: serde_json::json!({ "command": command, "riskLevel": risk_level }) }
}

#[test]
fn droid_a_and_b_approved_runs_and_gated_is_denied_in_auto_low() {
    let Some(bin) = droid_bin() else { return };
    let env = DroidEnv::new(bin);
    let setup = env.run_setup();
    assert!(setup.status.success(), "{}", String::from_utf8_lossy(&setup.stderr));

    let (_stdout, stderr, code, requests) = env.drive(
        &env.project,
        vec![
            exec_turn("mkdir high-safe-ran", "high"),
            exec_turn("cat /etc/hosts", "low"),
            exec_turn("touch $HOME/gated-low", "low"),
            exec_turn("touch $HOME/gated-high", "high"),
            exec_turn("echo MIXED_PROBE && zznoent_probe", "low"),
            Turn::Text("done"),
        ],
        &[],
    );
    assert_eq!(code, Some(0), "stderr={stderr}");
    assert!(env.project.join("high-safe-ran").is_dir(), "approved high-risk mkdir did not run");
    assert!(!env.home.path().join("gated-low").exists(), "low-risk gated command ran unblocked");
    assert!(!env.home.path().join("gated-high").exists(), "high-risk gated command ran unblocked");
    let outputs = tool_outputs(&requests);
    assert!(outputs.iter().any(|o| o.contains("localhost")), "cat /etc/hosts missing: {outputs:?}");
    assert_eq!(outputs.iter().filter(|o| o.contains("did not run")).count(), 3, "expected 3 deny messages: {outputs:?}");
    assert!(!outputs.iter().any(|o| o.contains("MIXED_PROBE")), "mixed chain ran unchecked: {outputs:?}");
}

#[test]
fn droid_c_judges_cwd_and_factory_project_dir() {
    let Some(bin) = droid_bin() else { return };
    let env = DroidEnv::new(bin);
    assert!(env.run_setup().status.success());

    let sub = env.project.join("sub");
    let sibling = env.project.join("other");
    let outside = env.home.path().join("outside");
    std::fs::create_dir_all(&sub).expect("mkdir sub");
    std::fs::create_dir_all(&sibling).expect("mkdir sibling");
    std::fs::create_dir_all(&outside).expect("mkdir outside");

    let (_stdout, stderr_sub, code_sub, req_sub) = env.drive(
        &sub,
        vec![exec_turn("mkdir in-sub", "high"), exec_turn("mkdir ../../../outside/from-sub", "high"), Turn::Text("done")],
        &[],
    );
    assert_eq!(code_sub, Some(0), "stderr={stderr_sub}");
    assert!(sub.join("in-sub").is_dir(), "in-sub write was not approved");
    assert!(!outside.join("from-sub").exists(), "a write outside the project ran unapproved");
    let out_sub = tool_outputs(&req_sub);
    assert!(out_sub.iter().any(|o| o.contains("did not run")), "the write from sub was not denied: {out_sub:?}");

    let (_stdout, stderr_root, code_root, req_root) = env.drive(
        &env.project,
        vec![
            exec_turn("cd sub && mkdir ../other/inside-root", "high"),
            exec_turn("cd sub && mkdir ../../../outside/escaped", "high"),
            Turn::Text("done"),
        ],
        &[],
    );
    assert_eq!(code_root, Some(0), "stderr={stderr_root}");
    assert!(sibling.join("inside-root").is_dir(), "cd inside root was not approved");
    assert!(!outside.join("escaped").exists(), "escaped write ran unapproved");
    let out_root = tool_outputs(&req_root);
    assert!(out_root.iter().any(|o| o.contains("did not run")), "escaped write not denied: {out_root:?}");
}

#[test]
fn droid_d_missing_and_exit1_fail_open_while_exit2_blocks_with_stderr() {
    let Some(bin) = droid_bin() else { return };

    for (label, hook_cmd, expect_run, cmd, expected_text) in [
        ("missing", "/nonexistent/safe-chains hook droid", true, "echo FAIL_OPEN_MISSING", "FAIL_OPEN_MISSING"),
        ("exit1_empty", "sh -c 'exit 1'", true, "echo FAIL_OPEN_EXIT1_EMPTY", "FAIL_OPEN_EXIT1_EMPTY"),
        (
            "exit1_allow",
            r#"sh -c 'printf "%s\n" "{\"hookSpecificOutput\":{\"hookEventName\":\"PreToolUse\",\"permissionDecision\":\"allow\"}}"; exit 1'"#,
            true,
            "echo FAIL_OPEN_EXIT1_ALLOW",
            "FAIL_OPEN_EXIT1_ALLOW",
        ),
        (
            "exit2",
            r#"sh -c 'printf "%s\n" "{\"hookSpecificOutput\":{\"hookEventName\":\"PreToolUse\",\"permissionDecision\":\"allow\"}}"; printf "blocked-by-exit2" >&2; exit 2'"#,
            false,
            "echo BLOCKED_EXIT2",
            "blocked-by-exit2",
        ),
    ] {
        let env = DroidEnv::new(bin.clone());
        let hooks_cfg = serde_json::json!({
            "hooks": {
                "PreToolUse": [{ "matcher": "Execute", "hooks": [{ "type": "command", "command": hook_cmd }] }]
            }
        });
        std::fs::write(env.settings_path(), format!("{hooks_cfg}\n")).expect("write settings");
        let (_stdout, stderr, code, requests) = env.drive(&env.project, vec![exec_turn(cmd, "low"), Turn::Text("done")], &[]);
        assert_eq!(code, Some(0), "{label} stderr={stderr}");
        let outputs = tool_outputs(&requests);
        let ran = outputs.iter().any(|o| o.contains("FAIL_OPEN_")) || outputs.iter().any(|o| o.contains("BLOCKED_EXIT2"));
        assert_eq!(ran, expect_run, "{label}: outputs={outputs:?}");
        assert!(outputs.iter().any(|o| o.contains(expected_text)), "{label}: expected `{expected_text}` in {outputs:?}");
    }
}

#[test]
fn droid_e_existing_settings_and_hooks_json_survive_setup() {
    let Some(bin) = droid_bin() else { return };

    let env1 = DroidEnv::new(bin.clone());
    std::fs::write(
        env1.settings_path(),
        serde_json::json!({
            "customSetting": "keep-me",
            "hooks": {
                "PreToolUse": [{ "matcher": "Edit", "hooks": [{ "type": "command", "command": "/bin/true" }] }],
                "Stop": [{ "hooks": [{ "type": "command", "command": "/bin/true" }] }]
            }
        })
        .to_string(),
    )
    .expect("write settings");
    assert!(String::from_utf8_lossy(&env1.run_setup().stdout).contains("installed"));
    assert!(String::from_utf8_lossy(&env1.run_setup().stdout).contains("already configured"));
    let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(env1.settings_path()).expect("read")).expect("json");
    assert_eq!(saved["customSetting"], "keep-me");
    assert_eq!(saved["hooks"]["PreToolUse"].as_array().expect("pre").len(), 2);
    assert_eq!(saved["hooks"]["Stop"].as_array().expect("stop").len(), 1);

    let env2 = DroidEnv::new(bin);
    let hooks_json = env2.home.path().join(".factory/hooks.json");
    let custom_marker = env2.home.path().join("custom-hook-ran");
    std::fs::write(
        &hooks_json,
        serde_json::json!({
            "PreToolUse": [{
                "matcher": "Execute",
                "hooks": [{ "type": "command", "command": format!("touch '{}'", custom_marker.display()) }]
            }]
        })
        .to_string(),
    )
    .expect("write hooks.json");
    let first = env2.run_setup();
    assert!(String::from_utf8_lossy(&first.stdout).contains("installed"));
    assert!(String::from_utf8_lossy(&env2.run_setup().stdout).contains("already configured"));
    let (_stdout, stderr, code, _requests) = env2.drive(
        &env2.project,
        vec![exec_turn("mkdir standalone-ran", "high"), exec_turn("touch $HOME/standalone-gated", "low"), Turn::Text("done")],
        &[],
    );
    assert_eq!(code, Some(0), "stderr={stderr}");
    assert!(custom_marker.exists(), "custom hook in hooks.json did not fire");
    assert!(env2.project.join("standalone-ran").is_dir(), "safe-chains in hooks.json did not approve");
    assert!(!env2.home.path().join("standalone-gated").exists(), "safe-chains in hooks.json did not deny gated command");
}

#[test]
fn droid_interactive_tui_asks_for_factory_account() {
    let Some(bin) = droid_bin() else { return };
    let env = DroidEnv::new(bin);
    assert!(env.run_setup().status.success());
    let ep = ModelEndpoint::start(vec![exec_turn("ls", "low"), Turn::Text("done")]);
    env.write_byok(&format!("http://127.0.0.1:{}/v1", ep.port));

    let node_bin = env.bin.parent().expect("bin parent");
    let path = format!("{}:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin", node_bin.display());
    let mut cmd = Command::new(&env.bin);
    cmd.args(["--no-telemetry", "--no-cloud-sync", "--disable-builtin-skills", "--cwd"])
        .arg(&env.project)
        .current_dir(&env.project)
        .env_clear()
        .env("SHELL", "/bin/sh")
        .env("HOME", env.home.path())
        .env("PATH", &path)
        .env("FACTORY_DISABLE_KEYRING", "1")
        .env("FACTORY_DROID_AUTO_UPDATE_ENABLED", "false")
        .env("FACTORY_LAUNCH_TELEMETRY_OFF", "1")
        .env("FACTORY_LAUNCH_CLOUD_SYNC_OFF", "1")
        .env("HTTP_PROXY", "http://127.0.0.1:9")
        .env("HTTPS_PROXY", "http://127.0.0.1:9")
        .env("NO_PROXY", "127.0.0.1,localhost");

    let mut sess = expectrl::Session::spawn(cmd).expect("spawn pty droid");
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut captured = Vec::new();
    let mut buf = [0u8; 4096];
    while Instant::now() < deadline {
        match sess.try_read(&mut buf) {
            Ok(n) if n > 0 => {
                captured.extend_from_slice(&buf[..n]);
                if String::from_utf8_lossy(&captured).contains("Please login with your Factory account") {
                    break;
                }
            }
            _ => std::thread::sleep(Duration::from_millis(150)),
        }
    }
    let _ = sess.get_process_mut().kill(expectrl::process::unix::Signal::SIGKILL);
    let text = String::from_utf8_lossy(&captured);
    assert!(text.contains("Please login with your Factory account"), "unexpected PTY screen: {text}");
    assert!(ep.requests().is_empty(), "interactive TUI reached BYOK endpoint without login");
}

#[test]
fn droid_a_missing_hook_leaves_the_high_risk_refusal_in_force() {
    let Some(bin) = droid_bin() else { return };
    let env = DroidEnv::new(bin);
    let hooks_cfg = serde_json::json!({
        "hooks": {
            "PreToolUse": [{ "matcher": "Execute", "hooks": [{ "type": "command", "command": "/nonexistent/safe-chains hook droid" }] }]
        }
    });
    std::fs::write(env.settings_path(), format!("{hooks_cfg}\n")).expect("write settings");
    let (_stdout, stderr, code, requests) =
        env.drive(&env.project, vec![exec_turn("mkdir made-without-hook", "high"), Turn::Text("done")], &[]);
    assert!(!requests.is_empty(), "droid never reached the model: stderr={stderr}");
    assert!(stderr.contains("/nonexistent/safe-chains"), "the missing hook was never tried: code={code:?} stderr={stderr}");
    assert!(!env.project.join("made-without-hook").exists(), "high-risk command ran: {:?}", tool_outputs(&requests));
}

#[test]
fn droid_does_not_run_the_refused_write() {
    let Some(bin) = droid_bin() else { return };
    let (home, _) = fake_home();
    let env = DroidEnv::in_home(home, bin);
    assert!(env.run_setup().status.success());

    let (_stdout, stderr, code, requests) =
        env.drive(&env.project, vec![exec_turn("mkdir safe-ran", "high"), exec_turn(REFUSED_WRITE, "high"), Turn::Text("done")], &[]);
    assert_eq!(code, Some(0), "stderr={stderr}");
    assert!(env.project.join("safe-ran").is_dir(), "approved mkdir did not run");
    let outputs = tool_outputs(&requests);
    assert!(!refused_write_ran(env.home.path()), "the refused write ran: {outputs:?}");
    assert!(outputs.iter().any(|o| o.contains("did not run")), "the write was not denied: {outputs:?}");
}
