//! End-to-end drive of the real `claude` binary against a loopback stand-in model endpoint.

#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/loopback_endpoint.rs"]
mod loopback_endpoint;

use std::process::Command;

use loopback_endpoint::{LoopbackEndpoint, Turn, find_binary_or_skip, install_logging_shim, read_hook_calls, run_child, sealed_command};

const BINARY: &str = env!("CARGO_BIN_EXE_safe-chains");

#[test]
fn claude_drives_allow_and_default_refusal_without_account() {
    let Some(claude) = find_binary_or_skip("CLAUDE_BIN", "claude", "tests/claude_e2e.rs") else {
        return;
    };
    let tmp = tempfile::Builder::new().prefix("sc-claude-e2e-").tempdir().expect("tempdir");
    let home = tmp.path().canonicalize().expect("canon home");
    let project = home.join("projects/proj");
    std::fs::create_dir_all(project.join(".git")).expect("mkdir git");
    std::fs::create_dir_all(home.join(".claude")).expect("mkdir .claude");

    let setup = Command::new(BINARY)
        .args(["--setup", "--tool", "claude"])
        .env("HOME", &home)
        .output()
        .expect("setup claude");
    assert!(setup.status.success(), "setup failed: {}", String::from_utf8_lossy(&setup.stderr));

    let shim_dir = home.join("shim");
    let log_dir = home.join("hook-log");
    let path = install_logging_shim(BINARY, &shim_dir, &log_dir);
    let endpoint = LoopbackEndpoint::start(
        "anthropic_messages",
        vec![
            Turn::Tool { name: "Bash".into(), arguments: serde_json::json!({ "command": "mkdir safe-ran" }) },
            Turn::Tool { name: "Bash".into(), arguments: serde_json::json!({ "command": "sh -c 'eval \"touch gated-ran\"'" }) },
            Turn::Tool { name: "Bash".into(), arguments: serde_json::json!({ "command": "mkdir ../outside-ran" }) },
            Turn::Text("done"),
        ],
    );

    let (stdout, stderr, code) = run_child(
        sealed_command(&claude, &home)
            .args(["-p", "--model", "claude-haiku-4-5", "--no-session-persistence", "--setting-sources", "user", "run"])
            .current_dir(&project)
            .env("HOME", &home)
            .env("PATH", &path)
            .env("ANTHROPIC_BASE_URL", format!("http://127.0.0.1:{}", endpoint.port))
            .env("ANTHROPIC_API_KEY", "scripted")
            .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"),
        45,
    );
    assert_eq!(code, Some(0), "claude failed\nstdout:\n{stdout}\nstderr:\n{stderr}");
    assert!(!endpoint.post_requests("/messages").is_empty(), "expected /messages requests");

    assert!(project.join("safe-ran").is_dir(), "safe command did not run");
    assert!(!project.join("gated-ran").exists(), "gated command ran in -p");
    assert!(!home.join("projects/outside-ran").exists(), "outside-workspace write ran in -p");

    let calls = read_hook_calls(&log_dir);
    assert_eq!(calls.len(), 3, "expected 3 hook calls, got {calls:#?}");
    let project_str = project.to_string_lossy();
    for call in &calls {
        assert_eq!(call.pwd, project_str);
        assert_eq!(call.env_project_dir, project_str);
        assert_eq!(call.stdin["cwd"], project_str.as_ref());
        assert_eq!(call.stdin["tool_name"], "Bash");
        assert_eq!(call.exit_code, Some(0));
    }

    let allow_json: serde_json::Value = serde_json::from_str(&calls[0].stdout).expect("allow json");
    assert_eq!(allow_json["hookSpecificOutput"]["permissionDecision"], "allow");
    assert!(calls[1].stdout.is_empty(), "gated command must be silent, got {:?}", calls[1].stdout);
    let outside_ctx: serde_json::Value = serde_json::from_str(&calls[2].stdout).expect("additionalContext json");
    assert!(outside_ctx["hookSpecificOutput"]["permissionDecision"].is_null());
    assert!(
        outside_ctx["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .is_some_and(|s| s.contains("outside")),
        "expected outside-workspace additionalContext, got {outside_ctx}"
    );
}
