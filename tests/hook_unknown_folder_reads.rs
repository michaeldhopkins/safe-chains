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

const SHARED_UNKNOWN_FOLDER_SENTENCE: &str = "With no folder named, commands such as `cat config`, `grep -r KEY`, `touch x`, \
    `git status` and `cargo build` are not approved, but listing names with `ls` or `find` still is.";

const CONFIG_REMEDY_SENTENCE: &str =
    "When the workspace folder would get a command approved, the refusal says so, unless it was stopped as a boundary.";

const NAMED_DENIED_IN_SENTENCE: &[&str] = &["cat config", "grep -r KEY", "touch x", "git status", "cargo build"];
const NAMED_ALLOWED_IN_SENTENCE: &[&str] = &["ls", "find"];

const WRITES_IN_THE_FOLDER: &[&str] = &["echo x > notes.md", "touch notes.md", "mkdir sub", "cargo build", "git commit -am x"];

const FOLDER_REMEDY: &str = "No folder was named, so safe-chains did not approve this here. Run it again with `working_directory` set.";

#[test]
fn docs_and_refusal_share_the_same_truthful_unknown_folder_sentence() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let safety = std::fs::read_to_string(root.join("docs/src/safety-levels.md")).expect("read safety-levels.md");
    assert!(safety.contains(SHARED_UNKNOWN_FOLDER_SENTENCE), "safety-levels.md missing the `none` sentence");
    for rel in ["docs/src/configuration.md", "docs/src/security.md", "docs/src/safety-levels.md"] {
        let content = std::fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"));
        assert!(!content.contains("approves nothing that reads or writes"), "{rel} still overclaims");
        assert!(!content.contains("nothing that reads or writes in an unnamed folder"), "{rel} still overclaims");
        assert!(!content.contains("Nothing that reads or writes in the folder"), "{rel} still overclaims");
        assert!(!content.contains("reading or writing files there is not approved"), "{rel} still overclaims");
    }
    let config_doc = std::fs::read_to_string(root.join("docs/src/configuration.md")).expect("read configuration.md");
    assert!(!config_doc.contains(SHARED_UNKNOWN_FOLDER_SENTENCE), "configuration.md states the `none` list as general Cursor behavior");
    assert!(config_doc.contains(FOLDER_REMEDY), "docs/src/configuration.md missing folder remedy");
    assert!(config_doc.contains(CONFIG_REMEDY_SENTENCE), "docs/src/configuration.md missing remedy sentence");
    let security = std::fs::read_to_string(root.join("docs/src/security.md")).expect("read security.md");
    assert!(!security.contains(SHARED_UNKNOWN_FOLDER_SENTENCE), "security.md states the `none` list as general Cursor behavior");
    assert!(!security.contains("`cat config`"), "security.md still claims `cat config` is unapproved");
    assert!(!security.contains("`grep -r KEY`"), "security.md still claims `grep -r KEY` is unapproved");
    assert!(!security.contains("`git status`"), "security.md still claims `git status` is unapproved");
    let cursor = safe_chains::targets::find("cursor").expect("cursor target");
    let remedy = cursor.hook_format().expect("cursor format").folder_remedy().expect("cursor folder remedy");
    assert!(remedy.contains(FOLDER_REMEDY), "cursor folder_remedy missing shared sentence: {remedy}");
    assert!(!remedy.contains("`cat config`") && !remedy.contains("`git status`") && !remedy.contains("`grep -r KEY`"), "{remedy}");
    assert!(!remedy.contains("reading or writing files there is not approved"), "cursor folder_remedy still overclaims: {remedy}");

    let fixture = Fixture::new();
    for command in NAMED_ALLOWED_IN_SENTENCE {
        assert!(SHARED_UNKNOWN_FOLDER_SENTENCE.contains(&format!("`{command}`")), "sentence missing `{command}`");
        assert_eq!(fixture.permission(&fixture.envelope(command)), "allow", "listing `{command}` stays approved");
    }
    for command in ["ls -la", "find . -type f"] {
        assert_eq!(fixture.permission(&fixture.envelope(command)), "allow", "listing `{command}` stays approved");
    }
    for command in NAMED_DENIED_IN_SENTENCE {
        assert!(SHARED_UNKNOWN_FOLDER_SENTENCE.contains(&format!("`{command}`")), "sentence missing `{command}`");
        assert_eq!(fixture.permission(&fixture.envelope(command)), "deny", "`{command}` is not approved");
    }
    for command in READS_IN_THE_FOLDER.iter().chain(WRITES_IN_THE_FOLDER.iter()).copied() {
        assert_eq!(fixture.permission(&fixture.envelope(command)), "deny", "`{command}` is not approved");
    }
}

