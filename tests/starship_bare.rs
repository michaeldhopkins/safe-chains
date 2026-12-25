//! Bare `starship` prints its help.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::is_safe_command;

#[test]
fn bare_starship_is_approved() {
    assert!(is_safe_command("starship"));
    for line in ["starship config", "starship --sc-unknown"] {
        assert!(!is_safe_command(line), "`{line}` was approved");
    }
}
