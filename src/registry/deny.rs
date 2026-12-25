use crate::parse::Token;

use super::route::pre_flags::skip_pre_flags;
use super::types::{CommandSpec, DispatchKind, SubSpec, TomlCommand, TomlSub};

#[derive(Debug, Clone)]
pub(crate) struct DenySubStep {
    pub names: Vec<String>,
    pub per_database: bool,
    pub pre_standalone: Vec<String>,
    pub pre_valued: Vec<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct DenyRule {
    pub commands: Vec<String>,
    pub pre_standalone: Vec<String>,
    pub pre_valued: Vec<String>,
    pub toolchain_selector: bool,
    pub sub_path: Vec<DenySubStep>,
}

pub(crate) fn extract_deny_rules(toml: &TomlCommand) -> Vec<DenyRule> {
    let mut commands = Vec::with_capacity(1 + toml.aliases.len());
    commands.push(toml.name.clone());
    commands.extend(toml.aliases.iter().cloned());

    let (pre_standalone, pre_valued, toolchain_selector) = match &toml.wrapper {
        Some(w) => (w.standalone.clone(), w.valued.clone(), w.toolchain_selector.unwrap_or(false)),
        None => (toml.standalone.clone(), toml.valued.clone(), false),
    };

    if toml.deny.unwrap_or(false) {
        return vec![DenyRule { commands, pre_standalone, pre_valued, toolchain_selector, sub_path: Vec::new() }];
    }

    let mut out = Vec::new();
    let mut prefix = Vec::new();
    collect_sub_denies(&toml.sub, &commands, (&pre_standalone, &pre_valued, toolchain_selector), &mut prefix, &mut out);
    out
}

fn collect_sub_denies(
    subs: &[TomlSub],
    commands: &[String],
    cmd_pre: (&[String], &[String], bool),
    prefix: &mut Vec<DenySubStep>,
    out: &mut Vec<DenyRule>,
) {
    for sub in subs {
        if sub.candidate.unwrap_or(false) {
            continue;
        }
        let mut names = Vec::with_capacity(1 + sub.aliases.len());
        names.push(sub.name.clone());
        names.extend(sub.aliases.iter().cloned());
        let step =
            DenySubStep { names, per_database: sub.per_database, pre_standalone: sub.standalone.clone(), pre_valued: sub.valued.clone() };
        prefix.push(step);
        if sub.deny.unwrap_or(false) {
            out.push(DenyRule {
                commands: commands.to_vec(),
                pre_standalone: cmd_pre.0.to_vec(),
                pre_valued: cmd_pre.1.to_vec(),
                toolchain_selector: cmd_pre.2,
                sub_path: prefix.clone(),
            });
        } else {
            collect_sub_denies(&sub.sub, commands, cmd_pre, prefix, out);
        }
        prefix.pop();
    }
}

pub(crate) fn is_deny_only(toml: &TomlCommand) -> bool {
    if toml.deny.unwrap_or(false) {
        return true;
    }
    let has_cmd_approval = toml.bare == Some(true)
        || !toml.bare_flags.is_empty()
        || !toml.standalone.is_empty()
        || !toml.valued.is_empty()
        || !toml.optional_valued.is_empty()
        || toml.max_positional.is_some()
        || toml.tolerate_unknown_short == Some(true)
        || toml.tolerate_unknown_long == Some(true)
        || toml.numeric_dash == Some(true)
        || toml.single_dash_words == Some(true)
        || !toml.reads_commands_from.is_empty()
        || !toml.first_arg.is_empty()
        || !toml.write_flags.is_empty()
        || !toml.require_any.is_empty()
        || toml.handler.is_some()
        || toml.verb_chain.is_some()
        || toml.behavior.is_some()
        || toml.fallback.is_some()
        || !toml.matrix.is_empty()
        || toml.eval_safe == Some(true)
        || toml.wrapper.as_ref().is_some_and(|w| w.bare_ok.unwrap_or(false));
    !has_cmd_approval && !toml.sub.is_empty() && toml.sub.iter().all(sub_is_deny_only)
}

fn sub_is_deny_only(sub: &TomlSub) -> bool {
    if sub.deny.unwrap_or(false) || sub.candidate.unwrap_or(false) {
        return true;
    }
    let has_sub_approval = sub.bare == Some(true)
        || (sub.level.is_some() && sub.bare != Some(false))
        || !sub.standalone.is_empty()
        || !sub.valued.is_empty()
        || !sub.optional_valued.is_empty()
        || sub.max_positional.is_some()
        || sub.min_positional.is_some()
        || sub.tolerate_unknown_short == Some(true)
        || sub.tolerate_unknown_long == Some(true)
        || sub.numeric_dash == Some(true)
        || sub.guard.is_some()
        || sub.allow_all == Some(true)
        || sub.policy.is_some()
        || sub.nested_bare == Some(true)
        || !sub.require_any.is_empty()
        || !sub.first_arg.is_empty()
        || !sub.write_flags.is_empty()
        || !sub.flag_values.is_empty()
        || !sub.ascii_letter_flags.is_empty()
        || sub.passthrough.is_some()
        || sub.delegate_after.is_some()
        || sub.delegate_skip.is_some()
        || sub.executor.is_some()
        || sub.handler.is_some()
        || sub.eval_safe == Some(true)
        || sub.profile.is_some();
    !has_sub_approval && !sub.sub.is_empty() && sub.sub.iter().all(sub_is_deny_only)
}

impl DenyRule {
    pub(crate) fn matches(
        &self,
        tokens: &[Token],
        cmd_name: &str,
        canon_name: &str,
        custom_spec: Option<&CommandSpec>,
        toml_spec: Option<&CommandSpec>,
    ) -> bool {
        if !self.commands.iter().any(|c| {
            crate::engine::resolve::regions::unicode_spelling::may_be_one_name(c, cmd_name)
                || crate::engine::resolve::regions::unicode_spelling::may_be_one_name(c, canon_name)
        }) {
            return false;
        }
        if self.sub_path.is_empty() {
            return true;
        }

        let (mut pre_s, mut pre_v, toolchain) = self.top_pre_flags(canon_name, custom_spec, toml_spec);
        let mut idx = skip_pre_flags(tokens, &pre_s, &pre_v, toolchain, 1);
        let mut custom_subs = custom_spec.and_then(|s| subs_of(&s.kind));
        let mut toml_subs = toml_spec.and_then(|s| subs_of(&s.kind));

        for (depth, step) in self.sub_path.iter().enumerate() {
            let Some(arg) = tokens.get(idx).map(Token::as_str) else {
                return false;
            };
            let known = crate::pathctx::expand_vars(arg, false);
            // After a flag that is not listed, nobody knows which word is the subcommand. A word
            // holding blanks may be several.
            if known.starts_with('-') || known.contains(char::is_whitespace) || crate::cst::block_reach::unreadable(&known) {
                let steps = expand_sub_steps(&self.sub_path[depth..], toml_subs);
                return crate::cst::block_reach::words_could_reach(&steps, &tokens[idx..]);
            }
            let arg = &*known;
            if !step_matches(step, arg, toml_subs) {
                return false;
            }
            let c_sub = custom_subs.and_then(|subs| find_sub(subs, arg));
            let t_sub = toml_subs.and_then(|subs| find_sub(subs, arg));
            pre_s = step.pre_standalone.clone();
            pre_v = step.pre_valued.clone();
            extend_sub_pre_flags(c_sub, &mut pre_s, &mut pre_v);
            extend_sub_pre_flags(t_sub, &mut pre_s, &mut pre_v);
            custom_subs = c_sub.and_then(|s| subs_of(&s.kind));
            toml_subs = t_sub.and_then(|s| subs_of(&s.kind));
            idx = skip_pre_flags(tokens, &pre_s, &pre_v, false, idx + 1);
        }
        true
    }

