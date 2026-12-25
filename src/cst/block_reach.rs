//! Whether a line an entry would approve could reach a blocked command. It reads the line as text
//! and only ever refuses, so it needs to understand no command: a refused entry counts as absent,
//! and the built-in rules judge the line or it asks.

use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::LazyLock;

use super::{Redir, SimpleCmd, Word, WordPart};
use crate::parse::Token;
use crate::registry::{DenyRule, DenySubStep};

#[derive(serde::Deserialize)]
struct StartsNothing {
    commands: HashSet<String>,
}

static STARTS_NOTHING: LazyLock<HashSet<String>> = LazyLock::new(|| {
    toml::from_str::<StartsNothing>(include_str!("../../starts-nothing.toml"))
        .expect("starts-nothing.toml is invalid TOML")
        .commands
});

const UNREAD: &str = "__SAFE_CHAINS_UNREAD__";

/// The words of the command being judged, after its name, and the input it and the commands around
/// it were given.
#[derive(Default)]
struct Line {
    words: Option<Vec<Word>>,
    redirects: Vec<Redir>,
    piped: bool,
}

thread_local! {
    static LINE: RefCell<Line> = RefCell::default();
}

#[must_use]
pub(crate) struct LineGuard(Option<Vec<Word>>, usize, bool);

impl Drop for LineGuard {
    fn drop(&mut self) {
        LINE.with_borrow_mut(|line| {
            line.words = self.0.take();
            line.redirects.truncate(self.1);
            line.piped = self.2;
        });
    }
}

/// Input that reaches every command judged while the guard is held.
pub(super) fn enter_input(redirects: &[Redir], piped: bool) -> LineGuard {
    LINE.with_borrow_mut(|line| {
        let guard = LineGuard(line.words.clone(), line.redirects.len(), line.piped);
        line.redirects.extend_from_slice(redirects);
        line.piped |= piped;
        guard
    })
}

pub(crate) fn enter_command(cmd: &SimpleCmd) -> LineGuard {
    let guard = enter_input(&cmd.redirs, false);
    let values = cmd.env.iter().map(|(_, value)| value);
    let words = cmd.words.iter().skip(1).chain(values).cloned().collect();
    LINE.with_borrow_mut(|line| line.words = Some(words));
    guard
}

/// Whether the entry for this line may not approve it.
pub(crate) fn refuses(tokens: &[Token]) -> bool {
    let Some(name) = tokens.first() else { return false };
    if !crate::registry::has_deny_rules() || starts_nothing(name) {
        return false;
    }
    LINE.with_borrow(|line| {
        let as_given;
        let words = if let Some(words) = &line.words {
            words
        } else {
            as_given = tokens[1..].iter().map(|token| Word(vec![WordPart::SQuote(token.as_str().to_string())])).collect();
            &as_given
        };
        may_reach_a_block(name.command_name(), words, &line.redirects, line.piped)
    })
}

fn starts_nothing(name: &Token) -> bool {
    let word = name.as_str();
    (!word.contains('/') || crate::engine::resolve::trusted_command_path(word)) && STARTS_NOTHING.contains(crate::registry::name_of(name))
}

fn may_reach_a_block(name: &str, words: &[Word], redirects: &[Redir], piped_in: bool) -> bool {
    if piped_in {
        return true;
    }
    let mut text = String::new();
    for word in words {
        text.push(' ');
        render(word, &mut text);
    }
    for redirect in redirects {
        text.push(' ');
        match redirect {
            Redir::HereStr(word) => render(word, &mut text),
            // A quoted here-document's body is not kept by the parser.
            Redir::HereDoc { body, .. } if !body.0.is_empty() => render(body, &mut text),
            Redir::HereDoc { .. } => return true,
            Redir::Write { target, .. } => render(target, &mut text),
            Redir::Read { target, .. } | Redir::ReadWrite { target, .. } => {
                if target.eval() != "/dev/null" {
                    return true;
                }
            }
            Redir::DupFd { src, .. } => {
                if *src == 0 {
                    return true;
                }
            }
        }
    }
    let text = text.replace("\\\n", "").replace(['"', '\'', '\\'], "");
    if unreadable(&text) {
        return true;
    }
    let tokens: Vec<String> = std::iter::once(name).chain(pieces(&text)).map(str::to_ascii_lowercase).collect();
    crate::registry::deny_rules().any(|rule| reaches(rule, &tokens))
}

