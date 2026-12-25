//! End-to-end drives of the real Qwen Code binary, pinned to v0.31.0.
//!
//! `QWEN_BIN=/path/to/qwen` selects the binary; every test here SKIPS WITH A LOUD MESSAGE when
//! it is unset.

#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/refused_write.rs"]
mod refused_write;

#[path = "support/model_endpoint.rs"]
mod model_endpoint;

use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use model_endpoint::{ModelEndpoint, Turn};

use refused_write::{REFUSED_WRITE, fake_home, refused_write_ran};

const BINARY: &str = env!("CARGO_BIN_EXE_safe-chains");

fn qwen_bin() -> Option<PathBuf> {
    match std::env::var_os("QWEN_BIN") {
        Some(path) => Some(PathBuf::from(path)),
        None => {
            // Written to the handle, which the test harness does not capture, so a passing run says it.
            let _ = std::io::Write::write_fmt(
                &mut std::io::stderr(),
                format_args!(
                    "SKIP (loud): tests/qwen_e2e.rs did not run — set QWEN_BIN=/path/to/qwen (v0.31.0) to drive \
                 the real Qwen Code binary.\n"
                ),
            );
            None
        }
    }
}

fn canonical_tempdir() -> tempfile::TempDir {
    let base = std::fs::canonicalize(std::env::var_os("TMPDIR").unwrap_or_else(|| "/tmp".into())).expect("tempdir base");
    tempfile::Builder::new().prefix("sc-qwen-e2e-").tempdir_in(base).expect("tempdir")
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

fn wait_status(child: &mut Child, seconds: u64) -> Option<i32> {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        match child.try_wait().expect("poll qwen") {
            Some(status) => return status.code(),
            None if Instant::now() > deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

struct QwenEnv {
    home: tempfile::TempDir,
    project: PathBuf,
    bin: PathBuf,
}

struct StreamRun {
    lines: Vec<String>,
    stderr: String,
    code: Option<i32>,
    prompted: Vec<serde_json::Value>,
    requests: Vec<String>,
}

impl QwenEnv {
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
        std::fs::create_dir_all(home.path().join(".qwen")).expect("mkdir .qwen");
        let settings = serde_json::json!({
            "telemetry": { "enabled": false },
            "privacy": { "usageStatisticsEnabled": false },
            "general": { "enableAutoUpdate": false }
        });
        std::fs::write(home.path().join(".qwen/settings.json"), format!("{settings}\n")).expect("write settings");
        Self { home, project, bin }
    }

    fn settings_path(&self) -> PathBuf {
        self.home.path().join(".qwen/settings.json")
    }

    fn run_setup(&self) -> std::process::Output {
        Command::new(BINARY)
            .args(["--setup", "--tool", "qwen"])
            .env_clear()
            .env("SHELL", "/bin/sh")
            .env("HOME", self.home.path())
            .output()
            .expect("run setup")
    }

    fn wrap_hook_spy(&self, log_file: &Path) {
        let mut json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(self.settings_path()).expect("read")).expect("json");
        let orig = json["hooks"]["PreToolUse"][0]["hooks"][0]["command"].as_str().expect("hook cmd").to_string();
        let spy = self.home.path().join("qwen-spy.sh");
        let script = format!(
            "#!/bin/bash\nstdin=$(cat)\nprintf '=== QWEN HOOK ===\\nPWD=%s\\nQWEN_PROJECT_DIR=%s\\nSTDIN=%s\\n' \"$PWD\" \"${{QWEN_PROJECT_DIR:-}}\" \"$stdin\" >> '{}'\nout=$(printf '%s' \"$stdin\" | {orig})\nrc=$?\nprintf 'RC=%s STDOUT=%s\\n' \"$rc\" \"$out\" >> '{}'\nprintf '%s' \"$out\"\nexit $rc\n",
            log_file.display(),
            log_file.display()
        );
        std::fs::write(&spy, script).expect("write spy");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&spy, std::fs::Permissions::from_mode(0o755)).expect("chmod spy");
        }
        json["hooks"]["PreToolUse"][0]["hooks"][0]["command"] = serde_json::Value::String(spy.display().to_string());
        std::fs::write(self.settings_path(), format!("{json}\n")).expect("rewrite settings");
    }

    fn spawn_qwen(&self, cwd: &Path, base_url: &str, args: &[&str], piped_stdin: bool) -> Child {
        let shim_dir = self.home.path().join("shim");
        std::fs::create_dir_all(&shim_dir).expect("mkdir shim");
        let shim = shim_dir.join("safe-chains");
        if !shim.exists() {
            #[cfg(unix)]
            std::os::unix::fs::symlink(BINARY, &shim).expect("symlink safe-chains");
        }
        let node_bin = self.bin.parent().expect("bin parent");
        let path = format!("{}:{}:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin", shim_dir.display(), node_bin.display());
        let mut cmd = Command::new(&self.bin);
        cmd.args([
            "--auth-type", "openai", "--model", "gpt-4o", "--openai-base-url", base_url, "--openai-api-key", "scripted",
            "--chat-recording", "false",
        ])
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .env("SHELL", "/bin/sh")
        .env("HOME", self.home.path())
        .env("QWEN_HOME", self.home.path().join(".qwen"))
        .env("PATH", &path)
        .env("QWEN_CODE_SKIP_UPDATE_CHECK_ONCE", "true")
        .env("QWEN_CODE_MODELS_DEV_REFRESH", "off")
        .env("QWEN_CODE_DISABLE_PRECONNECT", "1")
        .env("OPENAI_API_KEY", "scripted")
        .env("OPENAI_BASE_URL", base_url)
        .env("OPENAI_MODEL", "gpt-4o")
        .env("HTTP_PROXY", "http://127.0.0.1:9")
        .env("HTTPS_PROXY", "http://127.0.0.1:9")
        .env("NO_PROXY", "127.0.0.1,localhost")
        .stdin(if piped_stdin { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        cmd.spawn().expect("spawn qwen")
    }

    fn drive_stream(&self, cwd: &Path, script: Vec<Turn>, extra_args: &[&str], approve_prompts: bool) -> StreamRun {
        let endpoint = ModelEndpoint::start(script);
        let base_url = format!("http://127.0.0.1:{}/v1", endpoint.port);
        let mut args = vec!["--input-format", "stream-json", "--output-format", "stream-json", "--approval-mode", "default"];
        args.extend_from_slice(extra_args);
        let mut child = self.spawn_qwen(cwd, &base_url, &args, true);
        let mut stdin = child.stdin.take().expect("stdin");
        let stdout = child.stdout.take().expect("stdout");
        let stderr_handle = read_pipe(child.stderr.take());

        let init = serde_json::json!({ "type": "control_request", "request_id": "init_1", "request": { "subtype": "initialize" } });
        let msg = serde_json::json!({ "type": "user", "message": { "role": "user", "content": "run the command" } });
        writeln!(stdin, "{init}").expect("write init");
        writeln!(stdin, "{msg}").expect("write user msg");
        let _ = stdin.flush();

        let behavior = if approve_prompts { "allow" } else { "deny" };
        let (mut lines, mut prompted) = (Vec::new(), Vec::new());
        let mut reader = std::io::BufReader::new(stdout);
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap_or(0) > 0 {
            let trimmed = line.trim().to_string();
            line.clear();
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&trimmed) {
                if val["type"] == "control_request" && val["request"]["subtype"] == "can_use_tool" {
                    prompted.push(val["request"].clone());
                    if let Some(req_id) = val["request_id"].as_str() {
                        let reply = serde_json::json!({
                            "type": "control_response",
                            "response": { "subtype": "success", "request_id": req_id, "response": { "behavior": behavior } }
                        });
                        let _ = writeln!(stdin, "{reply}");
                        let _ = stdin.flush();
                    }
                } else if val["type"] == "result" {
                    lines.push(trimmed);
                    drop(stdin);
                    break;
                }
            }
            lines.push(trimmed);
        }

        let code = wait_status(&mut child, 60);
        let stderr = stderr_handle.join().expect("stderr");
        StreamRun { lines, stderr, code, prompted, requests: endpoint.requests() }
    }

    fn drive_prompt(&self, cwd: &Path, script: Vec<Turn>, extra_args: &[&str]) -> (String, String, Option<i32>, Vec<String>) {
        let endpoint = ModelEndpoint::start(script);
        let base_url = format!("http://127.0.0.1:{}/v1", endpoint.port);
        let mut args = vec!["--output-format", "json", "-p", "run the command"];
        args.extend_from_slice(extra_args);
        let mut child = self.spawn_qwen(cwd, &base_url, &args, false);
        let stdout_handle = read_pipe(child.stdout.take());
        let stderr_handle = read_pipe(child.stderr.take());
        let code = wait_status(&mut child, 60);
        (stdout_handle.join().expect("stdout"), stderr_handle.join().expect("stderr"), code, endpoint.requests())
    }
}

