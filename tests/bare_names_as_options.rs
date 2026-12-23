//! A bare file name handed to a command may spell an option.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::is_safe_command as ok;

#[test]
fn a_bare_name_where_an_option_is_read_asks() {
    for line in [
        "fd . sub -x find \"$HOME/notes\" \"{/}\"", "fd . sub -x rg x a.sh \"{/}\"", "fd . sub -x rg x a.sh \"{/.}\"",
        "fd . sub -x cat \"{/}\"", "fd . sub -X cat {/}", "find . -execdir find \"$HOME/notes\" {} \\;",
        "find . -execdir rg x a.sh {} \\;", "find . -execdir cat {} \\;", "find . -execdir cat {} +",
    ] {
        assert!(!ok(line), "{line}");
    }
}

#[test]
fn a_name_that_cannot_be_an_option_is_judged_as_before() {
    for line in [
        "fd . sub -x cat -- \"{/}\"", "fd . sub -x cat ./{/}", "fd . sub -x echo {/.}", "fd . sub -x cat {}",
        "find . -execdir cat -- {} \\;", "find . -execdir cat ./{} \\;", "find . -execdir echo {} \\;", "find . -exec cat {} \\;",
    ] {
        assert!(ok(line), "{line}");
    }
}
