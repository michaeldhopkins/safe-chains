//! Patterns that may become no word. With `nullglob` a pattern matching nothing is removed, so the
//! word after it takes its place: `find . -name zz* -name -delete` then deletes. A line that may
//! turn such an option on is refused wherever a command is given an unquoted pattern.

use crate::cst::{Cmd, Script, SimpleCmd, Word, WordPart};

thread_local! {
    static DROPS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

const OPTIONS: &[&str] = &["dotglob", "extglob", "failglob", "nullglob"];

/// Entering never clears the mark an outer guard set.
pub(crate) struct DroppedGuard(bool);

impl Drop for DroppedGuard {
    fn drop(&mut self) {
        DROPS.with(|cell| cell.set(self.0));
    }
}

pub(crate) fn enter_dropped_patterns(script: &Script) -> DroppedGuard {
    let on = script_turns_on(script);
    DroppedGuard(DROPS.with(|cell| cell.replace(cell.get() || on)))
}

/// Whether something could take the place of a pattern `cmd` is given: the pattern is the command
/// name, follows a flag, or has a plain word after it. Patterns that end the command move nothing.
pub(crate) fn drops_a_pattern(cmd: &SimpleCmd) -> bool {
    DROPS.with(std::cell::Cell::get)
        && cmd.words.iter().position(holds_a_pattern).is_some_and(|first| {
            let follows_a_flag = first.checked_sub(1).is_none_or(|before| {
                let before = cmd.words[before].eval();
                before.starts_with('-') && before != "--"
            });
            follows_a_flag || !cmd.words[first..].iter().all(holds_a_pattern)
        })
}

fn holds_a_pattern(word: &Word) -> bool {
    let unquoted: String = word
        .0
        .iter()
        .filter_map(|part| match part {
            WordPart::Lit(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    unquoted.contains(['*', '?']) || unquoted.find('[').is_some_and(|at| unquoted[at..].contains(']'))
}

fn script_turns_on(script: &Script) -> bool {
    script.0.iter().any(|stmt| stmt.pipeline.commands.iter().any(cmd_turns_on))
}

fn cmd_turns_on(cmd: &Cmd) -> bool {
    match cmd {
        Cmd::Simple(s) => simple_turns_on(s),
        Cmd::Subshell { body, .. } | Cmd::BraceGroup { body, .. } | Cmd::FunctionDef { body, .. } | Cmd::For { body, .. } => {
            script_turns_on(body)
        }
        Cmd::While { cond, body, .. } | Cmd::Until { cond, body, .. } => script_turns_on(cond) || script_turns_on(body),
        Cmd::If { branches, else_body, .. } => {
            branches.iter().any(|b| script_turns_on(&b.cond) || script_turns_on(&b.body)) || else_body.as_ref().is_some_and(script_turns_on)
        }
        Cmd::Case { arms, .. } => arms.iter().any(|arm| script_turns_on(&arm.body)),
        Cmd::DoubleBracket { .. } => false,
    }
}

/// `shopt -s` naming such an option, or naming one the line does not spell out.
fn simple_turns_on(s: &SimpleCmd) -> bool {
    let words: Vec<String> = s.words.iter().flat_map(Word::expand).collect();
    let mut words = words.iter().skip_while(|w| matches!(w.as_str(), "builtin" | "command" | "time" | "-p" | "--"));
    if words.next().is_none_or(|w| w != "shopt") {
        return false;
    }
    let (flags, names): (Vec<&String>, Vec<&String>) = words.partition(|w| w.starts_with('-'));
    flags.iter().any(|f| f.contains('s'))
        && names
            .iter()
            .any(|name| OPTIONS.contains(&name.as_str()) || name.contains(['$', '`']) || name.contains("__SAFE_CHAINS_"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn a_pattern_is_dropped_only_on_a_line_that_turns_the_option_on(
            option in prop::sample::select(OPTIONS.to_vec()),
            flags in prop::sample::select(vec!["-s", "-qs", "-sq", "-q -s"]),
            name in "[a-z]{1,8}",
        ) {
            let on = crate::cst::parse(&format!("shopt {flags} {option}; ls {name}*")).expect("parses");
            let off = crate::cst::parse(&format!("shopt -u {option}; ls {name}*")).expect("parses");
            prop_assert!(script_turns_on(&on));
            prop_assert!(!script_turns_on(&off));
        }
    }
}