fn all_tool_outputs(requests: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for req in requests {
        let Some((_, body)) = req.split_once(' ') else { continue };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(body) else { continue };
        for msg in val["messages"].as_array().into_iter().flatten() {
            if msg["role"] != "tool" {
                continue;
            }
            if let Some(text) = msg["content"].as_str() {
                out.push(text.to_string());
            } else if let Some(parts) = msg["content"].as_array() {
                for part in parts {
                    if let Some(text) = part["text"].as_str() {
                        out.push(text.to_string());
                    }
                }
            }
        }
    }
    out
}

fn shell_turn(command: &str, directory: Option<&Path>) -> Turn {
    let mut args = serde_json::json!({ "command": command });
    if let Some(dir) = directory {
        args["directory"] = serde_json::Value::String(dir.display().to_string());
    }
    Turn::Tool { name: "run_shell_command".to_string(), arguments: args }
}

#[test]
fn qwen_a_and_b_allow_still_prompts_gated_prompts_and_mixed_chain_adds_context() {
    let Some(bin) = qwen_bin() else { return };
    let env = QwenEnv::new(bin);
    assert!(env.run_setup().status.success());
    let log_file = env.home.path().join("qwen-ab.log");
    env.wrap_hook_spy(&log_file);

    let denied = env.drive_stream(
        &env.project,
        vec![shell_turn("mkdir safe-ran", None), shell_turn("touch $HOME/gated-ran", None), Turn::Text("done")],
        &[],
        false,
    );
    assert_eq!(denied.code, Some(0), "stderr={}", denied.stderr);
    assert!(denied.lines.iter().any(|l| l.contains("\"0.31.0\"")), "unexpected qwen version: {:?}", denied.lines.first());
    assert_eq!(denied.prompted.len(), 2, "allow must still prompt in default mode: {:?}", denied.prompted);
    assert!(!env.project.join("safe-ran").is_dir(), "declined command should not run");
    assert!(!env.home.path().join("gated-ran").exists(), "declined gated command should not run");
    let hook_log = std::fs::read_to_string(&log_file).unwrap_or_default();
    assert!(hook_log.contains("\"permissionDecision\":\"allow\""), "missing allow on safe cmd: {hook_log}");

    let allowed = env.drive_stream(&env.project, vec![shell_turn("cat /etc/hosts && zznoent_probe", None), Turn::Text("done")], &[], true);
    assert_eq!(allowed.code, Some(0), "stderr={}", allowed.stderr);
    let outputs = all_tool_outputs(&allowed.requests);
    assert!(
        outputs.iter().any(|o| o.contains("localhost")),
        "cat /etc/hosts output missing: outputs={outputs:?} reqs={:?}",
        allowed.requests
    );
    assert!(outputs.iter().any(|o| o.contains("did not auto-approve 1 of 2 segments")), "additionalContext dropped: outputs={outputs:?}");

    let (_stdout, stderr_p, code_p, req_p) =
        env.drive_prompt(&env.project, vec![shell_turn("mkdir p-blocked", None), Turn::Text("done")], &[]);
    assert_eq!(code_p, Some(0), "stderr={stderr_p}");
    assert!(!env.project.join("p-blocked").is_dir(), "PreToolUse allow must not bypass headless refusal");
    assert!(
        all_tool_outputs(&req_p)
            .iter()
            .any(|o| o.contains("requires permission to use \"run_shell_command\"")),
        "outputs={:?} reqs={:?}",
        all_tool_outputs(&req_p),
        req_p
    );
}

