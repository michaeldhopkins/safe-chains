//! `gotestsum --raw-command` runs its positional words as a command.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::is_safe_command;

#[test]
fn the_words_are_judged_as_a_command() {
    for line in [
        "gotestsum --raw-command unknown-program",
        "gotestsum --raw-command -- unknown-program",
        "gotestsum --raw-command=true unknown-program",
        "gotestsum --format testname --raw-command unknown-program -json",
        "gotestsum --raw-command go test ./...",
        "gotestsum --raw-command rm -rf /",
    ] {
        let approved = is_safe_command(line);
        assert_eq!(approved, line.contains(" go test "), "`{line}`");
    }
    assert!(is_safe_command("gotestsum --raw-command -- go test -json ./..."));
    assert!(is_safe_command("gotestsum --raw-command cat report.json"));
}
