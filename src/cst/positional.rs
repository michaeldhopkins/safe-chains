//! A function body with its quoted positional parameters written out, so a helper such as
//! `show() { ls "$1"; }` is judged by what each call passes.
//!
//! Only a whole word `"$N"`, `"${N}"`, `"$@"` or `"$*"` is replaced, by the literal word the shell
//! would put there, so no splitting or globbing is left to get wrong. Every other use stays as
//! written and is judged with the value unknown.

use super::{Cmd, Script, SimpleCmd, Word, WordPart};

/// Stands for an argument not yet known while a definition is judged.
const PLACEHOLDER: &str = "./sc_arg";

pub(super) enum Args<'a> {
    /// A definition: each parameter stands for one path in the working directory.
    Placeholder,
    /// A call: the leading arguments whose values are certain, and whether those are all of them.
    Call { values: &'a [String], complete: bool },
}

impl Args<'_> {
    /// The words `text` (the inside of a double-quoted word) stands for, `None` to leave it alone.
    fn words(&self, text: &str) -> Option<Vec<Word>> {
        let name = text.strip_prefix('$')?;
        let braced = name.strip_prefix('{').and_then(|n| n.strip_suffix('}'));
        let name = braced.unwrap_or(name);
        let literal = |v: &str| Word(vec![WordPart::SQuote(v.to_string())]);
        let numbered = |n: &str| n.bytes().all(|b| b.is_ascii_digit()) && !n.starts_with('0') && (braced.is_some() || n.len() == 1);
        let position = match name {
            "@" | "*" => None,
            _ if numbered(name) => Some(name.parse::<usize>().ok()?.checked_sub(1)?),
            _ => return None,
        };
        match (self, position) {
            (Args::Placeholder, _) => Some(vec![literal(PLACEHOLDER)]),
            (Args::Call { values, complete: true }, None) if name == "@" => Some(values.iter().map(|v| literal(v)).collect()),
            (Args::Call { values, complete: true }, None) if values.len() <= 1 => {
                Some(vec![literal(values.first().map_or("", String::as_str))])
            }
            (Args::Call { .. }, None) => None,
            (Args::Call { values, complete }, Some(at)) => {
                values.get(at).map(|v| vec![literal(v)]).or_else(|| complete.then(|| vec![literal("")]))
            }
        }
    }
}

/// `body` with its quoted parameters replaced, or `None` when it may renumber or reassign them.
pub(super) fn substituted(body: &Script, args: &Args) -> Option<Script> {
    if any_command(body, &renumbers) {
        return None;
    }
    let mut out = body.clone();
    script(&mut out, args);
    Some(out)
}

/// Whether `cmd` can change what `$1` holds: `shift`, `set`, zsh's `argv`, or a builtin that reads
/// or prints into a parameter named by number.
fn renumbers(cmd: &SimpleCmd) -> bool {
    let words: Vec<String> = cmd.words.iter().map(Word::eval).collect();
    let numbered = |w: &String| w.strip_prefix("-v").unwrap_or(w).starts_with(|c: char| c.is_ascii_digit());
    let fills = words.iter().any(|w| matches!(w.as_str(), "read" | "mapfile" | "readarray"))
        || words.iter().any(|w| w.starts_with("-v")) && words.iter().any(|w| matches!(w.as_str(), "printf" | "print"));
    words.iter().any(|w| matches!(w.as_str(), "shift" | "set" | "getopts") || w.contains("argv"))
        || fills && words.iter().any(numbered)
        || cmd
            .env
            .iter()
            .any(|(name, _)| name.starts_with(|c: char| c.is_ascii_digit()) || name.starts_with("argv"))
}

/// Whether `body` anywhere calls `name`, substitutions and nested bodies included.
pub(super) fn calls(body: &Script, name: &str) -> bool {
    any_command(body, &|cmd| cmd.words.first().is_some_and(|w| w.eval() == name))
}

