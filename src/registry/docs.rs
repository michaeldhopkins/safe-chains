#[path = "docs_behavior.rs"]
mod behavior;
use super::types::{CommandSpec, DispatchKind, ExecutorKind, FallbackSpec, MatrixSpec, OwnedPolicy, SubSpec};
use behavior::describe_behavior;

fn matrix_policy_usage(matrices: &[MatrixSpec]) -> std::collections::HashMap<&str, usize> {
    let mut usage: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for matrix in matrices {
        for action in matrix.actions.values() {
            *usage.entry(action.policy_key.as_str()).or_insert(0) += 1;
        }
    }
    usage
}

fn describe_shared_policies(matrices: &[MatrixSpec], handler_policies: &std::collections::HashMap<String, OwnedPolicy>) -> Option<String> {
    let usage = matrix_policy_usage(matrices);
    let mut shared: Vec<&String> = handler_policies.keys().filter(|k| usage.get(k.as_str()).copied().unwrap_or(0) >= 2).collect();
    shared.sort();
    if shared.is_empty() {
        return None;
    }
    let mut lines = vec!["**Shared flag sets:**".to_string()];
    for key in shared {
        let summary = handler_policies[key].flag_summary();
        if summary.is_empty() {
            lines.push(format!("- **{key}**"));
        } else {
            lines.push(format!("- **{key}**: {summary}"));
        }
    }
    Some(lines.join("\n"))
}

fn describe_matrices(matrices: &[MatrixSpec], handler_policies: &std::collections::HashMap<String, OwnedPolicy>) -> Option<String> {
    if matrices.is_empty() {
        return None;
    }
    let usage = matrix_policy_usage(matrices);
    let mut lines = vec!["**Subcommands by action verb:**".to_string()];
    for matrix in matrices {
        let parents = matrix.parents.join(", ");
        let level = format!("{:?}", matrix.level);
        lines.push(format!("- **{parents}** ({level})"));
        let mut actions: Vec<&String> = matrix.actions.keys().collect();
        actions.sort();
        for name in actions {
            let action = &matrix.actions[name];
            let guard = match (&action.guard, &action.guard_short) {
                (Some(long), Some(short)) => format!(" (requires {short}/{long})"),
                (Some(long), None) => format!(" (requires {long})"),
                _ => String::new(),
            };
            let shared_count = usage.get(action.policy_key.as_str()).copied().unwrap_or(0);
            if shared_count >= 2 {
                // Reference by name — the flag list shows up in
                // **Shared flag sets** below.
                lines.push(format!("  - **{name}**{guard}: see `{}` below", action.policy_key,));
            } else if let Some(policy) = handler_policies.get(&action.policy_key) {
                let summary = policy.flag_summary();
                if summary.is_empty() {
                    lines.push(format!("  - **{name}**{guard}"));
                } else {
                    lines.push(format!("  - **{name}**{guard}: {summary}"));
                }
            } else {
                lines.push(format!("  - **{name}**{guard}"));
            }
        }
    }
    Some(lines.join("\n"))
}

fn describe_custom(
    doc_body: &Option<String>,
    subs: &[SubSpec],
    fallback: &Option<FallbackSpec>,
    handler_policies: &std::collections::HashMap<String, OwnedPolicy>,
    matrices: &[MatrixSpec],
) -> String {
    let mut sections: Vec<String> = Vec::new();
    if let Some(body) = doc_body
        && !body.trim().is_empty()
    {
        sections.push(body.clone());
    }
    let shared_keys: std::collections::HashSet<&str> =
        matrix_policy_usage(matrices).iter().filter(|(_, count)| **count >= 2).map(|(k, _)| *k).collect();
    let mut sub_lines = Vec::new();
    for sub in subs {
        if let Some(ref_name) = sub.policy_ref.as_deref()
            && shared_keys.contains(ref_name)
        {
            sub_lines.push(format!("- **{}**: see `{ref_name}` below", sub.name));
        } else {
            sub.doc_line("", &mut sub_lines);
        }
    }
    if !sub_lines.is_empty() {
        sub_lines.sort();
        sections.push(sub_lines.join("\n"));
    }
    // Reader-friendly order: named subs → bare-flag forms → sub × action grid → shared sets.
    if let Some(f) = fallback {
        let alone = sections.is_empty() && matrices.is_empty();
        sections.push(describe_fallback(f, !alone));
    }
    if let Some(s) = describe_matrices(matrices, handler_policies) {
        sections.push(s);
    }
    if let Some(s) = describe_shared_policies(matrices, handler_policies) {
        sections.push(s);
    }
    sections.join("\n\n")
}

