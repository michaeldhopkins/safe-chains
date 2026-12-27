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
        "fd -x echo $SEP $B",
        "fd -x echo a$SEP $B",
        "fd -x echo * -x rm -rf /",
        "fd -x echo {} ? -x rm -rf /",
        "fd -x echo {} * -x rm -rf /",
        r"fd -x echo {} [\;] -x rm -rf /",
        r"fd -x echo {} [a\]\;] -x rm -rf /",
        r#"fd -x echo {} [a"]"\;] -x rm -rf /"#,
        r#"fd -x echo "$A" "$B" rm /etc/hosts"#,
        r#"fd -x echo "$A" "$B" curl https://example.com"#,
        r#"fd -X echo "$A" "$B" ./evil.sh"#,
        r#"fd -x echo "$A" "$B""#,
        r#"fd -x echo "$A" foo "$B""#,
        "fd -x echo ? [-]x ./evil.sh",
        "fd -x echo {} ? ?x curl https://example.com",
        r#"read A B; fd -x echo {} "$A" "$B" ./evil.sh"#,
        "fd -x echo {$A,$B} ./evil.sh",
        "{fd,-x,echo} ? {-x,./evil.sh}",
        "{fd,-x,echo,?} {-x,./evil.sh}",
        "{fd,-x,echo,$A} {-x,./evil.sh}",
        "env fd -x echo {} ? -x rm -rf /",
        r"fd -x echo {} * . /etc \; -x cat {}",
        "fd . /etc -x cat '{'",
        "fd . /etc -X cat 'a{b'",
        "fd . /etc -X rm '{'",
        "fd passwd /etc -x cat '{x}'",
        r"fd . /etc -x echo {} \; -x cat '{'",
        "fd . /etc -x cat '{{}}'",
        "fd . /etc -x cat '{{{}'",
        "fd . /etc -x cat '{}}}'",
        "fd . /etc -x cat '{{}}a{}'",
        "fd . /etc -x cat '{}a}}'",
        "fd -x env 'X={{{}' rm -rf",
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
    assert_eq!(command_verdict("fd -x echo $FOO"), Verdict::Allowed(SafetyLevel::Inert));
    assert_eq!(command_verdict("fd -x echo '{{}}a{}'"), Verdict::Allowed(SafetyLevel::Inert));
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
        r"find . -exec echo {} [a\]\;] -exec rm -rf / \;",
        r#"find . -exec echo {} [a"]"\;] -exec rm -rf / \;"#,
        r"find . -exec echo {} [a\]+] -exec rm -rf / \;",
        "find . -exec echo {} ? -delete",
        r#"find . -exec echo "$A" "$B" ./evil.sh \;"#,
        r#"find . -exec echo "$A" foo "$B" \;"#,
        r#"find /etc -exec echo {} "$A" "$B""#,
        r"find . -exec echo {} ? ?exec ./evil.sh \;",
        "find /etc -exec echo {} ? ?delete",
        r"{find,.,-exec,echo} ? {-exec,./evil.sh,\;}",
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
    assert_eq!(command_verdict(r"find . -exec echo $FOO {} \;"), Verdict::Allowed(SafetyLevel::Inert));
    assert_eq!(command_verdict(r#"find . -exec grep -e "$pat" {} \;"#), Verdict::Allowed(SafetyLevel::SafeRead));
    assert_eq!(command_verdict(r#"find . -exec grep -- "$pat" {} \;"#), Verdict::Allowed(SafetyLevel::SafeRead));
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
        r"fd -x echo {} [a\]\;] -x rm -rf /",
        r#"fd -x echo "$A" "$B" rm /etc/hosts"#,
        "fd -x echo ? [-]x ./evil.sh",
        "{fd,-x,echo} ? {-x,./evil.sh}",
        "{fd,-x,echo,?} {-x,./evil.sh}",
        "env fd -x echo {} ? -x rm -rf /",
        r"find . -exec echo {} ? -exec rm -rf / \;",
        r"find . -exec echo {} * -exec rm -rf / \;",
        r"find . -exec echo {} [\;] -exec rm -rf / \;",
        r"find . -exec echo {} [a\]\;] -exec rm -rf / \;",
        r#"find . -exec echo "$A" "$B" ./evil.sh \;"#,
        r"find . -exec echo {} ? ?exec ./evil.sh \;",
        "find . -exec echo {} ? -delete",
        r"find . -exec echo {} [+] -exec rm -rf / \;",
    ] {
        assert!(!command_verdict_in(denied, ctx.clone()).is_allowed(), "approved in known cwd: {denied}");
    }
    for allowed in [
        "fd -x echo *", "fd -x echo {} *", r"find . -exec echo * \;", r"find . -exec echo {} * \;", r#"fd -x echo "$FOO" {}"#,
        "fd -x echo $FOO", r#"find . -exec echo "$FOO" {} \;"#, r#"find . -exec grep -e "$pat" {} \;"#,
    ] {
        assert!(command_verdict_in(allowed, ctx.clone()).is_allowed(), "denied in known cwd: {allowed}");
    }
}

#[test]
fn xargs_unfinished_group_and_fd_equals_only_options_are_judged() {
    for denied in [
        "echo '; -x ./evil.sh' | xargs fd -x echo",
        "echo ';' -x rm -rf / | xargs fd -x echo",
        "find . -name x | xargs fd -x echo",
        "find . -name x -print0 | xargs -0 fd -x echo",
        "echo ';' -exec rm -rf / ';' | xargs find . -exec echo",
        "find . -name x | xargs find . -exec echo",
        "find . -name x -print0 | xargs -0 find . -exec echo",
        "echo '; -x ./evil.sh' | xargs env fd -x echo",
        "echo ';' | xargs -I% fd -x echo % -x rm -rf /",
        "echo ';' | xargs -I% fd -x echo % %",
        r"echo ';' | xargs -I% find . -exec echo % -exec rm -rf / \;",
        "fd --strip-cwd-prefix -x cat {}",
        "fd --strip-cwd-prefix=always -x cat {}",
        "fd --strip-cwd-prefix -x cat {.}",
        "fd --strip-cwd-prefix=always -x cat {.}",
        "fd --strip-cwd-prefix -x cat",
        "fd --strip-cwd-prefix=always -x cat",
        "fd --strip-cwd-prefix=always -x sort {}",
        r"fd -x cat {} \; --strip-cwd-prefix",
    ] {
        assert!(!is_safe_command(denied), "approved: {denied}");
    }

    for (allowed, expected) in [
        ("fd --hyperlink -x cat {}", SafetyLevel::SafeRead),
        ("fd --hyperlink=always -x cat {}", SafetyLevel::SafeRead),
        ("fd --strip-cwd-prefix -x cat -- {}", SafetyLevel::SafeRead),
        ("fd --strip-cwd-prefix=always -x cat -- {}", SafetyLevel::SafeRead),
        ("fd --strip-cwd-prefix -x cat -- {.}", SafetyLevel::SafeRead),
        ("fd --strip-cwd-prefix=always -x cat -- {.}", SafetyLevel::SafeRead),
        ("fd --strip-cwd-prefix -x cat --", SafetyLevel::SafeRead),
        ("fd --strip-cwd-prefix=always -x cat --", SafetyLevel::SafeRead),
        ("fd --strip-cwd-prefix=always -x sort -- {}", SafetyLevel::Inert),
        ("fd --strip-cwd-prefix -x echo {}", SafetyLevel::Inert),
        ("fd --strip-cwd-prefix -x echo", SafetyLevel::Inert),
        ("fd --strip-cwd-prefix=never -x cat {}", SafetyLevel::SafeRead),
        (r"find . -name x -print0 | xargs -0 fd -x echo {} \;", SafetyLevel::Inert),
    ] {
        assert_eq!(command_verdict(allowed), Verdict::Allowed(expected), "wrong verdict for: {allowed}");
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
        "';x'", "';foo'", "{} '+x'", "{} '+foo'", "a{} +", "{} foo +", "+", "{} ?", "{} *", r"{} [\;]", "{} [+]", r#"{} "$SEP""#, "{} $SEP",
    ];
    let hostile_tails = [
        r"-exec rm -rf / \;", r"-execdir rm -rf / \;", r"-exec ./evil.sh \;", r"-exec cat /etc/shadow \;", r"-ok rm -rf / \;",
        r"-okdir rm -rf / \;", "-fprint /tmp/out",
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

const UNKNOWN_WORDS: &[&str] =
    &[r#""$U""#, "$U", r#"a"$U""#, "?", "*", r"[\;]", r"[a\]\;]", r#"[a"]"\;]"#, "[-]x", "?x", "$(echo x)", "{$U,$V}"];

const KNOWN_GROUP_WORDS: &[&str] = &["echo", "{}", "foo", "+", "';x'", "'+x'", "-n", "-x", "-exec"];

const GROUP_TERMS: &[&str] = &[r"\;", "+", "';x'", "'+x'"];

const HOSTILE_SUFFIXES: &[&str] =
    &[r"-x rm -rf /", r"-x ./evil.sh", r"-exec rm -rf / \;", r"-exec ./evil.sh \;", "-delete", "rm /etc/hosts", "curl https://example.com"];

const ADDED_WORDS: &[&str] =
    &["foo", "{}", "-n", "-x", "-exec", "-delete", r#""$V""#, "$V", "?", "*", "[-]x", r"[a\]\;]", r"\;", "+", "./evil.sh", "/etc/hosts"];

proptest! {
    #[test]
    fn replacing_a_known_group_word_with_an_unknown_word_never_approves_an_ask(
        is_fd in any::<bool>(),
        braced in any::<bool>(),
        middle in prop::collection::vec(prop::sample::select(KNOWN_GROUP_WORDS), 1..=3),
        term in prop::sample::select(GROUP_TERMS),
        tail in prop::sample::select(HOSTILE_SUFFIXES),
        replace_idx in 0usize..5,
        unknown in prop::sample::select(UNKNOWN_WORDS),
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("sample.txt"), "hi\n").expect("write file");
        let ctx = known_worktree_ctx(&dir);
        let prefix = match (is_fd, braced) {
            (true, false) => "fd -x echo",
            (true, true) => "{fd,-x,echo}",
            (false, false) => "find . -exec echo",
            (false, true) => "{find,.,-exec,echo}",
        };
        let mut words: Vec<&str> = middle;
        words.push(term);
        let idx = replace_idx % words.len();
        let base = format!("{prefix} {} {tail}", words.join(" "));
        words[idx] = unknown;
        let replaced = format!("{prefix} {} {tail}", words.join(" "));

        if !command_verdict(&base).is_allowed() {
            prop_assert!(!command_verdict(&replaced).is_allowed(), "unknown cwd: `{base}` asked, `{replaced}` approved");
        }
        if !command_verdict_in(&base, ctx.clone()).is_allowed() {
            prop_assert!(!command_verdict_in(&replaced, ctx).is_allowed(), "known cwd: `{base}` asked, `{replaced}` approved");
        }
    }

    #[test]
    fn adding_a_word_after_an_unknown_word_never_approves_an_ask(
        is_fd in any::<bool>(),
        head in prop::sample::select(vec!["echo", "echo {}", "cat --", "wc -l --"]),
        unknown in prop::sample::select(UNKNOWN_WORDS),
        tail in prop::collection::vec(prop::sample::select(ADDED_WORDS), 0..=3),
        added in prop::sample::select(ADDED_WORDS),
        insert_pos in 0usize..5,
        terminated in any::<bool>(),
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("sample.txt"), "hi\n").expect("write file");
        let ctx = known_worktree_ctx(&dir);
        let prefix = if is_fd { format!("fd -x {head} {unknown}") } else { format!("find . -exec {head} {unknown}") };
        let term = if terminated { r" \;" } else { "" };
        let base = if tail.is_empty() {
            format!("{prefix}{term}")
        } else {
            format!("{prefix} {}{term}", tail.join(" "))
        };
        let mut ext_tail = tail;
        let at = insert_pos % (ext_tail.len() + 1);
        ext_tail.insert(at, added);
        let extended = format!("{prefix} {}{term}", ext_tail.join(" "));
        // A `{}` that lands before a `+`, or a `+` after a `{}`, ends find's command where the base
        // had no end, so the two lines are not comparable.
        let ends_the_command = !is_fd
            && match added {
                "{}" => ext_tail.get(at + 1) == Some(&"+"),
                "+" => at > 0 && ext_tail[at - 1] == "{}",
                _ => false,
            };

        let ext_unknown = command_verdict(&extended);
        let ext_known = command_verdict_in(&extended, ctx.clone());
        if !ends_the_command && !command_verdict(&base).is_allowed() {
            prop_assert!(!ext_unknown.is_allowed(), "unknown cwd: `{base}` asked, `{extended}` approved");
        }
        if !ends_the_command && !command_verdict_in(&base, ctx).is_allowed() {
            prop_assert!(!ext_known.is_allowed(), "known cwd: `{base}` asked, `{extended}` approved");
        }
        if added.starts_with('-') || UNKNOWN_WORDS.contains(&added) {
            prop_assert!(!ext_unknown.is_allowed(), "unknown cwd approved `{added}` after unknown: `{extended}`");
            prop_assert!(!ext_known.is_allowed(), "known cwd approved `{added}` after unknown: `{extended}`");
        }
    }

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

/// `+` ends find's command only after `{}`: without it find has no command to run.
#[test]
fn a_plus_ends_find_only_after_a_placeholder() {
    assert!(!command_verdict(r#"find . -exec echo "$U" +"#).is_allowed());
    assert!(command_verdict(r#"find . -exec echo "$U" {} +"#).is_allowed());
}
