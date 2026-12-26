//! The sample output in the docs states the number of built-in commands the program states.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::process::Command;

fn stated(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter_map(|line| line.strip_prefix("Built in: "))
}

#[test]
fn the_docs_state_the_programs_command_count() {
    let out = Command::new(env!("CARGO_BIN_EXE_safe-chains"))
        .env_clear()
        .env("HOME", isolate_home::home())
        .args(["config", "list"])
        .output()
        .expect("run safe-chains");
    let listing = String::from_utf8_lossy(&out.stdout);
    let expected = stated(&listing).next().expect("the listing states a count");
    let mut seen = 0;
    for page in ["docs/src/rules.md", "docs/src/custom-commands.md"] {
        let text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(page)).expect("read page");
        for line in stated(&text) {
            assert_eq!(line, expected, "{page}");
            seen += 1;
        }
    }
    assert!(seen > 0, "no page states a count");
}
