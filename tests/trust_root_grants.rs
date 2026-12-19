//! No grant opens a jj repository write at a trust root. `safe-chains config grant ~/.claude`
//! refuses, and the refusal says no grant can cover it; a grant written into the config by hand
//! must not let `jj -R ~/.claude new` through either, since a repository write reaches every file
//! beneath, the trust file included.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::path::PathBuf;
use std::process::{Command, Stdio};

struct Machine {
    _base: tempfile::TempDir,
    home: PathBuf,
    work: String,
}

impl Machine {
    fn with_grants(paths: &[&str]) -> Machine {
        // Not CARGO_TARGET_TMPDIR: a copy of the tree under the system temp folder (cargo-mutants builds
        // one) puts it below /private/var/folders, where a home's grant is not honoured, so the same
        // test would pass or fail by where the checkout lives.
        let base = tempfile::tempdir_in("/tmp").expect("tempdir");
        let home = base.path().join("home");
        for dir in [".claude", ".config", "notes"] {
            std::fs::create_dir_all(home.join(dir)).expect("mkdir");
        }
        let work = base.path().join("work");
        std::fs::create_dir_all(&work).expect("mkdir work");
        let grants: String = paths.iter().map(|p| format!("[[grant]]\npath = \"{p}\"\nread = true\nwrite = true\n\n")).collect();
        std::fs::write(home.join(".config/safe-chains.toml"), grants).expect("write config");
        let work = work.to_str().expect("utf-8 path").to_string();
        Machine { _base: base, home, work }
    }

    fn approves_in(&self, dir: &str, command: &str) -> bool {
        Command::new(env!("CARGO_BIN_EXE_safe-chains"))
            .args(["--cwd", dir, "--root", dir, command])
            .current_dir(&self.work)
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("run safe-chains")
            .code()
            == Some(0)
    }

    fn approves(&self, command: &str) -> bool {
        self.approves_in(&self.work, command)
    }
}

#[test]
fn a_hand_written_grant_does_not_open_a_repository_write_at_a_trust_root() {
    for grant in ["~/.claude", "~/.claude/", "~/.config", "~/.config/"] {
        let machine = Machine::with_grants(&[grant]);
        let root = grant.trim_end_matches('/');
        for command in [
            format!("jj -R {root} new"),
            format!("jj -R {root} describe -m x"),
            format!("jj -R {root} restore --from @- settings.json"),
            format!("jj --repository {root} new"),
            format!("jj --repository={root} new"),
            format!("jj --ignore-working-copy -R {root} new"),
            format!("jj -R {root} log"),
            format!("cd {root} && jj new"),
            format!("cd {root} && jj log"),
        ] {
            assert!(!machine.approves(&command), "grant {grant} approved {command}");
        }
        let read = format!("jj --ignore-working-copy -R {root} log");
        assert!(machine.approves(&read), "grant {grant}: {read} writes nothing and should be approved");
    }
}

#[test]
fn a_grant_still_opens_an_ordinary_repository() {
    let machine = Machine::with_grants(&["~/notes"]);
    assert!(machine.approves("jj -R ~/notes new"));
    assert!(machine.approves("cd ~/notes && jj new"));
    assert!(machine.approves("git -C ~/notes status"));
    assert!(machine.approves("jj --ignore-working-copy -R ~/notes log"));
    let ungranted = Machine::with_grants(&[]);
    assert!(!ungranted.approves("jj -R ~/notes new"), "without a grant an outside repository must stay refused");
    assert!(!ungranted.approves("jj --ignore-working-copy -R ~/notes log"), "without a grant its config is not loaded");
    assert!(!ungranted.approves("git -C ~/notes status"));
}

