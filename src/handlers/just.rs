use crate::parse::Token;
use crate::policy;
use crate::registry;
use crate::verdict::{SafetyLevel, Verdict};

fn mode_given(tokens: &[Token], key: &str) -> bool {
    let Some((standalone, valued)) = registry::handler_policy_flag_sets("just", "policy") else {
        return false;
    };
    let Some((wanted, _)) = registry::handler_policy_flag_sets("just", key) else {
        return false;
    };
    policy::flag_given(tokens, standalone, valued, policy::FlagTolerance::strict(), wanted)
}

pub(crate) fn runs_folder_code(tokens: &[Token]) -> bool {
    mode_given(tokens, "exec_modes")
}

pub fn check_just(tokens: &[Token]) -> Verdict {
    if tokens.len() == 2 && tokens[1] == "--help" {
        return Verdict::Allowed(SafetyLevel::Inert);
    }
    if !registry::check_handler_policy("just", "policy", tokens) {
        return Verdict::Denied;
    }
    if mode_given(tokens, "exec_modes") {
        return crate::engine::resolve::execute_project_verdict();
    }
    if mode_given(tokens, "read_modes") {
        return Verdict::Allowed(SafetyLevel::Inert);
    }
    Verdict::Denied
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use crate::engine::authoring::default_levels;
    use crate::engine::bridge::enter_eval_level;
    use crate::pathctx::{PathCtx, Root, enter};
    use crate::verdict::{SafetyLevel, Verdict};

    fn verdict_at(level_name: Option<&str>, cmd: &str) -> Verdict {
        let root = format!("{}/projects/app", crate::process_home::var().expect("HOME"));
        let _ctx = enter(PathCtx::new(Some(root.clone()), Root::Known(root), None));
        let _lvl = level_name.map(|name| {
            let level = default_levels().iter().find(|l| l.name == name).expect("level");
            enter_eval_level(level)
        });
        crate::command_verdict(cmd)
    }

    proptest! {
        #[test]
        fn evaluate_always_requires_developer_and_never_approves_below_it(
            extra in prop::sample::select(vec![
                "",
                "-f ./justfile",
                "--justfile ./justfile",
                "--dump",
                "--list",
                "-l",
                "--summary",
                "--variables",
                "--list-submodules",
                "PREFIX=/usr/local",
            ]),
            level in prop::sample::select(vec!["paranoid", "reader", "editor"]),
        ) {
            let cmd = if extra.is_empty() { "just --evaluate".to_string() } else { format!("just {extra} --evaluate") };
            prop_assert_eq!(verdict_at(Some(level), &cmd), Verdict::Denied, "{} at {}", cmd, level);
            prop_assert_eq!(verdict_at(Some("developer"), &cmd), Verdict::Allowed(SafetyLevel::SafeWrite), "{} at developer", cmd);
        }

        #[test]
        fn inspection_modes_without_evaluate_stay_inert(
            mode in prop::sample::select(vec!["--dump", "--list", "-l", "--summary", "--variables"]),
            modifier in prop::sample::select(vec!["", "--list-submodules", "--unsorted", "-u", "--color never"]),
        ) {
            let cmd = if modifier.is_empty() { format!("just {mode}") } else { format!("just {mode} {modifier}") };
            prop_assert_eq!(verdict_at(None, &cmd), Verdict::Allowed(SafetyLevel::Inert), "{}", cmd);
        }
    }
}