fn any_command(body: &Script, test: &dyn Fn(&SimpleCmd) -> bool) -> bool {
    body.0.iter().flat_map(|stmt| &stmt.pipeline.commands).any(|cmd| match cmd {
        Cmd::Simple(s) => {
            test(s)
                || s.words.iter().chain(s.env.iter().map(|(_, v)| v)).any(|w| any_in_word(w, test))
                || s.redirs.iter().any(|r| any_in_redir(r, test))
        }
        Cmd::Subshell { body, .. } | Cmd::BraceGroup { body, .. } | Cmd::FunctionDef { body, .. } => any_command(body, test),
        Cmd::For { var, items, body, .. } => {
            var.starts_with(|c: char| c.is_ascii_digit()) || items.iter().any(|w| any_in_word(w, test)) || any_command(body, test)
        }
        Cmd::While { cond, body, .. } | Cmd::Until { cond, body, .. } => any_command(cond, test) || any_command(body, test),
        Cmd::If { branches, else_body, .. } => {
            branches.iter().any(|b| any_command(&b.cond, test) || any_command(&b.body, test))
                || else_body.as_ref().is_some_and(|e| any_command(e, test))
        }
        Cmd::DoubleBracket { words, .. } => words.iter().any(|w| any_in_word(w, test)),
        Cmd::Case { subject, arms, .. } => any_in_word(subject, test) || arms.iter().any(|a| any_command(&a.body, test)),
    })
}

fn any_in_redir(redir: &super::Redir, test: &dyn Fn(&SimpleCmd) -> bool) -> bool {
    match redir {
        super::Redir::Write { target, .. } | super::Redir::Read { target, .. } => any_in_word(target, test),
        super::Redir::HereStr(word) => any_in_word(word, test),
        _ => false,
    }
}

fn any_in_word(word: &Word, test: &dyn Fn(&SimpleCmd) -> bool) -> bool {
    word.0.iter().any(|part| match part {
        WordPart::CmdSub(inner) | WordPart::ProcSub(inner) => any_command(inner, test),
        WordPart::DQuote(inner) | WordPart::Arith(inner) => any_in_word(inner, test),
        WordPart::Backtick(raw) => super::escape::parse_backtick(raw).is_some_and(|inner| any_command(&inner, test)),
        _ => false,
    })
}

fn script(body: &mut Script, args: &Args) {
    for cmd in body.0.iter_mut().flat_map(|stmt| stmt.pipeline.commands.iter_mut()) {
        match cmd {
            Cmd::Simple(s) => {
                s.env.iter_mut().for_each(|(_, v)| inside(v, args));
                words(&mut s.words, args);
            }
            Cmd::Subshell { body, .. } | Cmd::BraceGroup { body, .. } => script(body, args),
            Cmd::For { items, body, .. } => {
                words(items, args);
                script(body, args);
            }
            Cmd::While { cond, body, .. } | Cmd::Until { cond, body, .. } => {
                script(cond, args);
                script(body, args);
            }
            Cmd::If { branches, else_body, .. } => {
                for branch in branches {
                    script(&mut branch.cond, args);
                    script(&mut branch.body, args);
                }
                if let Some(body) = else_body {
                    script(body, args);
                }
            }
            Cmd::Case { arms, .. } => arms.iter_mut().for_each(|arm| script(&mut arm.body, args)),
            // A nested definition's parameters are its own.
            Cmd::FunctionDef { .. } | Cmd::DoubleBracket { .. } => {}
        }
    }
}

fn words(list: &mut Vec<Word>, args: &Args) {
    let mut out = Vec::with_capacity(list.len());
    for mut word in list.iter().cloned() {
        if let [WordPart::DQuote(inner)] = word.0.as_slice()
            && inner.0.iter().all(|part| matches!(part, WordPart::Lit(_)))
            && let Some(replaced) = args.words(&inner.eval())
        {
            out.extend(replaced);
            continue;
        }
        inside(&mut word, args);
        out.push(word);
    }
    // A command left with no words would read as a bare assignment, which persists.
    if !out.is_empty() || list.is_empty() {
        *list = out;
    }
}

