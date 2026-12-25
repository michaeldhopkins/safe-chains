//! A sibling project's files are read and written as the developer's own work. Its code is not this
//! project's, so running it asks.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::process::Command;

fn allows(line: &str) -> bool {
    let project = env!("CARGO_MANIFEST_DIR");
    let home = std::path::Path::new(project).parent().and_then(std::path::Path::parent).expect("two folders up");
    Command::new(env!("CARGO_BIN_EXE_safe-chains"))
        .args(["--cwd", project, "--root", project, line])
        .env("HOME", home)
        .current_dir(project)
        .output()
        .expect("run safe-chains")
        .status
        .success()
}

#[test]
fn a_sibling_is_read_but_not_run() {
    assert!(allows("cat ../sc-sibling/x.sh"));
    for line in [
        "bash ../sc-sibling/x.sh",
        "sh ../sc-sibling/x.sh",
        "python3 ../sc-sibling/x.py",
        "cargo run --manifest-path ../sc-sibling/Cargo.toml",
        "cd ../sc-sibling && cargo build",
        "../sc-sibling/x.sh",
    ] {
        assert!(!allows(line), "`{line}` was approved");
    }
    for line in ["bash ./x.sh", "python3 ./x.py", "cargo build", "cd src && cargo build"] {
        assert!(allows(line), "`{line}` was refused");
    }
}