    fn top_pre_flags(
        &self,
        canon_name: &str,
        custom_spec: Option<&CommandSpec>,
        toml_spec: Option<&CommandSpec>,
    ) -> (Vec<String>, Vec<String>, bool) {
        let mut pre_s = self.pre_standalone.clone();
        let mut pre_v = self.pre_valued.clone();
        let mut toolchain = self.toolchain_selector;
        for spec in [custom_spec, toml_spec].into_iter().flatten() {
            match &spec.kind {
                DispatchKind::Branching { pre_standalone, pre_valued, toolchain_selector, .. } => {
                    push_unique(&mut pre_s, pre_standalone);
                    push_unique(&mut pre_v, pre_valued);
                    toolchain |= *toolchain_selector;
                }
                DispatchKind::Wrapper { standalone, valued, .. } => {
                    push_unique(&mut pre_s, standalone);
                    push_unique(&mut pre_v, valued);
                }
                DispatchKind::Policy { policy, .. } => {
                    for f in &policy.standalone {
                        if !policy.valued.iter().any(|v| v == f) && !pre_s.iter().any(|x| x == f) {
                            pre_s.push(f.clone());
                        }
                    }
                    for f in &policy.valued {
                        if !policy.standalone.iter().any(|s| s == f) && !pre_v.iter().any(|x| x == f) {
                            pre_v.push(f.clone());
                        }
                    }
                    toolchain |= policy.toolchain_selector;
                }
                _ => {}
            }
        }
        if canon_name.eq_ignore_ascii_case("git") {
            for f in [
                "-p", "-P", "--paginate", "--no-pager", "--bare", "--no-replace-objects", "--no-lazy-fetch", "--no-optional-locks",
                "--no-advice", "--literal-pathspecs", "--glob-pathspecs", "--noglob-pathspecs", "--icase-pathspecs",
            ] {
                if !pre_s.iter().any(|x| x == f) {
                    pre_s.push(f.to_string());
                }
            }
            for f in ["-c", "--git-dir", "--work-tree", "--namespace", "--super-prefix", "--exec-path", "--config-env", "--list-cmds"] {
                if !pre_v.iter().any(|x| x == f) {
                    pre_v.push(f.to_string());
                }
            }
        }
        (pre_s, pre_v, toolchain)
    }
}

fn push_unique(dst: &mut Vec<String>, src: &[String]) {
    for item in src {
        if !dst.iter().any(|x| x == item) {
            dst.push(item.clone());
        }
    }
}

fn subs_of(kind: &DispatchKind) -> Option<&[SubSpec]> {
    match kind {
        DispatchKind::Branching { subs, .. } | DispatchKind::Custom { subs, .. } => Some(subs),
        _ => None,
    }
}

fn find_sub<'a>(subs: &'a [SubSpec], arg: &str) -> Option<&'a SubSpec> {
    subs.iter().find(|s| s.name.eq_ignore_ascii_case(arg))
}

