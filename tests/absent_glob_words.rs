//! With `nullglob` and its kin on, a pattern that matches nothing is no word at all.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::is_safe_command as ok;

#[test]
fn a_pattern_that_may_vanish_leaves_the_command_asking() {
    for line in [
        "shopt -s nullglob; find . -name zz* -name -delete",
        "shopt -s dotglob; find . -name zz* -name -delete",
        "shopt -s extglob; find . -name zz* -name -delete",
        "shopt -s failglob; find . -name zz* -name -delete",
        "shopt -qs nullglob; find . -name zz* -name -delete",
        "shopt -s \"$option\"; find . -name zz* -name -delete",
        "true && shopt -s nullglob && grep -e ./zz* notes",
        "if true; then shopt -s nullglob; fi; cp ./zz* ./kept",
    ] {
        assert!(!ok(line), "{line}");
    }
}

#[test]
fn patterns_elsewhere_are_judged_as_before() {
    for line in [
        "find . -name zz* -name -delete",
        "ls ./*.txt",
        "shopt -s nullglob; ls",
        "shopt -s nullglob; for f in *.txt; do cat \"./$f\"; done",
        "shopt -s nullglob; find . -name '*.txt'",
        "shopt -s nullglob; ls ./*.txt",
        "shopt -s nullglob; wc -l -- ./*.txt",
        "shopt -s nullglob; [ -f a ]",
        "shopt -u nullglob; ls ./*.txt",
    ] {
        assert!(ok(line), "{line}");
    }
}
