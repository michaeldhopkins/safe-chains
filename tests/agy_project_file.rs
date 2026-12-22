//! The Antigravity hook loads a project file from the envelope workspace root.
//!
//! A global agy hook runs in the directory that holds `hooks.json`, not in the project. The walk
//! starts at the first `workspacePaths` entry. When several folders are named, only that first
//! file counts. When none is named, no project file is read. A named root that cannot be used
//! asks. The process directory, top-level `cwd`, and `toolCall.args.Cwd` are not that start. A
//! root the agent names still only reaches a file the owner pinned.
//!
//! The command runs inside the workspace. A write outside it is refused on its own, which would
//! hide whether the project file was found.

#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/hooks.rs"]
mod hooks;

use std::fs;
use std::path::{Path, PathBuf};

use safe_chains::targets::agy::{EnvelopeField, EnvelopeJudgment, FieldChecks, UNREADABLE_REASON, judge_envelope, judge_envelope_checking};
use sha2::{Digest, Sha256};

const CONVERSATION: &str = "ec33ebf9-0cba-4100-8142-c61503f6c587";
const PROJECT: &str = "[[command]]\nname = \"attest\"\nlevel = \"SafeWrite\"\nbare = true\n";

struct World {
    _base: tempfile::TempDir,
    home: PathBuf,
    project: PathBuf,
    sub: PathBuf,
    outside: PathBuf,
}

fn world() -> World {
    let base = hooks::canonical_tempdir();
    world_in(base)
}

fn plain_world() -> World {
    let base = tempfile::tempdir_in("/Library/Caches").or_else(|_| tempfile::tempdir()).expect("tempdir");
    world_in(base)
}

fn world_in(base: tempfile::TempDir) -> World {
    let home = base.path().join("home");
    let project = home.join("projects/proj");
    let sub = project.join("sub");
    let outside = home.join("elsewhere");
    fs::create_dir_all(&sub).expect("project subdir");
    fs::create_dir_all(&outside).expect("outside dir");
    World { _base: base, home, project, sub, outside }
}

fn write_project(dir: &Path, body: &str) {
    fs::write(dir.join(".safe-chains.toml"), body).expect("project file");
}

fn pin(home: &Path, dir: &Path, body: &str) {
    let cfg = home.join(".config");
    fs::create_dir_all(&cfg).expect("config dir");
    let canon = fs::canonicalize(dir).expect("canonical pin path");
    let hash = sha256(body.as_bytes());
    let text = format!("[[trusted]]\npath = \"{}\"\nsha256 = \"{hash}\"\n", canon.display());
    fs::write(cfg.join("safe-chains.toml"), text).expect("user config");
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn envelope(paths: Option<&[&str]>, cwd: &str, arg_cwd: Option<&str>) -> String {
    let mut env = serde_json::json!({
        "conversationId": CONVERSATION,
        "transcriptPath": "/w/.gemini/antigravity-cli/transcript.jsonl",
        "artifactDirectoryPath": "/w/.gemini/antigravity-cli/artifacts",
        "modelName": "auto",
        "lastUserInput": "Check status",
        "hookEventName": "PreToolUse",
        "cwd": cwd,
        "toolCall": {
            "id": "toolu_01",
            "name": "run_command",
            "args": { "CommandLine": "attest" }
        },
        "stepIdx": 1
    });
    if let Some(paths) = paths {
        env["workspacePaths"] = serde_json::json!(paths);
    }
    if let Some(arg) = arg_cwd {
        env["toolCall"]["args"]["Cwd"] = serde_json::json!(arg);
    }
    env.to_string()
}

fn judged(dir: &Path, home: &Path, args: &[&str], payload: &str) -> String {
    let (stdout, stderr, code) = hooks::run_hook_in(args, payload, Some(dir), Some(home));
    assert_eq!(code, 0, "stderr: {stderr}\nstdout: {stdout}");
    serde_json::from_str::<serde_json::Value>(stdout.trim())
        .unwrap_or_else(|err| panic!("stdout is not JSON ({err}): {stdout}\nstderr: {stderr}"))
        .get("decision")
        .and_then(|d| d.as_str())
        .unwrap_or("")
        .to_string()
}

fn decide(dir: &Path, home: &Path, payload: &str) -> String {
    judged(dir, home, &["--log-everything", "hook", "antigravity"], payload)
}

fn decision_reason(dir: &Path, home: &Path, payload: &str) -> (String, String) {
    let (stdout, stderr, code) = hooks::run_hook_in(&["hook", "antigravity"], payload, Some(dir), Some(home));
    assert_eq!(code, 0, "stderr: {stderr}\nstdout: {stdout}");
    let value: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|err| panic!("stdout is not JSON ({err}): {stdout}"));
    let decision = value.get("decision").and_then(|item| item.as_str()).unwrap_or("").to_string();
    let reason = value.get("reason").and_then(|item| item.as_str()).unwrap_or("").to_string();
    (decision, reason)
}

fn command_payload(command: &str, cwd: &str, paths: &[&str]) -> serde_json::Value {
    serde_json::json!({
        "conversationId": CONVERSATION,
        "workspacePaths": paths,
        "hookEventName": "PreToolUse",
        "cwd": cwd,
        "toolCall": { "name": "run_command", "args": { "CommandLine": command } }
    })
}

fn with_field(command: &str, cwd: &str, paths: &[&str], field: &str, value: Option<&serde_json::Value>) -> String {
    let mut env = command_payload(command, cwd, paths);
    match value {
        Some(value) => env[field] = value.clone(),
        None => {
            env.as_object_mut().expect("envelope object").remove(field);
        }
    }
    env.to_string()
}

fn wrong_types(tempting: &str) -> [serde_json::Value; 4] {
    [
        serde_json::json!(1),
        serde_json::json!({ "value": tempting }),
        serde_json::json!([1, { "value": tempting }, true]),
        serde_json::json!(true),
    ]
}

const OPTIONAL_FIELDS: [&str; 3] = ["conversationId", "cwd", "workspacePaths"];

fn logged_session(home: &Path) -> Option<String> {
    let path = home.join(".local/state/safe-chains/log.jsonl");
    let text = fs::read_to_string(&path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
    text.lines().rev().find_map(|line| {
        let entry: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|err| panic!("log line: {err}: {line}"));
        entry.get("session_id").and_then(|value| value.as_str()).map(str::to_string)
    })
}

#[test]
fn project_file_is_found_from_the_workspace_root_not_the_process_directory() {
    let world = world();
    write_project(&world.project, PROJECT);
    pin(&world.home, &world.project, PROJECT);
    write_project(&world.sub, PROJECT);
    write_project(&world.outside, PROJECT);
    let project = world.project.to_str().unwrap();
    let sub = world.sub.to_str().unwrap();
    let payload = envelope(Some(&[project]), sub, Some(sub));
    let decision = decide(&world.outside, &world.home, &payload);
    assert_eq!(decision, "auto_approve", "a pinned project file is visible from workspacePaths, not the process directory");
    assert_eq!(logged_session(&world.home).as_deref(), Some(CONVERSATION));
}