fn extend_sub_pre_flags(sub: Option<&SubSpec>, pre_s: &mut Vec<String>, pre_v: &mut Vec<String>) {
    let Some(sub) = sub else {
        return;
    };
    if let DispatchKind::Branching { pre_standalone, pre_valued, .. } = &sub.kind {
        push_unique(pre_s, pre_standalone);
        push_unique(pre_v, pre_valued);
    }
}

fn step_matches(step: &DenySubStep, arg: &str, toml_subs: Option<&[SubSpec]>) -> bool {
    let direct = |candidate: &str| {
        if step
            .names
            .iter()
            .any(|n| crate::engine::resolve::regions::unicode_spelling::may_be_one_name(n, candidate))
        {
            return true;
        }
        if !step.per_database {
            return false;
        }
        let Some((base, dbname)) = candidate.rsplit_once(':') else {
            return false;
        };
        let plain = !dbname.is_empty() && dbname.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        plain
            && !crate::cst::check::is_opaque_value(dbname)
            && step
                .names
                .iter()
                .any(|n| crate::engine::resolve::regions::unicode_spelling::may_be_one_name(n, base))
    };
    direct(arg)
        || toml_subs.is_some_and(|subs| {
            subs.iter()
                .filter(|s| s.name.eq_ignore_ascii_case(arg))
                .any(|s| s.spellings.iter().any(|name| direct(name)))
        })
}

fn expand_sub_steps(sub_path: &[DenySubStep], mut toml_subs: Option<&[SubSpec]>) -> Vec<Vec<String>> {
    let mut out = Vec::with_capacity(sub_path.len());
    for step in sub_path {
        let mut names = step.names.clone();
        let mut next_subs = None;
        if let Some(subs) = toml_subs {
            for sub in subs {
                if step.names.iter().any(|n| n.eq_ignore_ascii_case(&sub.name)) {
                    push_unique(&mut names, &sub.spellings);
                    if next_subs.is_none() {
                        next_subs = subs_of(&sub.kind);
                    }
                }
            }
        }
        out.push(names);
        toml_subs = next_subs;
    }
    out
}

