//! Whether a line an entry would approve could reach a blocked command. It reads the whole command
//! line as text under each quote-and-escape reading and only ever refuses, so it needs to understand
//! no command: a refused entry counts as absent, and the built-in rules judge the line or it asks.

use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::LazyLock;

use crate::parse::Token;
use crate::registry::DenyRule;

#[derive(serde::Deserialize)]
struct StartsNothing {
    commands: HashSet<String>,
}

static STARTS_NOTHING: LazyLock<HashSet<String>> = LazyLock::new(|| {
    toml::from_str::<StartsNothing>(include_str!("../../starts-nothing.toml"))
        .expect("starts-nothing.toml is invalid TOML")
        .commands
});

thread_local! {
    static LINE: RefCell<Option<String>> = const { RefCell::new(None) };
}

#[must_use]
pub(crate) struct WholeLineGuard(bool);

impl Drop for WholeLineGuard {
    fn drop(&mut self) {
        if self.0 {
            LINE.with_borrow_mut(|line| *line = None);
        }
    }
}

pub(crate) fn enter_line(input: &str) -> WholeLineGuard {
    LINE.with_borrow_mut(|line| {
        let outermost = line.is_none();
        if outermost {
            *line = Some(input.to_string());
        }
        WholeLineGuard(outermost)
    })
}

pub(crate) fn refuses(tokens: &[Token]) -> bool {
    let Some(name) = tokens.first() else { return false };
    if !crate::registry::has_deny_rules() || starts_nothing(name) {
        return false;
    }
    if super::stdin_fed::external_input() {
        return true;
    }
    LINE.with_borrow(|line| match line.as_deref() {
        Some(text) => may_reach_a_block(text),
        None => {
            let joined = tokens.iter().map(Token::as_str).collect::<Vec<_>>().join(" ");
            may_reach_a_block(&joined)
        }
    })
}

fn starts_nothing(name: &Token) -> bool {
    let word = name.as_str();
    (!word.contains('/') || crate::engine::resolve::trusted_command_path(word)) && STARTS_NOTHING.contains(crate::registry::name_of(name))
}

fn may_reach_a_block(text: &str) -> bool {
    if unreadable(text) {
        return true;
    }
    let rules: Vec<_> = crate::registry::deny_rules().collect();
    readings(text).any(|tokens| rules.iter().any(|rule| reaches(rule, &tokens)))
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '/')
}

fn split_word_chars(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !is_word_char(c))
        .filter(|piece| !piece.is_empty())
        .map(str::to_ascii_lowercase)
}

fn pieces(text: &str, delete: &str, blank_bs: bool) -> Vec<String> {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if blank_bs {
                while chars.peek() == Some(&'\\') {
                    chars.next();
                }
                let _ = chars.next();
                out.push(' ');
            } else if chars.peek() == Some(&'\n') {
                chars.next();
            }
        } else if delete.contains(c) {
            continue;
        } else if matches!(c, '"' | '\'') && chars.peek() == Some(&c) {
            chars.next();
        } else if is_word_char(c) {
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(' ');
        }
    }
    out.split_whitespace().map(str::to_string).collect()
}

fn readings(text: &str) -> impl Iterator<Item = Vec<String>> + '_ {
    ["\"'[]()", "", "'[]()", "\"[]()"]
        .into_iter()
        .flat_map(move |delete| [false, true].into_iter().map(move |blank_bs| pieces(text, delete, blank_bs)))
}

fn last_part(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

fn has_letter_escape(text: &str) -> bool {
    text.as_bytes()
        .windows(2)
        .any(|w| w[0] == b'\\' && matches!(w[1], b'x' | b'u' | b'U' | b'0'..=b'9'))
}

fn has_inline_glob(text: &str) -> bool {
    text.as_bytes()
        .windows(3)
        .any(|w| matches!(w[1], b'^' | b'#' | b'~') && w[0].is_ascii_alphabetic() && w[2].is_ascii_alphabetic())
}

pub(crate) fn unreadable(text: &str) -> bool {
    text.contains(['$', '`', '*', '?', '[', '{'])
        || text.contains("__SAFE_CHAINS")
        || super::check::is_opaque_value(text)
        || has_letter_escape(text)
        || has_inline_glob(text)
}

pub(crate) fn words_could_reach(steps: &[Vec<String>], words: &[Token]) -> bool {
    let text = words
        .iter()
        .map(|word| crate::pathctx::expand_vars(word.as_str(), false))
        .collect::<Vec<_>>()
        .join(" ");
    unreadable(&text) || readings(&text).any(|tokens| in_order(steps, &tokens))
}

fn reaches(rule: &DenyRule, tokens: &[String]) -> bool {
    in_order(&crate::registry::rule_steps(rule), tokens)
}

fn in_order(steps: &[Vec<String>], tokens: &[String]) -> bool {
    let mut rest = tokens;
    for names in steps {
        let Some(after) = names.iter().filter_map(|name| match_spelling(name, rest)).max_by_key(|s| s.len()) else {
            return false;
        };
        rest = after;
    }
    true
}

fn match_spelling<'a>(name: &str, mut rest: &'a [String]) -> Option<&'a [String]> {
    let mut parts = split_word_chars(name).peekable();
    parts.peek()?;
    for part in parts {
        let want = last_part(&part);
        let pos = rest.iter().position(|token| names_it(token, want))?;
        rest = &rest[pos + 1..];
    }
    Some(rest)
}

fn names_it(token: &str, name: &str) -> bool {
    let word = last_part(token);
    word == name
        || crate::registry::builtin_name(word) == name
        || (token.starts_with('-') && !token.starts_with("--") && token.ends_with(name))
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
