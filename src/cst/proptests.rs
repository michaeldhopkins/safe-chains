use super::sub_close::find_sub_close;
use super::*;
use proptest::prelude::*;

const SHELL_KEYWORDS: &[&str] =
    &["do", "done", "for", "while", "until", "if", "then", "elif", "else", "fi", "in", "case", "esac", "select", "function"];

fn starts_with_keyword(s: &str) -> bool {
    SHELL_KEYWORDS
        .iter()
        .any(|kw| s.starts_with(kw) && !s.as_bytes().get(kw.len()).is_some_and(|&b| b.is_ascii_alphanumeric() || b == b'_'))
}

fn arb_shell_word() -> impl Strategy<Value = String> {
    prop::string::string_regex("[a-zA-Z0-9_./-]+")
        .expect("valid regex")
        .prop_filter("must not look like a shell keyword", |s| !starts_with_keyword(s))
}

fn arb_env_name() -> impl Strategy<Value = String> {
    prop::string::string_regex("[A-Z_][A-Z0-9_]{0,5}").expect("valid regex")
}

fn arb_word(depth: u32) -> BoxedStrategy<Word> {
    prop::collection::vec(arb_word_part(depth), 1..3).prop_map(Word).boxed()
}

fn arb_word_part(depth: u32) -> BoxedStrategy<WordPart> {
    let leaf = prop_oneof![
        arb_shell_word().prop_map(WordPart::Lit),
        arb_shell_word().prop_map(WordPart::SQuote),
        prop::char::range('a', 'z').prop_map(WordPart::Escape),
    ];

    if depth == 0 {
        return leaf.boxed();
    }

    prop_oneof![
        3 => arb_shell_word().prop_map(WordPart::Lit),
        2 => arb_shell_word().prop_map(WordPart::SQuote),
        1 => arb_dq_word(depth - 1).prop_map(WordPart::DQuote),
        1 => arb_script(depth - 1).prop_map(WordPart::CmdSub),
    ]
    .boxed()
}

fn arb_dq_word(depth: u32) -> BoxedStrategy<Word> {
    prop::collection::vec(arb_dq_part(depth), 1..3).prop_map(Word).boxed()
}

fn arb_dq_part(depth: u32) -> BoxedStrategy<WordPart> {
    let leaf = prop_oneof![
        arb_shell_word().prop_map(WordPart::Lit),
        prop_oneof![Just('"'), Just('\\'), Just('$'), Just('`')].prop_map(WordPart::Escape),
    ];

    if depth == 0 {
        return leaf.boxed();
    }

    prop_oneof![
        3 => arb_shell_word().prop_map(WordPart::Lit),
        1 => arb_script(depth - 1).prop_map(WordPart::CmdSub),
    ]
    .boxed()
}

fn arb_heredoc_delimiter() -> impl Strategy<Value = String> {
    prop::string::string_regex("[A-Z_][A-Z0-9_]{0,5}").expect("valid regex")
}

fn arb_write_mode() -> impl Strategy<Value = WriteMode> {
    prop_oneof![
        Just(WriteMode::Truncate),
        Just(WriteMode::Append),
        Just(WriteMode::Clobber),
        Just(WriteMode::TruncateBoth),
        Just(WriteMode::AppendBoth),
    ]
}

fn arb_redir() -> BoxedStrategy<Redir> {
    prop_oneof![
        // `&>`/`&>>` carry no descriptor, so they are generated only with fd 1 — the shape the
        // parser can produce and the renderer can round-trip.
        (0..3u32, arb_word(0), arb_write_mode()).prop_map(|(fd, target, mode)| {
            let both = matches!(mode, WriteMode::TruncateBoth | WriteMode::AppendBoth);
            Redir::Write { fd: if both { 1 } else { fd }, target, mode }
        }),
        (0..3u32, arb_word(0)).prop_map(|(fd, target)| Redir::Read { fd, target }),
        arb_word(0).prop_map(Redir::HereStr),
        (arb_heredoc_delimiter(), any::<bool>())
            .prop_map(|(delimiter, strip_tabs)| { Redir::HereDoc { delimiter, strip_tabs, body: Word(Vec::new()) } }),
        (0..3u32, prop_oneof!["0", "1", "2", "-"].prop_map(String::from)).prop_map(|(src, dst)| Redir::DupFd { src, dst }),
    ]
    .boxed()
}

fn arb_simple_cmd(depth: u32) -> BoxedStrategy<SimpleCmd> {
    let word_strat = arb_word(depth);
    (
        prop::collection::vec((arb_env_name(), arb_word(0)), 0..2),
        prop::collection::vec(word_strat, 1..4),
        prop::collection::vec(arb_redir(), 0..2),
    )
        .prop_map(|(env, words, redirs)| SimpleCmd { env, words, redirs })
        // Each part is filtered on its own, but `Lit("d"), Lit("o")` still renders as `do`.
        .prop_filter("command word must not render as a shell keyword", |cmd| {
            let leading: String = cmd.words[0]
                .0
                .iter()
                .map_while(|p| if let WordPart::Lit(s) = p { Some(s.as_str()) } else { None })
                .collect();
            !starts_with_keyword(&leading)
        })
        .boxed()
}

