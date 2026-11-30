//! `repository_roots` is the owner's setting for Grok's own reads, whose commands run inside the
//! runner's sandbox. An unsandboxed consumer (Claude Code's hook, the plain CLI) would run a copy's
//! repository configuration with the owner's rights, so only a hook declared sandboxed (`hook grok --sandboxed`, passed by the runner alone) honours the key.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

fn hook(args: &[&str], home: &Path, project: &Path, cwd: &Path, command: &str) -> String {
    let payload = match args[0] {
        "grok" => serde_json::json!({ "toolName": "run_terminal_command", "toolInput": { "command": command }, "cwd": cwd, "workspaceRoot": project }),
        _ => serde_json::json!({ "tool_name": "Bash", "tool_input": { "command": command }, "cwd": cwd }),
    }
    .to_string();
    let mut child = Command::new(env!("CARGO_BIN_EXE_safe-chains"))
        .args(["hook"])
        .args(args)
        .env_clear()
        .env("HOME", home)
        .env("PATH", "/usr/bin:/bin")
        .env("CLAUDE_PROJECT_DIR", project)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn");
    child.stdin.take().expect("stdin").write_all(payload.as_bytes()).expect("write");
    String::from_utf8(child.wait_with_output().expect("wait").stdout).expect("utf-8")
}

fn plain_cli(home: &Path, project: &Path, cwd: &Path, command: &str) -> bool {
    Command::new(env!("CARGO_BIN_EXE_safe-chains"))
        .arg(command)
        .current_dir(cwd)
        .env_clear()
        .env("HOME", home)
        .env("PATH", "/usr/bin:/bin")
        .env("CLAUDE_PROJECT_DIR", project)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("run")
        .success()
}

const READS: &[&str] = &["git status", "git log -5 --oneline", "jj --ignore-working-copy log -r @-"];

struct Setup {
    _base: tempfile::TempDir,
    home: std::path::PathBuf,
    project: std::path::PathBuf,
    copy: std::path::PathBuf,
}

fn setup(with_key: bool) -> Setup {
    let base = tempfile::tempdir().expect("tempdir");
    let home = base.path().join("home");
    let project = home.join("project");
    let copy = home.join("runs/run-1/ws");
    std::fs::create_dir_all(home.join(".config")).expect("mkdir");
    std::fs::create_dir_all(&project).expect("mkdir");
    std::fs::create_dir_all(&copy).expect("mkdir");
    let home = home.canonicalize().expect("canonical");
    let (project, copy) = (project.canonicalize().expect("canonical"), copy.canonicalize().expect("canonical"));
    if with_key {
        std::fs::write(home.join(".config/safe-chains.toml"), format!("repository_roots = [\"{}/runs\"]\n", home.display()))
            .expect("config");
    }
    Setup { _base: base, home, project, copy }
}

#[test]
fn only_a_hook_declared_sandboxed_honours_repository_roots() {
    let s = setup(true);
    for command in READS {
        let sandboxed = hook(&["grok", "--sandboxed"], &s.home, &s.project, &s.copy, command);
        assert!(sandboxed.contains("\"allow\""), "the runner's `hook grok --sandboxed` allows `{command}`: {sandboxed}");
        let bare = hook(&["grok"], &s.home, &s.project, &s.copy, command);
        assert!(!bare.contains("\"allow\""), "the installed `hook grok` must refuse `{command}`: {bare}");
        let claude = hook(&["claude"], &s.home, &s.project, &s.copy, command);
        assert!(!claude.contains("\"allow\""), "claude must refuse `{command}`: {claude}");
        let from_project = command.replacen("git ", &format!("git -C {} ", s.copy.display()), 1).replacen(
            "jj ",
            &format!("jj -R {} ", s.copy.display()),
            1,
        );
        assert!(!plain_cli(&s.home, &s.project, &s.project, &from_project), "the plain CLI must refuse `{from_project}`");
    }
}

#[test]
fn without_the_key_even_the_sandboxed_hook_refuses() {
    let s = setup(false);
    for command in READS {
        for args in [&["grok", "--sandboxed"][..], &["grok"][..]] {
            let out = hook(args, &s.home, &s.project, &s.copy, command);
            assert!(!out.contains("\"allow\""), "{args:?} must refuse `{command}` with no key: {out}");
        }
    }
}

#[test]
fn the_installed_grok_hook_is_the_bare_form() {
    let s = setup(false);
    std::fs::create_dir_all(s.home.join(".grok")).expect("mkdir");
    let status = Command::new(env!("CARGO_BIN_EXE_safe-chains"))
        .args(["--setup", "--tool", "grok"])
        .env_clear()
        .env("HOME", &s.home)
        .env("PATH", "/usr/bin:/bin")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("run");
    assert!(status.success());
    let written = std::fs::read_to_string(s.home.join(".grok/hooks/safe-chains.json")).expect("hook file");
    assert!(written.contains("safe-chains hook grok\""), "{written}");
    assert!(!written.contains("sandboxed"), "{written}");
}
