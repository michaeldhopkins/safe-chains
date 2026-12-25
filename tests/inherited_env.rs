#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::path::Path;
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_safe-chains")
}

fn run_cli(home: &Path, proj: &Path, envs: &[(&str, Option<&str>)], command: &str) -> i32 {
    let mut cmd = Command::new(bin());
    cmd.args(["--cwd", &proj.to_string_lossy(), "--root", &proj.to_string_lossy(), command])
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("PAGER")
        .env_remove("RAILS_ENV")
        .env_remove("RACK_ENV")
        .env_remove("DATABASE_URL")
        .env_remove("RAKEOPT");
    for (key, value) in envs {
        match value {
            Some(v) => {
                cmd.env(key, v);
            }
            None => {
                cmd.env_remove(key);
            }
        }
    }
    cmd.output().expect("run safe-chains").status.code().unwrap_or(-1)
}

#[test]
fn inherited_pager_refuses_other_pagers_and_allows_cat_and_less() {
    let home = tempfile::tempdir().expect("tempdir");
    let proj = home.path().join("projects/app");
    std::fs::create_dir_all(&proj).expect("mkdir proj");

    for dangerous in ["more", "/usr/bin/more", "more -s", "bat", "pax", "cat /etc/passwd"] {
        assert_eq!(
            run_cli(home.path(), &proj, &[("PAGER", Some(dangerous))], "zless -p foo a.gz"),
            1,
            "inherited PAGER={dangerous} must ask"
        );
    }
    for harmless in
        [None, Some(""), Some("less"), Some("/usr/bin/less"), Some("less -R"), Some("cat"), Some("/bin/cat"), Some("/usr/bin/cat")]
    {
        assert_eq!(run_cli(home.path(), &proj, &[("PAGER", harmless)], "zless -p foo a.gz"), 0, "inherited PAGER={harmless:?} must allow");
    }
}
