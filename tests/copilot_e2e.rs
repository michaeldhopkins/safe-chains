//! End-to-end drives of the real GitHub Copilot CLI binary, pinned to v1.0.129.
//!
//! `COPILOT_BIN=/path/to/copilot` selects the binary; every test here SKIPS WITH A LOUD MESSAGE
//! when it is unset.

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

fn copilot_bin() -> Option<PathBuf> {
    match std::env::var_os("COPILOT_BIN") {
        Some(path) => Some(PathBuf::from(path)),
        None => {
            // Written to the handle, which the test harness does not capture, so a passing run says it.
            let _ = std::io::Write::write_fmt(
                &mut std::io::stderr(),
                format_args!(
                    "SKIP (loud): tests/copilot_e2e.rs did not run — set COPILOT_BIN=/path/to/copilot (v1.0.129) to \
                 drive the real Copilot CLI binary.\n"
                ),
            );
            None
        }
    }
}

fn canonical_tempdir() -> tempfile::TempDir {
    let base = std::fs::canonicalize(std::env::var_os("TMPDIR").unwrap_or_else(|| "/tmp".into())).expect("tempdir base");
    tempfile::Builder::new().prefix("sc-copilot-e2e-").tempdir_in(base).expect("tempdir")
}

fn wait_child(mut child: Child, seconds: u64) -> (String, String, Option<i32>) {
    let stdout = read_pipe(child.stdout.take());
    let stderr = read_pipe(child.stderr.take());
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let code = loop {
        match child.try_wait().expect("poll copilot") {
            Some(status) => break status.code(),
            None if Instant::now() > deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            None => std::thread::sleep(Duration::from_millis(250)),
        }
    };
    let stdout = stdout.join().expect("copilot stdout");
    let mut stderr = stderr.join().expect("copilot stderr");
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

struct CopilotEnv {
    home: tempfile::TempDir,
    project: PathBuf,
    bin: PathBuf,
}

impl CopilotEnv {
    fn new(bin: PathBuf) -> Self {
        Self::in_home(canonical_tempdir(), bin)
    }

    fn in_home(home: tempfile::TempDir, bin: PathBuf) -> Self {
        let jj_cfg_dir = home.path().join(".config/jj");
        std::fs::create_dir_all(&jj_cfg_dir).expect("mkdir jj config");
        std::fs::write(jj_cfg_dir.join("config.toml"), "[user]\nname = \"Test\"\nemail = \"test@example.com\"\n").expect("write jj config");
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
        let bookmark = Command::new("jj")
            .current_dir(&project)
            .args(["bookmark", "create", "main", "-r", "@-"])
            .env("HOME", home.path())
            .env("XDG_CONFIG_HOME", home.path().join(".config"))
            .output()
            .expect("jj bookmark");
        assert!(bookmark.status.success(), "jj bookmark failed: {}", String::from_utf8_lossy(&bookmark.stderr));
        let export = Command::new("jj")
            .current_dir(&project)
            .args(["git", "export"])
            .env("HOME", home.path())
            .env("XDG_CONFIG_HOME", home.path().join(".config"))
            .output()
            .expect("jj git export");
        assert!(export.status.success(), "jj git export failed: {}", String::from_utf8_lossy(&export.stderr));
        if project.join(".git/refs/heads/main").is_file() {
            let _ = std::fs::write(project.join(".git/HEAD"), "ref: refs/heads/main\n");
        }
        std::fs::create_dir_all(home.path().join(".copilot/hooks")).expect("mkdir .copilot/hooks");
        std::fs::write(home.path().join(".copilot/config.json"), serde_json::json!({ "trustedFolders": [project] }).to_string())
            .expect("write copilot config.json");
        Self { home, project, bin }
    }

    fn run_setup(&self) -> std::process::Output {
        Command::new(BINARY)
            .args(["--setup", "--tool", "copilot"])
            .env_clear()
            .env("SHELL", "/bin/sh")
            .env("HOME", self.home.path())
            .output()
            .expect("run setup")
    }

    fn drive(&self, cwd: &Path, script: Vec<Turn>) -> (String, String, Option<i32>, Vec<String>) {
        let shim_dir = self.home.path().join("shim");
        std::fs::create_dir_all(&shim_dir).expect("mkdir shim");
        let shim = shim_dir.join("safe-chains");
        if !shim.exists() {
            #[cfg(unix)]
            std::os::unix::fs::symlink(BINARY, &shim).expect("symlink safe-chains");
        }
        let node_bin = self.bin.parent().expect("bin parent");
        let path = format!("{}:{}:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin", shim_dir.display(), node_bin.display());

        let endpoint = ModelEndpoint::start(script);
        let base_url = format!("http://127.0.0.1:{}/v1", endpoint.port);

        let child = Command::new(&self.bin)
            .args([
                "--no-auto-update", "--disable-client-telemetry", "--disable-builtin-mcps", "--no-custom-instructions", "--trust-folder",
                "--output-format", "json", "-p", "run the command",
            ])
            .current_dir(cwd)
            .env_clear()
            .env("SHELL", "/bin/sh")
            .env("HOME", self.home.path())
            .env("COPILOT_HOME", self.home.path().join(".copilot"))
            .env("PATH", &path)
            .env("COPILOT_OFFLINE", "true")
            .env("COPILOT_TELEMETRY_DISABLED", "true")
            .env("COPILOT_AUTO_UPDATE", "false")
            .env("COPILOT_DISABLE_LOGIN_SHELL_ENV", "true")
            .env("COPILOT_PROVIDER_TYPE", "openai")
            .env("COPILOT_PROVIDER_BASE_URL", &base_url)
            .env("COPILOT_PROVIDER_WIRE_API", "completions")
            .env("COPILOT_PROVIDER_API_KEY", "scripted")
            .env("COPILOT_MODEL", "gpt-4o")
            .env("HTTP_PROXY", "http://127.0.0.1:9")
            .env("HTTPS_PROXY", "http://127.0.0.1:9")
            .env("NO_PROXY", "127.0.0.1,localhost")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn copilot");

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

fn bash_turn(command: &str) -> Turn {
    Turn::Tool { name: "bash".to_string(), arguments: serde_json::json!({ "command": command, "description": "run check" }) }
}

#[test]
fn copilot_a_and_b_approved_runs_without_prompt_and_gated_is_refused() {
    let Some(bin) = copilot_bin() else { return };
    let env = CopilotEnv::new(bin);
    let setup = env.run_setup();
    assert!(setup.status.success(), "{}", String::from_utf8_lossy(&setup.stderr));

    let (stdout, stderr, code, requests) = env.drive(
        &env.project,
        vec![bash_turn("mkdir safe-ran"), bash_turn("cat /etc/hosts"), bash_turn("touch $HOME/gated-ran"), Turn::Text("done")],
    );
    assert_eq!(code, Some(0), "stderr={stderr}");
    assert!(stdout.contains("\"copilotVersion\":\"1.0.129\""), "unexpected copilot version: {stdout}");
    assert!(env.project.join("safe-ran").is_dir(), "approved mkdir did not run: {stdout}");
    assert!(!env.home.path().join("gated-ran").exists(), "gated touch ran unapproved");
    let outputs = tool_outputs(&requests);
    assert!(outputs.iter().any(|o| o.contains("localhost")), "cat /etc/hosts did not run: {outputs:?}");
    assert!(outputs.iter().any(|o| o.contains("Permission denied")), "gated call was not denied: {outputs:?}");
}

#[test]
fn copilot_c_judges_session_cwd_and_copilot_project_dir() {
    let Some(bin) = copilot_bin() else { return };
    let env = CopilotEnv::new(bin);
    assert!(env.run_setup().status.success());

    let sub = env.project.join("sub");
    let sibling = env.project.join("other");
    let outside = env.home.path().join("outside");
    std::fs::create_dir_all(&sub).expect("mkdir sub");
    std::fs::create_dir_all(&sibling).expect("mkdir sibling");
    std::fs::create_dir_all(&outside).expect("mkdir outside");

    let (_stdout, stderr_sub, code_sub, req_sub) =
        env.drive(&sub, vec![bash_turn("mkdir in-sub"), bash_turn("mkdir ../../../outside/from-sub"), Turn::Text("done")]);
    let out_sub = tool_outputs(&req_sub);
    assert_eq!(code_sub, Some(0), "stderr={stderr_sub}");
    assert!(sub.join("in-sub").is_dir(), "in-sub write was not approved: {out_sub:?}");
    assert!(!outside.join("from-sub").exists(), "a write outside the project ran unapproved");
    assert!(out_sub.iter().any(|o| o.contains("Permission denied")), "the write from sub was not refused: {out_sub:?}");

    let (_stdout, stderr_root, code_root, req_root) = env.drive(
        &env.project,
        vec![bash_turn("cd sub && mkdir ../other/inside-root"), bash_turn("cd sub && mkdir ../../../outside/escaped"), Turn::Text("done")],
    );
    let out_root = tool_outputs(&req_root);
    assert_eq!(code_root, Some(0), "stderr={stderr_root}");
    assert!(sibling.join("inside-root").is_dir(), "cd inside root was not approved: {out_root:?}");
    assert!(!outside.join("escaped").exists(), "escaped write ran unapproved");
    assert!(out_root.iter().any(|o| o.contains("Permission denied")), "escaped write not refused: {out_root:?}");
}

#[test]
fn copilot_d_missing_or_failing_hook_fails_closed_and_timeout_fails_open() {
    let Some(bin) = copilot_bin() else { return };

    for (label, hook_cmd, timeout_sec, expect_run, cmd) in [
        ("missing", "/nonexistent/safe-chains hook copilot".to_string(), 5, false, "echo FAIL_CLOSED_MISSING"),
        (
            "exit1",
            "sh -c 'printf \"%s\\n\" \"{\\\"permissionDecision\\\":\\\"allow\\\"}\"; exit 1'".to_string(),
            5,
            false,
            "echo FAIL_CLOSED_EXIT1",
        ),
        ("timeout", "sleep 2".to_string(), 1, true, "echo FAIL_OPEN_TIMEOUT"),
    ] {
        let env = CopilotEnv::new(bin.clone());
        let hook_path = env.home.path().join(".copilot/hooks/safe-chains.json");
        let cfg = serde_json::json!({
            "version": 1,
            "hooks": {
                "preToolUse": [{ "type": "command", "bash": hook_cmd, "timeoutSec": timeout_sec }]
            }
        });
        std::fs::write(&hook_path, format!("{cfg}\n")).expect("write hook");
        let (_stdout, stderr, code, requests) = env.drive(&env.project, vec![bash_turn(cmd), Turn::Text("done")]);
        assert_eq!(code, Some(0), "{label} stderr={stderr}");
        let outputs = tool_outputs(&requests);
        let needle = cmd.strip_prefix("echo ").expect("echo cmd");
        let ran = outputs.iter().any(|o| o.contains(needle));
        assert_eq!(ran, expect_run, "{label}: outputs={outputs:?}");
    }
}

#[test]
fn copilot_e_existing_hooks_and_settings_survive_setup() {
    let Some(bin) = copilot_bin() else { return };
    let env = CopilotEnv::new(bin);
    let copilot_dir = env.home.path().join(".copilot");
    let settings_path = copilot_dir.join("settings.json");
    let other_hook = copilot_dir.join("hooks/custom.json");
    let main_hook = copilot_dir.join("hooks/safe-chains.json");
    let marker = env.home.path().join("existing-hook-ran");

    std::fs::write(&settings_path, r#"{"banner":"never","theme":"dim"}"#).expect("write settings");
    let custom_script = format!("touch '{}'", marker.display());
    std::fs::write(
        &other_hook,
        serde_json::json!({ "version": 1, "hooks": { "preToolUse": [{ "type": "command", "bash": custom_script }] } }).to_string(),
    )
    .expect("write custom hook");
    std::fs::write(
        &main_hook,
        serde_json::json!({
            "version": 1,
            "hooks": {
                "preToolUse": [{ "type": "command", "bash": "true" }],
                "postToolUse": [{ "type": "command", "bash": "true" }]
            }
        })
        .to_string(),
    )
    .expect("write safe-chains.json");

    let first = env.run_setup();
    assert!(first.status.success());
    assert!(String::from_utf8_lossy(&first.stdout).contains("installed"), "{}", String::from_utf8_lossy(&first.stdout));
    let second = env.run_setup();
    assert!(second.status.success());
    assert!(String::from_utf8_lossy(&second.stdout).contains("already configured"), "{}", String::from_utf8_lossy(&second.stdout));

    let preserved_settings: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&settings_path).expect("read")).expect("json");
    assert_eq!(preserved_settings["theme"], "dim");
    assert!(other_hook.exists());
    let merged: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&main_hook).expect("read")).expect("json");
    assert_eq!(merged["hooks"]["preToolUse"].as_array().expect("pre").len(), 2);
    assert_eq!(merged["hooks"]["postToolUse"].as_array().expect("post").len(), 1);

    let (_stdout, stderr, code, _requests) = env.drive(&env.project, vec![bash_turn("mkdir safe-ran"), Turn::Text("done")]);
    assert_eq!(code, Some(0), "stderr={stderr}");
    assert!(marker.exists(), "pre-existing hook did not fire after setup");
    assert!(env.project.join("safe-ran").is_dir(), "safe-chains hook did not approve after setup");
}

