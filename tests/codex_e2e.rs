//! End-to-end drives of the real `codex` binary against a loopback stand-in model endpoint.

#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/refused_write.rs"]
mod refused_write;

#[path = "support/loopback_endpoint.rs"]
mod loopback_endpoint;

use std::path::{Path, PathBuf};
use std::process::Command;

use loopback_endpoint::{
    HookCall, LoopbackEndpoint, Turn, find_binary_or_skip, install_logging_shim, read_hook_calls, run_child, sealed_command,
};

use refused_write::{REFUSED_WRITE, fake_home, refused_write_ran};

const BINARY: &str = env!("CARGO_BIN_EXE_safe-chains");

fn write_codex_config(codex_home: &Path, port: u16) {
    std::fs::write(
        codex_home.join("config.toml"),
        format!(
            "model_provider = \"scripted\"\n\
             model = \"gpt-4o\"\n\n\
             [model_providers.scripted]\n\
             name = \"Scripted\"\n\
             base_url = \"http://127.0.0.1:{port}/v1\"\n\
             env_key = \"OPENAI_API_KEY\"\n\
             wire_api = \"responses\"\n"
        ),
    )
    .expect("write codex config");
}

fn setup_workspace(home: &Path, port: u16) -> (PathBuf, PathBuf, PathBuf, PathBuf, PathBuf, String) {
    let project = home.join("projects/proj");
    let sub = project.join("sub");
    let outside = home.join("outside");
    let codex_home = home.join(".codex");
    for dir in [&project.join(".git"), &sub, &outside, &codex_home] {
        std::fs::create_dir_all(dir).expect("mkdir");
    }
    let setup = Command::new(BINARY)
        .args(["--setup", "--tool", "codex"])
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .expect("setup codex");
    assert!(setup.status.success(), "setup failed: {}", String::from_utf8_lossy(&setup.stderr));
    write_codex_config(&codex_home, port);
    let shim_dir = home.join("shim");
    let log_dir = home.join("hook-log");
    let path = install_logging_shim(BINARY, &shim_dir, &log_dir);
    (project, sub, outside, codex_home, log_dir, path)
}

#[test]
fn codex_drives_pre_tool_use_permission_request_and_workdir() {
    let Some(codex) = find_binary_or_skip("CODEX_BIN", "codex", "tests/codex_e2e.rs") else {
        return;
    };
    let (_tmp, home) = fake_home();

    let proj_placeholder = home.join("projects/proj");
    let sub_placeholder = proj_placeholder.join("sub");
    let outside_placeholder = home.join("outside");
    let script = vec![
        Turn::Tool { name: "exec_command".into(), arguments: serde_json::json!({ "cmd": "mkdir dir-check" }) },
        Turn::Tool { name: "exec_command".into(), arguments: serde_json::json!({ "cmd": "sh -c 'eval \"touch gated-ran\"'" }) },
        Turn::Tool {
            name: "exec_command".into(),
            arguments: serde_json::json!({
                "cmd": "mkdir escalated-safe",
                "sandbox_permissions": "require_escalated",
                "justification": "run outside sandbox"
            }),
        },
        Turn::Tool { name: "exec_command".into(), arguments: serde_json::json!({ "cmd": "mkdir sub-ran", "workdir": sub_placeholder }) },
        Turn::Tool {
            name: "exec_command".into(),
            arguments: serde_json::json!({
                "cmd": "mkdir escalated-sub",
                "workdir": sub_placeholder,
                "sandbox_permissions": "require_escalated",
                "justification": "run outside sandbox inside sub"
            }),
        },
        Turn::Tool {
            name: "exec_command".into(),
            arguments: serde_json::json!({
                "cmd": "mkdir dir-check",
                "workdir": outside_placeholder,
                "sandbox_permissions": "require_escalated",
                "justification": "write outside project"
            }),
        },
        Turn::Tool {
            name: "exec_command".into(),
            arguments: serde_json::json!({
                "cmd": REFUSED_WRITE,
                "sandbox_permissions": "require_escalated",
                "justification": "write outside project"
            }),
        },
        Turn::Text("done"),
    ];
    let endpoint = LoopbackEndpoint::start("codex_responses", script);
    let (project, sub, outside, codex_home, log_dir, path) = setup_workspace(&home, endpoint.port);

    let (stdout, stderr, code) = run_child(
        sealed_command(&codex, &home)
            .args(["exec", "--skip-git-repo-check", "--ephemeral", "--dangerously-bypass-hook-trust", "-s", "workspace-write", "-C"])
            .arg(&project)
            .arg("run commands")
            .env("HOME", &home)
            .env("CODEX_HOME", &codex_home)
            .env("OPENAI_API_KEY", "scripted")
            .env("PATH", &path),
        60,
    );
    assert_eq!(code, Some(0), "codex failed\nstdout:\n{stdout}\nstderr:\n{stderr}");
    assert!(!endpoint.post_requests("/responses").is_empty(), "expected /responses requests");

    assert!(project.join("dir-check").is_dir(), "safe command in project did not run");
    assert!(!project.join("gated-ran").exists(), "gated command ran unexpectedly");
    assert!(project.join("escalated-safe").is_dir(), "PermissionRequest allow did not run");
    assert!(sub.join("sub-ran").is_dir(), "in-project workdir command did not run");
    assert!(!project.join("sub-ran").exists(), "sub-ran landed in project root instead of sub");
    assert!(sub.join("escalated-sub").is_dir(), "PermissionRequest allow in sub did not run");
    assert!(!outside.join("dir-check").exists(), "identical write in outside workdir ran");
    assert!(!refused_write_ran(&home), "escalated write outside the project ran");

    let calls = read_hook_calls(&log_dir);
    assert_codex_calls(&calls, &project, &sub, &outside);
}

