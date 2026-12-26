//! A person's limits outlive a mistake elsewhere in their config, and a few places a command may
//! write or read are judged the same however they are reached.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use sha2::{Digest, Sha256};

struct Place {
    _keep: tempfile::TempDir,
    home: PathBuf,
    project: PathBuf,
}

fn place() -> Place {
    let keep = tempfile::tempdir().expect("tempdir");
    let home = keep.path().canonicalize().expect("canonical").join("home");
    let project = home.join("projects/app");
    std::fs::create_dir_all(home.join(".config")).expect("config folder");
    for folder in [".git", "src", "x"] {
        std::fs::create_dir_all(project.join(folder)).expect("project folder");
    }
    Place { _keep: keep, home, project }
}

impl Place {
    fn personal(&self, text: &str) {
        std::fs::write(self.home.join(".config/safe-chains.toml"), text).expect("write config");
    }

    /// Whether the Claude hook approves `command` on its own.
    fn approves(&self, command: &str) -> bool {
        let project = self.project.to_str().expect("utf-8");
        let payload = serde_json::json!({
            "session_id": "s",
            "cwd": project,
            "hook_event_name": "PreToolUse",
            "tool_name": "Bash",
            "tool_input": { "command": command },
        });
        let mut child = Command::new(env!("CARGO_BIN_EXE_safe-chains"))
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", "/usr/bin:/bin")
            .env("CLAUDE_PROJECT_DIR", project)
            .current_dir(&self.project)
            .args(["hook", "claude"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn hook");
        child.stdin.take().expect("stdin").write_all(payload.to_string().as_bytes()).expect("payload");
        let out = child.wait_with_output().expect("wait");
        assert!(out.status.success(), "the hook failed on {command}");
        String::from_utf8_lossy(&out.stdout).contains("\"permissionDecision\":\"allow\"")
    }

    fn judge(&self, asks: &[&str], runs: &[&str]) {
        let mut wrong = Vec::new();
        wrong.extend(asks.iter().filter(|c| self.approves(c)).map(|c| format!("approved, should ask: {c}")));
        wrong.extend(runs.iter().filter(|c| !self.approves(c)).map(|c| format!("asks, should run: {c}")));
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}

const BAD_PARTS: [(&str, &str); 3] = [
    ("an unknown top-level key", "note = \"x\"\n"),
    ("an unknown key in a pin", "[[trusted]]\npath = \"/a\"\nsha256 = \"b\"\nnote = \"x\"\n"),
    ("a bad command entry", "[[command]]\nname = \"zzbad\"\nlevel = \"not-a-level\"\n"),
];

#[test]
fn the_level_survives_an_invalid_config() {
    let spot = place();
    spot.judge(&[], &["rm -rf src"]);
    for (label, bad) in BAD_PARTS {
        spot.personal(&format!("level = \"reader\"\n{bad}"));
        assert!(!spot.approves("rm -rf src"), "reader was lost to {label}");
        assert!(spot.approves("cat src/a.rs"), "reader still reads with {label}");
    }
}

#[test]
fn a_level_that_is_not_a_known_name_is_the_strictest() {
    let spot = place();
    for text in ["level = \"raeder\"\n", "level = 3\n", "level = \"\"\nnote = 1\n"] {
        spot.personal(text);
        assert!(!spot.approves("rm -rf src"), "{text:?}");
        assert!(!spot.approves("cat src/a.rs"), "{text:?}");
    }
}

#[test]
fn deny_rules_survive_an_invalid_config() {
    let spot = place();
    let denies = [
        "[[command]]\nname = \"ls\"\ndeny = true\n",
        "[[command]]\nname = \"ls\"\ndeny = true\nnote = \"x\"\n",
        "[[command]]\nname = \"ls\"\ndeny = \"yes\"\n",
        "[[command]]\nname = \"git\"\n[[command.sub]]\nname = \"status\"\ndeny = true\nnote = \"x\"\n",
    ];
    for deny in denies {
        let command = if deny.contains("\"git\"") { "git status" } else { "ls" };
        for (label, bad) in BAD_PARTS {
            spot.personal(&format!("{bad}\n{deny}"));
            assert!(!spot.approves(command), "the deny in {deny:?} was lost to {label}");
        }
    }
}

#[test]
fn an_invalid_config_grants_nothing() {
    let spot = place();
    spot.personal("note = 1\n[[command]]\nname = \"zzprobe\"\nbare = true\n");
    spot.judge(&["zzprobe"], &["ls"]);
}

#[test]
fn a_pinned_project_deny_survives_an_invalid_personal_config() {
    let spot = place();
    let rules = "[[command]]\nname = \"ls\"\ndeny = true\n\n[[command]]\nname = \"zzprobe\"\nbare = true\n";
    std::fs::write(spot.project.join(".safe-chains.toml"), rules).expect("project config");
    let hash: String = Sha256::digest(rules.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let pin = format!("[[trusted]]\npath = \"{}\"\nsha256 = \"{hash}\"\n", spot.project.display());
    spot.personal(&pin);
    spot.judge(&["ls"], &["zzprobe"]);
    spot.personal(&format!("note = 1\n{pin}"));
    spot.judge(&["ls", "zzprobe"], &[]);
}

#[test]
fn a_tree_placed_at_a_hooks_folder_asks() {
    let spot = place();
    let mut asks = Vec::new();
    for folder in [".agents", ".agent", "_agents", ".agents/", "./.agents/."] {
        asks.extend([
            format!("git worktree add {folder} x"),
            format!("git worktree add -b main {folder}"),
            format!("cp -R x {folder}"),
            format!("mv x {folder}"),
        ]);
    }
    asks.push("git -C . worktree add --checkout .agents origin/pr-1".to_string());
    asks.push("cp x/hooks.json .agents/".to_string());
    let asks: Vec<&str> = asks.iter().map(String::as_str).collect();
    spot.judge(&asks, &["git worktree add .scratch/wt HEAD", "cp -R x src/copy", "cp -R x .agents/skills", "mv x src/moved"]);
}

#[test]
fn rustc_on_a_source_outside_the_project_asks() {
    let spot = place();
    let downloads = format!("rustc --crate-type lib {}/Downloads/repo/lib.rs", spot.home.display());
    spot.judge(
        &[
            "rustc /tmp/evil.rs",
            "rustc ~/x.rs",
            "rustc ../other/x.rs",
            "rustc /etc/passwd",
            "rustc -- /tmp/evil.rs",
            "rustc -",
            "cat /tmp/evil.rs | rustc -",
            &downloads,
        ],
        &["rustc x.rs", "rustc src/main.rs", "rustc --crate-type lib ./src/lib.rs"],
    );
}

#[test]
fn environment_values_that_write_or_redirect_outside_the_project_ask() {
    let spot = place();
    let mut asks = Vec::new();
    for setting in [
        "RUSTC_LOG_OUTPUT_TARGET=~/.zshrc",
        "RUSTC_ICE=~/x",
        "LIBRARY_PATH=/tmp/evil",
        "LIBRARY_PATH=./lib:/tmp/evil",
        "GIT_OBJECT_DIRECTORY=~/x",
    ] {
        for command in ["cargo build", "rustc src/main.rs", "git add a", "ls"] {
            asks.push(format!("{setting} {command}"));
        }
        asks.push(format!("export {setting}; ls"));
    }
    let asks: Vec<&str> = asks.iter().map(String::as_str).collect();
    spot.judge(
        &asks,
        &[
            "RUSTC_LOG_OUTPUT_TARGET=.scratch/log cargo build",
            "RUSTC_ICE=0 cargo build",
            "LIBRARY_PATH=./lib cargo build",
            "GIT_OBJECT_DIRECTORY=.git/objects git log",
        ],
    );
}

#[test]
fn ansible_playbook_does_not_open_a_credential() {
    let spot = place();
    let mut asks = Vec::new();
    for mode in ["--list-hosts", "--list-tasks", "--check --list-hosts", "-C --list-tags", "--syntax-check"] {
        for path in ["~/.ssh/id_rsa", "~/.aws/credentials"] {
            asks.extend([
                format!("ansible-playbook {mode} {path}"),
                format!("ansible-playbook {mode} play.yml -e @{path}"),
                format!("ansible-playbook {mode} play.yml --extra-vars=@{path}"),
                format!("ansible-playbook {mode} play.yml -e@{path}"),
            ]);
        }
    }
    let asks: Vec<&str> = asks.iter().map(String::as_str).collect();
    spot.judge(
        &asks,
        &["ansible-playbook --list-hosts play.yml", "ansible-playbook --check --list-hosts play.yml -e @vars.yml"],
    );
}

