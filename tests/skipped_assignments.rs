//! What a variable holds where it is used.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::is_safe_command as ok;

#[test]
fn a_known_value_is_judged_as_the_option_it_becomes() {
    for name in ["TZ", "LANG", "X"] {
        let line = format!("{name}=-delete; find ~/notes \"${name}\"");
        assert!(!ok(&line), "{line}");
        let same = format!("{name}=-delete; find . \"${name}\"");
        assert_eq!(ok(&same), ok("find . -delete"), "{same}");
    }
}