#[test]
fn an_unpinned_file_under_the_workspace_root_grants_nothing() {
    let world = world();
    write_project(&world.project, PROJECT);
    pin(&world.home, &world.project, PROJECT);
    let parent = world.project.parent().unwrap();
    write_project(parent, PROJECT);
    let parent_s = parent.to_str().unwrap();
    let project = world.project.to_str().unwrap();
    let payload = envelope(Some(&[parent_s]), project, Some(project));
    let decision = decide(&world.project, &world.home, &payload);
    assert_eq!(decision, "force_ask", "an unpinned file at the workspace root approved attest");
    assert_eq!(logged_session(&world.home).as_deref(), Some(CONVERSATION));
}

#[test]
fn an_altered_file_under_the_pinned_root_grants_nothing() {
    let world = world();
    write_project(&world.project, PROJECT);
    pin(&world.home, &world.project, PROJECT);
    let altered = format!("{PROJECT}# altered\n");
    write_project(&world.project, &altered);
    let project = world.project.to_str().unwrap();
    let payload = envelope(Some(&[project]), project, Some(project));
    let decision = decide(&world.outside, &world.home, &payload);
    assert_eq!(decision, "force_ask", "a hash mismatch at the workspace root approved attest");
}

#[test]
fn a_missing_relative_or_unreadable_root_finds_no_project_file() {
    let world = world();
    write_project(&world.project, PROJECT);
    pin(&world.home, &world.project, PROJECT);
    let project = world.project.to_str().unwrap().to_string();
    let missing = world.project.join("missing");
    let missing_s = missing.to_str().unwrap().to_string();
    let mut roots: Vec<Option<Vec<String>>> = vec![
        None,
        Some(vec![]),
        Some(vec![String::new()]),
        Some(vec![".".into()]),
        Some(vec!["project".into()]),
        Some(vec!["../project".into()]),
        Some(vec![missing_s]),
    ];

    let locked = world.project.join("locked");
    fs::create_dir(&locked).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&locked).unwrap().permissions();
        perms.set_mode(0o000);
        fs::set_permissions(&locked, perms).unwrap();
    }
    let unreadable = fs::read_dir(&locked).is_err();
    if unreadable {
        roots.push(Some(vec![locked.to_str().unwrap().to_string()]));
    }

    for root in &roots {
        let paths = root.as_ref().map(|items| items.iter().map(String::as_str).collect::<Vec<_>>());
        let payload = envelope(paths.as_deref(), &project, Some(&project));
        let decision = decide(&world.project, &world.home, &payload);
        assert_eq!(decision, "force_ask", "root {root:?} used the process directory's pinned file");
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&locked).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&locked, perms).unwrap();
    }
}

const DENY_LS: &str = "[[command]]\nname = \"ls\"\ndeny = true\n";

/// `deny = true` on `ls` replaces the built-in allow. A usable first root applies that deny.
/// A named root that cannot be used asks because the envelope could not be read, so the deny is
/// not skipped. No named root, and a file that lives only on a later root, leave `ls` approved.
#[test]
fn a_pinned_deny_applies_from_a_usable_first_root_and_an_unusable_one_asks() {
    let world = world();
    write_project(&world.project, DENY_LS);
    pin(&world.home, &world.project, DENY_LS);
    let project = world.project.to_str().unwrap().to_string();
    let outside = world.outside.to_str().unwrap().to_string();

    let usable = command_payload("ls", &project, &[&project]).to_string();
    let (decision, reason) = decision_reason(&world.outside, &world.home, &usable);
    assert_eq!(decision, "force_ask", "a pinned deny in the first workspace folder did not ask");
    assert!(!reason.is_empty(), "a pinned deny asked with an empty reason");
    assert_ne!(reason, UNREADABLE_REASON, "a usable root was treated as unreadable: {reason}");

    let mut absent = command_payload("ls", &project, &[&project]);
    absent.as_object_mut().unwrap().remove("workspacePaths");
    assert_eq!(
        decide(&world.project, &world.home, &absent.to_string()),
        "auto_approve",
        "absent workspacePaths read the process directory"
    );

    let empty = command_payload("ls", &project, &[]).to_string();
    assert_eq!(decide(&world.project, &world.home, &empty), "auto_approve", "an empty workspacePaths read the process directory");

    let second = command_payload("ls", &outside, &[&outside, &project]).to_string();
    assert_eq!(decide(&world.outside, &world.home, &second), "auto_approve", "the file in the second workspace folder applied");

    let missing = world.project.join("missing");
    let note = world.project.join("note");
    fs::write(&note, b"x").unwrap();
    let locked = world.project.join("locked-deny");
    fs::create_dir(&locked).unwrap();
    let _restore = ModeRestore(&locked);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&locked).unwrap().permissions();
        perms.set_mode(0o000);
        fs::set_permissions(&locked, perms).unwrap();
    }
    let mut named =
        vec![String::new(), ".".into(), "project".into(), missing.to_str().unwrap().to_string(), note.to_str().unwrap().to_string()];
    if fs::read_dir(&locked).is_err() {
        named.push(locked.to_str().unwrap().to_string());
    }
    for root in &named {
        let payload = command_payload("ls", &project, &[root]).to_string();
        let (decision, reason) = decision_reason(&world.project, &world.home, &payload);
        assert_eq!(decision, "force_ask", "{root} approved ls");
        assert_eq!(reason, UNREADABLE_REASON, "{root}: {reason}");
    }
    let relative = command_payload("ls", &project, &["project"]).to_string();
    let (stdout, stderr, code) =
        hooks::run_hook_in(&["hook", "antigravity", "--deny-unapproved"], &relative, Some(&world.project), Some(&world.home));
    assert_eq!(code, 0, "{stderr} {stdout}");
    let value: serde_json::Value = serde_json::from_str(stdout.trim()).expect("json");
    assert_eq!(value["decision"], "deny", "{stdout}");
    assert_eq!(value["reason"], UNREADABLE_REASON, "{stdout}");
}

struct ModeRestore<'a>(&'a Path);

impl Drop for ModeRestore<'_> {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(meta) = fs::metadata(self.0) {
                let mut perms = meta.permissions();
                perms.set_mode(0o755);
                let _ = fs::set_permissions(self.0, perms);
            }
        }
    }
}

