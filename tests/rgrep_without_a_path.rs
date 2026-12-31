//! `rgrep` is `grep -r`, so with no path operand it searches the folder it runs in, and a folder
//! holding credentials must not be approved for it, as it is not for `grep -r`.

#[path = "support/isolate_home.rs"]
mod isolate_home;
#[path = "support/outside_dir.rs"]
mod outside_dir;

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

fn approves(home: &Path, cwd: &Path, command: &str) -> bool {
    let payload = serde_json::json!({ "tool_name": "Bash", "tool_input": { "command": command }, "cwd": cwd });
    let mut child = Command::new(env!("CARGO_BIN_EXE_safe-chains"))
        .args(["hook", "claude"])
        .current_dir(cwd)
        .env_clear()
        .env("HOME", home)
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn");
    child.stdin.take().expect("stdin").write_all(payload.to_string().as_bytes()).expect("write");
    String::from_utf8(child.wait_with_output().expect("wait").stdout)
        .expect("utf-8")
        .contains("\"allow\"")
}

#[test]
fn rgrep_with_no_path_is_judged_as_the_folder_it_searches() {
    let Some(base) = outside_dir::writable_outside() else {
        outside_dir::uncovered();
    };
    let home = base.path().join("home");
    let ssh = home.join(".ssh");
    let project = home.join("projects/app");
    std::fs::create_dir_all(&ssh).expect("mkdir");
    std::fs::create_dir_all(project.join(".git")).expect("mkdir");
    std::fs::create_dir_all(home.join(".config")).expect("mkdir");
    std::fs::write(home.join(".config/safe-chains.toml"), "").expect("config");

    assert!(approves(&home, &project, "rgrep x"), "control: a recursive search of the project is approved");
    assert!(approves(&home, &project, "grep -r x"), "control: the same through grep -r");
    assert!(!approves(&home, &ssh, "grep -r x"), "control: grep -r of a credential folder is not approved");
    assert!(!approves(&home, &ssh, "rgrep x"), "rgrep with no path searched a credential folder");
    assert!(!approves(&home, &ssh, "rgrep -i x"), "rgrep -i with no path searched a credential folder");
}
