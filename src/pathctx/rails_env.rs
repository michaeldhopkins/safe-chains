use std::cell::RefCell;

use super::vars::{Bound, lookup};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum EnvValue {
    #[default]
    Unset,
    Test,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) struct RailsDbEnv {
    pub(crate) rails_env: EnvValue,
    pub(crate) rack_env: EnvValue,
    pub(crate) database_url_set: bool,
}

impl RailsDbEnv {
    pub(crate) fn apply(&mut self, name: &str, value: &str) {
        let (base, appends) = name.strip_suffix('+').map_or((name, false), |stripped| (stripped, true));
        let exact_test = !appends && value == "test" && !crate::cst::check::is_opaque_value(value);
        match base {
            "RAILS_ENV" => {
                if self.rails_env != EnvValue::Other {
                    self.rails_env = if exact_test { EnvValue::Test } else { EnvValue::Other };
                }
            }
            "RACK_ENV" => {
                if self.rack_env != EnvValue::Other {
                    self.rack_env = if exact_test { EnvValue::Test } else { EnvValue::Other };
                }
            }
            "DATABASE_URL" => {
                self.database_url_set = true;
            }
            _ => {}
        }
    }

    pub(crate) fn mark_opaque(&mut self) {
        self.rails_env = EnvValue::Other;
        self.rack_env = EnvValue::Other;
        self.database_url_set = true;
    }

    pub(crate) fn is_test_only(self) -> bool {
        !self.database_url_set
            && matches!(self.rails_env, EnvValue::Test | EnvValue::Unset)
            && (self.rails_env == EnvValue::Test || self.rack_env != EnvValue::Other)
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

pub(crate) fn current() -> RailsDbEnv {
    let mut env = stacked();
    for name in ["RAILS_ENV", "RACK_ENV", "DATABASE_URL"] {
        if let Some(bound) = lookup(name) {
            match bound {
                Bound::Value(value) => env.apply(name, &value),
                Bound::Loop { .. } => env.apply(name, "__SAFE_CHAINS_CMDSUB__"),
            }
        }
    }
    env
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
            prop_assert_eq!(current().is_test_only(), outer_val == "test");
            {
                let _inner = enter_assignments([("RAILS_ENV", inner_val)]);
                prop_assert_eq!(current().is_test_only(), outer_val == "test" && inner_val == "test");
            }
            prop_assert_eq!(current().is_test_only(), outer_val == "test");
        }
    }
}
