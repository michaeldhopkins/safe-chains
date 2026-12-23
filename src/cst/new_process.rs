//! What a new process gets from the line: none of its functions or parameters, and, for a script
//! it reads, none of its variables.

use super::check::script_verdict;
use super::classify_budget::ClassifyGuard;
use super::functions::{SetAside, set_functions_aside};
use super::{SimpleCmd, Word, parse};
use crate::verdict::Verdict;

thread_local! {
    /// Variables a wrapper takes out of the environment of what it runs (`env -i`, `env -u`).
    static UNSET: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub(crate) struct UnsetGuard(usize);

impl Drop for UnsetGuard {
    fn drop(&mut self) {
        UNSET.with(|u| u.borrow_mut().truncate(self.0));
    }
}

pub(crate) fn enter_unset(names: impl IntoIterator<Item = String>) -> UnsetGuard {
    UNSET.with(|u| {
        let mut unset = u.borrow_mut();
        let before = unset.len();
        unset.extend(names);
        UnsetGuard(before)
    })
}

/// The line's functions and parameters, put away while a command that runs in a new process is
/// judged: that process has neither. `env name`, `bash -c`, `xargs`, `find -exec` and every other
/// wrapper judges what it runs with [`command_verdict`] or
/// [`argv_verdict`], which hold one of these.
///
/// A script a new process reads also gets none of the line's variables: it sees only exported ones,
/// whose values the line never pins. Words a wrapper passes on were already expanded by this shell,
/// so they keep them.
pub(super) struct NewProcess {
    _functions: SetAside,
    _parameters: Vec<crate::pathctx::VarGuard>,
}

impl NewProcess {
    pub(super) fn enter(script: bool) -> Self {
        use crate::pathctx::item_shape::{Binding, binding, bound_names};
        let mut names: Vec<String> = (1..=9).map(|i| i.to_string()).filter(|name| !matches!(binding(name), Binding::Unbound)).collect();
        if script {
            names.extend(bound_names());
            names.extend(UNSET.with(|u| u.borrow().clone()));
            names.sort();
            names.dedup();
        }
        let parameters = names
            .into_iter()
            .map(|name| crate::pathctx::enter_var(name, super::scope_budget::UNCERTAIN_VALUE.to_string()))
            .collect();
        NewProcess { _functions: set_functions_aside(), _parameters: parameters }
    }
}

/// The verdict for a command line a new process reads as a script.
pub fn command_verdict(input: &str) -> Verdict {
    new_process_verdict(input, true)
}

/// The verdict for the words a wrapper hands on as a command, which this shell already expanded.
pub(crate) fn argv_verdict(input: &str) -> Verdict {
    new_process_verdict(input, false)
}

fn new_process_verdict(input: &str, script_text: bool) -> Verdict {
    let _rules = crate::allowlist::suspended();
    let Some(_guard) = ClassifyGuard::enter(input.len()) else {
        return Verdict::Denied; // classification budget spent — fail closed
    };
    let Some(script) = parse(input) else {
        return Verdict::Denied;
    };
    let _own = NewProcess::enter(script_text);
    let verdict = script_verdict(&script);
    if super::scope_budget::walk_untrusted() {
        return Verdict::Denied; // shell state the walk could not track — fail closed
    }
    verdict
}

pub(super) fn starts_a_shell_with_a_startup_file(cmd: &SimpleCmd) -> bool {
    let words: Vec<String> = cmd.words.iter().map(Word::eval).collect();
    cmd.env
        .iter()
        .any(|(name, value)| crate::envvars::runs_a_shell_with_a_startup_file(name, &value.eval(), words.iter().map(String::as_str)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn a_child_script_never_reads_an_unexported_value(name in "SC_[A-Z]{1,6}", file in "[a-z]{1,8}") {
            let line = format!("{name}=./{file}; bash -c 'touch \"${name}/etc/x\"'");
            prop_assert!(!command_verdict(&line).is_allowed(), "{}", line);
            let _bound = crate::pathctx::enter_var(name.clone(), format!("./{file}"));
            let word = format!("touch \"${name}\"");
            prop_assert!(!command_verdict(&word).is_allowed(), "{}", word);
            prop_assert!(argv_verdict(&word).is_allowed(), "{}", word);
        }
    }
}