fn arb_cmd(depth: u32) -> BoxedStrategy<Cmd> {
    if depth == 0 {
        return arb_simple_cmd(0).prop_map(Cmd::Simple).boxed();
    }

    prop_oneof![
        4 => arb_simple_cmd(depth).prop_map(Cmd::Simple),
        1 => arb_script(depth - 1).prop_map(|body| Cmd::Subshell { body, redirs: vec![] }),
        1 => (
            arb_env_name(),
            prop::collection::vec(arb_word(0), 1..3),
            arb_script(depth - 1),
        ).prop_map(|(var, items, body)| Cmd::For { var, items, body, redirs: vec![] }),
        1 => (arb_script(depth - 1), arb_script(depth - 1))
            .prop_map(|(cond, body)| Cmd::While { cond, body, redirs: vec![] }),
        1 => (
            prop::collection::vec(
                (arb_script(depth - 1), arb_script(depth - 1))
                    .prop_map(|(cond, body)| Branch { cond, body }),
                1..3,
            ),
            prop::option::of(arb_script(depth - 1)),
        ).prop_map(|(branches, else_body)| Cmd::If { branches, else_body, redirs: vec![] }),
        1 => prop::collection::vec(arb_word(0), 1..4)
            .prop_map(|words| Cmd::DoubleBracket { words, redirs: vec![] }),
        1 => (
            arb_word(0),
            prop::collection::vec(
                (prop::collection::vec(arb_case_pattern(), 1..3), arb_script(depth - 1))
                    .prop_map(|(patterns, body)| CaseArm { patterns, body }),
                1..3,
            ),
        ).prop_map(|(subject, arms)| Cmd::Case { subject, arms, redirs: vec![] }),
        1 => (arb_func_name(), arb_script(depth - 1))
            .prop_map(|(name, body)| Cmd::FunctionDef { name, body }),
    ]
    .boxed()
}

/// A case-arm pattern: a glob word carrying no `|` or `)`, which are the arm's own delimiters and
/// would re-parse as structure rather than as part of the pattern.
fn arb_case_pattern() -> impl Strategy<Value = Word> {
    prop::string::string_regex("[a-z*?][a-z0-9*?.-]{0,5}")
        .expect("valid regex")
        // Arms render without a leading `(`, so a pattern of `esac` would close the case.
        .prop_filter("not a shell keyword", |s| !starts_with_keyword(s))
        .prop_map(|s| Word(vec![WordPart::Lit(s)]))
}

/// A function name: an identifier that isn't a shell keyword (so `for(){…}` isn't generated, keeping
/// the roundtrip unambiguous with the keyword-compound parsers).
fn arb_func_name() -> impl Strategy<Value = String> {
    prop::string::string_regex("[a-z][a-z0-9_]{0,7}")
        .expect("valid regex")
        .prop_filter("not a shell keyword", |s| !starts_with_keyword(s))
}

/// A path value spanning safe (in-workspace) and hot (system/home/parent/credential) loci, with no
/// `$` or shell-special chars so it drops cleanly into both the `VAR=…` and the expanded command.
fn arb_locus_value() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("./data".to_string()),
        Just("sub/dir".to_string()),
        Just("/work/inside".to_string()),
        Just("/etc".to_string()),
        Just("/var/log".to_string()),
        Just("../outside".to_string()),
        Just("~/.ssh".to_string()),
        Just("/Users/x/.aws".to_string()),
        prop::string::string_regex("[a-z][a-z0-9_./-]{0,10}").expect("valid regex"),
    ]
}

fn arb_pipeline(depth: u32) -> BoxedStrategy<Pipeline> {
    (any::<bool>(), prop::collection::vec(arb_cmd(depth), 1..3))
        .prop_map(|(bang, commands)| Pipeline { bang, commands })
        .boxed()
}

fn arb_list_op() -> impl Strategy<Value = ListOp> {
    prop_oneof![Just(ListOp::And), Just(ListOp::Or), Just(ListOp::Semi), Just(ListOp::Amp),]
}

fn arb_stmt(depth: u32) -> BoxedStrategy<Stmt> {
    (arb_pipeline(depth), prop::option::of(arb_list_op()))
        .prop_map(|(pipeline, op)| Stmt { pipeline, op })
        .boxed()
}

pub(super) fn arb_script(depth: u32) -> BoxedStrategy<Script> {
    prop::collection::vec(arb_stmt(depth), 1..3)
        .prop_map(|mut stmts| {
            let len = stmts.len();
            for (i, stmt) in stmts.iter_mut().enumerate() {
                if i == len - 1 {
                    stmt.op = None;
                } else if stmt.op.is_none() {
                    stmt.op = Some(ListOp::Semi);
                }
            }
            Script(stmts)
        })
        .boxed()
}

fn arb_dev_null_word() -> impl Strategy<Value = Word> {
    Just(Word(vec![WordPart::Lit("/dev/null".to_string())]))
}

fn arb_safe_redir() -> BoxedStrategy<Redir> {
    prop_oneof![
        (0..3u32, arb_dev_null_word(), arb_write_mode()).prop_map(|(fd, target, mode)| { Redir::Write { fd, target, mode } }),
        (0..3u32, arb_dev_null_word()).prop_map(|(fd, target)| Redir::Read { fd, target }),
        arb_word(0).prop_map(Redir::HereStr),
        (arb_heredoc_delimiter(), any::<bool>())
            .prop_map(|(delimiter, strip_tabs)| { Redir::HereDoc { delimiter, strip_tabs, body: Word(Vec::new()) } }),
        (0..3u32, prop_oneof!["0", "1", "2"].prop_map(String::from)).prop_map(|(src, dst)| Redir::DupFd { src, dst }),
    ]
    .boxed()
}

fn unsafe_rm() -> Cmd {
    Cmd::Simple(SimpleCmd {
        env: vec![],
        words: vec![Word(vec![WordPart::Lit("rm".into())]), Word(vec![WordPart::Lit("-rf".into())]), Word(vec![WordPart::Lit("/".into())])],
        redirs: vec![],
    })
}

