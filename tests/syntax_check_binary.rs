//! A syntax check is classified by the real binary. The command string is never executed.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::path::PathBuf;
use std::process::{Command, Stdio};

struct Project {
    _base: tempfile::TempDir,
    home: PathBuf,
    work: String,
}

impl Project {
    fn new() -> Project {
        let base = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).expect("tempdir");
        let home = base.path().join("home");
        std::fs::create_dir_all(home.join(".ssh")).expect("ssh");
        std::fs::write(home.join(".netrc"), "machine example\n").expect("netrc");
        std::fs::write(home.join(".pgpass"), "localhost:5432:db:user:secret\n").expect("pgpass");
        std::fs::write(home.join(".ssh/id_rsa"), "key\n").expect("key");
        let work = base.path().join("proj");
        std::fs::create_dir_all(&work).expect("proj");
        std::fs::write(work.join("app.js"), "let x = 1;\n").expect("js");
        std::fs::write(work.join("script.zsh"), "echo ok\n").expect("zsh");
        std::fs::write(work.join("app.ts"), "export const x = 1;\n").expect("ts");
        std::os::unix::fs::symlink(home.join(".netrc"), work.join("to-netrc")).expect("link");
        let work = work.to_str().expect("utf-8 path").to_string();
        Project { _base: base, home, work }
    }

    /// Exit 0 is approved and exit 1 is refused. Any other status is a harness failure.
    fn allows(&self, command: &str) -> Result<bool, String> {
        let out = Command::new(env!("CARGO_BIN_EXE_safe-chains"))
            .args(["--cwd", &self.work, "--root", &self.work, command])
            .current_dir(&self.work)
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::null())
            .output()
            .expect("run safe-chains");
        match out.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            other => Err(format!("exit {other:?}\n{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))),
        }
    }
}

#[test]
fn the_binary_refuses_a_syntax_check_that_reads_a_secret_or_a_missing_file() {
    let project = Project::new();
    for command in [
        "node --check ~/.netrc", "node -c ~/.pgpass", "node --check=~/.netrc", "node --check ~/.ssh/id_rsa", "node -c /etc/master.passwd",
        "zsh -n ~/.netrc", "deno check ~/.netrc", "deno check --config ~/.netrc app.ts", "node --check to-netrc", "deno check to-netrc",
        "zsh -n to-netrc", "node --check missing.js",
    ] {
        match project.allows(command) {
            Ok(false) => {}
            Ok(true) => panic!("approved {command}"),
            Err(detail) => panic!("{command}: {detail}"),
        }
    }
}

#[test]
fn the_binary_approves_a_syntax_check_of_an_existing_project_file() {
    let project = Project::new();
    for command in ["node --check app.js", "zsh -n script.zsh", "deno check app.ts"] {
        match project.allows(command) {
            Ok(true) => {}
            Ok(false) => panic!("refused {command}"),
            Err(detail) => panic!("{command}: {detail}"),
        }
    }
}