#[test]
fn a_session_working_at_the_trust_root_keeps_its_own_repository() {
    let machine = Machine::with_grants(&[]);
    let claude = machine.home.join(".claude");
    let claude = claude.to_str().expect("utf-8 path");
    assert!(machine.approves_in(claude, "jj new"));
    assert!(machine.approves_in(claude, "jj describe -m x"));
    assert!(machine.approves_in(claude, "git status"));
    assert!(machine.approves_in(claude, "tig"));
    assert!(!machine.approves_in(claude, "cd .. && jj log"));
}

#[test]
fn a_trailing_slash_does_not_hide_the_trust_root() {
    let machine = Machine::with_grants(&["~/.claude", "~/.config"]);
    for root in ["~/.claude/", "~/.config/", "~/.claude//"] {
        for command in [format!("jj -R {root} restore"), format!("jj --repository={root} new"), format!("jj --repository {root} new")] {
            assert!(!machine.approves(&command), "approved {command}");
        }
    }
}

#[test]
fn a_session_rooted_outside_any_project_still_has_its_working_directory_judged() {
    let machine = Machine::with_grants(&[]);
    let home = machine.home.to_str().expect("utf-8 path").to_string();
    let agents = machine.home.join("Library/LaunchAgents");
    std::fs::create_dir_all(&agents).expect("mkdir");
    let agents = agents.to_str().expect("utf-8 path").to_string();
    let mut dirs = vec!["/", "/etc", home.as_str()];
    if cfg!(target_os = "macos") {
        dirs.extend(["/private/etc", agents.as_str()]);
    }
    for dir in dirs {
        for command in ["jj new", "jj restore", "jj describe -m x"] {
            assert!(!machine.approves_in(dir, command), "a session rooted at {dir} approved {command}");
        }
    }
}

#[test]
fn a_repository_below_a_trust_root_is_refused_like_the_root() {
    for grant in ["~/.claude", "~/.config"] {
        let machine = Machine::with_grants(&[grant]);
        for sub in ["hooks", "skills", "sub", "sub/deeper"] {
            std::fs::create_dir_all(machine.home.join(&grant[2..]).join(sub)).expect("mkdir");
            let below = format!("{grant}/{sub}");
            for command in [
                format!("jj -R {below} new"),
                format!("jj -R {below}/ restore"),
                format!("jj --repository={below} describe -m x"),
                format!("cd {below} && jj restore"),
                format!("cd {below} && jj new"),
            ] {
                assert!(!machine.approves(&command), "grant {grant} approved {command}");
            }
            let read = format!("jj --ignore-working-copy -R {below} log");
            assert!(machine.approves(&read), "grant {grant}: {read} writes nothing and should be approved");
        }
    }
}

#[test]
fn a_repository_below_an_ordinary_grant_still_opens() {
    let machine = Machine::with_grants(&["~/notes"]);
    std::fs::create_dir_all(machine.home.join("notes/sub")).expect("mkdir");
    assert!(machine.approves("jj -R ~/notes/sub new"));
    assert!(machine.approves("cd ~/notes/sub && jj new"));
}

#[test]
fn a_session_working_below_the_trust_root_keeps_its_own_repository() {
    let machine = Machine::with_grants(&[]);
    let hooks = machine.home.join(".claude/hooks");
    std::fs::create_dir_all(&hooks).expect("mkdir");
    let hooks = hooks.to_str().expect("utf-8 path");
    assert!(machine.approves_in(hooks, "jj new"));
    assert!(!machine.approves_in(hooks, "jj -R ~/.claude new"));
}

#[test]
fn an_equals_sign_after_the_short_repository_flag_does_not_hide_the_path() {
    let machine = Machine::with_grants(&["~/.claude", "~/notes"]);
    std::fs::create_dir_all(machine.home.join(".claude/hooks")).expect("mkdir");
    let home = machine.home.to_str().expect("utf-8 path");
    for command in [
        format!("jj -R={home}/.claude new"),
        format!("jj -R={home}/.claude/hooks new"),
        "jj -R=/etc new".to_string(),
        "jj -R=~/notes new".to_string(),
    ] {
        assert!(!machine.approves(&command), "approved {command}");
    }
}
