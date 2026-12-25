//! A built-in whose file does not load panics with that file's name. The hook turns the panic
//! into the harness's refusal. An allow rule in that harness's own settings cannot approve it.
//!
//! The replacement is `SAFE_CHAINS_TEST_BROKEN_BUILTIN`, compiled only with the test-home feature.
//! One name (`git`) stands in for its file. `true` is a different file and still classifies.

#[path = "support/hooks.rs"]
mod hooks;
#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const BROKEN_NAME: &str = "git";
const BROKEN_FILE: &str = "commands/vcs/git.toml";
const OTHER: &str = "true";
const VARIANTS: &[&str] = &["git status", "sudo git status", "env git status", "true | git status"];

struct Contract {
    target: &'static str,
    payload: Option<&'static str>,
    exit_code: Option<i32>,
    deny_pointer: Option<&'static str>,
}

fn contracts() -> &'static [Contract] {
    &[
        Contract {
            target: "grok",
            payload: Some(r#"{"toolName":"run_terminal_command","toolInput":{"command":"zz-panic-sentinel"},"cwd":"/w"}"#),
            exit_code: Some(2),
            deny_pointer: Some("/decision"),
        },
        Contract {
            target: "codex",
            payload: Some(r#"{"tool_name":"Bash","tool_input":{"command":"zz-panic-sentinel"}}"#),
            exit_code: Some(0),
            deny_pointer: Some("/hookSpecificOutput/permissionDecision"),
        },
        Contract {
            target: "claude",
            payload: Some(r#"{"tool_input":{"command":"zz-panic-sentinel"}}"#),
            exit_code: Some(2),
            deny_pointer: None,
        },
        Contract {
            target: "cursor",
            payload: Some(r#"{"command":"zz-panic-sentinel","cwd":"/x"}"#),
            exit_code: Some(0),
            deny_pointer: Some("/permission"),
        },
        Contract {
            target: "copilot",
            payload: Some(r#"{"timestamp":1,"cwd":"/p","toolName":"bash","toolArgs":"{\"command\":\"zz-panic-sentinel\"}"}"#),
            exit_code: Some(2),
            deny_pointer: None,
        },
        Contract {
            target: "droid",
            payload: Some(r#"{"tool_name":"Execute","tool_input":{"command":"zz-panic-sentinel"}}"#),
            exit_code: Some(0),
            deny_pointer: Some("/hookSpecificOutput/permissionDecision"),
        },
        Contract {
            target: "gemini",
            payload: Some(r#"{"tool_name":"run_shell_command","tool_input":{"command":"zz-panic-sentinel"}}"#),
            exit_code: Some(0),
            deny_pointer: Some("/decision"),
        },
        Contract {
            target: "qwen",
            payload: Some(r#"{"tool_name":"Bash","tool_input":{"command":"zz-panic-sentinel"}}"#),
            exit_code: Some(2),
            deny_pointer: None,
        },
        Contract {
            target: "antigravity",
            payload: Some(
                r#"{"toolCall":{"name":"run_command","args":{"CommandLine":"zz-panic-sentinel"}},"workspacePaths":["/tmp/proj"]}"#,
            ),
            exit_code: Some(0),
            deny_pointer: Some("/decision"),
        },
        Contract {
            target: "opencode",
            payload: Some(r#"{"tool":"shell","action":"shell","command":"zz-panic-sentinel","cwd":"/w","root":"/w"}"#),
            exit_code: Some(0),
            deny_pointer: Some("/effect"),
        },
    ]
}

fn contract(target: &str) -> &'static Contract {
    contracts()
        .iter()
        .find(|row| row.target == target)
        .unwrap_or_else(|| panic!("no contract row for {target}"))
}

fn settings_dir(home: &Path, target: &str) -> PathBuf {
    let found = safe_chains::targets::registry()
        .into_iter()
        .find(|item| item.name() == target)
        .unwrap_or_else(|| panic!("no target {target}"));
    let mut dir = found
        .detect_paths(home)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("{target} has no settings dir"));
    if dir.file_name().and_then(|name| name.to_str()) == Some("hooks") {
        dir.pop();
    }
    dir
}

fn write_allow(home: &Path, target: &str, commands: &[&str]) {
    let dir = settings_dir(home, target);
    std::fs::create_dir_all(&dir).unwrap_or_else(|err| panic!("creating {}: {err}", dir.display()));
    let mut rules = Vec::new();
    for command in commands {
        rules.push(format!("Bash({command})"));
        rules.push(format!("command({command})"));
    }
    let body = serde_json::json!({ "permissions": { "allow": rules } });
    std::fs::write(dir.join("settings.json"), body.to_string()).unwrap_or_else(|err| panic!("writing settings: {err}"));
}

fn place_target_dir(target: &str, payload: &str, dir: &Path) -> String {
    match target {
        "grok" => {
            let mut value: serde_json::Value = serde_json::from_str(payload).expect("grok payload");
            value["cwd"] = serde_json::Value::String(dir.display().to_string());
            value.to_string()
        }
        "antigravity" => {
            let mut value: serde_json::Value = serde_json::from_str(payload).expect("antigravity payload");
            value["workspacePaths"] = serde_json::json!([dir.display().to_string()]);
            value.to_string()
        }
        _ => payload.to_string(),
    }
}

fn command_payload(target: &str, template: &str, command: &str, dir: &Path) -> String {
    place_target_dir(target, &template.replace("zz-panic-sentinel", command), dir)
}

fn spawn(args: &[&str], payload: &str, home: &Path) -> (String, String, i32) {
    let mut command = Command::new(hooks::binary());
    command
        .args(args)
        .current_dir(home)
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .env("SAFE_CHAINS_TEST_BROKEN_BUILTIN", BROKEN_NAME);
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn safe-chains");
    child.stdin.as_mut().expect("stdin").write_all(payload.as_bytes()).expect("write stdin");
    let out = child.wait_with_output().expect("wait");
    (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned(), out.status.code().unwrap_or(-1))
}

fn assert_crash_refusal(target: &str, command: &str, stdout: &str, stderr: &str, code: i32) {
    let row = contract(target);
    let want = row.exit_code.unwrap_or_else(|| panic!("{target} has no deny status"));
    assert_eq!(code, want, "{target} {command}: status {code}\nstdout: {stdout}\nstderr: {stderr}");
    assert!(stderr.contains("classification panicked"), "{target} {command} dropped the panic line:\n{stderr}");
    assert!(stderr.contains(".rs:"), "{target} {command} dropped the panic location:\n{stderr}");
    assert!(stderr.contains("could not classify"), "{target} {command} stderr is not the refusal:\n{stderr}");
    assert!(!stdout.contains(command) && !stderr.contains(command), "{target} echoes {command}:\nstdout: {stdout}\nstderr: {stderr}");
    assert!(!stdout.contains("\"allow\"") && !stdout.contains("\"auto_approve\""), "{target} approved {command}:\n{stdout}");
    if let Some(pointer) = row.deny_pointer {
        let value: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|err| panic!("{target}: {err}\n{stdout}"));
        assert_eq!(value.pointer(pointer).and_then(|item| item.as_str()), Some("deny"), "{target} {command}: {stdout}");
    }
}

fn assert_not_a_crash(target: &str, command: &str, stdout: &str, stderr: &str) {
    assert!(!stderr.contains("classification panicked"), "{target} panicked on {command} with the file intact:\n{stderr}");
    assert!(!stdout.contains("could not classify"), "{target} crash-refused {command} with the file intact:\n{stdout}");
}

fn assert_approved(target: &str, command: &str, stdout: &str, stderr: &str, code: i32) {
    assert_eq!(code, 0, "{target} {command}: status {code}\nstdout: {stdout}\nstderr: {stderr}");
    assert!(!stderr.contains("classification panicked"), "{target} panicked on {command}:\n{stderr}");
    assert!(!stdout.contains("\"deny\""), "{target} refused {command}:\n{stdout}");
}

fn refuse_variants(target: &str) {
    let _home = isolate_home::home();
    let row = contract(target);
    let template = row.payload.unwrap_or_else(|| panic!("{target} has no hook payload"));
    let home = hooks::canonical_tempdir();
    write_allow(home.path(), target, VARIANTS);
    let open = command_payload(target, template, "git status", home.path());
    let (stdout, stderr, _code) = hooks::run_hook_in(&["hook", target], &open, Some(home.path()), Some(home.path()));
    assert_not_a_crash(target, "git status", &stdout, &stderr);
    for command in VARIANTS {
        let home = hooks::canonical_tempdir();
        write_allow(home.path(), target, VARIANTS);
        let payload = command_payload(target, template, command, home.path());
        let (stdout, stderr, code) = spawn(&["hook", target], &payload, home.path());
        assert_crash_refusal(target, command, &stdout, &stderr, code);
    }
    let plain = hooks::canonical_tempdir();
    write_allow(plain.path(), target, &[OTHER]);
    let plain_payload = command_payload(target, template, OTHER, plain.path());
    let open_other = hooks::run_hook_in(&["hook", target], &plain_payload, Some(plain.path()), Some(plain.path()));
    let broken_home = hooks::canonical_tempdir();
    write_allow(broken_home.path(), target, &[OTHER]);
    let broken_payload = command_payload(target, template, OTHER, broken_home.path());
    let broken_other = spawn(&["hook", target], &broken_payload, broken_home.path());
    assert_eq!((broken_other.0.as_str(), broken_other.2), (open_other.0.as_str(), open_other.2), "{target} changed its answer for {OTHER}");
    assert_approved(target, OTHER, &broken_other.0, &broken_other.1, broken_other.2);
}

#[test]
fn test_grok_refuses_a_broken_built_in() {
    refuse_variants("grok");
}

#[test]
fn test_codex_refuses_a_broken_built_in() {
    refuse_variants("codex");
}

#[test]
fn test_claude_refuses_a_broken_built_in() {
    refuse_variants("claude");
}

#[test]
fn test_cursor_refuses_a_broken_built_in() {
    refuse_variants("cursor");
}

#[test]
fn test_copilot_refuses_a_broken_built_in() {
    refuse_variants("copilot");
}

#[test]
fn test_droid_refuses_a_broken_built_in() {
    refuse_variants("droid");
}

#[test]
fn test_gemini_refuses_a_broken_built_in() {
    refuse_variants("gemini");
}

#[test]
fn test_qwen_refuses_a_broken_built_in() {
    refuse_variants("qwen");
}

#[test]
fn test_antigravity_refuses_a_broken_built_in() {
    refuse_variants("antigravity");
}

#[test]
fn test_opencode_refuses_a_broken_built_in() {
    refuse_variants("opencode");
}

#[test]
fn test_codex_permission_request_refuses_a_broken_built_in() {
    let _home = isolate_home::home();
    let home = hooks::canonical_tempdir();
    write_allow(home.path(), "codex", VARIANTS);
    for command in VARIANTS {
        let payload = serde_json::json!({
            "hook_event_name": "PermissionRequest",
            "tool_name": "Bash",
            "tool_input": {"command": command},
            "cwd": home.path(),
        })
        .to_string();
        let (stdout, stderr, code) = spawn(&["hook", "codex"], &payload, home.path());
        assert_eq!(code, 2, "codex PermissionRequest {command}: status {code}\nstdout: {stdout}\nstderr: {stderr}");
        assert!(stderr.contains("classification panicked"), "dropped the panic line:\n{stderr}");
        assert!(stderr.contains(".rs:"), "dropped the panic location:\n{stderr}");
        assert!(stderr.contains("could not classify"), "exit 2 with empty stderr takes no decision:\n{stderr}");
        assert!(!stdout.contains(command) && !stderr.contains(command), "echoes {command}:\nstdout: {stdout}\nstderr: {stderr}");
        assert!(!stdout.contains("\"allow\""), "approved {command}:\n{stdout}");
    }
    let payload = serde_json::json!({
        "hook_event_name": "PermissionRequest",
        "tool_name": "Bash",
        "tool_input": {"command": OTHER},
        "cwd": home.path(),
    })
    .to_string();
    let open = hooks::run_hook_in(&["hook", "codex"], &payload, Some(home.path()), Some(home.path()));
    let broken = spawn(&["hook", "codex"], &payload, home.path());
    assert_eq!((broken.0.as_str(), broken.2), (open.0.as_str(), open.2), "codex PermissionRequest changed its answer for {OTHER}");
    assert_approved("codex", OTHER, &broken.0, &broken.1, broken.2);
}

#[test]
fn the_command_line_exits_nonzero_and_approves_nothing() {
    let _home = isolate_home::home();
    let home = hooks::canonical_tempdir();
    write_allow(home.path(), "claude", &["git status", OTHER]);
    let (stdout, stderr, code) = spawn(&["git status"], "", home.path());
    assert_ne!(code, 0, "the command line approved git status: status {code}\nstdout: {stdout}\nstderr: {stderr}");
    assert!(stdout.trim().is_empty(), "stdout is an approval:\n{stdout}");
    assert!(stderr.contains(BROKEN_FILE), "stderr dropped the file name:\n{stderr}");
    let (stdout, stderr, code) = spawn(&[OTHER], "", home.path());
    assert_eq!(code, 0, "true: status {code}\nstdout: {stdout}\nstderr: {stderr}");
    assert!(!stderr.contains(BROKEN_FILE), "true loaded the broken file:\n{stderr}");
}

#[test]
fn every_target_is_in_the_broken_builtin_table() {
    let _home = isolate_home::home();
    let src =
        std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/hook_broken_builtin.rs")).expect("this file");
    let mut missing = Vec::new();
    for target in safe_chains::targets::registry() {
        if !contracts().iter().any(|row| row.target == target.name()) {
            missing.push(format!("{} has no broken-builtin row", target.name()));
        }
    }
    for row in contracts() {
        if !safe_chains::targets::registry().iter().any(|target| target.name() == row.target) {
            missing.push(format!("{} is not a registered target", row.target));
        }
        if row.payload.is_some() != row.exit_code.is_some() {
            missing.push(format!("{} payload and deny status disagree", row.target));
        }
        if row.payload.is_some() && !src.contains(&format!("fn test_{}_refuses_a_broken_built_in", row.target)) {
            missing.push(format!("{} has no test", row.target));
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

#[test]
fn the_broken_builtin_seam_stays_behind_the_test_home_feature() {
    let _home = isolate_home::home();
    let src = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/registry/lookup.rs")).expect("lookup.rs");
    let needle = "SAFE_CHAINS_TEST_BROKEN_BUILTIN";
    let seam = src.find(needle).unwrap_or_else(|| panic!("{needle} missing from lookup.rs"));
    let cfg = src[..seam]
        .rfind("feature = \"test-home\"")
        .unwrap_or_else(|| panic!("{needle} is not behind test-home"));
    assert!(seam - cfg < 400, "{needle} escaped its test-only cfg");
}