#[test]
fn an_omitted_optional_field_still_judges_the_command() {
    let world = world();
    let project = world.project.to_str().unwrap();
    let paths = [project];
    for field in OPTIONAL_FIELDS {
        let absent_ok = decide(&world.project, &world.home, &with_field("ls", project, &paths, field, None));
        let absent_no = decide(&world.project, &world.home, &with_field("frobnicate --wizz", project, &paths, field, None));
        assert_eq!(absent_ok, "auto_approve", "omitted {field} did not approve ls");
        assert_eq!(absent_no, "force_ask", "omitted {field} did not ask on an unknown command");
    }
    let mut env = command_payload("ls", project, &paths);
    env["conversationId"] = serde_json::json!("scratchpad");
    let decision = decide(&world.project, &world.home, &env.to_string());
    assert_eq!(decision, "auto_approve", "a string that is not a uuid still leaves ls approved");
}

#[test]
fn a_wrong_typed_cwd_is_not_more_trusted_than_a_missing_one() {
    let world = world();
    let project = world.project.to_str().unwrap();
    let paths = [project];
    let real = decide(&world.project, &world.home, &command_payload("rm -rf sub", project, &paths).to_string());
    let missing = decide(&world.project, &world.home, &with_field("rm -rf sub", project, &paths, "cwd", None));
    assert_eq!(real, "auto_approve", "a deletion in the real workspace was not approved");
    assert_eq!(missing, "force_ask", "a deletion with no cwd was approved");
    for value in wrong_types(project) {
        let got = decide(&world.project, &world.home, &with_field("rm -rf sub", project, &paths, "cwd", Some(&value)));
        assert_eq!(got, missing, "cwd = {value} was more trusted than a missing cwd");
        assert_ne!(got, real, "cwd = {value} was read as the real workspace");
    }
}

#[test]
fn a_canonical_uuid_approves_its_scratchpad_and_other_ids_grant_nothing() {
    let world = world();
    let project = world.project.to_str().unwrap();
    let paths = [project];
    let script = |id: &str| format!("bash /tmp/{id}/x.sh");
    let run = |id: &str, command: &str| {
        let mut env = command_payload(command, project, &paths);
        env["conversationId"] = serde_json::json!(id);
        decide(&world.project, &world.home, &env.to_string())
    };
    assert_eq!(run(CONVERSATION, &script(CONVERSATION)), "auto_approve", "code under /tmp/<uuid>/ was not approved");
    for id in [
        "abc", "scratchpad", "foo/bar", "notes.txt",
        // 36-character hex strings with one separator at index 8, 13, 18, or 23 replaced by a hex digit.
        "ec33ebf900cba-4100-8142-c61503f6c587", "ec33ebf9-0cba04100-8142-c61503f6c587", "ec33ebf9-0cba-410008142-c61503f6c587",
        "ec33ebf9-0cba-4100-81420c61503f6c587",
    ] {
        assert_eq!(id.len() != 36 || id.contains('/'), !id.starts_with("ec33ebf9"), "{id} length sanity");
        assert_eq!(run(id, &script(CONVERSATION)), "force_ask", "{id} granted the uuid scratchpad");
        let own = if id.contains('/') { "bash /tmp/foo/bar/x.sh".to_string() } else { script(id) };
        assert_eq!(run(id, &own), "force_ask", "{id} granted its own folder");
    }
}

#[test]
fn a_pinned_file_in_a_parent_of_the_workspace_root_is_found_and_later_paths_are_ignored() {
    let world = world();
    write_project(&world.project, PROJECT);
    pin(&world.home, &world.project, PROJECT);
    let project = world.project.to_str().unwrap();
    let sub = world.sub.to_str().unwrap();
    let elsewhere = world.outside.to_str().unwrap();

    let parent = decide(&world.outside, &world.home, &envelope(Some(&[sub]), sub, None));
    assert_eq!(parent, "auto_approve", "a pinned file in a parent of workspacePaths[0] was not found");

    let kept = decide(&world.outside, &world.home, &envelope(Some(&[sub, elsewhere]), sub, None));
    assert_eq!(kept, "auto_approve", "workspacePaths[1] changed a file found from the first path");

    let ignored = decide(&world.outside, &world.home, &envelope(Some(&[elsewhere, project]), elsewhere, None));
    assert_eq!(ignored, "force_ask", "workspacePaths[1] was searched");
}

/// One field the hook reads, and the JSON values that are the wrong type for it.
#[derive(Clone, Copy, Debug)]
enum Place {
    ToolCall,
    Name,
    Args,
    CommandLine,
    ArgCwd,
    Cwd,
    WorkspacePaths,
    ConversationId,
}

struct Probe {
    field: EnvelopeField,
    /// Command left when this field's check is removed. Empty when that check owns the shell line.
    kept: String,
    label: String,
    payload: String,
}

fn string_wrongs() -> Vec<serde_json::Value> {
    vec![
        json_number(),
        serde_json::json!(true),
        serde_json::json!(null),
        serde_json::json!({"v": true}),
        serde_json::json!([1]),
        serde_json::json!(["/w", 1]),
    ]
}

fn object_wrongs() -> Vec<serde_json::Value> {
    vec![
        json_number(),
        serde_json::json!(true),
        serde_json::json!(null),
        serde_json::json!("/w"),
        serde_json::json!([1]),
        serde_json::json!(["/w", 1]),
    ]
}

fn path_wrongs() -> Vec<serde_json::Value> {
    vec![
        json_number(),
        serde_json::json!(true),
        serde_json::json!(null),
        serde_json::json!({"v": true}),
        serde_json::json!("/w"),
        serde_json::json!([1]),
        serde_json::json!(["/w", 1]),
    ]
}

fn json_number() -> serde_json::Value {
    serde_json::json!(1)
}

fn field_of(place: Place) -> EnvelopeField {
    match place {
        Place::ToolCall => EnvelopeField::ToolCall,
        Place::Name => EnvelopeField::Name,
        Place::Args => EnvelopeField::Args,
        Place::CommandLine => EnvelopeField::CommandLine,
        Place::ArgCwd => EnvelopeField::ArgCwd,
        Place::Cwd => EnvelopeField::Cwd,
        Place::WorkspacePaths => EnvelopeField::WorkspacePaths,
        Place::ConversationId => EnvelopeField::ConversationId,
    }
}

fn plant(env: &mut serde_json::Value, place: Place, value: &serde_json::Value) {
    match place {
        Place::ToolCall => env["toolCall"] = value.clone(),
        Place::Name => env["toolCall"]["name"] = value.clone(),
        Place::Args => env["toolCall"]["args"] = value.clone(),
        Place::CommandLine => env["toolCall"]["args"]["CommandLine"] = value.clone(),
        Place::ArgCwd => env["toolCall"]["args"]["Cwd"] = value.clone(),
        Place::Cwd => env["cwd"] = value.clone(),
        Place::WorkspacePaths => env["workspacePaths"] = value.clone(),
        Place::ConversationId => env["conversationId"] = value.clone(),
    }
}

fn shell_env(command: &str, cwd: &str, project: &str) -> serde_json::Value {
    serde_json::json!({
        "conversationId": CONVERSATION,
        "cwd": cwd,
        "workspacePaths": [project],
        "toolCall": { "name": "run_command", "args": { "CommandLine": command } }
    })
}

