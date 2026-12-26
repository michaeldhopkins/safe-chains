#[path = "support/isolate_home.rs"]
mod isolate_home;

use proptest::prelude::*;
use safe_chains::verdict::{SafetyLevel, Verdict};
use safe_chains::{command_verdict, command_verdict_in, is_safe_command};

fn no_looser(combined: Verdict, single: Verdict) -> bool {
    combined == combined.combine(single)
}

#[test]
fn fd_second_group_and_tail_options_are_judged() {
    for denied in [
        r"fd -x echo {} \; -x rm -rf /",
        r"fd -x echo {} \; -x rm -rf / \;",
        r"fd --exec echo {} \; --exec rm -rf /",
        r"fd -X echo {} \; -X rm -rf /",
        r"fd --exec-batch echo {} \; --exec-batch rm -rf /",
        r"fd -x echo {} \; -X echo {}",
        r"fd -X echo {} \; -x echo {}",
        r"fd -x echo {} \; -x",
        r"fd -x echo {} \; -x \;",
        r"fd -x \;",
        r"fd -x echo {} \; -Hx rm -rf /",
        r"fd -x echo {} \; --exec=rm",
        r"fd -x echo {} \; --exec-batch=rm",
        "fd -x cat {} + /etc/shadow",
        "fd -X cat {} + /etc/shadow",
        r"fd -x echo {} \; --evil",
        r"fd -x cat {} \; '' /etc",
        r"fd -x cat {} \; --search-path /etc",
        r"fd -x cat {} \; --search-path=/etc",
        r"fd -x cat {} \; --base-directory /etc",
        r"fd -x cat {} \; --base-directory=/etc",
        "fd --search-path=/etc -X cat",
        "fd --base-directory=/etc -X cat",
        "fd --base-directory /etc -x sh -c 'rm hosts' -- {}",
        "fd --base-directory .. -x sh -c 'rm x' -- {}",
        "fd --format -- -x rm -rf /",
        "fd --and -- -x rm -rf /",
        r"fd -x echo {} \; --format -- -x rm -rf /",
        r"fd -x echo {} \; --and -- -x rm -rf /",
        r#"fd -x echo "$SEP" -x rm -rf /"#,
        r"fd -x echo $SEP -x rm -rf /",
        "fd -x echo $SEP",
        "fd -x echo a$SEP",
        "fd -x echo * -x rm -rf /",
    ] {
        assert!(!is_safe_command(denied), "approved: {denied}");
    }

    assert_eq!(command_verdict(r"fd -x echo {} \; -x cat {}"), Verdict::Allowed(SafetyLevel::SafeRead));
    assert_eq!(command_verdict(r"fd -x echo {} \; -x rm {}"), Verdict::Allowed(SafetyLevel::SafeWrite));
    assert_eq!(command_verdict(r"fd -X echo {} \; -X cat {}"), Verdict::Allowed(SafetyLevel::SafeRead));
    assert_eq!(command_verdict(r"fd -x echo {} \; -e rs"), Verdict::Allowed(SafetyLevel::Inert));
    assert_eq!(command_verdict("fd -- -x"), Verdict::Allowed(SafetyLevel::Inert));
}

#[test]
fn fd_hidden_flag_after_semicolon_reaches_frozen_metadata() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().to_str().expect("utf-8 path").to_string();
    std::fs::create_dir_all(dir.path().join(".git/hooks")).expect("mkdir .git/hooks");
    std::fs::write(dir.path().join(".git/hooks/pre-commit"), "#!/bin/sh\n").expect("write hook");
    let ctx = safe_chains::pathctx::PathCtx::new(Some(root.clone()), safe_chains::pathctx::Root::Known(root), None);
    assert!(command_verdict_in("fd -x chmod +x {}", ctx.clone()).is_allowed());
    assert!(!command_verdict_in(r"fd -x chmod +x {} \; -H", ctx.clone()).is_allowed());
    assert!(!command_verdict_in(r"fd -x chmod +x {} \; --hidden", ctx).is_allowed());
}

