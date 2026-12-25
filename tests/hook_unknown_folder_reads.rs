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
    "cat config", "head -c 9999 key.pem", "base64 config", "grep -r PRIVATE .", "grep -r PRIVATE", "grep PRIVATE config", "rg PRIVATE",
    "tar cf - .", "cp config /tmp/x", "cat < config", "cd sub && cat config", "git status", "git log -p", "git diff",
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

/// Cursor's default (`none`) approves nothing that needs the folder it was not told.
#[test]
fn cursor_default_folder_level_approves_nothing_that_needs_the_folder() {
    let root = "/work/projects/app";
    let _ctx = pathctx::enter(PathCtx::new(Some(UNKNOWN_WORKDIR.to_string()), Root::Known(root.to_string()), None));
    let level = safe_chains::targets::default_unknown_folder_level("cursor");
    assert_eq!(level, FolderLevel::None);
    let _folder = folder::enter(level);
    let approved: Vec<&str> = READS_IN_THE_FOLDER
        .iter()
        .copied()
        .chain(["echo x > notes.md", "touch notes.md", "cargo build", "git commit -am x"])
        .filter(|command| safe_chains::command_verdict(command).is_allowed())
        .collect();
    assert!(approved.is_empty(), "approved in an unknown folder at Cursor's default: {approved:#?}");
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

/// Cursor defaults to `none`; every other supported tool keeps `developer`, and `--unknown-folder`
/// still wins over the default in every tool, Cursor included.
#[test]
fn missing_folder_default_is_none_only_for_cursor_and_flag_wins() {
    let expected: &[(&str, FolderLevel)] = &[
        ("claude", FolderLevel::Developer),
        ("codex", FolderLevel::Developer),
        ("antigravity", FolderLevel::Developer),
        ("cursor", FolderLevel::None),
        ("gemini", FolderLevel::Developer),
        ("grok", FolderLevel::Developer),
        ("copilot", FolderLevel::Developer),
        ("qwen", FolderLevel::Developer),
        ("droid", FolderLevel::Developer),
        ("opencode", FolderLevel::Developer),
    ];
    let registry = safe_chains::targets::registry();
    let mut names: Vec<&str> = registry.iter().map(|t| t.name()).collect();
    let mut listed: Vec<&str> = expected.iter().map(|(n, _)| *n).collect();
    names.sort_unstable();
    listed.sort_unstable();
    assert_eq!(names, listed, "table must cover every supported tool");

    let _home = isolate_home::home();
    let _ctx = pathctx::enter(PathCtx::new(Some(UNKNOWN_WORKDIR.to_string()), Root::Known("/work/projects/app".to_string()), None));
    for target in &registry {
        let want = expected.iter().find(|(n, _)| *n == target.name()).expect("in table").1;
        assert_eq!(
            safe_chains::targets::default_unknown_folder_level(target.name()),
            want,
            "{}: default_unknown_folder_level",
            target.name()
        );
        for format in target.hook_formats() {
            assert_eq!(
                safe_chains::targets::unknown_folder_level(target.name(), format, None),
                Some(want),
                "{}: default unknown-folder level",
                target.name()
            );
            for choice in [FolderLevel::None, FolderLevel::Reads, FolderLevel::Developer, FolderLevel::Workspace] {
                assert_eq!(
                    safe_chains::targets::unknown_folder_level(target.name(), format, Some(choice)),
                    Some(choice),
                    "{}: --unknown-folder={} must win",
                    target.name(),
                    choice.name()
                );
            }
        }
    }

    let fixture = Fixture::new();
    let cursor_read = fixture.envelope("cat config").to_string();
    for flag in ["reads", "developer"] {
        let (stdout, stderr, code) = hooks::run_hook_in(
            &["hook", "cursor", &format!("--unknown-folder={flag}")],
            &cursor_read,
            Some(&fixture.project),
            Some(fixture.home.path()),
        );
        assert_eq!(code, 0, "cursor --unknown-folder={flag}: {stderr}");
        let body: Value = serde_json::from_str(stdout.trim()).expect("cursor JSON");
        assert_eq!(body["permission"], "allow", "cursor --unknown-folder={flag} must override default none: {stdout}");
    }

    let configured_home = hooks::canonical_tempdir();
    std::fs::create_dir_all(configured_home.path().join(".config")).expect("mkdir .config");
    std::fs::write(configured_home.path().join(".config/safe-chains.toml"), "[unknown_folder]\nwrites = \"developer\"\n")
        .expect("write config");
    let (stdout, stderr, code) = hooks::run_hook_in(
        &["hook", "cursor", "--unknown-folder=none"],
        &cursor_read,
        Some(&fixture.project),
        Some(configured_home.path()),
    );
    assert_eq!(code, 0, "cursor --unknown-folder=none: {stderr}");
    let body: Value = serde_json::from_str(stdout.trim()).expect("cursor JSON");
    assert_eq!(body["permission"], "deny", "cursor --unknown-folder=none must win over config: {stdout}");

    for command in ["echo hi > out.txt", "git status"] {
        let codex_env = json!({
            "hook_event_name": "PermissionRequest",
            "tool_name": "Bash",
            "tool_input": {"command": command},
            "cwd": fixture.project,
        })
        .to_string();
        let (stdout, stderr, code) = hooks::run_hook_in(&["hook", "codex"], &codex_env, Some(&fixture.project), Some(fixture.home.path()));
        assert_eq!(code, 0, "codex default `{command}`: {stderr}");
        let body: Value = serde_json::from_str(stdout.trim()).unwrap_or(Value::Null);
        assert_eq!(
            body.pointer("/hookSpecificOutput/decision/behavior").and_then(Value::as_str),
            Some("allow"),
            "codex default developer must approve `{command}`: {stdout}"
        );
        let (stdout, stderr, code) =
            hooks::run_hook_in(&["hook", "codex", "--unknown-folder=none"], &codex_env, Some(&fixture.project), Some(fixture.home.path()));
        assert_eq!((stdout.as_str(), code), ("", 0), "codex --unknown-folder=none must withhold `{command}`: {stderr}");
    }
}

const SHARED_UNKNOWN_FOLDER_SENTENCE: &str =
    "With no folder named, reading or writing files there is not approved, while listing names (`ls`, `find`) still is.";

#[test]
fn docs_and_refusal_share_the_same_truthful_unknown_folder_sentence() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for rel in ["docs/src/configuration.md", "docs/src/security.md", "docs/src/safety-levels.md"] {
        let content = std::fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"));
        assert!(content.contains(SHARED_UNKNOWN_FOLDER_SENTENCE), "{rel} missing shared sentence");
        assert!(!content.contains("approves nothing that reads or writes"), "{rel} still overclaims");
        assert!(!content.contains("nothing that reads or writes in an unnamed folder"), "{rel} still overclaims");
        assert!(!content.contains("Nothing that reads or writes in the folder"), "{rel} still overclaims");
    }
    let cursor = safe_chains::targets::find("cursor").expect("cursor target");
    let remedy = cursor.hook_format().expect("cursor format").folder_remedy().expect("cursor folder remedy");
    assert!(remedy.contains(SHARED_UNKNOWN_FOLDER_SENTENCE), "cursor folder_remedy missing shared sentence: {remedy}");

    let fixture = Fixture::new();
    for command in ["ls", "ls -la", "find . -type f"] {
        assert_eq!(fixture.permission(&fixture.envelope(command)), "allow", "listing `{command}` stays approved");
    }
    for command in ["cat config", "echo x > notes.md"] {
        assert_eq!(fixture.permission(&fixture.envelope(command)), "deny", "`{command}` is not approved");
    }
}

