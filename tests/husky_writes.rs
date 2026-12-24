//! husky writes its hooks into the folder it is given, so that folder is judged as a write.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::is_safe_command as ok;

#[test]
fn a_system_folder_handed_to_husky_is_not_approved() {
    for line in ["husky /etc", "husky /usr/local/bin", "husky /etc/cron.d", "husky ~/.ssh", "husky -- /etc"] {
        assert!(!ok(line), "{line}");
    }
}

#[test]
fn ordinary_husky_runs_are_still_approved() {
    for line in ["husky", "husky init", "husky install", "husky .husky", "husky --help"] {
        assert!(ok(line), "{line}");
    }
}