#[test]
fn cursor_approves_a_relative_write_only_when_the_folder_is_named() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let doc = std::fs::read_to_string(root.join("docs/src/safety-levels.md")).expect("read safety-levels.md");
    assert!(
        doc.contains("In Cursor, a relative write is approved only when the folder is named."),
        "safety-levels.md missing relative-write sentence"
    );
    assert!(!doc.contains("No level approves a relative write in Cursor."), "safety-levels.md kept stale relative-write claim");

    let fixture = Fixture::new();
    for command in ["touch x", "echo x > notes.md", "mkdir sub"] {
        let mut with_folder = fixture.envelope(command);
        with_folder["cwd"] = json!(fixture.project);
        assert_eq!(fixture.permission(&with_folder), "allow", "`{command}` should be approved when the folder is named");

        let unnamed = fixture.envelope(command).to_string();
        for level in ["none", "reads", "developer", "workspace"] {
            let (stdout, stderr, code) = hooks::run_hook_in(
                &["hook", "cursor", &format!("--unknown-folder={level}")],
                &unnamed,
                Some(&fixture.project),
                Some(fixture.home.path()),
            );
            let (permission, _, _) = parse_cursor_answer(&stdout, &stderr, code, &format!("{command} {level}"));
            assert_eq!(permission, "deny", "`{command}` at --unknown-folder={level} with no folder must not be approved");
        }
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

#[test]
fn an_unnamed_folder_write_at_reads_does_not_claim_reads_are_unapproved() {
    let fixture = Fixture::new();
    let (stdout, stderr, code) = hooks::run_hook_in(
        &["hook", "cursor", "--unknown-folder=reads"],
        &fixture.envelope("touch x").to_string(),
        Some(&fixture.project),
        Some(fixture.home.path()),
    );
    assert_eq!(code, 0, "{stderr}");
    let body: Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| panic!("{e}: {stdout}"));
    assert_eq!(body["permission"], "deny", "{body}");
    let agent = body["agent_message"].as_str().unwrap_or_default();
    assert!(agent.contains(FOLDER_REMEDY), "{agent}");
    assert!(!agent.contains("git status"), "{agent}");
    assert!(!agent.contains("cat config"), "{agent}");
    assert!(!agent.contains("grep -r KEY"), "{agent}");
}

fn run_cursor_with_deadline(
    envelope: &Value,
    cwd: &std::path::Path,
    home: &std::path::Path,
    deadline_ms: Option<&str>,
) -> (String, String, i32) {
    let mut command = std::process::Command::new(hooks::binary());
    command
        .args(["hook", "cursor"])
        .current_dir(cwd)
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    if let Some(ms) = deadline_ms {
        command.env("SAFE_CHAINS_TEST_HOOK_DEADLINE_MS", ms);
    } else {
        command.env_remove("SAFE_CHAINS_TEST_HOOK_DEADLINE_MS");
    }
    let mut child = command.spawn().expect("spawn safe-chains");
    let _ = std::io::Write::write_all(&mut child.stdin.take().expect("stdin"), envelope.to_string().as_bytes());
    let output = child.wait_with_output().expect("wait safe-chains");
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
        output.status.code().unwrap_or(-1),
    )
}

fn parse_cursor_answer(stdout: &str, stderr: &str, code: i32, label: &str) -> (String, String, String) {
    assert_eq!(code, 0, "{label}: {stderr}");
    let body: Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| panic!("{label}: {e}: {stdout}"));
    (
        body["permission"].as_str().unwrap_or_default().to_string(),
        body["agent_message"].as_str().unwrap_or_default().to_string(),
        body["user_message"].as_str().unwrap_or_default().to_string(),
    )
}

