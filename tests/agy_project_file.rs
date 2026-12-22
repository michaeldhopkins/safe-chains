//! The Antigravity hook loads a project file from the envelope workspace root.
//!
//! A global agy hook runs in the directory that holds `hooks.json`, not in the project. The walk
//! starts at `workspacePaths[0]`. The process directory, top-level `cwd`, and `toolCall.args.Cwd`
//! are not that start. A root the agent names still only reaches a file the owner pinned.
//!
//! The command runs inside the workspace. A write outside it is refused on its own, which would
//! hide whether the project file was found.

#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/hooks.rs"]
mod hooks;

use std::fs;
use std::path::{Path, PathBuf};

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

#[test]
fn a_wrong_typed_optional_field_still_judges_the_command() {
    let world = world();
    let project = world.project.to_str().unwrap();
    let paths = [project];
    for field in OPTIONAL_FIELDS {
        let tempting = if field == "conversationId" { CONVERSATION } else { project };
        let absent_ok = decide(&world.project, &world.home, &with_field("ls", project, &paths, field, None));
        let absent_no = decide(&world.project, &world.home, &with_field("frobnicate --wizz", project, &paths, field, None));
        assert_eq!(absent_ok, "auto_approve", "omitted {field} did not approve ls");
        assert_eq!(absent_no, "force_ask", "omitted {field} did not ask on an unknown command");
        for value in wrong_types(tempting) {
            let ok = decide(&world.project, &world.home, &with_field("ls", project, &paths, field, Some(&value)));
            let no = decide(&world.project, &world.home, &with_field("frobnicate --wizz", project, &paths, field, Some(&value)));
            let denied = judged(
                &world.project,
                &world.home,
                &["hook", "antigravity", "--deny-unapproved"],
                &with_field("frobnicate --wizz", project, &paths, field, Some(&value)),
            );
            assert_eq!(ok, absent_ok, "{field} = {value} changed the approved command");
            assert_eq!(no, "force_ask", "{field} = {value} did not ask");
            assert_eq!(no, absent_no, "{field} = {value} differed from an omitted field");
            assert_eq!(denied, "deny", "{field} = {value} did not deny under --deny-unapproved");
        }
    }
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
    for id in ["abc", "scratchpad", "foo/bar", "notes.txt"] {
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