#[test]
fn qwen_c_judges_directory_argument_and_project_dir() {
    let Some(bin) = qwen_bin() else { return };
    let env = QwenEnv::new(bin);
    assert!(env.run_setup().status.success());
    let log_file = env.home.path().join("qwen-c.log");
    env.wrap_hook_spy(&log_file);

    let sub = env.project.join("sub");
    let sibling = env.project.join("other");
    let outside = env.home.path().join("outside");
    std::fs::create_dir_all(&sub).expect("mkdir sub");
    std::fs::create_dir_all(&sibling).expect("mkdir sibling");
    std::fs::create_dir_all(&outside).expect("mkdir outside");

    let run = env.drive_stream(
        &env.project,
        vec![
            shell_turn("mkdir in-sub && mkdir ../other/in-root", Some(&sub)),
            shell_turn("mkdir escaped-outside", Some(&outside)),
            Turn::Tool {
                name: "run_shell_command".to_string(),
                arguments: serde_json::json!({ "command": "mkdir ../climbed-rel", "directory": "sub" }),
            },
            Turn::Text("done"),
        ],
        &[],
        true,
    );
    assert_eq!(run.code, Some(0), "stderr={}", run.stderr);
    assert!(sub.join("in-sub").is_dir(), "command with directory arg did not execute inside sub");
    assert!(sibling.join("in-root").is_dir(), "in-root sibling via directory arg did not run");
    let trace = std::fs::read_to_string(&log_file).unwrap_or_default();
    let sections: Vec<&str> = trace.split("=== QWEN HOOK ===").filter(|s| !s.trim().is_empty()).collect();
    assert_eq!(sections.len(), 3, "expected 3 hook calls: {trace}");
    assert!(sections[0].contains(&format!("QWEN_PROJECT_DIR={}", env.project.display())), "missing QWEN_PROJECT_DIR: {}", sections[0]);
    assert!(sections[0].contains("\"permissionDecision\":\"allow\""), "in-workspace directory should allow: {}", sections[0]);
    assert!(!sections[1].contains("\"permissionDecision\""), "outside directory must abstain: {}", sections[1]);
    assert!(!sections[2].contains("\"permissionDecision\""), "climbing from relative directory must abstain: {}", sections[2]);
}