#[test]
fn boundary_reads_with_no_folder_give_no_hint() {
    let fixture = Fixture::new();
    let short_boundary = "This boundary is deliberate. Stop and tell the user.";
    let long_boundary =
        "This boundary is deliberate. Nothing you can rewrite, work around, or change in config will lift it. Stop and tell the user.";
    for command in ["cat .env", "cat .git/config", "cat .env && cat .git/config"] {
        let mut with_root = fixture.envelope(command);
        with_root["cwd"] = json!(fixture.project);
        assert_eq!(fixture.permission(&with_root), "allow", "`{command}` control with root");

        for cwd in [Some(json!("")), Some(Value::Null), None] {
            let mut envelope = fixture.envelope(command);
            match cwd {
                Some(val) => {
                    envelope["cwd"] = val;
                }
                None => {
                    envelope.as_object_mut().expect("object").remove("cwd");
                }
            }
            let (stdout, stderr, code) =
                hooks::run_hook_in(&["hook", "cursor"], &envelope.to_string(), Some(&fixture.project), Some(fixture.home.path()));
            let (permission, agent, user) = parse_cursor_answer(&stdout, &stderr, code, command);
            assert_eq!(permission, "deny", "`{command}` must stay denied");
            assert!(!agent.contains("working_directory"), "`{command}` must not show hint: {agent}");
            assert!(!user.contains("working_directory"), "`{command}` user_message must not show hint: {user}");
            assert!(agent.contains(short_boundary), "`{command}` missing short boundary sentence: {agent}");
            assert!(user.contains(short_boundary), "`{command}` user_message missing short boundary sentence: {user}");
            assert!(!agent.contains("Nothing you can rewrite"), "`{command}` overclaimed with no folder: {agent}");
            assert!(!user.contains("Nothing you can rewrite"), "`{command}` user_message overclaimed with no folder: {user}");
        }
    }

    let mut named_boundary = fixture.envelope("tee /etc/sudoers");
    named_boundary["cwd"] = json!(fixture.project);
    let (stdout, stderr, code) =
        hooks::run_hook_in(&["hook", "cursor"], &named_boundary.to_string(), Some(&fixture.project), Some(fixture.home.path()));
    let (permission, agent, user) = parse_cursor_answer(&stdout, &stderr, code, "named folder boundary");
    assert_eq!(permission, "deny");
    assert!(agent.contains(long_boundary), "named folder boundary should keep full text: {agent}");
    assert!(user.contains(long_boundary), "named folder boundary user_message should keep full text: {user}");
}

#[test]
fn named_refused_or_missing_folder_gives_no_hint() {
    let fixture = Fixture::new();
    let ssh = fixture.home.path().join(".ssh");
    std::fs::create_dir_all(&ssh).expect("create .ssh");
    let missing = fixture.project.join("no-such-folder");

    for cwd in [ssh.to_str().expect("utf8"), missing.to_str().expect("utf8"), "/nonexistent/safe-chains-missing"] {
        let mut envelope = fixture.envelope("cat config");
        envelope["cwd"] = json!(cwd);
        let (stdout, stderr, code) =
            hooks::run_hook_in(&["hook", "cursor"], &envelope.to_string(), Some(&fixture.project), Some(fixture.home.path()));
        let (permission, agent, user) = parse_cursor_answer(&stdout, &stderr, code, cwd);
        assert_eq!(permission, "deny", "cwd={cwd}");
        assert!(!agent.contains("working_directory"), "cwd={cwd} must not show hint: {agent}");
        assert!(!user.contains("working_directory"), "cwd={cwd} user_message must not show hint: {user}");
    }
}

#[test]
fn destructive_commands_denied_in_workspace_root_give_no_hint() {
    let fixture = Fixture::new();
    std::fs::create_dir_all(fixture.project.join(".git")).expect("create .git");

    for command in ["rm -rf .", "find . -delete", "chmod -R 777 ."] {
        let mut with_root = fixture.envelope(command);
        with_root["cwd"] = json!(fixture.project);
        assert_eq!(fixture.permission(&with_root), "deny", "`{command}` control with root must be denied");

        let (stdout, stderr, code) = hooks::run_hook_in(
            &["hook", "cursor"],
            &fixture.envelope(command).to_string(),
            Some(&fixture.project),
            Some(fixture.home.path()),
        );
        let (permission, agent, user) = parse_cursor_answer(&stdout, &stderr, code, command);
        assert_eq!(permission, "deny", "`{command}`");
        assert!(!agent.contains("working_directory"), "`{command}` must not show hint: {agent}");
        assert!(!user.contains("working_directory"), "`{command}` user_message must not show hint: {user}");
    }
}

