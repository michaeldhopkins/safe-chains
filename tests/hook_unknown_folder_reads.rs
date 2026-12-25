//! Where the hook is not told which folder a command runs in, nothing that depends on the folder is
//! approved. Cursor sends an empty `cwd` unless the model names a `working_directory`, and keeps a
//! shell's `cd` between calls, so the next command can run in `~/.ssh` while the hook is told
//! nothing.

#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/hooks.rs"]
mod hooks;

use std::path::PathBuf;

use safe_chains::pathctx::anchor::FolderLevel;
use safe_chains::pathctx::{self, PathCtx, Root, folder};
use safe_chains::targets::UNKNOWN_WORKDIR;
use serde_json::{Value, json};

const READS_IN_THE_FOLDER: &[&str] = &[
    "cat config",
    "head -c 9999 key.pem",
    "base64 config",
    "grep -r PRIVATE .",
    "grep -r PRIVATE",
    "grep PRIVATE config",
    "rg PRIVATE",
    "tar cf - .",
    "cp config /tmp/x",
    "cat < config",
    "cd sub && cat config",
    "find . -name config",
];

const NO_FOLDER_NEEDED: &[&str] = &["echo hi", "pwd", "cat /etc/hosts", "cd ~/.ssh"];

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

    fn envelope(&self, command: &str) -> Value {
        json!({
            "hook_event_name": "beforeShellExecution",
            "command": command,
            "cwd": "",
            "workspace_roots": [self.project.to_str().expect("utf-8 project path")],
        })
    }

    fn permission(&self, envelope: &Value) -> String {
        let (stdout, stderr, code) =
            hooks::run_hook_in(&["hook", "cursor"], &envelope.to_string(), Some(&self.project), Some(self.home.path()));
        serde_json::from_str::<Value>(stdout.trim())
            .ok()
            .and_then(|body| body.get("permission").and_then(Value::as_str).map(str::to_string))
            .unwrap_or_else(|| format!("exit {code}: {stdout}{stderr}"))
    }
}

#[test]
fn a_second_cursor_call_does_not_read_the_folder_the_first_one_moved_to() {
    let fixture = Fixture::new();
    fixture.permission(&fixture.envelope("cd ~/.ssh"));
    let approved: Vec<&str> = READS_IN_THE_FOLDER
        .iter()
        .copied()
        .filter(|command| fixture.permission(&fixture.envelope(command)) != "deny")
        .collect();
    assert!(approved.is_empty(), "approved with no folder: {approved:#?}");
}

#[test]
fn every_spelling_of_a_missing_folder_is_no_folder() {
    let fixture = Fixture::new();
    let mut envelope = fixture.envelope("cat config");
    envelope["cwd"] = json!(fixture.project);
    assert_eq!(fixture.permission(&envelope), "allow", "the control: a named folder is read");

    let mut approved = Vec::new();
    let missing = fixture.project.join("no-such-folder");
    for cwd in [json!(""), Value::Null, json!("."), json!("sub"), json!(missing), json!("/nonexistent/x")] {
        envelope["cwd"] = cwd.clone();
        if fixture.permission(&envelope) != "deny" {
            approved.push(cwd);
        }
    }
    envelope.as_object_mut().expect("object").remove("cwd");
    if fixture.permission(&envelope) != "deny" {
        approved.push(json!("absent"));
    }
    assert!(approved.is_empty(), "`cat config` approved with cwd: {approved:?}");
}

#[test]
fn a_command_that_needs_no_folder_is_still_approved() {
    let fixture = Fixture::new();
    for command in NO_FOLDER_NEEDED {
        assert_eq!(fixture.permission(&fixture.envelope(command)), "allow", "{command}");
    }
}

#[test]
fn the_refusal_says_to_name_the_folder() {
    let fixture = Fixture::new();
    let (stdout, _, _) = hooks::run_hook_in(
        &["hook", "cursor"],
        &fixture.envelope("cat config").to_string(),
        Some(&fixture.project),
        Some(fixture.home.path()),
    );
    let body: Value = serde_json::from_str(stdout.trim()).expect("an answer");
    let message = body["agent_message"].as_str().unwrap_or_default();
    assert!(message.contains("working_directory"), "{message}");
}

/// The rule is the default for every harness that does not say the folder, not a Cursor case.
#[test]
fn the_default_folder_level_approves_nothing_that_needs_the_folder() {
    let root = "/work/projects/app";
    let _ctx = pathctx::enter(PathCtx::new(Some(UNKNOWN_WORKDIR.to_string()), Root::Known(root.to_string()), None));
    let _folder = folder::enter(FolderLevel::DEFAULT);
    let approved: Vec<&str> = READS_IN_THE_FOLDER
        .iter()
        .copied()
        .chain(["echo x > notes.md", "touch notes.md", "cargo build", "git commit -am x"])
        .filter(|command| safe_chains::command_verdict(command).is_allowed())
        .collect();
    assert!(approved.is_empty(), "approved in an unknown folder by default: {approved:#?}");
}

/// Every JSON array is refused: serde would otherwise read one as an envelope, field by position.
#[test]
fn a_json_array_is_not_an_envelope_for_any_harness() {
    let arrays = [
        r#"["touch x","beforeShellExecution","/tmp",["/tmp"]]"#,
        r#"["ls"]"#,
        r#"["rm -rf /",null,null,[]]"#,
        r#"[{"command":"ls"}]"#,
        "[]",
    ];
    let mut read = Vec::new();
    for target in safe_chains::targets::registry() {
        for format in target.hook_formats() {
            for array in arrays {
                if format.parse_input(array).is_ok() {
                    read.push(format!("{}: {array}", target.name()));
                }
            }
        }
    }
    assert!(read.is_empty(), "read as an envelope: {read:#?}");
}