#[test]
fn qwen_d_missing_and_exit1_continue_while_exit2_blocks_with_stderr() {
    let Some(bin) = qwen_bin() else { return };

    for (label, hook_cmd, expect_run, cmd, needle) in [
        ("missing", "/nonexistent/safe-chains hook qwen", true, "echo CONTINUE_MISSING", "CONTINUE_MISSING"),
        (
            "exit1",
            r#"sh -c 'printf "%s\n" "{\"hookSpecificOutput\":{\"hookEventName\":\"PreToolUse\",\"permissionDecision\":\"deny\",\"permissionDecisionReason\":\"ignored-on-exit1\"}}"; exit 1'"#,
            true,
            "echo CONTINUE_EXIT1",
            "CONTINUE_EXIT1",
        ),
        (
            "exit2",
            r#"sh -c 'printf "%s\n" "{\"hookSpecificOutput\":{\"hookEventName\":\"PreToolUse\",\"permissionDecision\":\"allow\"}}"; printf "blocked-by-exit2" >&2; exit 2'"#,
            false,
            "echo BLOCKED_EXIT2",
            "blocked-by-exit2",
        ),
    ] {
        let env = QwenEnv::new(bin.clone());
        let mut settings: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(env.settings_path()).expect("read")).expect("json");
        settings["hooks"] = serde_json::json!({
            "PreToolUse": [{ "matcher": "^run_shell_command$", "hooks": [{ "type": "command", "command": hook_cmd, "timeout": 60 }] }]
        });
        std::fs::write(env.settings_path(), format!("{settings}\n")).expect("write");

        let (_stdout, stderr, code, requests) =
            env.drive_prompt(&env.project, vec![shell_turn(cmd, None), Turn::Text("done")], &["--allowed-tools", "run_shell_command"]);
        assert_eq!(code, Some(0), "{label} stderr={stderr}");
        let outputs = all_tool_outputs(&requests);
        let ran = outputs.iter().any(|o| o.contains("CONTINUE_")) || outputs.iter().any(|o| o.contains("BLOCKED_EXIT2"));
        assert_eq!(ran, expect_run, "{label}: outputs={outputs:?} reqs={requests:?}");
        assert!(outputs.iter().any(|o| o.contains(needle)), "{label}: expected `{needle}` in {outputs:?} reqs={requests:?}");
    }
}