fn push_place(rows: &mut Vec<Probe>, project: &str, outside: &str, place: Place, values: &[serde_json::Value]) {
    let commands = [("ls", project), ("frobnicate --wizz", project), ("touch sub/x", outside)];
    for (command, cwd) in commands {
        for value in values {
            let mut env = shell_env(command, cwd, project);
            plant(&mut env, place, value);
            let kept = match place {
                Place::ToolCall | Place::Args | Place::CommandLine => String::new(),
                _ => command.to_string(),
            };
            rows.push(Probe { field: field_of(place), kept, label: format!("{place:?} {value} :: {command}"), payload: env.to_string() });
        }
    }
}

fn malformed_rows(project: &str, outside: &str) -> Vec<Probe> {
    let mut rows = Vec::new();
    push_place(&mut rows, project, outside, Place::Name, &string_wrongs());
    push_place(&mut rows, project, outside, Place::CommandLine, &string_wrongs());
    push_place(&mut rows, project, outside, Place::ArgCwd, &string_wrongs());
    push_place(&mut rows, project, outside, Place::Cwd, &string_wrongs());
    push_place(&mut rows, project, outside, Place::ConversationId, &string_wrongs());
    push_place(&mut rows, project, outside, Place::ToolCall, &object_wrongs());
    push_place(&mut rows, project, outside, Place::Args, &object_wrongs());
    push_place(&mut rows, project, outside, Place::WorkspacePaths, &path_wrongs());
    rows
}

fn expect_unreadable(dir: &Path, home: &Path, deny: bool, label: &str, payload: &str) {
    let args: &[&str] = if deny { &["hook", "antigravity", "--deny-unapproved"] } else { &["hook", "antigravity"] };
    let (stdout, stderr, code) = hooks::run_hook_in(args, payload, Some(dir), Some(home));
    assert_eq!(code, 0, "{label} stderr: {stderr}\nstdout: {stdout}");
    let value: serde_json::Value =
        serde_json::from_str(stdout.trim()).unwrap_or_else(|err| panic!("{label} stdout is not JSON ({err}): {stdout}\nstderr: {stderr}"));
    let decision = value.get("decision").and_then(|item| item.as_str()).unwrap_or("");
    let reason = value.get("reason").and_then(|item| item.as_str()).unwrap_or("");
    let expect = if deny { "deny" } else { "force_ask" };
    assert_eq!(decision, expect, "{label}: {stdout}");
    assert_eq!(reason, UNREADABLE_REASON, "{label}: {stdout}");
    assert_ne!(decision, "auto_approve", "{label}");
}

/// A JSON `null` is a present value of the wrong type, not an omitted key. Treating it as absent
/// is how a dropped `workspacePaths` made the declared cwd the project root, and how a dropped
/// `args.Cwd` made the hook say nothing. Null is one of the wrong types below.
///
/// 49 field/type pairs, 3 commands, and both modes: 294 runs of the built binary. The reason is
/// part of the assertion, so an unknown command that still asks for a different reason fails.
#[test]
fn every_wrong_typed_field_is_unreadable_for_every_command_and_mode() {
    let world = world();
    let project = world.project.to_str().expect("utf8");
    let outside = world.outside.to_str().expect("utf8");
    let rows = malformed_rows(project, outside);
    assert_eq!(rows.len(), 49 * 3, "one row per field, wrong JSON type, and command");
    for row in &rows {
        expect_unreadable(&world.project, &world.home, false, &row.label, &row.payload);
        expect_unreadable(&world.project, &world.home, true, &row.label, &row.payload);
    }
}

fn assert_check_is_load_bearing(field: EnvelopeField, raw: &str, command_left: &str) {
    assert!(matches!(judge_envelope(raw), EnvelopeJudgment::Unreadable), "{field:?} {raw}");
    match judge_envelope_checking(raw, FieldChecks::ALL.without(field)) {
        EnvelopeJudgment::Ready(ready) => assert_eq!(ready.command, command_left, "{field:?}"),
        other => panic!("{field:?} weakened to {other:?}"),
    }
}

/// Each `1` row of the table is unreadable only while its own check is on. Removing that check
/// leaves a ready envelope, so the table's reason assertion would fail.
#[test]
fn the_table_fails_when_one_field_check_is_removed() {
    let rows = malformed_rows("/w", "/outside");
    let places = [
        Place::ToolCall,
        Place::Name,
        Place::Args,
        Place::CommandLine,
        Place::ArgCwd,
        Place::Cwd,
        Place::WorkspacePaths,
        Place::ConversationId,
    ];
    for place in places {
        let label = format!("{place:?} 1 :: ls");
        let row = rows.iter().find(|row| row.label == label).unwrap_or_else(|| panic!("table missing {label}"));
        assert_check_is_load_bearing(row.field, &row.payload, &row.kept);
    }
    assert_missing_keys_stay_with_their_check();
}

fn assert_missing_keys_stay_with_their_check() {
    let mut missing_call = shell_env("ls", "/w", "/w");
    missing_call.as_object_mut().expect("object").remove("toolCall");
    assert_check_is_load_bearing(EnvelopeField::ToolCall, &missing_call.to_string(), "");

    let mut missing_name = shell_env("ls", "/w", "/w");
    missing_name["toolCall"].as_object_mut().expect("call").remove("name");
    assert_check_is_load_bearing(EnvelopeField::Name, &missing_name.to_string(), "ls");

    let mut missing_line = shell_env("ls", "/w", "/w");
    missing_line["toolCall"]["args"].as_object_mut().expect("args").remove("CommandLine");
    assert_check_is_load_bearing(EnvelopeField::CommandLine, &missing_line.to_string(), "");

    let mut missing_args = shell_env("ls", "/w", "/w");
    missing_args["toolCall"].as_object_mut().expect("call").remove("args");
    let raw = missing_args.to_string();
    assert_check_is_load_bearing(EnvelopeField::CommandLine, &raw, "");
    let weakened = judge_envelope_checking(&raw, FieldChecks::ALL.without(EnvelopeField::Args));
    assert!(matches!(weakened, EnvelopeJudgment::Unreadable), "absent args stays unreadable without the args check: {weakened:?}");
}

fn slot_payload(world: &World, slot: usize, value: &serde_json::Value) -> String {
    let places = [
        Place::ToolCall,
        Place::Name,
        Place::Args,
        Place::CommandLine,
        Place::ArgCwd,
        Place::Cwd,
        Place::WorkspacePaths,
        Place::ConversationId,
    ];
    let project = world.project.to_str().expect("utf8");
    let mut env = shell_env("ls", project, project);
    plant(&mut env, places[slot], value);
    env.to_string()
}

