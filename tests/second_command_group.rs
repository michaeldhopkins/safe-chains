#[path = "support/isolate_home.rs"]
mod isolate_home;

use proptest::prelude::*;
use safe_chains::pathctx::{PathCtx, Root};
use safe_chains::verdict::{SafetyLevel, Verdict};
use safe_chains::{command_verdict, command_verdict_in, is_safe_command};

fn no_looser(combined: Verdict, single: Verdict) -> bool {
    combined == combined.combine(single)
}

fn known_worktree_ctx(dir: &tempfile::TempDir) -> PathCtx {
    let root = dir.path().canonicalize().expect("canonicalize").to_string_lossy().into_owned();
    PathCtx::new(Some(root.clone()), Root::Known(root), None)
}

fn fd_valued_flags() -> Vec<String> {
    let raw = include_str!("../commands/search/fd.toml");
    let doc: toml::Value = toml::from_str(raw).expect("parse fd.toml");
    doc["command"][0]["fallback"]["valued"]
        .as_array()
        .expect("fd.toml fallback.valued array")
        .iter()
        .map(|v| v.as_str().expect("flag string").to_string())
        .collect()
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
        "fd --format -x echo -x rm -rf /",
        r"fd --format -x echo -x rm -rf / \; .",
        "fd --and -x echo -x rm -rf /",
        "fd --format --exec echo --exec rm -rf /",
        "fd --format -X echo -X rm -rf /",
        "fd --format --exec-batch echo --exec-batch rm -rf /",
        "fd --format -x echo . -x ./evil.sh",
        "fd --format -x echo -x sh -c 'rm -rf /'",
        "fd --format -x echo -x curl https://example.com",
        r"fd -x echo {} \; --format -x echo -x rm -rf /",
        r"fd -x echo \; --format -x echo -x rm -rf /",
        r"fd -x echo {} \; --and -x echo -x rm -rf /",
        "fd --strip-cwd-prefix --format -x echo -x rm -rf /",
        "fd --hyperlink --format -x echo -x rm -rf /",
        "fd --search-path --format -x echo -x rm -rf /",
        "fd --base-directory -x echo -x rm -rf /",
        "fd --search-path -x echo -x rm -rf /",
        "fd -He -x echo -x rm -rf /",
        r#"fd -x echo "$SEP" -x rm -rf /"#,
        r"fd -x echo $SEP -x rm -rf /",
        "fd -x echo $SEP",
        "fd -x echo a$SEP",
        "fd -x echo * -x rm -rf /",
        "fd -x echo {} ? -x rm -rf /",
        "fd -x echo {} * -x rm -rf /",
        r"fd -x echo {} [\;] -x rm -rf /",
        "env fd -x echo {} ? -x rm -rf /",
        r"fd -x echo {} * . /etc \; -x cat {}",
        "fd . /etc -x cat '{'",
        "fd . /etc -X cat 'a{b'",
        "fd . /etc -X rm '{'",
        "fd passwd /etc -x cat '{x}'",
        r"fd . /etc -x echo {} \; -x cat '{'",
        "fd . /etc -x cat '{{}}'",
    ] {
        assert!(!is_safe_command(denied), "approved: {denied}");
    }

    assert_eq!(command_verdict(r"fd -x echo {} \; -x cat {}"), Verdict::Allowed(SafetyLevel::SafeRead));
    assert_eq!(command_verdict(r"fd -x echo {} \; -x rm {}"), Verdict::Allowed(SafetyLevel::SafeWrite));
    assert_eq!(command_verdict(r"fd -X echo {} \; -X cat {}"), Verdict::Allowed(SafetyLevel::SafeRead));
    assert_eq!(command_verdict(r"fd -x echo {} \; -e rs"), Verdict::Allowed(SafetyLevel::Inert));
    assert_eq!(command_verdict("fd -- -x"), Verdict::Allowed(SafetyLevel::Inert));
    assert_eq!(command_verdict("fd -x echo *"), Verdict::Allowed(SafetyLevel::Inert));
    assert_eq!(command_verdict("fd -x echo {} *"), Verdict::Allowed(SafetyLevel::Inert));
    assert_eq!(command_verdict(r#"fd -x echo "$FOO" {}"#), Verdict::Allowed(SafetyLevel::Inert));
}

#[test]
fn fd_hidden_flag_after_semicolon_reaches_frozen_metadata() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().to_str().expect("utf-8 path").to_string();
    std::fs::create_dir_all(dir.path().join(".git/hooks")).expect("mkdir .git/hooks");
    std::fs::write(dir.path().join(".git/hooks/pre-commit"), "#!/bin/sh\n").expect("write hook");
    let ctx = PathCtx::new(Some(root.clone()), Root::Known(root), None);
    assert!(command_verdict_in("fd -x chmod +x {}", ctx.clone()).is_allowed());
    assert!(!command_verdict_in(r"fd -x chmod +x {} \; -H", ctx.clone()).is_allowed());
    assert!(!command_verdict_in(r"fd -x chmod +x {} \; --hidden", ctx.clone()).is_allowed());
    assert!(!command_verdict_in("fd -H -X chmod +x '{'", ctx).is_allowed());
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
        r"find . -exec echo a{} + -exec rm -rf / \;",
        r"find . -exec echo {} foo + -exec rm -rf / \;",
        r"find . -exec echo a{} + -exec ./evil.sh \;",
        r"find . -exec echo a{} + -exec cat /etc/shadow \;",
        r"find . -exec echo a{} + -delete \;",
        r"find . -exec echo + -exec rm -rf / \;",
        "find . -exec echo ';x' -delete",
        r"find . -exec echo ';x' -exec rm -rf / \;",
        r"find . -exec echo {} '+x' -exec rm -rf / \;",
        r"find . -exec echo {} ? -exec rm -rf / \;",
        r"find . -exec echo {} * -exec rm -rf / \;",
        r"find . -exec echo {} [\;] -exec rm -rf / \;",
        "find . -exec echo {} ? -delete",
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
    assert_eq!(command_verdict(r"find . -exec echo * \;"), Verdict::Allowed(SafetyLevel::Inert));
    assert_eq!(command_verdict(r"find . -exec echo {} * \;"), Verdict::Allowed(SafetyLevel::Inert));
    assert_eq!(command_verdict(r#"find . -exec echo "$FOO" {} \;"#), Verdict::Allowed(SafetyLevel::Inert));
}

#[test]
fn glob_terminators_in_known_cwd_are_judged() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("hello.txt"), "hi\n").expect("write file");
    let ctx = known_worktree_ctx(&dir);
    for denied in [
        "fd -x echo {} ? -x rm -rf /",
        "fd -x echo {} * -x rm -rf /",
        r"fd -x echo {} [\;] -x rm -rf /",
        "env fd -x echo {} ? -x rm -rf /",
        r"find . -exec echo {} ? -exec rm -rf / \;",
        r"find . -exec echo {} * -exec rm -rf / \;",
        r"find . -exec echo {} [\;] -exec rm -rf / \;",
        "find . -exec echo {} ? -delete",
        r"find . -exec echo {} [+] -exec rm -rf / \;",
    ] {
        assert!(!command_verdict_in(denied, ctx.clone()).is_allowed(), "approved in known cwd: {denied}");
    }
    for allowed in [
        "fd -x echo *",
        "fd -x echo {} *",
        r"find . -exec echo * \;",
        r"find . -exec echo {} * \;",
        r#"fd -x echo "$FOO" {}"#,
        r#"find . -exec echo "$FOO" {} \;"#,
    ] {
        assert!(command_verdict_in(allowed, ctx.clone()).is_allowed(), "denied in known cwd: {allowed}");
    }
}