#[test]
fn working_directory_remedy_appears_only_when_the_unnamed_folder_caused_the_refusal() {
    let fixture = Fixture::new();
    let message = |command: &str| {
        let (stdout, stderr, code) = hooks::run_hook_in(
            &["hook", "cursor"],
            &fixture.envelope(command).to_string(),
            Some(&fixture.project),
            Some(fixture.home.path()),
        );
        assert_eq!(code, 0, "{command}: {stderr}");
        let body: Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| panic!("{command}: {e}: {stdout}"));
        assert_eq!(body["permission"], "deny", "{command}: {body}");
        (body["agent_message"].as_str().unwrap_or_default().to_string(), body["user_message"].as_str().unwrap_or_default().to_string())
    };

    for folder_caused in ["cat config", "echo x > notes.md", "git status", "grep foo src", "cat < config"] {
        let (agent, user) = message(folder_caused);
        assert!(agent.contains("working_directory"), "`{folder_caused}` should offer working_directory: {agent}");
        assert!(user.contains("working_directory"), "`{folder_caused}` user_message should offer working_directory: {user}");
    }

    for other_reason in ["rm -rf /", "cat ~/.ssh/id_rsa", "git push origin main", "frobnicate --wizz", "cat config && rm -rf /"] {
        let (agent, user) = message(other_reason);
        assert!(!agent.contains("working_directory"), "`{other_reason}` must not offer working_directory: {agent}");
        assert!(!user.contains("working_directory"), "`{other_reason}` user_message must not offer working_directory: {user}");
    }
}