/// The text the shell passes on for `word`: only an unquoted or double-quoted variable that the
/// line binds to known text is filled in.
fn render(word: &Word, out: &mut String) {
    for part in &word.0 {
        match part {
            WordPart::Lit(text) if crate::pathctx::names_a_loop_var(text) => out.push_str(UNREAD),
            WordPart::Lit(text) => out.push_str(&crate::pathctx::expand_vars(text, false)),
            WordPart::SQuote(text) => out.push_str(text),
            WordPart::Escape(c) => out.push(*c),
            WordPart::AnsiC(raw) => out.push_str(&super::ansi_c::decode(raw)),
            WordPart::DQuote(inner) => render(inner, out),
            WordPart::CmdSub(_) | WordPart::ProcSub(_) | WordPart::Backtick(_) | WordPart::Arith(_) => out.push_str(UNREAD),
        }
    }
}

fn pieces(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_whitespace() || ";|&(){}<>=,:'\"`".contains(c))
        .filter(|piece| !piece.is_empty())
}

fn last_part(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

/// Whether a word's value is not on the line.
pub(crate) fn unreadable(word: &str) -> bool {
    word.contains(['$', '`', '*', '?', '[', '{', '}']) || word.contains("__SAFE_CHAINS") || super::check::is_opaque_value(word)
}

/// Whether the words of a command, from the first one whose place is unknown, could hold the rest
/// of a blocked subcommand.
pub(crate) fn words_could_reach(steps: &[DenySubStep], words: &[Token]) -> bool {
    let words: Vec<_> = words.iter().map(|word| crate::pathctx::expand_vars(word.as_str(), false)).collect();
    if words.iter().any(|word| unreadable(word)) {
        return true;
    }
    let tokens: Vec<String> = words.iter().flat_map(|word| pieces(word)).map(str::to_ascii_lowercase).collect();
    in_order(steps.iter().map(|step| &step.names), &tokens)
}

/// Whether the rule's command and subcommand words appear in order, anything between them.
fn reaches(rule: &DenyRule, tokens: &[String]) -> bool {
    in_order(std::iter::once(&rule.commands).chain(rule.sub_path.iter().map(|step| &step.names)), tokens)
}

fn in_order<'a>(mut steps: impl Iterator<Item = &'a Vec<String>>, tokens: &[String]) -> bool {
    let mut rest = tokens.iter();
    steps.all(|names| {
        // A name such as `db:drop` is cut the way the line is.
        let spellings: Vec<Vec<String>> = names
            .iter()
            .map(|name| pieces(name).map(|piece| last_part(piece).to_ascii_lowercase()).collect())
            .collect();
        rest.any(|token| spellings.iter().any(|spelling| spelling.first().is_some_and(|piece| names_it(token, piece))))
            && spellings
                .iter()
                .any(|spelling| spelling.iter().skip(1).all(|piece| rest.any(|token| names_it(token, piece))))
    })
}

/// A flag may hold the name glued on (`-prm`).
fn names_it(token: &str, name: &str) -> bool {
    let word = last_part(token);
    word == name || crate::registry::builtin_name(word) == name || token.starts_with('-') && token.ends_with(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_said_to_start_nothing_is_built_in() {
        let unknown: Vec<&String> = STARTS_NOTHING.iter().filter(|name| !crate::handlers::is_built_in(name)).collect();
        assert!(unknown.is_empty(), "{unknown:?}");
    }
}
