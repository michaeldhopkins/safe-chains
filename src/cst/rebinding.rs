//! Values and definitions a call changes that the words of the line do not show.

use super::check::{ShellEffects, certain_value, lookup_function, scan_script_effects};
use super::scope_budget::rebind_uncertain;
use super::{ListOp, SimpleCmd, Stmt, Word};
use crate::pathctx::item_shape::{Binding, binding};

/// Whether setting `name` to `value` in front of a command changes a value the line already gave
/// it. A function body or script that reads the name sees the new one, while the line is judged
/// with the old, so the caller refuses. `+=` always changes it.
pub(crate) fn resets_a_value(name: &str, value: &str) -> bool {
    let appended = name.strip_suffix('+');
    match binding(appended.unwrap_or(name)) {
        Binding::Unbound => false,
        Binding::Loop => true,
        Binding::Value(old) => appended.is_some() || old != value,
    }
}

/// [`resets_a_value`] for the assignments written in front of `cmd`.
pub(super) fn changes_a_value_in_front(cmd: &SimpleCmd) -> bool {
    !cmd.words.is_empty() && cmd.env.iter().any(|(name, value)| resets_a_value(name, &certain_value(value)))
}

/// Adds what the body `cmd` calls may change in the current shell. A body can set a name its
/// arguments spell, so each distinct such call is scanned.
pub(super) fn scan_call(cmd: &SimpleCmd, name: String, depth: usize, seen: &mut Vec<String>, out: &mut ShellEffects) {
    let Some(body) = lookup_function(&name) else {
        return;
    };
    let written = super::functions::body_as_called(cmd, &body);
    let key = match &written {
        Some(_) => cmd.words.iter().map(Word::eval).collect::<Vec<_>>().join(" "),
        None => name,
    };
    if !seen.contains(&key) {
        seen.push(key);
        scan_script_effects(written.as_ref().unwrap_or(&body), depth, seen, out);
    }
}

/// The names assigned behind `&&` in a chain still running: their values hold only inside it.
#[derive(Default)]
pub(super) struct Conditional {
    pending: Vec<String>,
    rails: Vec<crate::pathctx::rails_env::RailsDbEnvGuard>,
}

impl Conditional {
    /// Binds what the statement starting `rest` assigns. An assignment the shell may skip (after
    /// `||`) or make in a subshell (a list sent off with `&`) leaves the value unknown. One behind
    /// `&&` holds while the chain goes on and is unknown past it.
    pub(super) fn bind(
        &mut self,
        previous: Option<ListOp>,
        rest: &[Stmt],
        assigned: Vec<(String, String)>,
        effect_vars: &[String],
        vars: &mut Vec<crate::pathctx::VarGuard>,
    ) {
        self.rails.push(crate::pathctx::rails_env::enter_statement(previous, rest, &assigned, effect_vars));
        let conditional = |op: &Option<ListOp>| matches!(op, Some(ListOp::And | ListOp::Or));
        let list_end = rest.iter().map(|stmt| stmt.op).find(|op| !conditional(op));
        if !assigned.is_empty() && (previous == Some(ListOp::Or) || list_end == Some(Some(ListOp::Amp))) {
            rebind_uncertain(assigned.into_iter().map(|(name, _)| name), vars);
        } else {
            for (name, value) in assigned {
                if previous == Some(ListOp::And) {
                    self.pending.push(name.clone());
                }
                vars.push(crate::pathctx::enter_var(name, value));
            }
        }
        if rest.first().is_none_or(|stmt| stmt.op != Some(ListOp::And)) {
            rebind_uncertain(self.pending.drain(..), vars);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn a_name_keeps_only_the_value_the_line_gave_it(old in "[a-z./]{1,8}", new in "[a-z./]{1,8}") {
            prop_assert!(!resets_a_value("SC_REBOUND", &new), "a name the line never set");
            let _bound = crate::pathctx::enter_var("SC_REBOUND".to_string(), old.clone());
            prop_assert_eq!(resets_a_value("SC_REBOUND", &new), old != new);
            prop_assert!(resets_a_value("SC_REBOUND+", &new));
        }
    }
}
