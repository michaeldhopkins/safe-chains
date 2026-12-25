//! Some variables change without an assignment that names them, so the value a line gave one of
//! them is not the value a later word holds.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use proptest::prelude::*;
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
    for line in ["f=./a; rm -rf \"$f\"", "CDPATH=./a; echo \"$CDPATH\"", "lsof -o 5 ./a", "lsof -o5 ./a", "lsof -r 5", "lsof -o ./a"] {
        assert!(is_safe_command(line), "`{line}` was refused");
    }
}

#[test]
fn a_name_the_shell_sets_only_when_asked_keeps_the_scripts_value_until_it_is_asked() {
    for name in ["match", "MATCH", "reply", "REPLY", "argv"] {
        for line in [
            format!("{name}=./a; rm -rf \"${name}\""),
            format!("{name}=./a; find . -name x; rm -rf \"${name}\""),
            format!("{name}=./a; if true; then rm -rf \"${name}\"; fi"),
        ] {
            assert!(is_safe_command(&line), "`{line}` was refused");
        }
    }
}

#[test]
fn a_name_the_line_asks_the_shell_to_set_is_not_known() {
    for (name, setter) in [
        ("match", "[[ /etc/x =~ (.*) ]]"),
        ("MATCH", "[[ /etc/x =~ .* ]]"),
        ("match", "[[ /etc/x = (#b)(*) ]]"),
        ("match", "[[ /etc/passwd = (#ib)(*) ]]"),
        ("MATCH", "[[ /etc/passwd = (#im)* ]]"),
        ("match", "[[ /etc/passwd = (#bi)(*) ]]"),
        ("MATCH", "x=${y//(#m)*/z}"),
        ("match", "[[ /etc/x -regex-match (.*) ]]"),
        ("REPLY", "read <<< /etc/x"),
        ("REPLY", "r''ead <<< /etc/x"),
        ("REPLY", "c=read; $c <<< /etc/x"),
        ("REPLY", "select x in /etc/x; do break; done"),
        ("reply", "read -A <<< /etc/x"),
        ("reply", "vared -c x"),
        ("argv", "set -- /etc/x"),
        ("argv", "shift"),
        ("argv", "f() { rm -rf \"$argv\"; }; f /etc/x"),
        ("REPLY", ". ./env.sh"),
        ("match", "true && source ./env.sh"),
    ] {
        for line in
            [format!("{name}=./a; {setter}; rm -rf \"${name}\""), format!("{name}=./a; if true; then {setter}; rm -rf \"${name}\"; fi")]
        {
            assert!(!is_safe_command(&line), "`{line}` was approved");
        }
    }
    for line in [
        "match=./a; [[ /etc/passwd = (#ib)(*) ]]; rm -rf $match",
        "MATCH=./a; [[ /etc/passwd = (#im)* ]]; echo y > $MATCH",
        "match=./a; [[ /etc/passwd = (#bi)(*) ]]; echo y > $match",
        "match=./a; [[ /etc/passwd = (\"\"#b)(*) ]]; rm -rf $match",
        "match=./a; [[ /etc/passwd = (''#b)(*) ]]; rm -rf $match",
        "match=./a; [[ /etc/passwd = ($''#b)(*) ]]; rm -rf $match",
        "empty=\"\"; match=./a; [[ /etc/passwd = ($empty#b)(*) ]]; rm -rf $match",
        "MATCH=./a; [[ /etc/passwd = (\"\"#m)* ]]; rm -rf $MATCH",
    ] {
        assert!(!is_safe_command(line), "`{line}` was approved");
    }
    assert!(is_safe_command("match=./a; [[ /etc/passwd = (\\#b)(*) ]]; rm -rf $match"));
}

proptest! {
    #[test]
    fn any_zsh_pattern_flag_combination_marks_match_unknown(
        prefix in prop::sample::select(vec!["", "\"\"", "''", "$''", "\"\"''", "$empty", "\"$empty\""]),
        flags in "[a-zA-Z0-9]{1,5}",
        name in prop::sample::select(vec!["match", "MATCH"]),
    ) {
        let line = format!("{name}=./a; [[ /etc/passwd = ({prefix}#{flags})(*) ]]; rm -rf \"${name}\"");
        prop_assert!(!is_safe_command(&line), "`{}` was approved", line);
    }
}
