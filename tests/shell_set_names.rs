//! Some variables change without an assignment that names them, so the value a line gave one of
//! them is not the value a later word holds.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::is_safe_command;

#[test]
fn a_value_the_shell_replaces_is_never_known() {
    for line in [
        "_=./a; echo /etc/x; rm -rf \"$_\"",
        "MATCH=./a; [[ /etc/x =~ .* ]]; rm -rf \"$MATCH\"",
        "BASH_REMATCH=./a; [[ /etc/x =~ .* ]]; rm -rf \"$BASH_REMATCH\"",
        "PWD=./a; cd ./b; rm -rf \"$PWD/x\"",
        "CDPATH=./a; cdpath=/etc/x; rm -rf \"$CDPATH\"",
        "manpath=./a; MANPATH=/etc/x; rm -rf \"$manpath\"",
        "typeset -T A a; A=./a; a=/etc/x; rm -rf \"$A\"",
        "local -T SC_A sc_a; SC_A=./a; sc_a=/etc/x; rm -rf \"$SC_A\"",
        "lsof -o 5v",
        "lsof -o 5Dw/etc/x",
        "lsof -r 2v",
    ] {
        assert!(!is_safe_command(line), "`{line}` was approved");
    }
}

#[test]
fn ordinary_values_and_numbers_are_judged_as_before() {
    for line in [
        "f=./a; rm -rf \"$f\"",
        "CDPATH=./a; echo \"$CDPATH\"",
        "lsof -o 5 ./a",
        "lsof -o5 ./a",
        "lsof -r 5",
        "lsof -o ./a",
    ] {
        assert!(is_safe_command(line), "`{line}` was refused");
    }
}