fn expand_command_names(commands: &[String]) -> Vec<String> {
    let mut names = commands.to_vec();
    for cmd in commands {
        let base = cmd.rsplit('/').next().unwrap_or(cmd);
        let spec = super::lookup::spec_by_name(base).or_else(|| super::lookup::spec_by_name(&base.to_ascii_lowercase()));
        if let Some(spec) = spec
            && base.eq_ignore_ascii_case(&spec.name)
            && let Some(canon) = super::lookup::spec_by_name(&spec.name)
        {
            push_unique(&mut names, &canon.aliases);
        }
    }
    names
}

pub(crate) fn rule_steps(rule: &DenyRule) -> Vec<Vec<String>> {
    let toml_spec = rule
        .commands
        .iter()
        .find_map(|c| super::lookup::spec_by_name(c).or_else(|| super::lookup::spec_by_name(&c.to_ascii_lowercase())));
    let mut steps = Vec::with_capacity(1 + rule.sub_path.len());
    steps.push(expand_command_names(&rule.commands));
    steps.extend(expand_sub_steps(&rule.sub_path, toml_spec.and_then(|s| subs_of(&s.kind))));
    steps
}

pub(crate) fn is_custom_denied_in(denies: &[DenyRule], tokens: &[Token]) -> bool {
    let Some(first) = tokens.first() else {
        return false;
    };
    let cmd = crate::engine::resolve::invocation_name(first);
    let custom_spec = super::entries::entry_for_token(first);
    // An entry written under another spelling of a built-in command (`sh` for `bash`) does not
    // take that spelling out from under a deny of the built-in name.
    let builtin = super::lookup::spec_by_name(cmd).or_else(|| super::lookup::spec_by_name(&cmd.to_ascii_lowercase()));
    let canon = custom_spec.or(builtin).map_or(cmd, |s| s.name.as_str());
    let toml_spec = super::lookup::spec_by_name(canon).or(builtin);
    denies.iter().any(|rule| {
        rule.matches(tokens, cmd, canon, custom_spec, toml_spec)
            || builtin.is_some_and(|spec| rule.matches(tokens, cmd, &spec.name, None, Some(spec)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn toks(words: &[&str]) -> Vec<Token> {
        words.iter().map(|w| Token::from_test(w)).collect()
    }

    proptest! {
        #[test]
        fn subcommand_deny_matches_across_arbitrary_pre_flags_and_never_matches_other_subs(
            cmd in "[a-z]{3,8}",
            denied_sub in "[a-z]{3,8}",
            other_sub in "[a-z]{3,8}",
            flag_count in 0usize..4,
            use_valued in any::<bool>(),
        ) {
            prop_assume!(denied_sub != other_sub);
            let mut src = format!(
                "[[command]]\nname = \"{cmd}\"\nbare = true\n[command.wrapper]\nstandalone = [\"-v\"]\nvalued = [\"-c\"]\n\
                 [[command.sub]]\nname = \"{denied_sub}\"\ndeny = true\n\
                 [[command.sub]]\nname = \"{other_sub}\"\nlevel = \"SafeRead\"\n"
            );
            let parsed = super::super::user_schema::parse_user_toml(&src).expect("valid");
            let rules = extract_deny_rules(&parsed.command[0]);
            prop_assert_eq!(rules.len(), 1);
            let rule = &rules[0];
            let mut words: Vec<String> = vec![cmd.clone()];
            for _ in 0..flag_count {
                words.push("-v".to_string());
            }
            if use_valued {
                words.push("-c".to_string());
                words.push("cfg".to_string());
            }
            let mut denied_words = words.clone();
            denied_words.push(denied_sub.clone());
            let denied_refs: Vec<&str> = denied_words.iter().map(String::as_str).collect();
            prop_assert!(rule.matches(&toks(&denied_refs), &cmd, &cmd, None, None));

            words.push(other_sub.clone());
            let other_refs: Vec<&str> = words.iter().map(String::as_str).collect();
            prop_assert!(!rule.matches(&toks(&other_refs), &cmd, &cmd, None, None));
            let _ = &mut src;
        }
    }
}