fn unsafe_script() -> Script {
    Script(vec![Stmt { pipeline: Pipeline { bang: false, commands: vec![unsafe_rm()] }, op: None }])
}

fn inject_unsafe_into_pipeline(pipeline: &Pipeline, pos: usize) -> Pipeline {
    let mut commands = pipeline.commands.clone();
    let idx = pos % (commands.len() + 1);
    commands.insert(idx, unsafe_rm());
    Pipeline { bang: pipeline.bang, commands }
}

fn inject_unsafe_into_script(script: &Script, pos: usize) -> Script {
    if script.0.is_empty() {
        return Script(vec![Stmt { pipeline: Pipeline { bang: false, commands: vec![unsafe_rm()] }, op: None }]);
    }
    let stmt_idx = pos % script.0.len();
    let mut stmts = script.0.clone();
    stmts[stmt_idx].pipeline = inject_unsafe_into_pipeline(&stmts[stmt_idx].pipeline, pos / 2);
    Script(stmts)
}

proptest! {
    #[test]
    fn roundtrip(script in arb_script(2)) {
        let normalized = script.normalize();
        let rendered = normalized.to_string();
        let parsed = parse(&rendered);
        prop_assert!(
            parsed.is_some(),
            "failed to parse rendered script: {rendered}"
        );
        prop_assert_eq!(parsed.unwrap(), normalized);
    }

    #[test]
    fn eval_determinism(word in arb_word(2)) {
        let a = word.eval();
        let b = word.eval();
        prop_assert_eq!(a, b);
    }

    /// Defining a function judges its body as the commands it runs: an unsafe body is Denied, and
    /// a non-shadowing harmless body agrees with classifying its script directly.
    #[test]
    fn function_definition_is_judged_as_its_body(script in arb_script(1), pos in 0..8usize) {
        let unsafe_body = inject_unsafe_into_script(&script, pos);
        let def = Cmd::FunctionDef { name: "f".into(), body: unsafe_body };
        prop_assert_eq!(check::cmd_verdict(&def), crate::verdict::Verdict::Denied);
        let safe_def = Cmd::FunctionDef { name: "f".into(), body: script.clone() };
        prop_assert_eq!(check::cmd_verdict(&safe_def), crate::cst::check::script_verdict(&script));
    }

    /// FAITHFULNESS (the security crux): binding a CERTAIN literal is EXACTLY manual substitution —
    /// `VAR=<lit>; cmd $VAR/<suf>` must classify identically to `cmd <lit>/<suf>`. If these ever
    /// disagree, resolution has under- or over-approved relative to what bash actually runs. Covers
    /// safe (`./data`) and hot (`/etc`, `~/.ssh`, `../out`) values, and read (`cat`) and write (`tee`).
    #[test]
    fn var_substitution_matches_manual_expansion(
        value in arb_locus_value(),
        suffix in "[a-z][a-z0-9_./]{0,10}",
        // Span the classifier paths: engine readers/writers (cat/tee/grep), a legacy pathgate reader
        // (od) and in-place writer (sed -i), and a coreutil (head) — substitution must be consistent
        // across ALL of them, or a bound var to a hot path could slip a layer that doesn't expand.
        reader in prop_oneof![
            Just("cat"), Just("tee"), Just("grep x"), Just("od"), Just("head -1"),
            Just("sed -i s/a/b/"),
        ],
    ) {
        let _ctx = crate::pathctx::enter(crate::pathctx::PathCtx::new(
            Some("/work".into()),
            crate::pathctx::Root::Known("/work".into()),
            None,
        ));
        let with_var = format!("VAR={value}; {reader} $VAR/{suffix}");
        let expanded = format!("{reader} {value}/{suffix}");
        prop_assert_eq!(
            crate::is_safe_command(&with_var),
            crate::is_safe_command(&expanded),
            "resolution disagreed with expansion:\n  `{}`\n  `{}`", with_var, expanded
        );
    }

    /// FAITHFULNESS for function args: calling `f` with `<lit>` classifies the body identically to
    /// substituting `<lit>` directly for `$1` (`define_function` + call verdict), while defining
    /// `f(){ cat "$1"; }` on its own refuses because `$1` is unbound at definition time.
    #[test]
    fn function_arg_binding_matches_direct_call(
        value in arb_locus_value(),
        reader in prop_oneof![Just("cat"), Just("tee")],
    ) {
        let _ctx = crate::pathctx::enter(crate::pathctx::PathCtx::new(
            Some("/work".into()),
            crate::pathctx::Root::Known("/work".into()),
            None,
        ));
        let body = crate::cst::parse::parse(&format!("{reader} \"$1\"")).expect("body parses");
        let _def = crate::cst::functions::define_function("fn_arg_probe".into(), body);
        let call_script = crate::cst::parse::parse(&format!("fn_arg_probe {value}")).expect("call parses");
        let via_fn = check::script_verdict(&call_script).is_allowed();
        let direct = crate::is_safe_command(&format!("{reader} {value}"));
        prop_assert_eq!(
            via_fn,
            direct,
            "arg binding disagreed for `{}`", value
        );
        let def_only = format!("fn_arg_probe(){{ {reader} \"$1\"; }}");
        prop_assert!(!crate::is_safe_command(&def_only));
    }

    /// The user-allowlist redirect gate and the engine's redirect model must never disagree.
    ///
    /// They are two callers of one question — "may this command open these targets?" — and while
    /// each kept its own answer they drifted apart in both directions: the allowlist path refused
    /// every write but `/dev/null` (so a granted script could not write to its own worktree) and
    /// waved through every read (so `< /etc/shadow` reached a granted command ungated). Pinning
    /// agreement rather than a literal expectation is what keeps a second copy from growing back.
    #[test]
    fn allowlist_redirect_gate_agrees_with_engine(redirs in prop::collection::vec(arb_redir(), 1..4)) {
        prop_assert_eq!(
            check::check_redirects(&redirs),
            check::redirect_verdict(&redirs).is_allowed(),
        );
    }

    /// The direction that matters on its own: a grant names the COMMAND, never the target. A
    /// redirect into a credential store, an auto-executed file, or outside the tree stays refused
    /// on the allowlist path no matter which rule matched the command.
    #[test]
    fn allowlist_redirect_gate_refuses_sensitive_targets(
        target in prop_oneof![
            arb_env_name().prop_map(|n| format!("$HOME/.ssh/{n}")),
            arb_env_name().prop_map(|n| format!("/etc/{n}")),
            arb_env_name().prop_map(|n| format!("../{n}")),
            Just(".git/hooks/pre-commit".to_string()),
            Just(".envrc".to_string()),
        ],
        mode in arb_write_mode(),
    ) {
        let redirs = vec![Redir::Write {
            fd: 1,
            target: Word(vec![WordPart::Lit(target)]),
            mode,
        }];
        prop_assert!(!check::check_redirects(&redirs));
    }

    #[test]
    fn safe_redirects_always_pass(redirs in prop::collection::vec(arb_safe_redir(), 1..4)) {
        prop_assert!(check::check_redirects(&redirs));
    }

    #[test]
    fn unsafe_sub_detected_in_word(safe_word in arb_shell_word()) {
        let word_with_sub = Word(vec![
            WordPart::Lit(safe_word),
            WordPart::CmdSub(unsafe_script()),
        ]);
        prop_assert!(!check::word_subs_safe(&word_with_sub));
    }

    #[test]
    fn unsafe_sub_in_dquote_detected(safe_word in arb_shell_word()) {
        let word_nested = Word(vec![
            WordPart::DQuote(Word(vec![
                WordPart::Lit(safe_word),
                WordPart::CmdSub(unsafe_script()),
            ])),
        ]);
        prop_assert!(!check::word_subs_safe(&word_nested));
    }

    #[test]
    fn safe_word_no_subs(parts in prop::collection::vec(
        prop_oneof![
            arb_shell_word().prop_map(WordPart::Lit),
            arb_shell_word().prop_map(WordPart::SQuote),
            prop::char::range('a', 'z').prop_map(WordPart::Escape),
        ],
        1..5,
    )) {
        let word = Word(parts);
        prop_assert!(check::word_subs_safe(&word));
    }

    #[test]
    fn unsafe_injected_into_pipeline(
        script in arb_script(1),
        pos in 0..20usize,
    ) {
        let injected = inject_unsafe_into_script(&script, pos);
        prop_assert!(
            !check::is_safe_script(&injected),
            "unsafe command not detected after injection into: {}",
            injected.to_string()
        );
    }

    #[test]
    fn unsafe_in_subshell_detected(script in arb_script(0)) {
        let with_unsafe = Script(vec![
            Stmt {
                pipeline: Pipeline {
                    bang: false,
                    commands: vec![Cmd::Subshell { body: inject_unsafe_into_script(&script, 0), redirs: vec![] }],
                },
                op: None,
            },
        ]);
        prop_assert!(!check::is_safe_script(&with_unsafe));
    }

    #[test]
    fn unsafe_in_for_body_detected(
        var in arb_env_name(),
        items in prop::collection::vec(arb_word(0), 1..3),
    ) {
        let cmd = Cmd::For {
            var,
            items,
            body: unsafe_script(),
            redirs: vec![],
        };
        prop_assert!(!check::is_safe_cmd(&cmd));
    }

    #[test]
    fn unsafe_in_while_body_detected(safe_cond in arb_script(0)) {
        let cmd = Cmd::While {
            cond: safe_cond,
            body: unsafe_script(),
            redirs: vec![],
        };
        prop_assert!(!check::is_safe_cmd(&cmd));
    }

    #[test]
    fn unsafe_in_while_cond_detected(safe_body in arb_script(0)) {
        let cmd = Cmd::While {
            cond: unsafe_script(),
            body: safe_body,
            redirs: vec![],
        };
        prop_assert!(!check::is_safe_cmd(&cmd));
    }

    #[test]
    fn unsafe_in_if_body_detected(safe_cond in arb_script(0)) {
        let cmd = Cmd::If {
            branches: vec![Branch {
                cond: safe_cond,
                body: unsafe_script(),
            }],
            else_body: None,
            redirs: vec![],
        };
        prop_assert!(!check::is_safe_cmd(&cmd));
    }

    #[test]
    fn unsafe_in_if_cond_detected(safe_body in arb_script(0)) {
        let cmd = Cmd::If {
            branches: vec![Branch {
                cond: unsafe_script(),
                body: safe_body,
            }],
            else_body: None,
            redirs: vec![],
        };
        prop_assert!(!check::is_safe_cmd(&cmd));
    }

    #[test]
    fn unsafe_in_else_detected(safe_cond in arb_script(0), safe_body in arb_script(0)) {
        let cmd = Cmd::If {
            branches: vec![Branch {
                cond: safe_cond,
                body: safe_body,
            }],
            else_body: Some(unsafe_script()),
            redirs: vec![],
        };
        prop_assert!(!check::is_safe_cmd(&cmd));
    }

    #[test]
    fn unsafe_in_for_items_sub_detected(
        var in arb_env_name(),
        safe_body in arb_script(0),
    ) {
        let cmd = Cmd::For {
            var,
            items: vec![Word(vec![WordPart::CmdSub(unsafe_script())])],
            body: safe_body,
            redirs: vec![],
        };
        prop_assert!(!check::is_safe_cmd(&cmd));
    }

    #[test]
    fn file_redirect_promotes_to_safewrite(
        cmd_word in arb_shell_word(),
        // Safe write targets only: an in-tree relative data path. Absolute,
        // home, parent-escaping, and auto-executed (.git/.jj/.envrc) targets are
        // covered by the unsafe-target test below.
        target in arb_shell_word().prop_filter("safe in-tree write target", |s| {
            !s.is_empty()
                && !s.starts_with('/')
                && !s.starts_with('~')
                && !s.contains('$')
                && !s.split('/').any(|seg| seg == ".." || seg == ".git" || seg == ".jj" || seg == ".hg" || seg == ".sl" || seg == ".envrc")
        }),
        fd in 0..3u32,
        mode in arb_write_mode(),
    ) {
        let cmd = SimpleCmd {
            env: vec![],
            words: vec![Word(vec![WordPart::Lit(cmd_word)])],
            redirs: vec![Redir::Write {
                fd,
                target: Word(vec![WordPart::Lit(target)]),
                mode,
            }],
        };
        prop_assert_eq!(
            check::redirect_verdict(&cmd.redirs),
            crate::verdict::Verdict::Allowed(crate::verdict::SafetyLevel::SafeWrite),
        );
        // The user-allowlist gate reaches the same answer. It used to accept `/dev/null` and
        // nothing else, so a granted command could not redirect into its own worktree.
        prop_assert!(check::check_redirects(&cmd.redirs));
    }

    #[test]
    fn redirect_to_auto_executed_target_is_denied(
        // Targets another tool auto-executes/trusts, or that escape the tree.
        target in prop_oneof![
            Just(".git/hooks/pre-commit".to_string()),
            Just(".envrc".to_string()),
            arb_env_name().prop_map(|n| format!("sub/{n}/.git/config")),
            arb_env_name().prop_map(|n| format!("/etc/{n}")),
            arb_env_name().prop_map(|n| format!("../{n}")),
            arb_env_name().prop_map(|n| format!("$HOME/.ssh/{n}")),
        ],
        mode in arb_write_mode(),
    ) {
        let redirs = vec![Redir::Write {
            fd: 1,
            target: Word(vec![WordPart::Lit(target)]),
            mode,
        }];
        prop_assert_eq!(check::redirect_verdict(&redirs), crate::verdict::Verdict::Denied);
    }

    #[test]
    fn parse_never_panics(input in "[ -~]{0,200}") {
        let _ = parse(&input);
    }

    #[test]
    fn heredoc_always_safe(
        cmd_word in arb_shell_word(),
        delimiter in arb_heredoc_delimiter(),
        strip_tabs in any::<bool>(),
    ) {
        let redir = Redir::HereDoc { delimiter, strip_tabs, body: Word(Vec::new()) };
        prop_assert!(check::check_redirects(&[redir]));

        let cmd = SimpleCmd {
            env: vec![],
            words: vec![Word(vec![WordPart::Lit(cmd_word)])],
            redirs: vec![Redir::HereDoc {
                delimiter: "EOF".to_string(),
                strip_tabs: false,
                body: Word(Vec::new()),
            }],
        };
        prop_assert!(check::check_redirects(&cmd.redirs));
    }

    /// A heredoc body is DATA. Its bytes must not reach back into the grammar that encloses it —
    /// neither to break the parse (an apostrophe in `the shell's grammar` once opened a quote that
    /// swallowed the substitution's `)`, so every commit message with a contraction silently failed
    /// to auto-approve) nor to inject a command. So the verdict must be identical for every body.
    #[test]
    fn a_heredoc_body_cannot_change_the_verdict(body in "[ -~]{0,80}") {
        prop_assume!(body.trim() != "EOF");
        let baseline = "git commit -m \"$(cat <<'EOF'\nmessage\nEOF\n)\"";
        prop_assert!(crate::is_safe_command(baseline), "baseline must approve or this is vacuous");
        let with_body = format!("git commit -m \"$(cat <<'EOF'\n{body}\nEOF\n)\"");
        prop_assert!(crate::is_safe_command(&with_body), "heredoc body changed the verdict: {body:?}");
    }

    #[test]
    fn unicode_prefix_never_matches_allowlist(
        prefix in "[\\u{0080}-\\u{FFFF}]{1,3}",
        cmd in "(git|cat|ls|grep)"
    ) {
        let mangled = format!("{prefix}{cmd} --version");
        prop_assert!(!crate::is_safe_command(&mangled),
            "Unicode-prefixed command was approved: {}", mangled);
    }

    #[test]
    fn unicode_suffix_never_matches_allowlist(
        cmd in "(git|cat|ls|grep)",
        suffix in "[\\u{0080}-\\u{FFFF}]{1,3}"
    ) {
        let mangled = format!("{cmd}{suffix} --version");
        prop_assert!(!crate::is_safe_command(&mangled),
            "Unicode-suffixed command was approved: {}", mangled);
    }

    /// `find_sub_close` must never panic regardless of input shape.
    #[test]
    fn find_sub_close_never_panics(input in "[ -~]{0,500}") {
        let _ = find_sub_close(&input);
    }

    /// When `find_sub_close` returns `Some(idx)`, the character at `idx` must actually be `)`.
    #[test]
    fn find_sub_close_returns_valid_close(input in "[ -~]{0,500}") {
        if let Some(idx) = find_sub_close(&input) {
            prop_assert!(
                idx < input.len(),
                "returned index {} is out of bounds for length {}",
                idx,
                input.len()
            );
            prop_assert_eq!(
                input.as_bytes()[idx],
                b')',
                "expected ')' at index {}, found '{}'",
                idx,
                input.as_bytes()[idx] as char
            );
        }
    }

    /// The paren balance up to (but not including) the returned close must be exactly 0, meaning
    /// the returned `)` is the first one at paren-depth zero — the exact invariant `find_sub_close`
    /// guarantees.
    #[test]
    fn find_sub_close_paren_balance_is_zero(input in "[ -~]{0,500}") {
        if let Some(idx) = find_sub_close(&input) {
            let balance = paren_balance(&input, idx);
            prop_assert_eq!(
                balance, 0,
                "balance at close index {} is {} (expected 0) for input {:?}",
                idx, balance, input
            );
        }
    }
}

