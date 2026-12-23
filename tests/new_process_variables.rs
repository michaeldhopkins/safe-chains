//! A new process sees only exported variables, so its script cannot be judged with the line's values.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::is_safe_command as ok;

#[test]
fn a_child_script_does_not_read_the_lines_unexported_values() {
    for line in [
        "X=./a; bash -c 'touch \"$X/etc/x\"'",
        "X=./a; sh -c 'touch \"$X/etc/x\"'",
        "X=./a; zsh -c 'touch \"$X/etc/x\"'",
        "X=./a; timeout 5 bash -c 'touch \"$X/etc/x\"'",
        "X=./a; env bash -c 'touch \"$X/etc/x\"'",
        "X=./a; env -i bash -c 'touch \"$X/etc/x\"'",
        "X=./a; xargs sh -c 'touch \"$X/etc/x\"'",
        "X=./a; find . -exec sh -c 'touch \"$X/etc/x\"' \\;",
        "X=./a; fd a -x sh -c 'touch \"$X/etc/x\"'",
        "X=./a; hyperfine 'touch \"$X/etc/x\"'",
        "for X in ./a; do bash -c 'touch \"$X/etc/x\"'; done",
        "env -i bash -c 'ls \"$TMPDIR/x\"'",
        "env -u TMPDIR bash -c 'ls \"$TMPDIR/x\"'",
    ] {
        assert!(!ok(line), "{line}");
    }
}

#[test]
fn values_the_new_process_does_get_still_count() {
    for line in [
        "X=./a; cat \"$X\"", "X=./a; timeout 5 cat \"$X\"", "X=./a; env cat \"$X\"", "X=./a; find . -exec cat \"$X\" \\;",
        "X=./a; bash -c 'echo \"$X\"'", "X=./a; bash -c 'X=./b; touch \"$X\"'", "bash -c 'ls \"$TMPDIR/x\"'",
        "env -u FOO bash -c 'ls \"$TMPDIR/x\"'", "env -i bash -c 'ls \"$PWD/x\"'", "export X=./a; bash -c 'echo \"$X\"'",
        "X=./a bash -c 'echo \"$X\"'",
    ] {
        assert!(ok(line), "{line}");
    }
}
