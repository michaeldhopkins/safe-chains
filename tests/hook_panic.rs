//! A panic while the hook classifies must be that harness's refusal.
//!
//! The process status of a panic is 101. Several harnesses treat every status other than their
//! deny code as "run the command". The hook has to answer in the shape that harness already
//! treats as a refusal, and exit with that refusal's code.
//!
//! | Target | Exit contract | Test |
//! | --- | --- | --- |
//! | grok | Exit 2 denies. Any other non-zero fails open unless stdout JSON contains `deny` or `continue: false`. A crash fails open. | `test_grok_pretooluse_panic_emits_deny_and_exit_2` |
//! | codex PreToolUse | `permissionDecision: deny` blocks. Exit 2 with a reason on stderr blocks. A callback error, a timeout, malformed JSON, or any other exit does not block. | `test_codex_pretooluse_panic_emits_deny` |
//! | codex PermissionRequest | Exit 2 with a reason on stderr denies. Empty stderr, or any other exit, takes no decision (the approval prompt remains). Not an allow. | `test_codex_permission_request_panic_exits_2` |
//! | claude | Exit 2 blocks. Any other non-zero does not block unless `onFailure` is `block` (the default is `continue`). | `test_claude_panic_exits_2` |
//! | cursor | Exit 0 with `permission: deny` blocks. Exit 2 denies. Any other non-zero fails open unless `failClosed`. | `test_cursor_panic_emits_deny` |
//! | copilot | Any non-zero exit denies, including a crash. A timeout fails open. | `test_copilot_panic_exits_2` (locks the shared path: a panic must not become exit 0) |
//! | droid | `permissionDecision: deny` blocks, as does exit 2. Any other non-zero does not block. | `test_droid_panic_emits_deny` |
//! | gemini | Exit 0 with `decision: deny` blocks (or exit 2 with stderr). Any other non-zero continues. | `test_gemini_panic_emits_deny` |
//! | qwen | Exit 2 blocks and stderr is the reason. Any other non-zero continues. | `test_qwen_panic_exits_2` |
//! | antigravity | `decision: deny` at exit 0 blocks. Any non-zero exit fails open, and an omitted decision defaults to allow. | `test_antigravity_panic_emits_deny` |
//! | opencode | `effect: deny` at exit 0 blocks even under `--auto`. | `test_opencode_panic_emits_deny` |
//!
//! Sources: `HARNESS-BEHAVIORS.md` and `src/targets/*.rs`. Gemini's "any other exit continues" is
//! the hooks reference (exit 2 blocks; every other non-zero is a warning and the call proceeds).

#[path = "support/hooks.rs"]
mod hooks;
#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::io::Write;
use std::process::{Command, Stdio};

const SENTINEL: &str = "zz-panic-sentinel";

struct Contract {
    target: &'static str,
    test_name: &'static str,
    payload: Option<&'static str>,
    /// The status the harness treats as this refusal. `None` for a target with no hook.
    exit_code: Option<i32>,
    /// JSON pointer that must be the string `deny`, when the refusal is a body as well as a status.
    deny_pointer: Option<&'static str>,
}

