use super::super::types::{OwnedPolicy, TomlCommand, TomlHandlerPolicy, TomlMatrixAction};

#[cfg(test)]
thread_local! {
    static TABLES_KEPT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The one place a value table is made permanent, so that a test can count them.
fn keep_for_good(rules: crate::value_rules::ValueRules) -> &'static crate::value_rules::ValueRules {
    #[cfg(test)]
    TABLES_KEPT.set(TABLES_KEPT.get() + 1);
    Box::leak(Box::new(rules))
}

/// A policy whose value table is not made yet. The table is permanent, so it is made only once
/// everything that goes into it is known.
#[must_use]
pub(in crate::registry) struct UnfinishedPolicy {
    policy: OwnedPolicy,
    optional_valued: Vec<String>,
}

impl UnfinishedPolicy {
    /// Compiles `optional_valued` into both flag lists.
    pub(super) fn new(mut policy: OwnedPolicy, optional_valued: Vec<String>) -> Self {
        for flag in &optional_valued {
            policy.standalone.push(flag.clone());
            policy.valued.push(flag.clone());
        }
        Self { policy, optional_valued }
    }

    pub(super) fn finish(self, owner: &str, rules: Option<crate::value_rules::ValueRules>) -> Result<OwnedPolicy, String> {
        let Some(mut rules) = rules else { return Ok(self.finish_without_rules()) };
        rules.optional_valued = self.optional_valued;
        let mut policy = self.policy;
        read_values_by(&mut policy, owner, Some(rules))?;
        Ok(policy)
    }

    pub(in crate::registry) fn finish_without_rules(self) -> OwnedPolicy {
        let Self { mut policy, optional_valued } = self;
        if !optional_valued.is_empty() {
            let rules = crate::value_rules::ValueRules { optional_valued, ..crate::value_rules::ValueRules::default() };
            policy.tolerance.values = Some(keep_for_good(rules));
        }
        policy
    }
}

pub(super) fn build_handler_policy(toml: TomlHandlerPolicy) -> OwnedPolicy {
    let mut policy = super::build_policy(
        toml.standalone, toml.valued, toml.optional_valued, toml.bare, toml.max_positional, toml.tolerate_unknown_short,
        toml.tolerate_unknown_long, toml.numeric_dash,
    )
    .finish_without_rules();
    crate::registry::optional_word::remember(&mut policy, toml.optional_word);
    policy
}

pub(super) fn read_values_by(policy: &mut OwnedPolicy, owner: &str, rules: Option<crate::value_rules::ValueRules>) -> Result<(), String> {
    let Some(mut rules) = rules else { return Ok(()) };
    for flag in rules.glued.iter().chain(&rules.glued_number) {
        let short = flag.len() == 2 && flag.starts_with('-');
        if !short || policy.standalone.contains(flag) || policy.valued.contains(flag) {
            fail!("'{owner}': `{flag}` in values.glued or values.glued_number must be a short flag declared nowhere else");
        }
    }
    for flag in rules.number.iter().chain(&rules.ends_at_dollar) {
        if !policy.valued.contains(flag) {
            fail!("'{owner}': `{flag}` in values.number or values.ends_at_dollar must be in `valued`");
        }
    }
    if !rules.glued_dash.is_empty() && rules.short_value != crate::value_rules::ShortValue::RestOfWord {
        fail!("'{owner}': values.glued_dash requires default rest_of_word short_value");
    }
    for flag in &rules.glued_dash {
        let b = flag.as_bytes();
        let short = b.len() == 2 && b[0] == b'-' && b[1].is_ascii() && !matches!(b[1], b'-' | b'=');
        if !short {
            fail!("'{owner}': `{flag}` in values.glued_dash must be a single-letter short flag");
        }
        if !policy.valued.contains(flag) || policy.standalone.contains(flag) {
            fail!("'{owner}': `{flag}` in values.glued_dash must be strictly in `valued` (not standalone or optional_valued)");
        }
        if rules.glued.contains(flag)
            || rules.glued_number.contains(flag)
            || rules.number.contains(flag)
            || rules.ends_at_dollar.contains(flag)
        {
            fail!("'{owner}': `{flag}` in values.glued_dash cannot also appear in glued, glued_number, number, or ends_at_dollar");
        }
    }
    for flag in rules.glued.iter().chain(&rules.glued_number) {
        policy.standalone.push(flag.clone());
        policy.valued.push(flag.clone());
    }
    if let Some(existing) = policy.tolerance.values {
        rules.optional_valued.extend(existing.optional_valued.iter().cloned());
    }
    policy.tolerance.values = Some(keep_for_good(rules));
    Ok(())
}