fn describe_fallback(f: &FallbackSpec, with_header: bool) -> String {
    let mut lines = Vec::new();
    if with_header {
        lines.push("**Without a subcommand:**".to_string());
    }
    if f.policy.bare {
        lines.push("- Bare invocation allowed".to_string());
    }
    if !f.policy.standalone.is_empty() {
        lines.push(format!("- Allowed standalone flags: {}", f.policy.standalone.join(", ")));
    }
    if !f.policy.valued.is_empty() {
        lines.push(format!("- Allowed valued flags: {}", f.policy.valued.join(", ")));
    }
    for note in &f.doc_also_allowed {
        lines.push(format!("- Also allowed: {note}"));
    }
    match f.positional_shape {
        Some(crate::policy::PositionalShape::Path) => {
            lines.push("- First positional must look like a path (contains `/`, `.`, or is `-` for stdin)".to_string());
        }
        Some(crate::policy::PositionalShape::GoPackage) => {
            lines.push("- First positional must be a local package path (`.`, `./…`, `/…`, or a `*.go` file)".to_string());
        }
        Some(crate::policy::PositionalShape::ToolchainName) => {
            lines.push("- First positional must be a toolchain name (letters, digits, `.`, `_`, `-`)".to_string());
        }
        Some(crate::policy::PositionalShape::LocalPath) => {
            lines.push("- First positional must be a local folder, not a repository address".to_string());
        }
        None => {}
    }
    lines.extend(f.policy.tolerance.doc_lines());
    lines.join("\n")
}

impl CommandSpec {
    pub(super) fn to_command_doc(&self) -> crate::docs::CommandDoc {
        // A `[command.behavior]` command documents what it DOES, from its facets — the
        // authoritative classification — rather than its legacy fallback fields (which drift:
        // e.g. cat's legacy `standalone` lists -V/-h/-l, which the behavior grammar denies).
        let description = if let Some(b) = &self.behavior { describe_behavior(b) } else { self.describe_kind() };
        let description = self.hooks.describe(description);
        let mut doc = crate::docs::CommandDoc::handler(
            // These were `Box::leak`ed to satisfy a `&'static str`. `CommandDoc` owns both now,
            // so the clone is the whole cost — the leak bought nothing and paid per call.
            self.name.clone(),
            self.url.clone(),
            description,
            &self.category,
        );
        doc.aliases = self.aliases.iter().map(|a| a.to_string()).collect();
        doc.examples = self.examples_safe.clone();
        doc
    }

    /// The legacy-field description for a non-`behavior` command, keyed by dispatch kind.
    fn describe_kind(&self) -> String {
        match &self.kind {
            DispatchKind::Policy { policy, .. } => policy.describe(),
            DispatchKind::RequireAny { require_any, policy, .. } => {
                let req = require_any.join(", ");
                let summary = policy.describe();
                if summary.is_empty() { format!("Requires {req}.") } else { format!("Requires {req}.\n{summary}") }
            }
            DispatchKind::Branching { bare_flags, subs, bare_ok, first_arg, .. } => {
                let mut lines = Vec::new();
                if *bare_ok {
                    lines.push("- Bare invocation allowed".to_string());
                }
                if !bare_flags.is_empty() {
                    lines.push(format!("- Allowed standalone flags: {}", bare_flags.join(", ")));
                }
                for sub in subs {
                    sub.doc_line("", &mut lines);
                }
                if !first_arg.is_empty() {
                    lines.push(format!("- Allowed arguments: {}", first_arg.join(", ")));
                }
                lines.sort();
                lines.join("\n")
            }
            DispatchKind::Wrapper { bare_flags, .. } => {
                let mut lines = vec!["- Recursively validates the inner command.".to_string()];
                if !bare_flags.is_empty() {
                    lines.push(format!("- Allowed standalone flags: {}", bare_flags.join(", ")));
                }
                lines.join("\n")
            }
            DispatchKind::FirstArg { patterns, .. } => {
                let args = patterns.join(", ");
                format!("Allowed first arguments: {args}")
            }
            DispatchKind::Custom { doc_body, subs, fallback, handler_policies, matrices, .. } => {
                describe_custom(doc_body, subs, fallback, handler_policies, matrices)
            }
            DispatchKind::WriteFlagged { policy, .. } => policy.describe(),
            DispatchKind::VerbChain(spec) => {
                let mut verbs: Vec<&str> = spec.verbs.iter().map(String::as_str).collect();
                verbs.sort_unstable();
                format!("- Read-only verb chain (`verb [args] {} verb …`). Allowed verbs: {}", spec.separator, verbs.join(", "),)
            }
            DispatchKind::Executor { policy, kind, .. } => describe_executor(policy, *kind),
            DispatchKind::DelegateAfterSeparator(_) | DispatchKind::DelegateSkip { .. } => String::new(),
        }
    }
}