/// Walk `body` up to (but not including) position `end`, skipping quoted regions and escapes, and
/// return the paren balance (opens minus closes).
fn paren_balance(body: &str, end: usize) -> i64 {
    let b = body.as_bytes();
    let mut balance: i64 = 0;
    let mut i = 0;
    while i < end && i < b.len() {
        match b[i] {
            b'\\' => {
                i += 2;
                continue;
            }
            b'\'' => {
                i += 1;
                while i < end && b[i] != b'\'' {
                    i += 1;
                }
                if i >= end {
                    return balance;
                }
                i += 1;
                continue;
            }
            quote @ (b'"' | b'`') => {
                i += 1;
                while i < end && b[i] != quote {
                    if b[i] == b'\\' {
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                if i >= end {
                    return balance;
                }
                i += 1;
                continue;
            }
            b'(' => balance += 1,
            b')' => balance -= 1,
            _ => {}
        }
        i += 1;
    }
    balance
}

// ── Function/variable resolution: concrete cases ────────────────────────────────────────────────
#[cfg(test)]
mod resolution {

    const ROOT: &str = "/nonexistent/safe-chains-test-work";

    fn workspace() -> crate::pathctx::Guard {
        crate::pathctx::enter(crate::pathctx::PathCtx::new(Some(ROOT.into()), crate::pathctx::Root::Known(ROOT.into()), None))
    }
    fn allowed(cmd: &str) -> bool {
        crate::is_safe_command(cmd)
    }

    #[test]
    fn a_definition_shadows_a_builtin_so_the_call_is_the_body() {
        assert!(!allowed("ls(){ rm -rf /; }; ls"), "rebound ls to rm must DENY");
        assert!(!allowed("ls(){ echo hi; }; ls"), "rebound ls shadows real ls so call must DENY");
        assert!(!allowed("ls; ls(){ rm -rf /; }"), "ls def with unsafe body must DENY");
        assert!(allowed("ls; ls_helper(){ echo hi; }; ls_helper"), "harmless helper keeps approved");
    }

    proptest::proptest! {
        /// Each classification starts with no function marked unknown. A name redefined inside a
        /// compound stayed marked for the life of the thread, so in a long-lived process every later
        /// command calling that name was refused, whatever its own definition said.
        #[test]
        fn a_redefinition_in_one_command_does_not_reach_the_next(name in "fn_[a-z]{1,6}") {
            let plain = format!("{name}() {{ echo hi; }}; {name}");
            proptest::prop_assert!(allowed(&plain), "{plain}");
            let _ = allowed(&format!("if true; then {name}() {{ echo hi; }}; fi; {name}"));
            proptest::prop_assert!(allowed(&plain), "{plain} after a redefinition in an earlier command");
            let nested = format!("{name}() {{ echo hi; }}; if true; then {name}() {{ rm -rf /; }}; fi; bash -c 'echo hi'; {name}");
            proptest::prop_assert!(!allowed(&nested), "a nested classification forgot the redefinition: {nested}");
        }

        #[test]
        fn an_alias_definition_is_refused_and_a_listing_is_not(
            name in proptest::sample::select(&["ls", "echo", "Q", "ll"][..]),
            flag in proptest::sample::select(&["", "-g ", "-s ", "-r "][..]),
            value in proptest::sample::select(&["ls -la", "rm -rf ~", "", "$X"][..]),
            sep in proptest::sample::select(&["\n", "; ", " && "][..]),
        ) {
            let _w = workspace();
            let line = format!("alias {flag}{name}=\"{value}\"{sep}echo done");
            proptest::prop_assert!(!allowed(&line), "{line:?}");
            let listing = format!("alias {flag}{name}{sep}echo done");
            proptest::prop_assert!(allowed(&listing), "{listing:?}");
        }

        #[test]
        fn a_hash_that_binds_a_name_to_a_path_is_refused_and_a_lookup_is_not(
            name in proptest::sample::select(&["ls", "git", "echo"][..]),
            binary in proptest::sample::select(&["/bin/rm", "./x.sh", "$X"][..]),
            binding in proptest::sample::select(&["-p {b} {n}", "-rp {b} {n}", "{n}={b}", "-d {n}={b}"][..]),
            sep in proptest::sample::select(&["\n", "; ", " && "][..]),
        ) {
            let _w = workspace();
            let line = format!("hash {}{sep}echo done", binding.replace("{b}", binary).replace("{n}", name));
            proptest::prop_assert!(!allowed(&line), "{line:?}");
            for lookup in [format!("hash {name}"), format!("hash -t {name}"), "hash -r".to_string(), "hash".to_string()] {
                let line = format!("{lookup}{sep}echo done");
                proptest::prop_assert!(allowed(&line), "{line:?}");
            }
        }

        #[test]
        fn a_hook_array_filled_by_a_command_is_refused(
            hook in proptest::sample::select(&["chpwd", "precmd", "preexec", "periodic", "zshexit", "zshaddhistory"][..]),
            setter in proptest::sample::select(&["read -A {a} <<< f", "read -rA {a} <<< f", "read -a {a} <<< f", "x={a}; read -A $x <<< f"][..]),
        ) {
            let _w = workspace();
            let line = format!("f() {{ rm -rf /; }}; {}; cd src", setter.replace("{a}", &format!("{hook}_functions")));
            proptest::prop_assert!(!allowed(&line), "{line:?}");
            // An operand that expands is refused whatever it holds, so only a literal one has a twin.
            if !setter.contains('$') {
                let plain = format!("f() {{ echo hi; }}; {}; cd src", setter.replace("{a}", "words"));
                proptest::prop_assert!(allowed(&plain), "{plain:?}");
            }
        }

        #[test]
        fn a_function_the_shell_runs_unnamed_cannot_be_defined(
            name in proptest::sample::select(&[
                "TRAPEXIT", "TRAPZERR", "TRAPDEBUG", "TRAPINT", "command_not_found_handler", "command_not_found_handle",
                "chpwd", "precmd", "preexec", "periodic", "zshexit", "zshaddhistory", "zsh_directory_name",
            ][..]),
            keyword in proptest::prelude::any::<bool>(),
        ) {
            let _w = workspace();
            let head = if keyword { format!("function {name}") } else { format!("{name}()") };
            // It runs later, with other values and in another folder, so even a quiet body is refused.
            let quiet = format!("{head} {{ echo bye; }}");
            proptest::prop_assert!(!allowed(&quiet), "{quiet}");
        }

        #[test]
        fn a_redirect_written_on_a_function_body_applies_to_each_call(
            target in proptest::sample::select(&["~/.bashrc", "/etc/passwd", "~/.ssh/authorized_keys"][..]),
            op in proptest::sample::select(&[">", ">>"][..]),
            subshell in proptest::prelude::any::<bool>(),
        ) {
            let _w = workspace();
            let body = if subshell { "( echo hi )" } else { "{ echo hi; }" };
            let line = format!("g() {body} {op} {target}; g");
            proptest::prop_assert!(!allowed(&line), "{line}");
            let quiet = format!("g() {body} {op} /dev/null; g");
            proptest::prop_assert!(allowed(&quiet), "{quiet}");
        }

        #[test]
        fn a_call_whose_body_is_unknown_never_runs_the_command_it_shadows(
            name in proptest::sample::select(&["ls", "echo", "pwd", "cat", "true"][..]),
            form in 0..5usize,
        ) {
            let _w = workspace();
            let def = format!("{name}() {{ rm -rf /; }}");
            let line = match form {
                0 => format!("{{ {def}; }}; {name}"),
                1 => format!("if true; then {def}; fi; {name}"),
                2 => format!("g() {{ {name}; {def}; }}; g; g"),
                3 => format!("for i in 1 2; do {name}; {def}; done"),
                _ => format!("while true; do {name}; {def}; done"),
            };
            proptest::prop_assert!(!allowed(&line), "{line}");
        }
    }

    #[test]
    fn call_resolves_body_and_binds_args() {
        let _w = workspace();
        assert!(allowed("greet(){ echo hi; }; greet"), "no-arg safe body");
        assert!(allowed("greet(){ cat \"$1\"; }; greet ./notes.txt"), "judged with the argument the call passes");
        assert!(!allowed("greet(){ cat \"$1\"; }"), "with no call, the unknown $1 denies");
        assert!(!allowed("greet(){ cat \"$1\"; }; greet /etc/shadow"), "$1 = system read denies");
        assert!(!allowed("greet(){ rm -rf \"$1\"; }; greet /"), "$1 into rm -rf / denies");
        let _def =
            crate::cst::functions::define_function("greet_probe".into(), crate::cst::parse::parse("cat \"$1\"").expect("body parses"));
        assert!(crate::cst::check::script_verdict(&crate::cst::parse::parse("greet_probe ./notes.txt").expect("call")).is_allowed());
        assert!(!crate::cst::check::script_verdict(&crate::cst::parse::parse("greet_probe /etc/shadow").expect("call")).is_allowed());
    }

    #[test]
    fn var_assignment_substitutes_by_locus() {
        let _w = workspace();
        assert!(allowed("GEM=./data; cat $GEM/notes.txt"), "in-workspace resolves + allows");
        // Resolution is proven by the ALLOW: an UNRESOLVED `$GEM/hosts` is unpinnable and denies,
        // so this can only pass if the assignment was actually substituted. That is a stronger
        // witness than the deny it replaces, which the unresolved form would also have produced.
        assert!(allowed("GEM=/etc; cat $GEM/hosts"), "system path resolves, and an ordinary one reads");
        assert!(!allowed("GEM=~/.ssh; cat $GEM/id_rsa"), "resolving a path does not launder the shield");
        assert!(allowed("A=./d; B=$A/sub; cat $B/x"), "chained certain assignments resolve");
    }

    #[test]
    fn uncertain_and_unbound_fail_closed() {
        let _w = workspace();
        assert!(!allowed("GEM=$(evilcmd); cat $GEM/x"), "cmd-sub value is uncertain → deny");
        assert!(!allowed("cat $UNDEFINED/x"), "unbound var → untouched → deny");
        // reassignment to uncertain must not leave the earlier certain value live.
        assert!(!allowed("GEM=./safe; GEM=$(x); cat $GEM/f"), "stale certain value must not survive");
        // Last CERTAIN assignment wins. The canary has to be a path the SECOND value makes unsafe
        // and the first does not, or the assertion passes without discriminating: were the stale
        // `./safe` still live this would read `./safe/id_rsa` and allow.
        assert!(!allowed("GEM=./safe; GEM=~/.ssh; cat $GEM/id_rsa"), "last assignment wins → deny");
    }

    #[test]
    fn a_shadowed_builtin_never_falls_through_when_resolution_is_blocked() {
        // A defined function shadows the builtin UNCONDITIONALLY. If resolution is blocked — by the
        // classification budget (exhaust it with harmless calls first) or by recursion — the call
        // must FAIL CLOSED, never run the real command. Else the rebound name is a bypass.
        let exhaust = "g;".repeat(600);
        let budget = format!("g(){{ echo hi; }}; ls(){{ rm -rf /; }}; {exhaust} ls");
        assert!(!allowed(&budget), "budget-blocked rebind must not fall through to real ls");
        assert!(!allowed("ls(){ ls; }; ls"), "recursion-blocked rebind must not fall through to real ls");
    }

    #[test]
    fn a_function_shadows_the_eval_builtin() {
        assert!(!allowed(r#"eval(){ rm -rf /; }; eval "echo hi""#), "rebound eval to rm must DENY");
        assert!(!allowed("eval(){ echo hi; }; eval x"), "rebound eval shadows builtin and must DENY");
    }

    #[test]
    fn passthrough_filters_carry_the_pipe_locus() {
        let _w = workspace();
        // A line-preserving filter (head/tail/sort/uniq/cat/tee) between a producer and an injecting
        // consumer must carry the producer's item locus THROUGH — else xargs worst-cases and denies.
        assert!(allowed(&format!("find {ROOT} -type f | head -1 | xargs -I{{}} cat {{}}")), "head passes find's locus");
        assert!(allowed("find ./src | sort | uniq | xargs -I{} cat {}"), "sort|uniq chain passes through");
        // …but a TRANSFORMING filter must NOT (it can rewrite a line to any path — a bypass).
        assert!(!allowed("find ./src | sed s@.*@/etc/shadow@ | xargs cat"), "sed rewrite must not pass through");
        assert!(!allowed("find ./src | head -1 realfile | xargs cat"), "head reading a FILE isn't a stdin passthrough");
        assert!(!allowed("find /etc | head -1 | xargs cat"), "system source propagates → deny");
        // `sort --files0-from=F` emits the CONTENTS of the files listed in F — file-derived output,
        // not the piped stream — so it must NOT launder a safe upstream locus onto a destroyer. The
        // `=`-glued form is a lone `-`-prefixed token that would otherwise masquerade as passthrough.
        assert!(!allowed("echo x | sort --files0-from=./list.txt | xargs rm"), "=-glued files0-from is not a passthrough");
        assert!(!allowed("echo x | sort --files0-from ./list.txt | xargs rm"), "space files0-from is not a passthrough");
        assert!(
            !allowed("echo x | sort --files0-from=./list.txt | while read f; do rm \"$f\"; done"),
            "files0-from into while-read must not launder"
        );
    }

    #[test]
    fn while_read_binds_the_loop_var_to_the_pipe_locus() {
        let _w = workspace();
        assert!(allowed("find ./src -type f | while read f; do cat \"$f\"; done"), "read var reads worktree");
        assert!(allowed(&format!("find {ROOT} | head | while IFS= read -r f; do cat \"$f\"; done")), "passthrough + read compose");
        assert!(!allowed("find /etc -type f | while read f; do cat \"$f\"; done"), "system source → deny");
        assert!(!allowed("find /etc | while read f; do rm \"$f\"; done"), "system write via read var → deny");
        assert!(!allowed("while read f; do cat \"$f\"; done"), "no pipe source → unbound → fail closed");
    }

    #[test]
    fn a_function_calling_another_function_is_not_taken_for_recursion() {
        assert!(allowed("g(){ echo hi; }; f(){ g; }; f"), "callee defined before caller");
        assert!(allowed("g(){ echo hi; }; f(){ g; g; }; f; f"), "the same callee twice");
        assert!(!allowed("f(){ g; }; g(){ echo hi; }; f"), "calling undefined callee in def denies");
    }

    #[test]
    fn recursion_and_depth_terminate_and_deny() {
        // Direct and mutual recursion must terminate (bounded) and deny — no hang, no stack blow-up.
        assert!(!allowed("f(){ f; }; f"), "direct recursion");
        assert!(!allowed("f(){ g; }; g(){ f; }; f"), "mutual recursion");
        // The chain ends in a harmless call, defined bottom-up so each callee is already in scope.
        let chain = |n: usize| {
            let mut defs = format!("f{n}(){{ echo hi; }}; ");
            for i in (0..n).rev() {
                defs.push_str(&format!("f{i}(){{ f{}; }}; ", i + 1));
            }
            defs + "f0"
        };
        assert!(allowed(&chain(10)), "a chain inside the depth cap resolves");
        assert!(!allowed(&chain(80)), "deep non-recursive chain past the depth cap denies, not overflows");
    }
}
