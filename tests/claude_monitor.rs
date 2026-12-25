#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_safe-chains")
}

fn run_setup(home: &Path) -> (String, String, i32) {
    let out = Command::new(bin())
        .args(["--setup", "--tool", "claude"])
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .expect("run --setup");
    (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned(), out.status.code().unwrap_or(-1))
}

fn run_hook(home: &Path, cwd: &Path, args: &[&str], payload: &Value) -> (String, String, i32) {
    let mut child = Command::new(bin())
        .args(args)
        .current_dir(cwd)
        .env("HOME", home)
        .env("CLAUDE_PROJECT_DIR", cwd)
        .env_remove("XDG_CONFIG_HOME")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn safe-chains");
    child.stdin.take().expect("stdin").write_all(payload.to_string().as_bytes()).expect("write payload");
    let out = child.wait_with_output().expect("wait");
    (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned(), out.status.code().unwrap_or(-1))
}

#[test]
fn claude_setup_installs_bash_and_monitor_matcher_in_scratch_home() {
    let home = tempfile::tempdir().expect("tempdir");
    let claude_dir = home.path().join(".claude");
    std::fs::create_dir_all(&claude_dir).expect("mkdir .claude");

    let (_stdout, stderr, code) = run_setup(home.path());
    assert_eq!(code, 0, "stderr: {stderr}");

    let settings: Value =
        serde_json::from_str(&std::fs::read_to_string(claude_dir.join("settings.json")).expect("read settings")).expect("parse settings");
    let entries = settings.pointer("/hooks/PreToolUse").and_then(Value::as_array).expect("PreToolUse array");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].get("matcher").and_then(Value::as_str), Some("Bash|Monitor"));
    assert_eq!(entries[0].pointer("/hooks/0/command").and_then(Value::as_str), Some("safe-chains"));

    let (stdout2, _stderr2, code2) = run_setup(home.path());
    assert_eq!(code2, 0);
    assert!(stdout2.contains("already configured"), "second setup should be idempotent: {stdout2}");
}

#[test]
fn claude_setup_migrates_legacy_bash_matcher_without_touching_sibling_hooks() {
    let home = tempfile::tempdir().expect("tempdir");
    let claude_dir = home.path().join(".claude");
    std::fs::create_dir_all(&claude_dir).expect("mkdir .claude");
    let settings_path = claude_dir.join("settings.json");
    let legacy = json!({
        "permissions": {"allow": ["Read"]},
        "hooks": {
            "PreToolUse": [
                {
                    "matcher": "Bash",
                    "hooks": [{"type": "command", "command": "safe-chains --log"}]
                },
                {
                    "matcher": "Bash",
                    "hooks": [{"type": "command", "command": "my-other-hook"}]
                }
            ]
        }
    });
    std::fs::write(&settings_path, serde_json::to_string_pretty(&legacy).expect("json")).expect("write");

    let (stdout, stderr, code) = run_setup(home.path());
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("installed"), "migration should report update: {stdout}");

    let updated: Value = serde_json::from_str(&std::fs::read_to_string(&settings_path).expect("read")).expect("parse");
    let entries = updated.pointer("/hooks/PreToolUse").and_then(Value::as_array).expect("PreToolUse");
    assert_eq!(entries.len(), 2, "must not duplicate entries");
    assert_eq!(entries[0].get("matcher").and_then(Value::as_str), Some("Bash|Monitor"));
    assert_eq!(entries[0].pointer("/hooks/0/command").and_then(Value::as_str), Some("safe-chains --log"));
    assert_eq!(entries[1].get("matcher").and_then(Value::as_str), Some("Bash"));
    assert_eq!(entries[1].pointer("/hooks/0/command").and_then(Value::as_str), Some("my-other-hook"));
    assert_eq!(updated.pointer("/permissions/allow/0").and_then(Value::as_str), Some("Read"));

    let (stdout2, _stderr2, code2) = run_setup(home.path());
    assert_eq!(code2, 0);
    assert!(stdout2.contains("already configured"), "re-run after migration should be idempotent: {stdout2}");
}

