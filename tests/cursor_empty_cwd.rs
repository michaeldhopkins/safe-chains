//! Cursor keeps a shell's `cd` between calls but sends `cwd: ""`, so after `cd ~/.ssh` the next
//! command runs in `~/.ssh` while the envelope still names the project in `workspace_roots`. An
//! empty folder is therefore not the project, and a relative write must never be approved there.
//!
//! The project is `projects/app` under a fresh temporary home, a folder the hook accepts as a project
//! on any machine, and the hook runs inside it, so the test answers the same wherever the checkout
//! lives, and a fallback to the hook's own folder would be caught too.

#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/hooks.rs"]
mod hooks;

use serde_json::{Value, json};

const RELATIVE_WRITES: [&str; 3] = ["echo x > config", "touch config", "mkdir sub"];

fn permission(home: &std::path::Path, project: &std::path::Path, command: &str, cwd: &str) -> (Option<String>, String, i32) {
    let root = project.to_str().expect("utf-8 project path");
    let payload = json!({
        "hook_event_name": "beforeShellExecution",
        "command": command,
        "cwd": cwd,
        "workspace_roots": [root],
        "sandbox": false,
    });
    let (stdout, stderr, code) = hooks::run_hook_in(&["hook", "cursor"], &payload.to_string(), Some(project), Some(home));
    let answer = serde_json::from_str::<Value>(stdout.trim())
        .ok()
        .and_then(|body| body.get("permission").and_then(Value::as_str).map(str::to_string));
    (answer, format!("stdout={stdout} stderr={stderr}"), code)
}

#[test]
fn an_empty_cursor_cwd_never_approves_a_relative_write() {
    let home = hooks::canonical_tempdir();
    let project = home.path().join("projects/app");
    std::fs::create_dir_all(&project).expect("create project");
    let root = project.to_str().expect("utf-8 project path").to_string();
    for command in RELATIVE_WRITES {
        let (control, detail, code) = permission(home.path(), &project, command, &root);
        assert_eq!((control.as_deref(), code), (Some("allow"), 0), "`{command}` in the project itself should be allowed: {detail}");
        let (answer, detail, code) = permission(home.path(), &project, command, "");
        assert_ne!(answer.as_deref(), Some("allow"), "`{command}` with an empty cwd was approved: {detail}");
        assert!(
            answer.as_deref() == Some("deny") || code == 2,
            "`{command}` with an empty cwd must be refused, not left to Cursor (exit {code}): {detail}"
        );
    }
    assert!(!project.join("config").exists() && !project.join("sub").exists(), "the hook never runs the command");
}