fn assert_output_follows_the_judgment(world: &World, payload: &str, deny: bool) {
    let args: &[&str] = if deny { &["hook", "antigravity", "--deny-unapproved"] } else { &["hook", "antigravity"] };
    let (stdout, stderr, code) = hooks::run_hook_in(args, payload, Some(&world.project), Some(&world.home));
    assert_eq!(code, 0, "stderr: {stderr}\nstdout: {stdout}\npayload: {payload}");
    let judgment = judge_envelope(payload);
    let trimmed = stdout.trim();
    let parsed: Option<serde_json::Value> = serde_json::from_str(trimmed).ok();
    let decision = parsed.as_ref().and_then(|value| value.get("decision")).and_then(|item| item.as_str());
    if decision == Some("auto_approve") {
        match &judgment {
            EnvelopeJudgment::Ready(ready) => assert!(!ready.command.trim().is_empty(), "{payload}"),
            other => panic!("approved an envelope that is not well typed: {other:?} {payload}"),
        }
    }
    if matches!(judgment, EnvelopeJudgment::Silent) {
        assert!(trimmed.is_empty(), "silent emitted {stdout}");
    }
    if trimmed.is_empty() {
        let allowed = match &judgment {
            EnvelopeJudgment::Silent => true,
            EnvelopeJudgment::Ready(ready) => ready.command.trim().is_empty(),
            EnvelopeJudgment::Unreadable => false,
        };
        assert!(allowed, "empty stdout for {judgment:?} payload {payload}");
    }
    if matches!(judgment, EnvelopeJudgment::Unreadable) {
        let expect = if deny { "deny" } else { "force_ask" };
        assert_eq!(decision, Some(expect), "{stdout} {payload}");
        let reason = parsed.as_ref().and_then(|value| value.get("reason")).and_then(|item| item.as_str());
        assert_eq!(reason, Some(UNREADABLE_REASON), "{stdout}");
    }
}

#[test]
fn every_json_shape_in_one_field_follows_the_judgment() {
    let world = world();
    let shapes = [
        serde_json::json!(1),
        serde_json::json!(true),
        serde_json::json!(null),
        serde_json::json!({"v": true}),
        serde_json::json!([1]),
        serde_json::json!(["/w", 1]),
        serde_json::json!("ls"),
    ];
    for slot in 0..8 {
        for shape in &shapes {
            let payload = slot_payload(&world, slot, shape);
            assert_output_follows_the_judgment(&world, &payload, false);
            assert_output_follows_the_judgment(&world, &payload, true);
        }
    }
}

fn random_json() -> impl proptest::strategy::Strategy<Value = serde_json::Value> {
    use proptest::prelude::{Just, Strategy};
    proptest::prop_oneof![
        Just(serde_json::json!(null)),
        Just(serde_json::json!(true)),
        Just(serde_json::json!(1)),
        Just(serde_json::json!("ls")),
        Just(serde_json::json!("")),
        Just(serde_json::json!("   ")),
        Just(serde_json::json!("edit_file")),
        Just(serde_json::json!([1])),
        Just(serde_json::json!(["/w", 1])),
        Just(serde_json::json!({"v": 1})),
        proptest::string::string_regex("[A-Za-z0-9./_-]{0,12}")
            .expect("regex")
            .prop_map(|text| serde_json::json!(text)),
    ]
}

proptest::proptest! {
    #![proptest_config(proptest::test_runner::Config::with_cases(16))]
    #[test]
    fn a_random_value_in_one_field_never_auto_approves_an_unreadable_envelope(value in random_json(), slot in 0usize..8) {
        let world = world();
        let payload = slot_payload(&world, slot, &value);
        assert_output_follows_the_judgment(&world, &payload, false);
        assert_output_follows_the_judgment(&world, &payload, true);
    }
}

/// Release 0.246.2 writes nothing and exits 0: the empty string is not JSON, and a parse failure
/// says nothing. Whitespace-only input is the same.
#[test]
fn empty_input_stays_silent_on_the_binary() {
    let world = world();
    for input in ["", " ", "\n", "\t\n "] {
        for deny in [false, true] {
            let args: &[&str] = if deny { &["hook", "antigravity", "--deny-unapproved"] } else { &["hook", "antigravity"] };
            let (stdout, stderr, code) = hooks::run_hook_in(args, input, Some(&world.project), Some(&world.home));
            assert_eq!(code, 0, "{input:?} stderr: {stderr}");
            assert!(stdout.is_empty(), "{input:?} emitted {stdout:?}");
        }
    }
}

#[test]
fn non_empty_garbage_asks_or_denies() {
    let world = world();
    for input in ["{", "null", "[]", "\"ls\""] {
        expect_unreadable(&world.project, &world.home, false, input, input);
        expect_unreadable(&world.project, &world.home, true, input, input);
    }
}

fn run_bytes(args: &[&str], bytes: &[u8], dir: &Path, home: &Path) -> (String, String, i32) {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new(hooks::binary())
        .args(args)
        .current_dir(dir)
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn safe-chains");
    child.stdin.as_mut().expect("stdin").write_all(bytes).expect("write stdin");
    let out = child.wait_with_output().expect("wait");
    (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned(), out.status.code().unwrap_or(-1))
}

fn assert_unreadable_output(stdout: &str, stderr: &str, code: i32, deny: bool) {
    assert_eq!(code, 0, "{stderr} {stdout}");
    let value: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|err| panic!("{err}: {stdout}"));
    let expect = if deny { "deny" } else { "force_ask" };
    assert_eq!(value["decision"], expect, "{stdout}");
    assert_eq!(value["reason"], UNREADABLE_REASON, "{stdout}");
}

#[test]
fn non_utf8_bytes_ask_or_deny() {
    let world = world();
    let bytes = [0xff, 0xfe];
    for deny in [false, true] {
        let args: &[&str] = if deny { &["hook", "antigravity", "--deny-unapproved"] } else { &["hook", "antigravity"] };
        let (stdout, stderr, code) = run_bytes(args, &bytes, &world.project, &world.home);
        assert_unreadable_output(&stdout, &stderr, code, deny);
    }
}

#[test]
fn a_failed_stdin_read_asks_or_denies() {
    let world = world();
    for deny in [false, true] {
        let args: &[&str] = if deny { &["hook", "antigravity", "--deny-unapproved"] } else { &["hook", "antigravity"] };
        let file = fs::File::open(&world.project).expect("a directory opens");
        let out = std::process::Command::new(hooks::binary())
            .args(args)
            .current_dir(&world.project)
            .env("HOME", &world.home)
            .env_remove("XDG_CONFIG_HOME")
            .stdin(file)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .output()
            .expect("spawn safe-chains");
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_unreadable_output(&stdout, &stderr, out.status.code().unwrap_or(-1), deny);
    }
}

fn quoted_path(path: &str) -> String {
    serde_json::to_string(path).expect("path")
}

