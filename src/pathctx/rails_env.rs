use std::cell::RefCell;

use crate::cst::{Cmd, ListOp, Stmt, Word};

const SAFE_SETTING_NAMES: &[&str] =
    &["CI", "CLICOLOR", "CLICOLOR_FORCE", "DISABLE_SPRING", "FORCE_COLOR", "MT_NO_PLUGINS", "NO_COLOR", "PARALLEL_WORKERS", "VERBOSE"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) struct RailsDbEnv {
    unsafe_setting: bool,
}

pub(crate) fn setting_is_safe(name: &str, value: &str) -> bool {
    let (base, appends) = name.strip_suffix('+').map_or((name, false), |stripped| (stripped, true));
    if appends || crate::cst::check::is_opaque_value(value) || value.contains("__SAFE_CHAINS_") {
        return false;
    }
    match base {
        "RAILS_ENV" | "RACK_ENV" => value == "test",
        other => SAFE_SETTING_NAMES.contains(&other),
    }
}

impl RailsDbEnv {
    pub(crate) fn apply(&mut self, name: &str, value: &str) {
        if !setting_is_safe(name, value) {
            self.unsafe_setting = true;
        }
    }

    pub(crate) fn mark_opaque(&mut self) {
        self.unsafe_setting = true;
    }

    pub(crate) fn is_test_only(self) -> bool {
        !self.unsafe_setting
    }
}

thread_local! {
    static STACK: RefCell<Vec<RailsDbEnv>> = const { RefCell::new(Vec::new()) };
}

pub(crate) struct RailsDbEnvGuard;

impl Drop for RailsDbEnvGuard {
    fn drop(&mut self) {
        STACK.with(|stack| {
            stack.borrow_mut().pop();
        });
    }
}

fn stacked() -> RailsDbEnv {
    STACK.with(|stack| stack.borrow().last().copied().unwrap_or_default())
}

#[must_use]
fn push(env: RailsDbEnv) -> RailsDbEnvGuard {
    STACK.with(|stack| stack.borrow_mut().push(env));
    RailsDbEnvGuard
}

#[must_use]
pub(crate) fn enter_assignments<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> RailsDbEnvGuard {
    let mut next = stacked();
    for (name, value) in pairs {
        next.apply(name, value);
    }
    push(next)
}

#[must_use]
pub(crate) fn enter_opaque() -> RailsDbEnvGuard {
    let mut next = stacked();
    next.mark_opaque();
    push(next)
}

#[must_use]
pub(crate) fn enter_statement(
    previous: Option<ListOp>,
    rest: &[Stmt],
    assigned: &[(String, String)],
    effect_vars: &[String],
) -> RailsDbEnvGuard {
    let mut next = stacked();
    let conditional = |op: &Option<ListOp>| matches!(op, Some(ListOp::And | ListOp::Or));
    let list_end = rest.iter().map(|stmt| stmt.op).find(|op| !conditional(op));
    let uncertain_branch = previous == Some(ListOp::Or) || list_end == Some(Some(ListOp::Amp));

    for (name, value) in assigned {
        if uncertain_branch {
            next.apply(name, "__SAFE_CHAINS_CMDSUB__");
        } else {
            next.apply(name, value);
        }
    }

    let mut handled: Vec<String> = Vec::new();
    let mut is_unset_cmd = false;
    if let Some(stmt) = rest.first()
        && let [Cmd::Simple(simple)] = stmt.pipeline.commands.as_slice()
        && let Some(first) = simple.words.first().map(Word::eval)
    {
        if first == "unset" {
            is_unset_cmd = true;
        } else if !uncertain_branch && matches!(first.as_str(), "export" | "declare" | "typeset") {
            let mut after_sep = false;
            for word in &simple.words[1..] {
                let text = word.eval();
                if !after_sep && matches!(text.as_str(), "--" | "-" | "+") {
                    after_sep = true;
                    continue;
                }
                if !after_sep && text.len() > 1 && text.starts_with(['-', '+']) {
                    continue;
                }
                if word.expand().len() != 1 {
                    next.mark_opaque();
                    continue;
                }
                if let Some((raw_name, raw_val)) = text.split_once('=') {
                    let base = raw_name.trim_end_matches('+');
                    let resolved = if crate::pathctx::names_a_loop_var(raw_val) {
                        "__SAFE_CHAINS_CMDSUB__".to_string()
                    } else {
                        let expanded = crate::pathctx::expand_vars(raw_val, false).into_owned();
                        if expanded.contains('$') { "__SAFE_CHAINS_CMDSUB__".to_string() } else { expanded }
                    };
                    next.apply(raw_name, &resolved);
                    handled.push(base.to_string());
                } else {
                    next.apply(&text, "__SAFE_CHAINS_CMDSUB__");
                    handled.push(text);
                }
            }
        }
    }

    if !is_unset_cmd {
        for name in effect_vars {
            if !handled.iter().any(|h| h == name) {
                next.apply(name, "__SAFE_CHAINS_CMDSUB__");
            }
        }
    }

    push(next)
}