#[test]
fn claude_setup_splits_shared_bash_matcher_group_without_widening_neighbor_hook() {
    let home = tempfile::tempdir().expect("tempdir");
    let claude_dir = home.path().join(".claude");
    std::fs::create_dir_all(&claude_dir).expect("mkdir .claude");
    let settings_path = claude_dir.join("settings.json");
    let shared = json!({
        "hooks": {
            "PreToolUse": [
                {
                    "matcher": "Bash",
                    "hooks": [
                        {"type": "command", "command": "my-neighbor-hook"},
                        {"type": "command", "command": "safe-chains --log"}
                    ]
                }
            ]
        }
    });
    std::fs::write(&settings_path, serde_json::to_string_pretty(&shared).expect("json")).expect("write");

    let (stdout, stderr, code) = run_setup(home.path());
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("installed"), "migration should report update: {stdout}");

    let updated: Value = serde_json::from_str(&std::fs::read_to_string(&settings_path).expect("read")).expect("parse");
    let entries = updated.pointer("/hooks/PreToolUse").and_then(Value::as_array).expect("PreToolUse");
    assert_eq!(entries.len(), 2, "shared group must split: {updated}");
    let neighbor_entry = entries
        .iter()
        .find(|e| e.get("matcher").and_then(Value::as_str) == Some("Bash"))
        .expect("neighbor Bash group");
    let sc_entry = entries
        .iter()
        .find(|e| e.get("matcher").and_then(Value::as_str) == Some("Bash|Monitor"))
        .expect("safe-chains group");
    let neighbor_hooks = neighbor_entry.get("hooks").and_then(Value::as_array).expect("neighbor hooks");
    let sc_hooks = sc_entry.get("hooks").and_then(Value::as_array).expect("sc hooks");
    assert_eq!(neighbor_hooks.len(), 1);
    assert_eq!(neighbor_hooks[0].get("command").and_then(Value::as_str), Some("my-neighbor-hook"));
    assert_eq!(sc_hooks.len(), 1);
    assert_eq!(sc_hooks[0].get("command").and_then(Value::as_str), Some("safe-chains --log"));

    let (stdout2, _stderr2, code2) = run_setup(home.path());
    assert_eq!(code2, 0);
    assert!(stdout2.contains("already configured"), "re-run after split must be idempotent: {stdout2}");
}

#[test]
fn claude_hook_classifies_monitor_shell_commands_and_abstains_on_websocket_watches() {
    let home = tempfile::tempdir().expect("tempdir");
    let proj = home.path().join("projects/app");
    std::fs::create_dir_all(proj.join(".git")).expect("mkdir proj");

    for hook_args in [&[][..], &["hook", "claude"][..]] {
        let safe = json!({
            "tool_name": "Monitor",
            "tool_input": {"command": "git status", "description": "watch repo status"},
            "cwd": proj,
        });
        let (stdout, stderr, code) = run_hook(home.path(), &proj, hook_args, &safe);
        assert_eq!(code, 0, "{hook_args:?}: stderr={stderr}");
        let body: Value = serde_json::from_str(stdout.trim()).expect("allow json");
        assert_eq!(body.pointer("/hookSpecificOutput/permissionDecision").and_then(Value::as_str), Some("allow"));

        let gated = json!({
            "tool_name": "Monitor",
            "tool_input": {"command": "git push", "description": "push"},
            "cwd": proj,
        });
        let (stdout, stderr, code) = run_hook(home.path(), &proj, hook_args, &gated);
        assert_eq!(code, 0, "{hook_args:?}: stderr={stderr}");
        assert_eq!(stdout, "", "gated Monitor command must defer silently");

        let outside = json!({
            "tool_name": "Monitor",
            "tool_input": {"command": "rm -rf /", "description": "outside"},
            "cwd": proj,
        });
        let (stdout, stderr, code) = run_hook(home.path(), &proj, hook_args, &outside);
        assert_eq!(code, 0, "{hook_args:?}: stderr={stderr}");
        assert!(!stdout.contains("permissionDecision"), "outside Monitor command must not decide: {stdout}");

        let ws_only = json!({
            "tool_name": "Monitor",
            "tool_input": {"ws": {"url": "wss://example.com/events"}, "description": "watch socket"},
            "cwd": proj,
        });
        let (stdout, stderr, code) = run_hook(home.path(), &proj, hook_args, &ws_only);
        assert_eq!(code, 0, "WebSocket Monitor watch must abstain, not exit 2: stderr={stderr}");
        assert_eq!(stdout, "", "WebSocket Monitor watch must not approve");
        assert_eq!(stderr, "", "WebSocket Monitor watch must stay silent");
    }
}

#[test]
fn claude_hook_refuses_malformed_monitor_and_bash_ws_envelopes() {
    let home = tempfile::tempdir().expect("tempdir");
    let proj = home.path().join("projects/app");
    std::fs::create_dir_all(&proj).expect("mkdir proj");

    let malformed = [
        json!({"tool_name": "Monitor", "tool_input": {"ws": {"url": "wss://example.com"}, "command": "ls"}, "cwd": proj}),
        json!({"tool_name": "Monitor", "tool_input": {"ws": "not-an-object"}, "cwd": proj}),
        json!({"tool_name": "Monitor", "tool_input": {"description": "missing both"}, "cwd": proj}),
        json!({"tool_name": "Bash", "tool_input": {"ws": {"url": "wss://example.com"}}, "cwd": proj}),
    ];
    for payload in malformed {
        let (stdout, stderr, code) = run_hook(home.path(), &proj, &["hook", "claude"], &payload);
        assert_eq!(code, 2, "must fail closed on {payload}: stdout={stdout} stderr={stderr}");
        assert_eq!(stdout, "");
        assert_eq!(stderr.trim(), "safe-chains could not read the hook input");
    }
}