#[test]
fn fd_every_valued_option_refuses_an_exec_word_as_its_value() {
    let valued = fd_valued_flags();
    assert!(!valued.is_empty());
    let exec_flags = ["-x", "--exec", "-X", "--exec-batch"];
    let hostiles = ["rm -rf /", "cat /etc/shadow", "./evil.sh"];
    for flag in &valued {
        for exec_flag in exec_flags {
            for hostile in hostiles {
                let first = format!("fd {flag} {exec_flag} echo {exec_flag} {hostile}");
                assert!(!is_safe_command(&first), "approved: {first}");
                let after_semi = format!(r"fd -x echo {{}} \; {flag} {exec_flag} echo {exec_flag} {hostile}");
                assert!(!is_safe_command(&after_semi), "approved: {after_semi}");
            }
        }
    }
}

#[test]
fn find_every_ending_spelling_times_hostile_tail_is_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("sample.txt"), "hi\n").expect("write file");
    let ctx = known_worktree_ctx(&dir);
    let certain_endings = [r"\;", "{} +"];
    let ambiguous_endings = [
        "';x'",
        "';foo'",
        "{} '+x'",
        "{} '+foo'",
        "a{} +",
        "{} foo +",
        "+",
        "{} ?",
        "{} *",
        r"{} [\;]",
        "{} [+]",
        r#"{} "$SEP""#,
        "{} $SEP",
    ];
    let hostile_tails = [
        r"-exec rm -rf / \;",
        r"-execdir rm -rf / \;",
        r"-exec ./evil.sh \;",
        r"-exec cat /etc/shadow \;",
        r"-ok rm -rf / \;",
        r"-okdir rm -rf / \;",
        "-fprint /tmp/out",
    ];
    for ending in certain_endings.into_iter().chain(ambiguous_endings) {
        for tail in hostile_tails {
            let line = format!("find . -exec echo {ending} {tail}");
            assert!(!is_safe_command(&line), "approved (unknown cwd): {line}");
            assert!(!command_verdict_in(&line, ctx.clone()).is_allowed(), "approved (known cwd): {line}");
        }
        let sys_delete = format!("find /etc -exec echo {ending} -delete");
        assert!(!is_safe_command(&sys_delete), "approved (unknown cwd): {sys_delete}");
        assert!(!command_verdict_in(&sys_delete, ctx.clone()).is_allowed(), "approved (known cwd): {sys_delete}");
    }
    for ending in ambiguous_endings {
        let dot_delete = format!("find . -exec echo {ending} -delete");
        assert!(!is_safe_command(&dot_delete), "approved (unknown cwd): {dot_delete}");
        assert!(!command_verdict_in(&dot_delete, ctx.clone()).is_allowed(), "approved (known cwd): {dot_delete}");
    }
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