fn inherited_env_is_dangerous(mut get: impl FnMut(&str) -> Option<String>) -> bool {
    for name in ["RAILS_ENV", "RACK_ENV"] {
        if get(name).as_deref().is_some_and(|value| !value.is_empty() && value != "test") {
            return true;
        }
    }
    for name in ["DATABASE_URL", "RAKEOPT"] {
        if get(name).as_deref().is_some_and(|value| !value.is_empty()) {
            return true;
        }
    }
    false
}

fn inherited_is_dangerous() -> bool {
    if !crate::process_home::reads_ambient_env() {
        return false;
    }
    inherited_env_is_dangerous(|name| std::env::var(name).ok())
}

pub(crate) fn settings_are_safe(extra: &[(&str, &str)]) -> bool {
    if inherited_is_dangerous() {
        return false;
    }
    let mut env = stacked();
    for &(name, value) in extra {
        env.apply(name, value);
    }
    env.is_test_only()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn database_url_always_denies_test_only_regardless_of_other_assignments(
            rails_val in proptest::option::of(prop::sample::select(vec!["test", "production", "development", ""])),
            db_val in "[a-zA-Z0-9:/_.-]{0,20}",
            before in any::<bool>(),
        ) {
            let mut env = RailsDbEnv::default();
            if before {
                env.apply("DATABASE_URL", &db_val);
            }
            if let Some(val) = rails_val {
                env.apply("RAILS_ENV", val);
            }
            if !before {
                env.apply("DATABASE_URL", &db_val);
            }
            prop_assert!(!env.is_test_only());
        }

        #[test]
        fn rails_env_approves_only_when_unset_or_exact_test(
            value in "[a-zA-Z0-9_.-]{0,16}",
            appends in any::<bool>(),
        ) {
            let mut env = RailsDbEnv::default();
            let key = if appends { "RAILS_ENV+" } else { "RAILS_ENV" };
            env.apply(key, &value);
            let expected = !appends && value == "test";
            prop_assert_eq!(env.is_test_only(), expected);
        }

        #[test]
        fn non_test_rails_env_is_sticky_even_if_followed_by_test(
            other in "[a-zA-Z0-9_.-]{0,12}",
        ) {
            prop_assume!(other != "test");
            let mut env = RailsDbEnv::default();
            env.apply("RAILS_ENV", &other);
            env.apply("RAILS_ENV", "test");
            prop_assert!(!env.is_test_only());
        }

        #[test]
        fn nested_guards_restore_outer_state_on_drop(
            outer_val in prop::sample::select(vec!["test", "production"]),
            inner_val in prop::sample::select(vec!["test", "production"]),
        ) {
            let _outer = enter_assignments([("RAILS_ENV", outer_val)]);
            prop_assert_eq!(settings_are_safe(&[]), outer_val == "test");
            {
                let _inner = enter_assignments([("RAILS_ENV", inner_val)]);
                prop_assert_eq!(settings_are_safe(&[]), outer_val == "test" && inner_val == "test");
            }
            prop_assert_eq!(settings_are_safe(&[]), outer_val == "test");
        }

        #[test]
        fn unlisted_setting_names_always_deny_and_safe_names_allow(
            name in "[A-Z][A-Z0-9_]{1,14}",
            value in "[a-zA-Z0-9_./:-]{0,16}",
        ) {
            let mut env = RailsDbEnv::default();
            env.apply(&name, &value);
            let expected = match name.as_str() {
                "RAILS_ENV" | "RACK_ENV" => value == "test",
                other => SAFE_SETTING_NAMES.contains(&other),
            };
            prop_assert_eq!(env.is_test_only(), expected, "{}={}", name, value);
        }
    }

    #[test]
    fn inherited_env_rules_flag_dangerous_values_and_allow_test_or_unset() {
        assert!(!inherited_env_is_dangerous(|_| None));
        assert!(!inherited_env_is_dangerous(|k| (k == "RAILS_ENV").then(|| "test".to_string())));
        assert!(!inherited_env_is_dangerous(|k| (k == "RACK_ENV").then(|| "test".to_string())));
        assert!(inherited_env_is_dangerous(|k| (k == "RAILS_ENV").then(|| "production".to_string())));
        assert!(inherited_env_is_dangerous(|k| (k == "RACK_ENV").then(|| "development".to_string())));
        assert!(inherited_env_is_dangerous(|k| (k == "DATABASE_URL").then(|| "postgres://prod".to_string())));
        assert!(inherited_env_is_dangerous(|k| (k == "RAKEOPT").then(|| "-f/tmp/x".to_string())));
    }
}