impl OwnedPolicy {
    pub(super) fn describe(&self) -> String {
        let mut lines = Vec::new();
        if !self.standalone.is_empty() {
            lines.push(format!("- Allowed standalone flags: {}", self.standalone.join(", ")));
        }
        if !self.valued.is_empty() {
            lines.push(format!("- Allowed valued flags: {}", self.valued.join(", ")));
        }
        if self.bare {
            lines.push("- Bare invocation allowed".to_string());
        }
        if let Some(n) = self.min_positional {
            lines.push(format!("- Requires at least {n} positional argument{}", if n == 1 { "" } else { "s" }));
        }
        lines.extend(self.tolerance.doc_lines());
        if lines.is_empty() && !self.bare {
            return "- Positional arguments only".to_string();
        }
        lines.join("\n")
    }

    pub(super) fn flag_summary(&self) -> String {
        let mut parts = Vec::new();
        if !self.standalone.is_empty() {
            parts.push(format!("Flags: {}", self.standalone.join(", ")));
        }
        if !self.valued.is_empty() {
            parts.push(format!("Valued: {}", self.valued.join(", ")));
        }
        if self.tolerance.unknown != crate::policy::UnknownTolerance::Strict {
            parts.push("Positional args accepted".to_string());
        }
        if self.tolerance.numeric_dash {
            parts.push("Numeric -N accepted".to_string());
        }
        if let Some(n) = self.min_positional {
            parts.push(format!("At least {n} positional argument{}", if n == 1 { "" } else { "s" }));
        }
        parts.join(". ")
    }
}

impl SubSpec {
    pub(super) fn doc_line(&self, prefix: &str, out: &mut Vec<String>) {
        let label = if prefix.is_empty() { self.name.clone() } else { format!("{prefix} {}", self.name) };
        match &self.kind {
            DispatchKind::Policy { policy, .. } => {
                let summary = policy.flag_summary();
                if summary.is_empty() {
                    out.push(format!("- **{label}**"));
                } else {
                    out.push(format!("- **{label}**: {summary}"));
                }
            }
            DispatchKind::RequireAny { require_any, policy, .. } => {
                let req = require_any.join(", ");
                let summary = policy.flag_summary();
                if summary.is_empty() {
                    out.push(format!("- **{label}** (requires {req})"));
                } else {
                    out.push(format!("- **{label}** (requires {req}): {summary}"));
                }
            }
            DispatchKind::Branching { subs, pre_standalone, pre_valued, .. } => {
                if !pre_standalone.is_empty() || !pre_valued.is_empty() {
                    let mut parts = Vec::new();
                    if !pre_standalone.is_empty() {
                        parts.push(format!("Flags: {}", pre_standalone.join(", ")));
                    }
                    if !pre_valued.is_empty() {
                        parts.push(format!("Valued: {}", pre_valued.join(", ")));
                    }
                    out.push(format!("- **{label}**: {}", parts.join(". ")));
                }
                for sub in subs {
                    sub.doc_line(&label, out);
                }
            }
            DispatchKind::FirstArg { patterns, .. } => {
                let args = patterns.join(", ");
                out.push(format!("- **{label}**: Allowed arguments: {args}"));
            }
            DispatchKind::WriteFlagged { policy, .. } => {
                let summary = policy.flag_summary();
                if summary.is_empty() {
                    out.push(format!("- **{label}**"));
                } else {
                    out.push(format!("- **{label}**: {summary}"));
                }
            }
            DispatchKind::DelegateAfterSeparator(_) | DispatchKind::DelegateSkip { .. } => {
                out.push(format!("- **{label}**: delegates to inner command"));
            }
            DispatchKind::Custom { doc_body, .. } => {
                if let Some(body) = doc_body {
                    out.push(format!("- **{label}**: {body}"));
                } else {
                    out.push(format!("- **{label}**"));
                }
            }
            DispatchKind::Executor { policy, kind, .. } => {
                let summary = policy.flag_summary();
                let body = describe_executor(policy, *kind);
                if summary.is_empty() {
                    out.push(format!("- **{label}**: {body}"));
                } else {
                    out.push(format!("- **{label}**: {body} {summary}"));
                }
            }
            DispatchKind::VerbChain(_) => out.push(format!("- **{label}**: verb chain")),
            DispatchKind::Wrapper { .. } => {}
        }
    }
}