#[test]
fn refused_or_empty_or_mixed_workspace_roots_give_no_hint() {
    let fixture = Fixture::new();
    let repo = fixture.home.path().join("projects/repo");
    std::fs::create_dir_all(repo.join(".git")).expect("create repo .git");
    let clean = fixture.project.to_str().expect("utf8");
    let repo_str = repo.to_str().expect("utf8");

    for (command, roots) in [
        ("git status", vec!["/"]),
        ("cat config", vec!["/"]),
        ("cat .env", vec!["/"]),
        ("cat config", vec![]),
        ("cat config", vec![clean, "/"]),
        ("rm -rf .", vec![clean, repo_str]),
        ("git status", vec![clean, repo_str]),
    ] {
        let envelope = json!({
            "hook_event_name": "beforeShellExecution",
            "command": command,
            "cwd": "",
            "workspace_roots": roots,
        });
        let (stdout, stderr, code) =
            hooks::run_hook_in(&["hook", "cursor"], &envelope.to_string(), Some(&fixture.project), Some(fixture.home.path()));
        let (permission, agent, user) = parse_cursor_answer(&stdout, &stderr, code, command);
        assert_eq!(permission, "deny", "`{command}` roots={roots:?}");
        assert!(!agent.contains("working_directory"), "`{command}` roots={roots:?} must not show hint: {agent}");
        assert!(!user.contains("working_directory"), "`{command}` roots={roots:?} user_message must not show hint: {user}");
    }

    let both_approve = json!({
        "hook_event_name": "beforeShellExecution",
        "command": "cat config",
        "cwd": "",
        "workspace_roots": [clean, repo_str],
    });
    let (stdout, stderr, code) =
        hooks::run_hook_in(&["hook", "cursor"], &both_approve.to_string(), Some(&fixture.project), Some(fixture.home.path()));
    let (permission, agent, user) = parse_cursor_answer(&stdout, &stderr, code, "multi-root cat config");
    assert_eq!(permission, "deny");
    assert!(agent.contains("working_directory"), "both roots approve: {agent}");
    assert!(user.contains("working_directory"), "both roots approve user_message: {user}");
}

#[test]
fn short_remaining_time_gives_no_hint() {
    let fixture = Fixture::new();
    let envelope = fixture.envelope("cat config");
    let (stdout, stderr, code) = run_cursor_with_deadline(&envelope, &fixture.project, fixture.home.path(), Some("1500"));
    let (permission, agent, user) = parse_cursor_answer(&stdout, &stderr, code, "short deadline cat config");
    assert_eq!(permission, "deny");
    assert!(!agent.contains("working_directory"), "short deadline must omit hint: {agent}");
    assert!(!user.contains("working_directory"), "short deadline user_message must omit hint: {user}");
}

struct PropFixture {
    home: tempfile::TempDir,
    clean: PathBuf,
    repo: PathBuf,
    ssh: PathBuf,
    missing: PathBuf,
}

fn prop_fixture() -> &'static PropFixture {
    static FIXTURE: std::sync::OnceLock<PropFixture> = std::sync::OnceLock::new();
    FIXTURE.get_or_init(|| {
        let home = hooks::canonical_tempdir();
        let clean = home.path().join("projects/clean");
        let repo = home.path().join("projects/repo");
        let ssh = home.path().join(".ssh");
        let missing = home.path().join("projects/missing");
        std::fs::create_dir_all(&clean).expect("create clean");
        std::fs::create_dir_all(repo.join(".git")).expect("create repo");
        std::fs::create_dir_all(&ssh).expect("create ssh");
        PropFixture { home, clean, repo, ssh, missing }
    })
}

