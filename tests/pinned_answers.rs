//! Every way into safe-chains answers when a project file is pinned. A hook that never answers
//! stops its agent dead, and a pinned file once did exactly that: loading it waited on itself.

#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/hooks.rs"]
mod hooks;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use sha2::{Digest, Sha256};

const PROJECT: &str = r#"[[command]]
name = "attest"
level = "SafeWrite"
bare = true

[[command]]
name = "ls"
level = "SafeRead"
bare = true
"#;

struct World {
    _base: tempfile::TempDir,
    home: PathBuf,
    project: PathBuf,
}

fn world() -> World {
    let base = hooks::canonical_tempdir();
    let home = base.path().join("home");
    let project = home.join("projects/proj");
    fs::create_dir_all(&project).expect("project dir");
    fs::create_dir_all(home.join(".config")).expect("config dir");
    fs::write(project.join(".safe-chains.toml"), PROJECT).expect("project file");
    let hash: String = Sha256::digest(PROJECT.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let pin = format!("[[trusted]]\npath = \"{}\"\nsha256 = \"{hash}\"\n", project.display());
    fs::write(home.join(".config/safe-chains.toml"), pin).expect("user config");
    World { _base: base, home, project }
}

fn answer(world: &World, args: &[&str], stdin: &str) -> (String, String, i32) {
    answer_under(world, None, args, stdin)
}

fn answer_under(world: &World, project_dir: Option<&Path>, args: &[&str], stdin: &str) -> (String, String, i32) {
    let mut command = Command::new(hooks::binary());
    if let Some(dir) = project_dir {
        command.env("CLAUDE_PROJECT_DIR", dir);
    } else {
        command.env_remove("CLAUDE_PROJECT_DIR");
    }
    let child = command
        .args(args)
        .current_dir(&world.project)
        .env("HOME", &world.home)
        .env_remove("XDG_CONFIG_HOME")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn safe-chains");
    hooks::finish(child, stdin.as_bytes())
}

#[test]
fn the_command_line_answers_and_reads_the_pinned_file() {
    let world = world();
    let (stdout, stderr, code) = answer(&world, &["attest"], "");
    assert_eq!(code, 0, "{stdout}{stderr}");
    let (stdout, stderr, _) = answer(&world, &["config", "list"], "");
    assert!(stdout.contains("command attest: SafeWrite"), "{stdout}{stderr}");
    assert!(stdout.contains("command ls (replaces built-in): SafeRead"), "{stdout}{stderr}");
    for args in [&["--explain", "attest"][..], &["--suggest", "unheard-of --x"], &["trust", "."], &["--list-tools"]] {
        answer(&world, args, "");
    }
}

#[test]
fn every_hook_answers() {
    let world = world();
    let cwd = serde_json::json!(world.project);
    let (tools, _, _) = answer(&world, &["--list-tools"], "");
    let mut asked = 0;
    for name in tools.split_whitespace() {
        let Some(target) = safe_chains::targets::find(name) else {
            continue;
        };
        for format in target.hook_formats() {
            let payload = format.cwd_envelope("attest", Some(&cwd));
            answer(&world, &["hook", name], &payload);
            answer(&world, &["hook", name, "--deny-unapproved"], &payload);
            asked += 1;
        }
    }
    assert!(asked >= 9, "only {asked} hook formats were asked, from:\n{tools}");
    let claude = serde_json::json!({"tool_name": "Bash", "tool_input": {"command": "attest"}, "cwd": cwd}).to_string();
    let (stdout, stderr, _) = answer_under(&world, Some(&world.project), &[], &claude);
    assert!(stdout.contains("\"allow\""), "{stdout}{stderr}");
    let (stdout, stderr, _) = hooks::run_hook_in(&[], &claude, Some(&world.project), Some(&world.home));
    assert!(!stdout.contains("\"allow\""), "a hook naming no project root read the project file: {stdout}{stderr}");
}

#[test]
fn the_mcp_server_answers() {
    let world = world();
    let requests: String = [
        serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-11-25"}}),
        serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "check_command", "arguments": {"command": "attest"}}}),
        serde_json::json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "list_rules", "arguments": {}}}),
    ]
    .iter()
    .map(|request| format!("{request}\n"))
    .collect();
    let (stdout, stderr, _) = answer(&world, &["mcp"], &requests);
    assert!(stdout.contains("command attest"), "{stdout}{stderr}");
}