pub(super) fn assert_flat_or_structured(toml: &TomlCommand) -> Result<(), String> {
    if toml.sub.is_empty() {
        return Ok(());
    }
    let set = [
        ("standalone", !toml.standalone.is_empty()),
        ("valued", !toml.valued.is_empty()),
        ("max_positional", toml.max_positional.is_some()),
        ("tolerate_unknown_short", toml.tolerate_unknown_short.is_some()),
        ("tolerate_unknown_long", toml.tolerate_unknown_long.is_some()),
        ("numeric_dash", toml.numeric_dash.is_some()),
        ("single_dash_words", toml.single_dash_words.is_some()),
        ("reads_commands_from", !toml.reads_commands_from.is_empty()),
        ("values", toml.values.is_some()),
    ];
    let conflicts: Vec<&str> = set.iter().filter(|(_, present)| *present).map(|(name, _)| *name).collect();
    if !conflicts.is_empty() {
        return Err(format!(
            "command '{}' mixes flat-style top-level fields ({}) with [[command.sub]] blocks. \
             When subs are present these fields are silently dropped. \
             Either drop the subs (if the command is flat) or move global \
             flags into a [command.wrapper] block.",
            toml.name,
            conflicts.join(", "),
        ));
    }
    Ok(())
}

pub(super) fn assert_matrix_policy_keys_exist(toml: &TomlCommand) -> Result<(), String> {
    if toml.matrix.is_empty() {
        return Ok(());
    }
    for matrix in &toml.matrix {
        for (action_name, action) in &matrix.actions {
            let policy_key = match action {
                TomlMatrixAction::Policy(k) => k,
                TomlMatrixAction::Detailed(d) => &d.policy,
            };
            if !toml.handler_policy.contains_key(policy_key) {
                return Err(format!(
                    "command '{}' matrix action `{}` references \
                     handler_policy `{}` which is not declared. \
                     Add a [command.handler_policy.{}] block or fix the typo.",
                    toml.name, action_name, policy_key, policy_key,
                ));
            }
        }
    }
    Ok(())
}

pub(super) fn assert_matrix_no_duplicate_parent_action(toml: &TomlCommand) -> Result<(), String> {
    if toml.matrix.len() < 2 {
        return Ok(());
    }
    let mut seen: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();
    for matrix in &toml.matrix {
        for parent in &matrix.parents {
            for action in matrix.actions.keys() {
                let key = (parent.clone(), action.clone());
                if !seen.insert(key) {
                    return Err(format!(
                        "command '{}' matrix has duplicate (parent, action) pair \
                         (`{}`, `{}`). The first match would silently win — \
                         consolidate into one matrix block or remove the duplicate.",
                        toml.name, parent, action,
                    ));
                }
            }
        }
    }
    Ok(())
}

pub(super) fn assert_fallback_requires_handler(toml: &TomlCommand) -> Result<(), String> {
    if toml.fallback.is_some() && toml.handler.is_none() {
        return Err(format!(
            "command '{}' declares [command.fallback] without a handler. \
             Fallback grammars are only consulted via \
             registry::try_fallback_grammar() from a Rust handler — without \
             handler = \"...\" the block is silently dropped. \
             Either set handler or remove [command.fallback].",
            toml.name,
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    /// A table that is replaced after it was made permanent can never be freed or reached, which
    /// the leak checker on Linux reports.
    #[test]
    fn each_command_makes_at_most_one_permanent_value_table() {
        let flat_rules = "[command.values]\nnumber = [\"-n\"]\n";
        let cases = [
            ("flat, neither", "valued = [\"-n\"]\n".to_string(), 0),
            ("flat, optional only", "optional_valued = [\"--color\"]\n".to_string(), 1),
            ("flat, rules only", format!("valued = [\"-n\"]\n{flat_rules}"), 1),
            ("flat, both", format!("valued = [\"-n\"]\noptional_valued = [\"--color\"]\n{flat_rules}"), 1),
            (
                "sub, both",
                "[[command.sub]]\nname = \"ls\"\nvalued = [\"-n\"]\noptional_valued = [\"--color\"]\n\
                 [command.sub.values]\nnumber = [\"-n\"]\n"
                    .to_string(),
                1,
            ),
        ];
        for (case, body, expected) in cases {
            let before = super::TABLES_KEPT.get();
            crate::registry::load_toml(&format!("[[command]]\nname = \"tc\"\n{body}"), "test").expect(case);
            assert_eq!(super::TABLES_KEPT.get() - before, expected, "{case}");
        }
    }

    proptest! {
        #[test]
        fn mixing_flat_fields_with_subs_names_every_conflicting_field(
            use_standalone in any::<bool>(),
            use_valued in any::<bool>(),
            use_max in any::<bool>(),
        ) {
            prop_assume!(use_standalone || use_valued || use_max);
            let mut src = String::from("[[command]]\nname = \"tc\"\n");
            if use_standalone {
                src.push_str("standalone = [\"-v\"]\n");
            }
            if use_valued {
                src.push_str("valued = [\"-o\"]\n");
            }
            if use_max {
                src.push_str("max_positional = 1\n");
            }
            src.push_str("[[command.sub]]\nname = \"ls\"\n");
            let err = crate::registry::load_toml(&src, "test").expect_err("must reject mixed flat and sub fields");
            prop_assert_eq!(err.contains("standalone"), use_standalone);
            prop_assert_eq!(err.contains("valued"), use_valued);
            prop_assert_eq!(err.contains("max_positional"), use_max);
        }
    }
}