const PROP_COMMANDS: &[(&str, bool)] = &[
    ("cat config", false),
    ("cat .env", true),
    ("cat .git/config", true),
    ("echo x > notes.md", false),
    ("git status", false),
    ("rm -rf .", false),
    ("find . -delete", false),
    ("chmod -R 777 .", false),
    ("ls", false),
    ("echo hi", false),
    ("rm -rf /", false),
    ("cat ~/.ssh/id_rsa", false),
    ("git push origin main", false),
    ("frobnicate --wizz", false),
    ("cat .env && cat .git/config", true),
    ("cat config && rm -rf /", true),
    ("tee /etc/sudoers", true),
];

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig {
        failure_persistence: None,
        cases: 48,
        ..proptest::prelude::ProptestConfig::default()
    })]

    #[test]
    fn folder_hint_matches_root_approval_and_never_changes_verdict(
        cmd_idx in 0..PROP_COMMANDS.len(),
        root_picks in proptest::collection::vec(0usize..5, 0..=2),
        cwd_kind in 0usize..5,
    ) {
        let fx = prop_fixture();
        let (command, boundary) = PROP_COMMANDS[cmd_idx];
        let pool = [
            fx.clean.to_str().expect("utf8"),
            fx.repo.to_str().expect("utf8"),
            "/",
            fx.ssh.to_str().expect("utf8"),
            fx.missing.to_str().expect("utf8"),
        ];
        let roots: Vec<&str> = root_picks.iter().map(|&idx| pool[idx]).collect();
        let mut envelope = json!({
            "hook_event_name": "beforeShellExecution",
            "command": command,
            "workspace_roots": roots,
        });
        let unnamed = match cwd_kind {
            0 => {
                envelope["cwd"] = json!("");
                true
            }
            1 => {
                envelope["cwd"] = Value::Null;
                true
            }
            2 => true,
            3 => {
                envelope["cwd"] = json!(fx.ssh);
                false
            }
            _ => {
                envelope["cwd"] = json!(fx.missing);
                false
            }
        };

        let (stdout, stderr, code) = run_cursor_with_deadline(&envelope, &fx.clean, fx.home.path(), None);
        let (permission, agent, user) = parse_cursor_answer(&stdout, &stderr, code, command);

        let (short_stdout, short_stderr, short_code) = run_cursor_with_deadline(&envelope, &fx.clean, fx.home.path(), Some("1500"));
        let (short_permission, short_agent, _) = parse_cursor_answer(&short_stdout, &short_stderr, short_code, command);
        proptest::prop_assert_eq!(&permission, &short_permission, "hint changed verdict for `{}`", command);
        proptest::prop_assert_eq!(code, short_code);
        proptest::prop_assert!(!short_agent.contains("working_directory"), "{}", short_agent);

        if permission != "deny" {
            proptest::prop_assert!(!agent.contains("working_directory"));
            return Ok(());
        }

        let roots_approve = !roots.is_empty()
            && roots.iter().all(|root| {
                let retry = json!({
                    "hook_event_name": "beforeShellExecution",
                    "command": command,
                    "cwd": root,
                    "workspace_roots": roots,
                });
                let (r_out, r_err, r_code) = run_cursor_with_deadline(&retry, &fx.clean, fx.home.path(), None);
                let (r_perm, _, _) = parse_cursor_answer(&r_out, &r_err, r_code, command);
                r_perm == "allow"
            });
        let expected_hint = !boundary && unnamed && roots_approve;

        proptest::prop_assert_eq!(
            agent.contains("working_directory"),
            expected_hint,
            "cmd=`{}` roots={:?} unnamed={} boundary={} agent={}",
            command,
            roots,
            unnamed,
            boundary,
            agent
        );
        proptest::prop_assert_eq!(
            user.contains("working_directory"),
            expected_hint,
            "cmd=`{}` roots={:?} unnamed={} boundary={} user={}",
            command,
            roots,
            unnamed,
            boundary,
            user
        );
        if expected_hint {
            proptest::prop_assert!(!agent.contains("Stop and tell the user"), "{}", agent);
            proptest::prop_assert!(!user.contains("Stop and tell the user"), "{}", user);
        }
        if roots_approve {
            proptest::prop_assert!(!agent.contains("Nothing you can rewrite"), "{}", agent);
            proptest::prop_assert!(!user.contains("Nothing you can rewrite"), "{}", user);
        }
        if boundary {
            proptest::prop_assert!(agent.contains("This boundary is deliberate. Stop and tell the user."), "{}", agent);
            proptest::prop_assert!(user.contains("This boundary is deliberate. Stop and tell the user."), "{}", user);
            proptest::prop_assert!(!agent.contains("Nothing you can rewrite"), "{}", agent);
            proptest::prop_assert!(!user.contains("Nothing you can rewrite"), "{}", user);
            proptest::prop_assert!(!agent.contains("working_directory"), "{}", agent);
            proptest::prop_assert!(!user.contains("working_directory"), "{}", user);
        } else {
            proptest::prop_assert!(!agent.contains("This boundary is deliberate."), "{}", agent);
            proptest::prop_assert!(!user.contains("This boundary is deliberate."), "{}", user);
        }
    }
}