impl crate::policy::FlagTolerance {
    pub(crate) fn doc_lines(self) -> Vec<String> {
        let mut lines = Vec::new();
        if self.unknown != crate::policy::UnknownTolerance::Strict {
            lines.push("- Hyphen-prefixed positional arguments accepted".to_string());
        }
        if self.numeric_dash {
            lines.push("- Numeric shorthand accepted (e.g. -20 for -n 20)".to_string());
        }
        if self.single_dash_words {
            lines.push("- Single-dash words accepted as one option".to_string());
        }
        if self.reads_commands.plus {
            lines.push("- Plus-prefixed line numbers accepted".to_string());
        }
        if self.reads_commands.stdin {
            lines.push("- Runs with a terminal for standard input".to_string());
        }
        lines
    }
}

/// One-line doc for an executor node: what it runs and that the executor is locus-gated.
fn describe_executor(_policy: &OwnedPolicy, kind: ExecutorKind) -> String {
    match kind {
        ExecutorKind::File => "Runs a workspace-local script/package (the first positional).".to_string(),
        ExecutorKind::Project => "Runs this project's own code.".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::policy::check_owned;
    use super::super::types::{FallbackSpec, OwnedPolicy};
    use super::describe_fallback;
    use crate::parse::{Token, WordSet};
    use crate::policy::{CommandSources, FlagPolicy, FlagTolerance, UnknownTolerance};
    use crate::verdict::SafetyLevel;

    const HYPHEN: &str = "- Hyphen-prefixed positional arguments accepted";
    const NUMERIC: &str = "- Numeric shorthand accepted (e.g. -20 for -n 20)";
    const SINGLE: &str = "- Single-dash words accepted as one option";
    const PLUS: &str = "- Plus-prefixed line numbers accepted";
    const STDIN: &str = "- Runs with a terminal for standard input";
    const TOLERANCE_LINES: &[&str] = &[HYPHEN, NUMERIC, SINGLE, PLUS, STDIN];

    fn owned(tolerance: FlagTolerance, standalone: &[&str]) -> OwnedPolicy {
        OwnedPolicy {
            standalone: standalone.iter().map(|s| (*s).to_string()).collect(),
            valued: Vec::new(),
            bare: true,
            max_positional: None,
            min_positional: None,
            tolerance,
            passthrough: None,
            toolchain_selector: false,
        }
    }

    fn allows(tolerance: FlagTolerance, standalone: &[&str], args: &[&str]) -> bool {
        let mut words = vec!["tool".to_string()];
        words.extend(args.iter().map(|s| (*s).to_string()));
        let tokens: Vec<Token> = words.into_iter().map(Token::from_raw).collect();
        check_owned(&tokens, &owned(tolerance, standalone))
    }

    fn policy_doc(tolerance: FlagTolerance) -> String {
        owned(tolerance, &[]).describe()
    }

    fn flag_doc(tolerance: FlagTolerance) -> String {
        FlagPolicy { standalone: WordSet::flags(&[]), valued: WordSet::flags(&[]), bare: false, max_positional: None, tolerance }.describe()
    }

    fn fallback_doc(tolerance: FlagTolerance) -> String {
        let spec = FallbackSpec {
            policy: owned(tolerance, &[]),
            level: SafetyLevel::Inert,
            positional_shape: None,
            executor: None,
            executor_redirect_flag: None,
            passes_argv: false,
            write_flags: Vec::new(),
            doc_also_allowed: Vec::new(),
        };
        describe_fallback(&spec, false)
    }

    fn shown(doc: &str) -> Vec<String> {
        doc.lines().filter(|line| TOLERANCE_LINES.contains(line)).map(str::to_string).collect()
    }

    fn stdin_changes_a_verdict() -> bool {
        let on = "[[command]]\nname = \"zzdoctol\"\nbare = true\nreads_commands_from = [\"stdin\"]\n";
        let off = "[[command]]\nname = \"zzdoctol\"\nbare = true\n";
        let fed = "echo x | zzdoctol";
        let allowed = |src| super::super::with_test_commands(src, || crate::command_verdict(fed).is_allowed());
        allowed(off) && !allowed(on)
    }

    #[test]
    fn fallback_with_tolerance_shows_hyphen_prefixed_line() {
        let specs = super::super::load_toml(
            "[[command]]\nname = \"zzfallback\"\nhandler = \"demo_handler\"\n\n[command.fallback]\nbare = false\ntolerate_unknown_short = true\n",
            "test",
        )
        .expect("fallback with a short tolerance loads");
        let doc = specs[0].to_command_doc();
        assert!(doc.description.contains(HYPHEN), "{}", doc.description);
        assert!(!doc.description.contains("Without a subcommand"), "{}", doc.description);
    }

    proptest::proptest! {
        #[test]
        fn every_verdict_changing_tolerance_appears_in_policy_and_fallback_docs(
            unknown in proptest::sample::select(vec![
                UnknownTolerance::Strict,
                UnknownTolerance::Short,
                UnknownTolerance::Long,
                UnknownTolerance::Both,
            ]),
            bits in 0u8..16,
        ) {
            let numeric_dash = bits & 1 != 0;
            let single_dash_words = bits & 2 != 0;
            let plus = bits & 4 != 0;
            let stdin = bits & 8 != 0;
            let tolerance = FlagTolerance {
                unknown,
                numeric_dash,
                single_dash_words,
                reads_commands: CommandSources { plus, stdin },
                values: None,
            };
            let strict = FlagTolerance::strict();
            let short = FlagTolerance { unknown: UnknownTolerance::Short, ..strict };
            let long = FlagTolerance { unknown: UnknownTolerance::Long, ..strict };
            let numeric = FlagTolerance { numeric_dash: true, ..strict };
            let words = FlagTolerance { single_dash_words: true, ..strict };
            let plus_only = FlagTolerance { reads_commands: CommandSources { plus: true, stdin: false }, ..strict };
            proptest::prop_assert_ne!(allows(short, &[], &["-z"]), allows(strict, &[], &["-z"]));
            proptest::prop_assert_eq!(allows(short, &[], &["--z"]), allows(strict, &[], &["--z"]));
            proptest::prop_assert_ne!(allows(long, &[], &["--z"]), allows(strict, &[], &["--z"]));
            proptest::prop_assert_eq!(allows(long, &[], &["-z"]), allows(strict, &[], &["-z"]));
            proptest::prop_assert_ne!(allows(numeric, &[], &["-20"]), allows(strict, &[], &["-20"]));
            proptest::prop_assert_ne!(allows(words, &["-n", "-l"], &["-nl"]), allows(strict, &["-n", "-l"], &["-nl"]));
            proptest::prop_assert_ne!(allows(plus_only, &[], &["+word"]), allows(strict, &[], &["+word"]));
            proptest::prop_assert_eq!(allows(plus_only, &[], &["+42"]), allows(strict, &[], &["+42"]));
            proptest::prop_assert!(stdin_changes_a_verdict());

            let lines = tolerance.doc_lines();
            let policy = policy_doc(tolerance);
            let flags = flag_doc(tolerance);
            let fallback = fallback_doc(tolerance);
            proptest::prop_assert_eq!(shown(&policy), lines.clone());
            proptest::prop_assert_eq!(shown(&flags), lines.clone());
            proptest::prop_assert_eq!(shown(&fallback), lines.clone());
            let axis_line = |on: bool, line: &str| {
                if on { lines.iter().any(|item| item == line) } else { !lines.iter().any(|item| item == line) }
            };
            proptest::prop_assert!(axis_line(unknown != UnknownTolerance::Strict, HYPHEN));
            proptest::prop_assert!(axis_line(numeric_dash, NUMERIC));
            proptest::prop_assert!(axis_line(single_dash_words, SINGLE));
            proptest::prop_assert!(axis_line(plus, PLUS));
            proptest::prop_assert!(axis_line(stdin, STDIN));
            for doc in [&policy, &flags, &fallback] {
                let lower = doc.to_lowercase();
                for banned in ["denied", "blocked", "rejected", "forbidden", "dangerous", "unsafe", "not allowed"] {
                    proptest::prop_assert!(!lower.contains(banned), "{doc}");
                }
            }
            if unknown != UnknownTolerance::Strict || numeric_dash || single_dash_words || plus || stdin {
                proptest::prop_assert_ne!(lines, strict.doc_lines());
            }
        }
    }
}