fn duplicate_command_lines(project: &str, first: &str, second: &str) -> String {
    let path = quoted_path(project);
    format!(
        r#"{{"conversationId":"{CONVERSATION}","cwd":{path},"workspacePaths":[{path}],"toolCall":{{"name":"run_command","args":{{"CommandLine":"{first}","CommandLine":"{second}"}}}}}}"#
    )
}

fn duplicate_roots(project: &str, first: &str, second: &str) -> String {
    let path = quoted_path(project);
    format!(
        r#"{{"conversationId":"{CONVERSATION}","cwd":{path},"workspacePaths":{first},"workspacePaths":{second},"toolCall":{{"name":"run_command","args":{{"CommandLine":"ls"}}}}}}"#
    )
}

fn duplicate_ids(project: &str, first: &str, second: &str) -> String {
    let path = quoted_path(project);
    let script = serde_json::to_string(&format!("bash /tmp/{CONVERSATION}/x.sh")).expect("script");
    format!(
        r#"{{"conversationId":{first},"conversationId":{second},"cwd":{path},"workspacePaths":[{path}],"toolCall":{{"name":"run_command","args":{{"CommandLine":{script}}}}}}}"#
    )
}

fn duplicate_calls(project: &str, first: &str, second: &str) -> String {
    let path = quoted_path(project);
    format!(
        r#"{{"cwd":{path},"workspacePaths":[{path}],"toolCall":{{"name":"{first}","args":{{"CommandLine":"ls"}}}},"toolCall":{{"name":"{second}","args":{{"CommandLine":"ls"}}}}}}"#
    )
}

fn duplicate_model_name(project: &str) -> String {
    let path = quoted_path(project);
    format!(
        r#"{{"modelName":"a","modelName":"b","conversationId":"{CONVERSATION}","cwd":{path},"workspacePaths":[{path}],"toolCall":{{"name":"run_command","args":{{"CommandLine":"ls"}}}}}}"#
    )
}

/// serde_json keeps the last copy of a repeated key. A key this hook reads is malformed on the
/// second copy, so neither copy can approve the command.
#[test]
fn a_repeated_key_cannot_approve_from_either_copy() {
    let world = world();
    let project = world.project.to_str().expect("utf8");
    let collapsed: serde_json::Value = serde_json::from_str(r#"{"CommandLine":"frobnicate --wizz","CommandLine":"ls"}"#).expect("json");
    assert_eq!(collapsed["CommandLine"], "ls", "serde_json keeps the last copy");
    for payload in
        [duplicate_command_lines(project, "ls", "frobnicate --wizz"), duplicate_command_lines(project, "frobnicate --wizz", "ls")]
    {
        expect_unreadable(&world.project, &world.home, false, "command", &payload);
        expect_unreadable(&world.project, &world.home, true, "command", &payload);
    }
    let list = serde_json::json!([project]).to_string();
    for payload in [duplicate_roots(project, &list, "1"), duplicate_roots(project, "1", &list)] {
        expect_unreadable(&world.project, &world.home, false, "roots", &payload);
        expect_unreadable(&world.project, &world.home, true, "roots", &payload);
    }
    let id = serde_json::to_string(CONVERSATION).expect("id");
    for payload in [duplicate_ids(project, &id, "1"), duplicate_ids(project, "1", &id)] {
        expect_unreadable(&world.project, &world.home, false, "id", &payload);
        expect_unreadable(&world.project, &world.home, true, "id", &payload);
    }
    for payload in [duplicate_calls(project, "edit_file", "run_command"), duplicate_calls(project, "run_command", "edit_file")] {
        expect_unreadable(&world.project, &world.home, false, "toolCall", &payload);
    }
    let approved = decide(&world.project, &world.home, &duplicate_model_name(project));
    assert_eq!(approved, "auto_approve", "an unread duplicate key made ls unreadable");
}

struct ReleaseCase {
    label: &'static str,
    payload: String,
    dir: PathBuf,
}

fn release_case(label: &'static str, payload: serde_json::Value, dir: &Path) -> ReleaseCase {
    ReleaseCase { label, payload: payload.to_string(), dir: dir.to_path_buf() }
}

fn release_cases(world: &World, project: &str, outside: &str, other: &str, home: &str, hook_dir: &Path) -> Vec<ReleaseCase> {
    let paths = [project];
    let ls = command_payload("ls", project, &paths);
    let mut missing_cwd = ls.clone();
    missing_cwd.as_object_mut().expect("object").remove("cwd");
    let mut missing_root = ls.clone();
    missing_root.as_object_mut().expect("object").remove("workspacePaths");
    let mut missing_id = ls.clone();
    missing_id.as_object_mut().expect("object").remove("conversationId");
    let mut short_id = ls.clone();
    short_id["conversationId"] = serde_json::json!("scratchpad");
    let mut short_script = command_payload("bash /tmp/scratchpad/x.sh", project, &paths);
    short_script["conversationId"] = serde_json::json!("scratchpad");
    let uuid_script = command_payload(&format!("bash /tmp/{CONVERSATION}/x.sh"), project, &paths);
    let mut overridden = command_payload("touch sub/x", project, &paths);
    overridden["toolCall"]["args"]["Cwd"] = serde_json::json!(outside);
    let mut foreign = command_payload("ls", project, &paths);
    foreign["toolCall"]["name"] = serde_json::json!("edit_file");
    vec![
        release_case("ls in the workspace", ls, &world.project),
        release_case("unknown command", command_payload("frobnicate --wizz", project, &paths), &world.project),
        release_case("touch outside the workspace", command_payload("touch sub/x", outside, &paths), &world.outside),
        release_case("rm inside the workspace", command_payload("rm -rf sub", project, &paths), &world.project),
        release_case("missing cwd", missing_cwd, &world.project),
        release_case("missing workspacePaths", missing_root, &world.project),
        release_case("missing conversationId", missing_id, &world.project),
        release_case("non-uuid id with ls", short_id, &world.project),
        release_case("non-uuid id with its temp script", short_script, &world.project),
        release_case("uuid scratchpad script", uuid_script, &world.project),
        release_case("args.Cwd outside", overridden, &world.project),
        release_case("foreign tool", foreign, &world.project),
        release_case("blank command", command_payload("", project, &paths), &world.project),
        release_case("pinned project file", command_payload("attest", project, &paths), &world.outside),
        release_case("pinned deny with no workspacePaths", without_workspace("ls", hook_dir), hook_dir),
        release_case("pinned deny with empty workspacePaths", command_payload("ls", hook_s(hook_dir), &[]), hook_dir),
        release_case("pinned deny with workspacePaths elsewhere", command_payload("ls", hook_s(hook_dir), &[outside]), hook_dir),
        release_case("home workspace rm in another project", command_payload("rm -rf sub", other, &[home]), &world.outside),
        release_case("home workspace bash in another project", command_payload("bash x.sh", other, &[home]), &world.outside),
        release_case("filesystem root workspace rm in another project", command_payload("rm -rf sub", other, &["/"]), &world.outside),
    ]
}

fn hook_s(dir: &Path) -> &str {
    dir.to_str().expect("utf8")
}

fn without_workspace(command: &str, cwd: &Path) -> serde_json::Value {
    let mut env = command_payload(command, hook_s(cwd), &[]);
    env.as_object_mut().expect("object").remove("workspacePaths");
    env
}

fn decision_text(stdout: &str) -> String {
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return "silent".to_string();
    }
    serde_json::from_str::<serde_json::Value>(trimmed)
        .ok()
        .and_then(|value| value.get("decision").and_then(|item| item.as_str()).map(str::to_string))
        .unwrap_or_else(|| trimmed.to_string())
}

