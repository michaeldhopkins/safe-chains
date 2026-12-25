//! What Cursor's envelope may and may not unlock.
//!
//! Cursor keeps a shell's `cd` between calls but sends `cwd: ""`, so after `cd ~/.ssh` the next
//! command runs in `~/.ssh` while the envelope still names the project in `workspace_roots`. A
//! request with no working folder, however it is spelled, is therefore not the project, and a
//! relative write must never be approved there.
//!
//! Cursor also sends a `session_id`. No temporary folder of Cursor's is known to carry it, so it
//! must not turn a folder under `/tmp` into a scratchpad whose files may be run.
//!
//! The project is `projects/app` under a fresh temporary home, a folder the hook accepts as a project
//! on any machine, and the hook runs inside it, so the tests answer the same wherever the checkout
//! lives, and a fallback to the hook's own folder would be caught too.

#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/hooks.rs"]
mod hooks;

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

const RELATIVE_WRITES: [&str; 3] = ["echo x > config", "touch config", "mkdir sub"];
const SESSION_ID: &str = "0f9c2d1e-1111-2222-3333-444455556666";

struct Fixture {
    home: tempfile::TempDir,
    project: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let home = hooks::canonical_tempdir();
        let project = home.path().join("projects/app");
        std::fs::create_dir_all(&project).expect("create project");
        Self { home, project }
    }

    fn root(&self) -> &str {
        self.project.to_str().expect("utf-8 project path")
    }

    fn envelope(&self, command: &str) -> Value {
        json!({
            "hook_event_name": "beforeShellExecution",
            "command": command,
            "workspace_roots": [self.root()],
            "sandbox": false,
        })
    }

    fn permission(&self, envelope: &Value) -> (Option<String>, String, i32) {
        let project: &Path = &self.project;
        let (stdout, stderr, code) = hooks::run_hook_in(&["hook", "cursor"], &envelope.to_string(), Some(project), Some(self.home.path()));
        let answer = serde_json::from_str::<Value>(stdout.trim())
            .ok()
            .and_then(|body| body.get("permission").and_then(Value::as_str).map(str::to_string));
        (answer, format!("stdout={stdout} stderr={stderr}"), code)
    }

    fn assert_allowed(&self, envelope: &Value) {
        let (answer, detail, code) = self.permission(envelope);
        assert_eq!((answer.as_deref(), code), (Some("allow"), 0), "{envelope} should be allowed: {detail}");
    }

    fn assert_refused(&self, envelope: &Value) {
        let (answer, detail, code) = self.permission(envelope);
        assert_ne!(answer.as_deref(), Some("allow"), "{envelope} was approved: {detail}");
        assert!(answer.as_deref() == Some("deny") || code == 2, "{envelope} must be refused, not left to Cursor (exit {code}): {detail}");
    }
}

#[test]
fn a_cursor_request_with_no_working_folder_never_approves_a_relative_write() {
    let fixture = Fixture::new();
    for command in RELATIVE_WRITES {
        let mut envelope = fixture.envelope(command);
        envelope["cwd"] = json!(fixture.root());
        fixture.assert_allowed(&envelope);

        fixture.assert_refused(&fixture.envelope(command));
        for cwd in [json!(""), Value::Null] {
            envelope["cwd"] = cwd;
            fixture.assert_refused(&envelope);
        }
    }
    assert!(!fixture.project.join("config").exists() && !fixture.project.join("sub").exists(), "the hook never runs the command");
}

#[test]
fn a_cursor_session_id_does_not_make_a_temporary_folder_runnable() {
    let fixture = Fixture::new();
    for command in [format!("bash /tmp/{SESSION_ID}/run.sh"), format!("python3 /tmp/{SESSION_ID}/run.py")] {
        let mut envelope = fixture.envelope(&command);
        envelope["cwd"] = json!(fixture.root());
        fixture.assert_refused(&envelope);
        envelope["session_id"] = json!(SESSION_ID);
        fixture.assert_refused(&envelope);
    }
}

#[test]
fn cursor_scorecard_and_decision_table_agree_with_cursor_section() {
    let text =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("HARNESS-BEHAVIORS.md")).expect("read HARNESS-BEHAVIORS.md");
    let verified = text
        .lines()
        .find_map(|line| line.strip_prefix("Verified: cursor "))
        .expect("Verified: cursor line in §Cursor");
    let mut parts = verified.split_whitespace();
    let version = parts.next().expect("cursor version");
    let date = parts.next().expect("cursor date");

    let scorecard_row = text.lines().find(|line| line.starts_with("| **Cursor** |")).expect("Cursor scorecard row");
    assert!(scorecard_row.contains("Verified live"), "stale status: {scorecard_row}");
    assert!(scorecard_row.contains(version), "scorecard version disagrees with §Cursor ({version}): {scorecard_row}");
    assert!(scorecard_row.contains(date), "scorecard date disagrees with §Cursor ({date}): {scorecard_row}");
    assert!(!scorecard_row.contains("v2026.10.08"), "stale docs-checked version: {scorecard_row}");

    let remaining = text
        .lines()
        .find(|line| line.starts_with("**Remaining live-verification work:**"))
        .expect("Remaining live-verification work paragraph");
    assert!(!remaining.contains("v2026.10.08"), "stale Cursor note in summary: {remaining}");
    assert!(!remaining.contains("the v2026.07.16 drive is the last live result"), "stale Cursor note in summary: {remaining}");

    let decision_row = text.lines().find(|line| line.starts_with("| Cursor  |")).expect("Cursor decision-contract row");
    assert!(decision_row.contains(version), "decision-contract row disagrees with §Cursor ({version}): {decision_row}");
}
