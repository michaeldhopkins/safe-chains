//! An assignment the shell may skip leaves the earlier value in place.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::is_safe_command as ok;

#[test]
fn a_conditional_assignment_does_not_settle_the_value() {
    for line in [
        "TERM=~/.ssh/id_ed25519; true || TERM=a; cat \"$TERM\"",
        "TERM=~/.ssh/id_ed25519; false && TERM=a; cat \"$TERM\"",
        "X=/etc/shadow || X=a; cat \"$X\"",
        "TERM=w/etc/x; true || TERM=a; sed -n \"$TERM\" f",
        "X=/etc/shadow; true || X=a && cat \"$X\"",
        "X=/etc/shadow; false && X=a && true; cat \"$X\"",
        "X=/etc/shadow; X=a & cat \"$X\"",
        "X=/etc/shadow; true && X=a & cat \"$X\"",
        "TZ=-delete; false && TZ=a; find ~/notes \"$TZ\"",
    ] {
        assert!(!ok(line), "{line}");
    }
}

#[test]
fn an_assignment_that_reaches_its_use_still_counts() {
    for line in ["X=./a; cat \"$X\"", "true && X=./a && cat \"$X\"", "X=./a && cat \"$X\"", "true || X=./a; echo \"$X\""] {
        assert!(ok(line), "{line}");
    }
}

#[test]
fn a_known_value_is_judged_as_the_option_it_becomes() {
    for name in ["TZ", "LANG", "X"] {
        let line = format!("{name}=-delete; find ~/notes \"${name}\"");
        assert!(!ok(&line), "{line}");
        let same = format!("{name}=-delete; find . \"${name}\"");
        assert_eq!(ok(&same), ok("find . -delete"), "{same}");
    }
}