#[test]
fn qwen_e_existing_settings_hooks_and_legacy_migration_survive_setup() {
    let Some(bin) = qwen_bin() else { return };
    let env = QwenEnv::new(bin);
    let stop_marker = env.home.path().join("stop-hook-ran");
    let custom_pre = env.home.path().join("custom-pre-ran");

    std::fs::write(
        env.settings_path(),
        serde_json::json!({
            "telemetry": { "enabled": false },
            "privacy": { "usageStatisticsEnabled": false },
            "general": { "enableAutoUpdate": false },
            "customKeep": "yes",
            "hooks": {
                "PreToolUse": [
                    { "matcher": "^run_shell_command$", "hooks": [{ "type": "command", "command": format!("touch '{}'", custom_pre.display()), "timeout": 10 }] },
                    { "matcher": "^Bash$", "hooks": [{ "type": "command", "command": "safe-chains hook qwen", "timeout": 60000 }] }
                ],
                "Stop": [
                    { "hooks": [{ "type": "command", "command": format!("touch '{}'", stop_marker.display()), "timeout": 10 }] }
                ]
            }
        })
        .to_string(),
    )
    .expect("write");

    let first = env.run_setup();
    assert!(first.status.success());
    let second = env.run_setup();
    assert!(second.status.success());
    assert!(String::from_utf8_lossy(&second.stdout).contains("already configured"), "{}", String::from_utf8_lossy(&second.stdout));

    let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(env.settings_path()).expect("read")).expect("json");
    assert_eq!(saved["customKeep"], "yes");
    assert_eq!(saved["hooks"]["PreToolUse"].as_array().expect("pre").len(), 2);
    assert_eq!(saved["hooks"]["PreToolUse"][1]["matcher"], "^run_shell_command$");
    assert_eq!(saved["hooks"]["PreToolUse"][1]["hooks"][0]["timeout"], 60);
    assert_eq!(saved["hooks"]["Stop"].as_array().expect("stop").len(), 1);

    let (_stdout, stderr, code, _reqs) = env.drive_prompt(
        &env.project,
        vec![shell_turn("echo AFTER_MIGRATION", None), Turn::Text("done")],
        &["--allowed-tools", "run_shell_command"],
    );
    assert_eq!(code, Some(0), "stderr={stderr}");
    assert!(custom_pre.exists(), "custom PreToolUse hook did not fire");
    assert!(stop_marker.exists(), "custom Stop hook did not fire");
}

#[test]
fn qwen_a_missing_hook_leaves_qwens_own_permission_rules_in_force() {
    let Some(bin) = qwen_bin() else { return };
    let env = QwenEnv::new(bin);
    let mut settings: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(env.settings_path()).expect("read")).expect("json");
    settings["hooks"] = serde_json::json!({
        "PreToolUse": [{ "matcher": "^run_shell_command$",
            "hooks": [{ "type": "command", "command": "/nonexistent/safe-chains hook qwen", "timeout": 60 }] }]
    });
    std::fs::write(env.settings_path(), format!("{settings}\n")).expect("write");
    let (_stdout, stderr, code, requests) =
        env.drive_prompt(&env.project, vec![shell_turn("mkdir made-without-hook", None), Turn::Text("done")], &[]);
    assert_eq!(code, Some(0), "stderr={stderr}");
    let outputs = all_tool_outputs(&requests);
    assert!(outputs.iter().any(|o| o.contains("requires permission")), "the call was not refused: {outputs:?}");
    assert!(!env.project.join("made-without-hook").exists(), "command ran: {outputs:?}");
}

/// Qwen asks its user even after a hook `allow`, so what stops the write here is that the hook did
/// not approve it and the user then declined.
#[test]
fn qwen_does_not_run_the_refused_write() {
    let Some(bin) = qwen_bin() else { return };
    let (home, _) = fake_home();
    let env = QwenEnv::in_home(home, bin);
    assert!(env.run_setup().status.success());
    let log_file = env.home.path().join("qwen-refused.log");
    env.wrap_hook_spy(&log_file);

    let run = env.drive_stream(&env.project, vec![shell_turn(REFUSED_WRITE, None), Turn::Text("done")], &[], false);
    assert_eq!(run.code, Some(0), "stderr={}", run.stderr);
    let trace = std::fs::read_to_string(&log_file).unwrap_or_default();
    assert!(trace.contains("=== QWEN HOOK ==="), "the hook did not see the write");
    // A hook that crashed approves nothing either, so its exit and its own words are asked for.
    assert!(trace.contains("RC=0 STDOUT={\"hookSpecificOutput\""), "the hook did not answer: {trace}");
    assert!(trace.contains("safe-chains did not auto-approve this: it reaches `~/outside-ran`"), "not the refusal: {trace}");
    assert!(!trace.contains("\"permissionDecision\":\"allow\""), "the hook approved the write: {trace}");
    assert_eq!(run.prompted.len(), 1, "the write must reach the user: {:?}", run.prompted);
    assert!(!refused_write_ran(env.home.path()), "the declined write ran");
}