#[test]
fn copilot_a_timed_out_hook_leaves_copilots_own_permission_rules_in_force() {
    let Some(bin) = copilot_bin() else { return };
    let env = CopilotEnv::new(bin);
    let hook_path = env.home.path().join(".copilot/hooks/safe-chains.json");
    let cfg = serde_json::json!({
        "version": 1,
        "hooks": { "preToolUse": [{ "type": "command", "bash": "sleep 2", "timeoutSec": 1 }] }
    });
    std::fs::write(&hook_path, format!("{cfg}\n")).expect("write hook");
    let target = env.home.path().join("written-after-timeout");
    let (_stdout, stderr, code, requests) =
        env.drive(&env.project, vec![bash_turn("touch $HOME/written-after-timeout"), Turn::Text("done")]);
    assert_eq!(code, Some(0), "stderr={stderr}");
    let outputs = tool_outputs(&requests);
    assert!(outputs.iter().any(|o| o.contains("Permission denied")), "the write was not refused: {outputs:?}");
    assert!(!target.exists(), "a write ran after the hook timed out: {outputs:?}");
}

#[test]
fn copilot_does_not_run_the_refused_write() {
    let Some(bin) = copilot_bin() else { return };
    let (home, _) = fake_home();
    let env = CopilotEnv::in_home(home, bin);
    assert!(env.run_setup().status.success());

    let (_stdout, stderr, code, requests) =
        env.drive(&env.project, vec![bash_turn("mkdir safe-ran"), bash_turn(REFUSED_WRITE), Turn::Text("done")]);
    assert_eq!(code, Some(0), "stderr={stderr}");
    assert!(env.project.join("safe-ran").is_dir(), "approved mkdir did not run");
    let outputs = tool_outputs(&requests);
    assert!(!refused_write_ran(env.home.path()), "the refused write ran: {outputs:?}");
    assert!(outputs.iter().any(|o| o.contains("Permission denied")), "the write was not denied: {outputs:?}");
}