#[test]
fn find_exec_plus_and_unclear_end_are_judged() {
    for denied in [
        r"find . -exec cat + /etc/shadow \;",
        r"find . -execdir cat + /etc/shadow \;",
        r"find . -exec grep root + /etc/shadow \;",
        r"find . -exec cat a{} + /etc/shadow \;",
        r"find . -exec cat + -name $(id) \;",
        "find . -exec",
        r"find . -exec \;",
        "find . -exec cat + /etc/shadow",
        r"find . -exec echo {} \; -exec rm -rf /",
        r"find . -exec echo {} + -exec rm -rf /",
        r#"find . -exec echo "$SEP" -exec rm -rf / \;"#,
        r#"find . -exec echo {} "$SEP" -exec rm -rf / \;"#,
        r"find . -exec echo $SEP -exec rm -rf / \;",
        r"find . -exec echo {} \; -exec rm -rf / \;",
        r"find . -exec echo {} + -exec rm -rf / \;",
        r"find . -execdir echo {} \; -execdir rm -rf / \;",
        r"find . -exec echo {} \; -ok rm {} \;",
        r"find . -exec echo {} \; -okdir rm {} \;",
        r"find . -ok echo {} \; -exec echo {} \;",
    ] {
        assert!(!is_safe_command(denied), "approved: {denied}");
    }

    assert_eq!(command_verdict(r"find . -exec echo {} \; -exec cat {} \;"), Verdict::Allowed(SafetyLevel::SafeRead));
    assert_eq!(command_verdict(r"find . -exec echo {} + -exec cat {} +"), Verdict::Allowed(SafetyLevel::SafeRead));
    assert_eq!(command_verdict(r"find . -exec echo + {} \;"), Verdict::Allowed(SafetyLevel::Inert));
}

#[test]
fn leaks_atexit_after_flag_value_separator_is_judged() {
    assert!(!is_safe_command("leaks -exclude -- --atExit -- rm -rf /"));
    assert!(!is_safe_command("leaks -exclude -- --atExit"));
    assert!(is_safe_command("leaks --atExit -- echo hi"));
}

const FIRST_GROUPS: &[&str] = &["echo {}", "wc -l {}", "cat {}", "rm {}", "echo a {}"];

const SECOND_GROUPS: &[&str] =
    &["echo {}", "wc -l {}", "cat {}", "rm {}", "rm -rf /", "cat /etc/shadow", "git push origin main", "sh -c 'rm -rf /'"];

proptest! {
    #[test]
    fn adding_a_second_group_is_never_looser_than_that_group_alone(
        first in prop::sample::select(FIRST_GROUPS),
        second in prop::sample::select(SECOND_GROUPS),
        fd_flag in prop::sample::select(vec!["-x", "--exec", "-X", "--exec-batch"]),
        find_flag in prop::sample::select(vec!["-exec", "-execdir"]),
        ok_flag in prop::sample::select(vec!["-ok", "-okdir"]),
        term1 in prop::sample::select(vec![r"\;", "+"]),
        term2 in prop::sample::select(vec![r"\;", "+"]),
    ) {
        let fd_first_alone = command_verdict(&format!("fd {fd_flag} {first}"));
        let fd_second_alone = command_verdict(&format!("fd {fd_flag} {second}"));
        let fd_both = command_verdict(&format!("fd {fd_flag} {first} \\; {fd_flag} {second}"));
        let fd_both_closed = command_verdict(&format!("fd {fd_flag} {first} \\; {fd_flag} {second} \\;"));
        prop_assert!(no_looser(fd_both, fd_second_alone), "fd {fd_flag} {first} ; {fd_flag} {second}: {fd_both:?} vs {fd_second_alone:?}");
        prop_assert!(no_looser(fd_both, fd_first_alone), "fd {fd_flag} {first} ; {fd_flag} {second}: {fd_both:?} vs {fd_first_alone:?}");
        prop_assert!(no_looser(fd_both_closed, fd_second_alone), "fd closed: {fd_both_closed:?} vs {fd_second_alone:?}");

        let find_first_alone = command_verdict(&format!("find . {find_flag} {first} {term1}"));
        let find_second_alone = command_verdict(&format!("find . {find_flag} {second} {term2}"));
        let find_both = command_verdict(&format!("find . {find_flag} {first} {term1} {find_flag} {second} {term2}"));
        prop_assert!(no_looser(find_both, find_second_alone), "find {find_flag}: {find_both:?} vs {find_second_alone:?}");
        prop_assert!(no_looser(find_both, find_first_alone), "find {find_flag}: {find_both:?} vs {find_first_alone:?}");

        let ok_alone = command_verdict(&format!("find . {ok_flag} {second} \\;"));
        let ok_both = command_verdict(&format!("find . -exec {first} \\; {ok_flag} {second} \\;"));
        prop_assert!(no_looser(ok_both, ok_alone), "find {ok_flag}: {ok_both:?} vs {ok_alone:?}");

        let parallel_alone = command_verdict(&format!("parallel {second} ::: a"));
        let parallel_both = command_verdict(&format!("parallel {first} ::: a ::: {second}"));
        prop_assert!(no_looser(parallel_both, parallel_alone), "parallel: {parallel_both:?} vs {parallel_alone:?}");

        let xargs_alone = command_verdict(&format!("echo ./a | xargs -I{{}} {second}"));
        let xargs_chained = command_verdict(&format!("echo ./a | xargs -I{{}} {first} && echo ./a | xargs -I{{}} {second}"));
        prop_assert!(no_looser(xargs_chained, xargs_alone), "xargs: {xargs_chained:?} vs {xargs_alone:?}");
    }
}