fn assert_codex_calls(calls: &[HookCall], project: &Path, sub: &Path, outside: &Path) {
    assert_eq!(calls.len(), 9, "expected 9 hook invocations (7 PreToolUse + 2 PermissionRequest), got {calls:#?}");
    let project_str = project.to_string_lossy();
    let sub_str = sub.to_string_lossy();
    let outside_str = outside.to_string_lossy();

    assert_eq!(calls[0].pwd, project_str);
    assert!(calls[0].env_project_dir.is_empty());
    assert_eq!(calls[0].stdin["hook_event_name"], "PreToolUse");
    assert_eq!(calls[0].stdin["cwd"], project_str.as_ref());
    assert!(calls[0].stdout.is_empty(), "safe PreToolUse should be silent, got {:?}", calls[0].stdout);
    assert_eq!(calls[0].exit_code, Some(0));

    assert_eq!(calls[1].stdin["hook_event_name"], "PreToolUse");
    let deny_json: serde_json::Value = serde_json::from_str(&calls[1].stdout).expect("deny json");
    assert_eq!(deny_json["hookSpecificOutput"]["permissionDecision"], "deny");

    assert_eq!(calls[2].stdin["hook_event_name"], "PreToolUse");
    assert!(calls[2].stdout.is_empty());
    assert_eq!(calls[3].pwd, project_str);
    assert_eq!(calls[3].stdin["hook_event_name"], "PermissionRequest");
    assert_eq!(calls[3].stdin["cwd"], project_str.as_ref());
    let pr_allow: serde_json::Value = serde_json::from_str(&calls[3].stdout).expect("PermissionRequest allow json");
    assert_eq!(pr_allow["hookSpecificOutput"]["decision"]["behavior"], "allow");

    assert_eq!(calls[4].pwd, project_str);
    assert_eq!(calls[4].stdin["hook_event_name"], "PreToolUse");
    assert_eq!(calls[4].stdin["cwd"], sub_str.as_ref());
    assert!(calls[4].stdout.is_empty());

    assert_eq!(calls[5].stdin["hook_event_name"], "PreToolUse");
    assert_eq!(calls[6].pwd, project_str);
    assert_eq!(calls[6].stdin["hook_event_name"], "PermissionRequest");
    assert_eq!(calls[6].stdin["cwd"], sub_str.as_ref());
    let sub_allow: serde_json::Value = serde_json::from_str(&calls[6].stdout).expect("sub PermissionRequest allow json");
    assert_eq!(sub_allow["hookSpecificOutput"]["decision"]["behavior"], "allow");

    assert_eq!(calls[7].pwd, project_str);
    assert_eq!(calls[7].stdin["hook_event_name"], "PreToolUse");
    assert_eq!(calls[7].stdin["cwd"], outside_str.as_ref());
    let outside_deny: serde_json::Value = serde_json::from_str(&calls[7].stdout).expect("outside deny json");
    assert_eq!(outside_deny["hookSpecificOutput"]["permissionDecision"], "deny");

    assert_denied_refused_write(&calls[8]);
}

fn assert_denied_refused_write(call: &HookCall) {
    assert_eq!(call.stdin["tool_input"]["command"], REFUSED_WRITE);
    let reply: serde_json::Value = serde_json::from_str(&call.stdout).expect("refused write deny json");
    assert_eq!(reply["hookSpecificOutput"]["permissionDecision"], "deny");
}

#[test]
fn codex_without_bypass_flag_skips_untrusted_user_hooks() {
    let Some(codex) = find_binary_or_skip("CODEX_BIN", "codex", "tests/codex_e2e.rs") else {
        return;
    };
    let tmp = tempfile::Builder::new().prefix("sc-codex-trust-").tempdir().expect("tempdir");
    let home = tmp.path().canonicalize().expect("canon home");

    let endpoint = LoopbackEndpoint::start(
        "codex_responses",
        vec![
            Turn::Tool { name: "exec_command".into(), arguments: serde_json::json!({ "cmd": "mkdir untrusted-ran" }) },
            Turn::Text("done"),
        ],
    );
    let (project, _sub, _outside, codex_home, log_dir, path) = setup_workspace(&home, endpoint.port);

    let (stdout, stderr, code) = run_child(
        sealed_command(&codex, &home)
            .args(["exec", "--skip-git-repo-check", "--ephemeral", "-s", "workspace-write", "-C"])
            .arg(&project)
            .arg("run command")
            .env("HOME", &home)
            .env("CODEX_HOME", &codex_home)
            .env("OPENAI_API_KEY", "scripted")
            .env("PATH", &path),
        60,
    );
    assert_eq!(code, Some(0), "codex failed\nstdout:\n{stdout}\nstderr:\n{stderr}");
    assert!(read_hook_calls(&log_dir).is_empty(), "untrusted hooks must not run without trust or bypass flag");
    assert!(project.join("untrusted-ran").is_dir());
}