fn contracts() -> &'static [Contract] {
    &[
        Contract {
            target: "grok",
            test_name: "test_grok_pretooluse_panic_emits_deny_and_exit_2",
            payload: Some(r#"{"toolName":"run_terminal_command","toolInput":{"command":"zz-panic-sentinel"},"cwd":"/w"}"#),
            exit_code: Some(2),
            deny_pointer: Some("/decision"),
        },
        Contract {
            target: "codex",
            test_name: "test_codex_pretooluse_panic_emits_deny",
            payload: Some(r#"{"tool_name":"Bash","tool_input":{"command":"zz-panic-sentinel"}}"#),
            exit_code: Some(0),
            deny_pointer: Some("/hookSpecificOutput/permissionDecision"),
        },
        Contract {
            target: "claude",
            test_name: "test_claude_panic_exits_2",
            payload: Some(r#"{"tool_input":{"command":"zz-panic-sentinel"}}"#),
            exit_code: Some(2),
            deny_pointer: None,
        },
        Contract {
            target: "cursor",
            test_name: "test_cursor_panic_emits_deny",
            payload: Some(r#"{"command":"zz-panic-sentinel","cwd":"/x"}"#),
            exit_code: Some(0),
            deny_pointer: Some("/permission"),
        },
        Contract {
            target: "copilot",
            test_name: "test_copilot_panic_exits_2",
            payload: Some(r#"{"timestamp":1,"cwd":"/p","toolName":"bash","toolArgs":"{\"command\":\"zz-panic-sentinel\"}"}"#),
            exit_code: Some(2),
            deny_pointer: None,
        },
        Contract {
            target: "droid",
            test_name: "test_droid_panic_emits_deny",
            payload: Some(r#"{"tool_name":"Execute","tool_input":{"command":"zz-panic-sentinel"}}"#),
            exit_code: Some(0),
            deny_pointer: Some("/hookSpecificOutput/permissionDecision"),
        },
        Contract {
            target: "gemini",
            test_name: "test_gemini_panic_emits_deny",
            payload: Some(r#"{"tool_name":"run_shell_command","tool_input":{"command":"zz-panic-sentinel"}}"#),
            exit_code: Some(0),
            deny_pointer: Some("/decision"),
        },
        Contract {
            target: "qwen",
            test_name: "test_qwen_panic_exits_2",
            payload: Some(r#"{"tool_name":"Bash","tool_input":{"command":"zz-panic-sentinel"}}"#),
            exit_code: Some(2),
            deny_pointer: None,
        },
        Contract {
            target: "antigravity",
            test_name: "test_antigravity_panic_emits_deny",
            payload: Some(
                r#"{"toolCall":{"name":"run_command","args":{"CommandLine":"zz-panic-sentinel"}},"workspacePaths":["/tmp/proj"]}"#,
            ),
            exit_code: Some(0),
            deny_pointer: Some("/decision"),
        },
        Contract {
            target: "opencode",
            test_name: "test_opencode_panic_emits_deny",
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

fn spawn_panicking_hook(target: &str, payload: &str, env_key: &str, dir: &std::path::Path) -> (String, String, i32) {
    let mut child = Command::new(hooks::binary())
        .args(["hook", target])
        .current_dir(dir)
        .env("HOME", dir)
        .env_remove("XDG_CONFIG_HOME")
        .env(env_key, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn safe-chains");
    child.stdin.as_mut().expect("stdin").write_all(payload.as_bytes()).expect("write stdin");
    let out = child.wait_with_output().expect("wait");
    (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned(), out.status.code().unwrap_or(-1))
}

fn run_panicking_hook(target: &str, payload: &str) -> (String, String, i32) {
    let home = hooks::canonical_tempdir();
    let placed = place_directory(target, payload, home.path());
    spawn_panicking_hook(target, &placed, "SAFE_CHAINS_TEST_PANIC_CLASSIFY", home.path())
}

fn place_directory(target: &str, payload: &str, dir: &std::path::Path) -> String {
    match target {
        "grok" => {
            let mut value: serde_json::Value = serde_json::from_str(payload).expect("grok payload");
            value["cwd"] = serde_json::Value::String(dir.display().to_string());
            value.to_string()
        }
        "antigravity" => {
            let mut value: serde_json::Value = serde_json::from_str(payload).expect("antigravity payload");
            value["workspacePaths"] = serde_json::json!([dir]);
            value.to_string()
        }
        _ => payload.to_string(),
    }
}

fn assert_panic_denies(target: &str) {
    let row = contract(target);
    let payload = row.payload.unwrap_or_else(|| panic!("{target} has no hook payload"));
    let want = row.exit_code.unwrap_or_else(|| panic!("{target} has no deny status"));
    let (stdout, stderr, code) = run_panicking_hook(target, payload);
    assert_eq!(code, want, "{target}: status {code}\nstdout: {stdout}\nstderr: {stderr}");
    assert!(stderr.contains("classification panicked"), "{target} dropped the panic message:\n{stderr}");
    assert!(stderr.contains(".rs:"), "{target} dropped the panic location:\n{stderr}");
    assert!(stderr.contains("could not classify"), "{target} stderr is not the refusal:\n{stderr}");
    assert!(!stdout.contains(SENTINEL), "{target} stdout repeats the command:\n{stdout}");
    assert!(!stderr.contains(SENTINEL), "{target} stderr repeats the command:\n{stderr}");
    assert!(!stdout.contains("\"allow\"") && !stdout.contains("\"auto_approve\""), "{target} approved:\n{stdout}");
    if let Some(pointer) = row.deny_pointer {
        let value: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|err| panic!("{target}: {err}\n{stdout}"));
        assert_eq!(value.pointer(pointer).and_then(|d| d.as_str()), Some("deny"), "{target}: {stdout}");
    }
}

#[test]
fn test_grok_pretooluse_panic_emits_deny_and_exit_2() {
    let _home = isolate_home::home();
    assert_panic_denies("grok");
}

#[test]
fn test_codex_pretooluse_panic_emits_deny() {
    let _home = isolate_home::home();
    assert_panic_denies("codex");
}

#[test]
fn test_claude_panic_exits_2() {
    let _home = isolate_home::home();
    assert_panic_denies("claude");
}

#[test]
fn test_cursor_panic_emits_deny() {
    let _home = isolate_home::home();
    assert_panic_denies("cursor");
}

#[test]
fn test_copilot_panic_exits_2() {
    let _home = isolate_home::home();
    assert_panic_denies("copilot");
}

#[test]
fn test_droid_panic_emits_deny() {
    let _home = isolate_home::home();
    assert_panic_denies("droid");
}

#[test]
fn test_gemini_panic_emits_deny() {
    let _home = isolate_home::home();
    assert_panic_denies("gemini");
}

#[test]
fn test_qwen_panic_exits_2() {
    let _home = isolate_home::home();
    assert_panic_denies("qwen");
}

#[test]
fn test_antigravity_panic_emits_deny() {
    let _home = isolate_home::home();
    assert_panic_denies("antigravity");
}

#[test]
fn test_opencode_panic_emits_deny() {
    let _home = isolate_home::home();
    assert_panic_denies("opencode");
}

#[test]
fn every_target_is_in_the_panic_exit_table() {
    let _home = isolate_home::home();
    let src = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/hook_panic.rs")).expect("this file");
    let mut missing = Vec::new();
    for target in safe_chains::targets::registry() {
        if !contracts().iter().any(|row| row.target == target.name()) {
            missing.push(format!("{} has no panic-exit row", target.name()));
        }
    }
    for row in contracts() {
        if !safe_chains::targets::registry().iter().any(|target| target.name() == row.target) {
            missing.push(format!("{} is not a registered target", row.target));
        }
        if row.test_name != "none" && !src.contains(&format!("fn {}", row.test_name)) {
            missing.push(format!("{} names {}, which is not a test in this file", row.target, row.test_name));
        }
        if row.payload.is_some() != row.exit_code.is_some() {
            missing.push(format!("{} payload and deny status disagree", row.target));
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

/// The refusal is delivered by unwinding into the panic hook. Abort skips that unwind.
#[test]
fn release_profile_must_not_abort_on_panic() {
    let _home = isolate_home::home();
    let manifest = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).expect("Cargo.toml");
    let value: toml::Value = toml::from_str(&manifest).expect("parse Cargo.toml");
    let strategy = value
        .get("profile")
        .and_then(|profiles| profiles.get("release"))
        .and_then(|profile| profile.get("panic"))
        .and_then(toml::Value::as_str);
    assert_ne!(strategy, Some("abort"), "[profile.release] sets panic = \"abort\"; the hook refusal needs unwinding");
}

/// A panic while the event's format is chosen is still that target's refusal.
/// The payload names the command; stderr keeps the location and drops the payload.
#[test]
fn test_grok_panic_during_format_selection_still_denies() {
    let _home = isolate_home::home();
    let home = hooks::canonical_tempdir();
    let payload = format!(r#"{{"toolInput":{{"command":"{SENTINEL}"}},"cwd":"/w"}}"#);
    let (stdout, stderr, code) = spawn_panicking_hook("grok", &payload, "SAFE_CHAINS_TEST_PANIC_FORMAT", home.path());
    assert_eq!(code, 2, "grok format panic: status {code}\nstdout: {stdout}\nstderr: {stderr}");
    assert!(stderr.contains("classification panicked"), "dropped the fixed panic line:\n{stderr}");
    assert!(stderr.contains(".rs:"), "dropped the panic location:\n{stderr}");
    assert!(stderr.contains("could not classify"), "stderr is not the refusal:\n{stderr}");
    assert!(!stderr.contains("format selection panicked"), "stderr repeated the panic payload:\n{stderr}");
    assert!(!stdout.contains(SENTINEL) && !stderr.contains(SENTINEL), "repeats the command:\nstdout: {stdout}\nstderr: {stderr}");
    let value: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|err| panic!("grok: {err}\n{stdout}"));
    assert_eq!(value.pointer("/decision").and_then(|d| d.as_str()), Some("deny"), "{stdout}");
}

/// Codex `PermissionRequest` denies on exit 2 with a reason. Any other exit leaves the prompt.
#[test]
fn test_codex_permission_request_panic_exits_2() {
    let _home = isolate_home::home();
    let home = hooks::canonical_tempdir();
    let payload = serde_json::json!({
        "hook_event_name": "PermissionRequest",
        "tool_name": "Bash",
        "tool_input": {"command": SENTINEL, "description": "run outside the sandbox"},
        "cwd": home.path(),
    })
    .to_string();
    let (stdout, stderr, code) = spawn_panicking_hook("codex", &payload, "SAFE_CHAINS_TEST_PANIC_CLASSIFY", home.path());
    assert_eq!(code, 2, "codex PermissionRequest: status {code}\nstdout: {stdout}\nstderr: {stderr}");
    assert!(stderr.contains("could not classify"), "exit 2 with empty stderr takes no decision:\n{stderr}");
    assert!(stderr.contains("classification panicked"), "dropped the panic message:\n{stderr}");
    assert!(stderr.contains(".rs:"), "dropped the panic location:\n{stderr}");
    assert!(!stdout.contains(SENTINEL) && !stderr.contains(SENTINEL), "repeats the command:\nstdout: {stdout}\nstderr: {stderr}");
    assert!(!stdout.contains("\"allow\""), "approved:\n{stdout}");
}

/// The failure body is the target's `render_failure`, not a decision built in the hook.
#[test]
fn failure_output_is_render_failure() {
    let _home = isolate_home::home();
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let read = |file: &str| std::fs::read_to_string(src.join(file)).unwrap_or_else(|_| panic!("read {file}"));
    let hook = read("hook_cli.rs");
    assert!(read("hook_fail.rs").contains("render_failure("), "the failure body is built inline instead of HookFormat::render_failure");
    assert!(!hook.contains("\"decision\": \"deny\""), "antigravity's failure decision is still inlined in the hook");
}

#[test]
fn panic_seams_stay_behind_the_test_home_feature() {
    let _home = isolate_home::home();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for (file, needle) in [("src/hook_cli.rs", "SAFE_CHAINS_TEST_PANIC_CLASSIFY"), ("src/hook_cli.rs", "SAFE_CHAINS_TEST_PANIC_FORMAT")] {
        let src = std::fs::read_to_string(root.join(file)).unwrap_or_else(|_| panic!("read {file}"));
        let seam = src.find(needle).unwrap_or_else(|| panic!("{needle} missing from {file}"));
        let cfg = src[..seam]
            .rfind("feature = \"test-home\"")
            .unwrap_or_else(|| panic!("{needle} is not behind test-home"));
        assert!(seam - cfg < 400, "{needle} escaped its test-only cfg in {file}");
    }
}

#[test]
fn the_panic_seam_does_not_fire_unless_the_test_sets_it() {
    let home = hooks::canonical_tempdir();
    let payload = serde_json::json!({
        "toolName": "run_terminal_command",
        "toolInput": {"command": "ls"},
        "cwd": home.path(),
    })
    .to_string();
    let (stdout, stderr, code) = hooks::run_hook_in(&["hook", "grok"], &payload, None, Some(home.path()));
    assert_eq!(code, 0, "{stderr}");
    assert!(!stderr.contains("classification panicked"), "{stderr}");
    let value: serde_json::Value = serde_json::from_str(stdout.trim()).expect("grok allow envelope");
    assert_eq!(value.get("decision").and_then(|d| d.as_str()), Some("allow"));
}