fn recorded_release(label: &str) -> &'static str {
    for line in include_str!("fixtures/agy/0.246.2-decisions.tsv").lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (name, decision) = line.split_once('\t').unwrap_or_else(|| panic!("fixture row {line}"));
        if name == label {
            return decision;
        }
    }
    panic!("fixture has no row for {label}")
}

/// The fixture records release 0.246.2. Eight envelopes differ, and the rest match.
///
/// A canonical session id approves that session's scratchpad script. A pinned project file is
/// read from the first workspace folder, so `attest` is approved from there. A pinned deny of
/// `ls` in the process directory is not read when `workspacePaths` is absent, empty, or another
/// folder, so `ls` stays approved. A workspace of the home directory or `/` is not a project:
/// `rm -rf sub` and `bash x.sh` in another project ask. 0.246.2 approved those three.
#[test]
fn recorded_release_decisions_differ_only_where_the_hook_changed() {
    let world = world();
    let other = world.home.join("projects/other");
    let hook_dir = world.home.join("projects/hookdir");
    fs::create_dir_all(&other).expect("other project");
    fs::create_dir_all(&hook_dir).expect("hook dir");
    write_project(&world.project, PROJECT);
    write_project(&hook_dir, DENY_LS);
    pin_all(&world.home, &[(&world.project, PROJECT), (&hook_dir, DENY_LS)]);
    let project = world.project.to_str().expect("utf8");
    let outside = world.outside.to_str().expect("utf8");
    let other_s = other.to_str().expect("utf8");
    let home = world.home.to_str().expect("utf8");
    let mut differed = Vec::new();
    for case in release_cases(&world, project, outside, other_s, home, &hook_dir) {
        let (stdout, stderr, code) = hooks::run_hook_in(&["hook", "antigravity"], &case.payload, Some(&case.dir), Some(&world.home));
        assert_eq!(code, 0, "{} stderr {stderr}", case.label);
        let ours = decision_text(&stdout);
        let recorded = recorded_release(case.label);
        if ours != recorded {
            differed.push(format!("{}: ours `{ours}` 0.246.2 `{recorded}`", case.label));
        }
    }
    assert_eq!(
        differed,
        vec![
            "uuid scratchpad script: ours `auto_approve` 0.246.2 `force_ask`".to_string(),
            "pinned project file: ours `auto_approve` 0.246.2 `force_ask`".to_string(),
            "pinned deny with no workspacePaths: ours `auto_approve` 0.246.2 `force_ask`".to_string(),
            "pinned deny with empty workspacePaths: ours `auto_approve` 0.246.2 `force_ask`".to_string(),
            "pinned deny with workspacePaths elsewhere: ours `auto_approve` 0.246.2 `force_ask`".to_string(),
            "home workspace rm in another project: ours `force_ask` 0.246.2 `auto_approve`".to_string(),
            "home workspace bash in another project: ours `force_ask` 0.246.2 `auto_approve`".to_string(),
            "filesystem root workspace rm in another project: ours `force_ask` 0.246.2 `auto_approve`".to_string(),
        ],
        "the envelopes that differ from 0.246.2 changed"
    );
}

fn pin_all(home: &Path, entries: &[(&Path, &str)]) {
    let cfg = home.join(".config");
    fs::create_dir_all(&cfg).expect("config dir");
    let mut text = String::new();
    for (dir, body) in entries {
        let canon = fs::canonicalize(dir).expect("canonical pin path");
        let hash = sha256(body.as_bytes());
        text.push_str(&format!("[[trusted]]\npath = \"{}\"\nsha256 = \"{hash}\"\n", canon.display()));
    }
    fs::write(cfg.join("safe-chains.toml"), text).expect("user config");
}

/// The envelope's top-level `cwd` is the model's directory. A named root that is not an accepted
/// workspace does not adopt that directory, so a delete, a script, and a build there ask. `ls`
/// stays approved. No `workspacePaths` keeps the released approval: the directory is the project.
/// A directory inside an accepted root stays approved too.
#[test]
fn a_dropped_workspace_root_does_not_adopt_the_working_directory() {
    let world = world();
    let other = world.home.join("projects/other");
    let inside = other.join("sub");
    fs::create_dir_all(&inside).expect("other project");
    let link = world.home.join("link-home");
    std::os::unix::fs::symlink(&world.home, &link).expect("link to home");

    let home = world.home.to_str().expect("utf8").to_string();
    let other_s = other.to_str().expect("utf8").to_string();
    let inside_s = inside.to_str().expect("utf8").to_string();
    let sibling = world.project.to_str().expect("utf8").to_string();
    let outside = world.outside.to_str().expect("utf8").to_string();
    let link_s = link.to_str().expect("utf8").to_string();
    let trailing = format!("{home}/");
    // `writes` is the released-or-kept approval of a delete, a script, and a build. The other rows ask.
    let roots = [
        ("home", Some(home.as_str()), other_s.as_str(), false),
        ("slash", Some("/"), other_s.as_str(), false),
        ("sibling", Some(sibling.as_str()), other_s.as_str(), false),
        ("project", Some(other_s.as_str()), other_s.as_str(), true),
        ("home is the cwd", Some(home.as_str()), home.as_str(), false),
        ("no workspacePaths", None, other_s.as_str(), true),
        ("link to home", Some(link_s.as_str()), other_s.as_str(), false),
        ("home with a trailing slash", Some(trailing.as_str()), other_s.as_str(), false),
        ("outside the accepted roots", Some(outside.as_str()), other_s.as_str(), false),
        ("cwd inside the project", Some(other_s.as_str()), inside_s.as_str(), true),
    ];
    let commands = ["rm -rf sub", "bash x.sh", "cargo build", "ls"];
    let mut failed = Vec::new();
    for (label, root, cwd, writes) in roots {
        for command in commands {
            let expect = if writes || command == "ls" { "auto_approve" } else { "force_ask" };
            let (got, reason) = decision_reason(&world.outside, &world.home, &workspace_payload(command, cwd, root));
            if got != expect || (got == "force_ask" && reason == UNREADABLE_REASON) {
                failed.push(format!("{label} `{command}`: {got} ({reason}), expected {expect}"));
            }
        }
    }
    assert!(failed.is_empty(), "dropped workspace root:\n{}", failed.join("\n"));
}

