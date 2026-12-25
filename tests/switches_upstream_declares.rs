//! Upstream declares each of these as a switch, so the word after it is not its value.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::is_safe_command;

#[test]
fn a_switch_takes_no_value_word() {
    for line in [
        "arduino-cli compile --no-color", "bombardier --no-print http://localhost:8080", "buildah version --json",
        "dotnet-ef migrations list --json", "dotnet-ef dbcontext list --json", "dotnet-ef dbcontext info --json",
        "helmfile template --debug", "k6 convert --no-batch ./a.har", "vyper --no-optimize ./a.vy",
    ] {
        let ended = format!("{line} --");
        assert!(is_safe_command(line), "`{line}` was refused");
        assert!(is_safe_command(&ended), "`{ended}` was refused");
    }
}