/// The substitutions inside `word`, which see the same parameters.
fn inside(word: &mut Word, args: &Args) {
    for part in &mut word.0 {
        match part {
            WordPart::CmdSub(inner) | WordPart::ProcSub(inner) => script(inner, args),
            WordPart::DQuote(inner) => inside(inner, args),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn parsed(text: &str) -> Script {
        super::super::parse(text).unwrap_or_else(|| panic!("failed to parse: {text}"))
    }

    proptest! {
        #[test]
        fn a_quoted_parameter_becomes_the_argument_written_there(
            args in prop::collection::vec("[a-z./-]{1,8}", 0..4),
            at in 1usize..5,
        ) {
            let call = Args::Call { values: &args, complete: true };
            let got = substituted(&parsed(&format!("cat \"${at}\" x")), &call);
            let expected = args.get(at - 1).cloned().unwrap_or_default();
            prop_assert_eq!(got, Some(parsed(&format!("cat '{expected}' x"))));
            let all: Vec<String> = args.iter().map(|a| format!("'{a}'")).collect();
            let got = substituted(&parsed("cat \"$@\""), &call);
            prop_assert_eq!(got.map(|s| s.0.len()), Some(1));
            let spelled = parsed(&format!("cat {}", all.join(" ")));
            prop_assert_eq!(substituted(&parsed("cat \"$@\""), &call), Some(spelled));
        }

        #[test]
        fn a_joined_list_is_written_out_only_for_one_argument_or_none(
            args in prop::collection::vec("[a-z./-]{0,8}", 0..5),
            complete in any::<bool>(),
            spelled in prop::sample::select(&["\"$*\"", "\"${*}\""][..]),
        ) {
            let body = parsed(&format!("cat {spelled}"));
            let got = substituted(&body, &Args::Call { values: &args, complete });
            let expected = if complete && args.len() <= 1 {
                parsed(&format!("cat '{}'", args.first().cloned().unwrap_or_default()))
            } else {
                body
            };
            prop_assert_eq!(got, Some(expected));
        }

        #[test]
        fn only_a_braced_parameter_takes_more_than_one_digit(digits in "[0-9]{1,3}") {
            let args: Vec<String> = (1..=999).map(|n| format!("a{n}")).collect();
            let call = Args::Call { values: &args, complete: true };
            let named = |spelled: String, written: bool| {
                let body = parsed(&format!("cat \"{spelled}\""));
                let expected = if written { parsed(&format!("cat 'a{}'", digits.parse::<usize>().unwrap_or(0))) } else { body.clone() };
                (substituted(&body, &call), Some(expected))
            };
            let canonical = !digits.starts_with('0');
            let (got, expected) = named(format!("${digits}"), canonical && digits.len() == 1);
            prop_assert_eq!(got, expected);
            let (got, expected) = named(format!("${{{digits}}}"), canonical);
            prop_assert_eq!(got, expected);
        }

        #[test]
        fn a_body_that_renumbers_its_parameters_is_left_alone(
            change in prop::sample::select(&["shift", "set -- /", "builtin shift", "read 1", "printf -v 1 x", "read argv"][..]),
        ) {
            let body = parsed(&format!("{{ {change}; cat \"$1\"; }}"));
            prop_assert!(substituted(&body, &Args::Placeholder).is_none(), "{}", change);
        }
    }

    #[test]
    fn a_parameter_inside_a_substitution_becomes_the_argument_written_there() {
        let values = ["a.txt".to_string()];
        let call = Args::Call { values: &values, complete: true };
        for (body, written) in [
            ("echo $(cat \"$1\")", "echo $(cat 'a.txt')"),
            ("cat <(cat \"$1\")", "cat <(cat 'a.txt')"),
            ("echo \"$(cat \"$1\")\"", "echo \"$(cat 'a.txt')\""),
        ] {
            assert_eq!(substituted(&parsed(body), &call), Some(parsed(written)), "{body}");
        }
    }
}