fn workspace_payload(command: &str, cwd: &str, root: Option<&str>) -> String {
    let mut env = serde_json::json!({
        "conversationId": CONVERSATION,
        "hookEventName": "PreToolUse",
        "cwd": cwd,
        "toolCall": { "name": "run_command", "args": { "CommandLine": command } }
    });
    if let Some(root) = root {
        env["workspacePaths"] = serde_json::json!([root]);
    }
    env.to_string()
}

/// A `Cwd` the hook cannot place leaves the command in the unknown folder. When the envelope's own
/// folder is outside the named root, that root is not the project either, so writes and builds ask.
#[test]
fn an_unplaced_cwd_beside_an_outside_folder_does_not_keep_the_named_root() {
    let world = world();
    let project = world.home.join("projects/app");
    let other = world.home.join("projects/other");
    fs::create_dir_all(project.join("sub")).expect("project");
    fs::create_dir_all(&other).expect("other project");
    let mut failed = Vec::new();
    for folder in [other.to_str().expect("utf8"), "/etc"] {
        for named in ["sub", "", "../other"] {
            for command in ["touch x", "rm -rf x", "bash x.sh", "cargo build"] {
                let mut payload: serde_json::Value =
                    serde_json::from_str(&workspace_payload(command, folder, project.to_str())).expect("json");
                payload["toolCall"]["args"]["Cwd"] = serde_json::json!(named);
                let (got, _) = decision_reason(&world.outside, &world.home, &payload.to_string());
                if got != "force_ask" {
                    failed.push(format!("cwd {folder}, Cwd {named:?}, `{command}`: {got}"));
                }
            }
        }
    }
    assert!(failed.is_empty(), "the named root was kept:\n{}", failed.join("\n"));
}

/// A usable root with the command in the temp folder keeps asking, as it did before a dropped root
/// was told apart from no root.
#[test]
fn a_usable_root_does_not_open_the_temp_folder() {
    let world = world();
    let project = world.home.join("projects/app");
    fs::create_dir_all(&project).expect("project");
    for command in ["touch x", "rm -rf x"] {
        let payload = workspace_payload(command, "/tmp", project.to_str());
        let (got, _) = decision_reason(&world.outside, &world.home, &payload);
        assert_eq!(got, "force_ask", "{command}");
    }
}

/// `..` after a link climbs from where the link leads. None of these roots open the folder they
/// spell, so nothing is trusted because of them.
#[test]
fn a_root_that_climbs_out_through_a_link_is_not_the_folder_it_spells() {
    let world = plain_world();
    let project = world.home.join("projects/app");
    fs::create_dir_all(&project).expect("project");
    fs::create_dir_all(world.home.join("foo")).expect("folder in home");
    std::os::unix::fs::symlink(world.home.join("foo"), project.join("to-foo")).expect("link");
    fs::create_dir_all(world.home.join("projects/other/sub")).expect("another project");
    std::os::unix::fs::symlink(world.home.join("projects/other/sub"), project.join("to-other")).expect("link");
    fs::create_dir_all(project.join("sub/deep")).expect("deeper subdir in same project");
    std::os::unix::fs::symlink(project.join("sub/deep"), project.join("to-deep")).expect("link");
    let spelled = project.to_str().expect("utf8");
    let mut failed = Vec::new();
    for link in ["to-foo", "to-other", "to-deep"] {
        let root = format!("{spelled}/{link}/..");
        for command in ["touch x", "bash x.sh", "cargo build"] {
            let mut without_cwd: serde_json::Value =
                serde_json::from_str(&workspace_payload(command, spelled, Some(&root))).expect("payload");
            without_cwd.as_object_mut().expect("object").remove("cwd");
            let payloads = [
                ("cwd in the project", workspace_payload(command, spelled, Some(&root))),
                ("cwd as spelled", workspace_payload(command, &root, Some(&root))),
                ("no cwd", without_cwd.to_string()),
            ];
            for (shape, payload) in payloads {
                let (got, _) = decision_reason(&world.outside, &world.home, &payload);
                if got != "force_ask" {
                    failed.push(format!("{link}, {shape}, `{command}`: {got}"));
                }
            }
        }
    }
    assert!(failed.is_empty(), "the root was read as the folder it spells:\n{}", failed.join("\n"));
}

/// Ordinary links to a project, trailing slashes, and `.` components keep today's
/// `auto_approve` answer.
#[test]
fn ordinary_link_trailing_slash_and_dot_roots_keep_auto_approve() {
    let world = plain_world();
    let project = world.home.join("projects/app");
    fs::create_dir_all(&project).expect("project");
    std::os::unix::fs::symlink(&project, world.home.join("projects/link-to-app")).expect("link to project");
    let spelled = project.to_str().expect("utf8");
    let link_root = world.home.join("projects/link-to-app").to_str().expect("utf8").to_string();
    let trailing_slash = format!("{spelled}/");
    let trailing_dot = format!("{spelled}/.");
    let mut failed = Vec::new();
    for (label, root) in
        [("ordinary link", link_root.as_str()), ("trailing slash", trailing_slash.as_str()), ("trailing dot", trailing_dot.as_str())]
    {
        for (cwd_label, cwd) in [("cwd spelled", spelled), ("cwd root", root)] {
            let payload = workspace_payload("touch x", cwd, Some(root));
            let (got, reason) = decision_reason(&world.outside, &world.home, &payload);
            if got != "auto_approve" {
                failed.push(format!("{label}, {cwd_label}: {got} ({reason})"));
            }
        }
    }
    assert!(failed.is_empty(), "expected auto_approve:\n{}", failed.join("\n"));
}

/// The harness reports the project and the call names a relative folder outside it. The command
/// runs outside, so a write or a build there asks.
#[test]
fn a_relative_cwd_that_leaves_the_project_asks() {
    let world = world();
    let project = world.home.join("projects/app");
    fs::create_dir_all(&project).expect("project");
    fs::create_dir_all(world.home.join("projects/other")).expect("other project");
    let mut failed = Vec::new();
    for named in ["../other", "../../..", "sub/../../other"] {
        for command in ["touch x", "rm -rf x", "bash x.sh", "cargo build"] {
            let mut payload: serde_json::Value =
                serde_json::from_str(&workspace_payload(command, project.to_str().expect("utf8"), project.to_str())).expect("json");
            payload["toolCall"]["args"]["Cwd"] = serde_json::json!(named);
            let (got, _) = decision_reason(&world.outside, &world.home, &payload.to_string());
            if got != "force_ask" {
                failed.push(format!("Cwd {named:?} `{command}`: {got}"));
            }
        }
    }
    assert!(failed.is_empty(), "a folder outside the project was judged as the project:\n{}", failed.join("\n"));
}
