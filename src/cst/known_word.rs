//! Whether a call's argument is one word that is known, decided by listing what is. Everything not
//! listed may be several words to the shell, or none, or other text, and is unknown.

use super::{Word, WordPart};
use crate::pathctx::item_shape::{Binding, binding};

/// The one word `word` certainly passes, `None` when it is not known to be one. Listed: unquoted
/// plain characters, after an optional `~/`; single-quoted text; double-quoted text and variables
/// with a value the line gave; and an unquoted variable whose value is plain, while `IFS` is
/// untouched.
pub(super) fn one_known_word(word: &Word) -> Option<String> {
    let mut out = String::new();
    for (at, part) in super::eval::merged_literals(word).iter().enumerate() {
        match part {
            WordPart::Lit(text) => {
                let tilde = at == 0 && text.starts_with("~/") && matches!(binding("HOME"), Binding::Unbound);
                let text = if tilde {
                    out.push_str("~/");
                    &text[2..]
                } else {
                    text
                };
                // zsh reads a leading `=` as a command to look up.
                if out.is_empty() && text.starts_with('=') {
                    return None;
                }
                spliced(text, false, &mut out)?;
            }
            WordPart::SQuote(text) if !text.contains('$') => out.push_str(text),
            WordPart::DQuote(inner) => {
                for part in super::eval::merged_literals(inner) {
                    let WordPart::Lit(text) = part else { return None };
                    spliced(&text, true, &mut out)?;
                }
            }
            _ => return None,
        }
    }
    Some(out)
}

/// A character no shell splits on, matches files with, or expands.
fn plain(c: char) -> bool {
    c.is_ascii_alphanumeric() || "_./:=@%+,-".contains(c)
}

/// Appends `text` with each variable's value in it. Unquoted, the text and the values must be
/// plain, and a value not empty.
fn spliced(mut text: &str, quoted: bool, out: &mut String) -> Option<()> {
    let literal = |s: &str, out: &mut String| (quoted || s.chars().all(plain)).then(|| out.push_str(s));
    while let Some((before, after)) = text.split_once('$') {
        literal(before, out)?;
        let (name, rest) = variable(after)?;
        let Binding::Value(value) = binding(name) else { return None };
        let unknown = value == super::scope_budget::UNCERTAIN_VALUE || value.contains('$') || super::check::is_opaque_value(&value);
        let comes_apart = !quoted
            && (value.is_empty()
                || !value.chars().all(plain)
                || value.contains("__SAFE_CHAINS_")
                || !matches!(binding("IFS"), Binding::Unbound));
        if unknown || comes_apart {
            return None;
        }
        out.push_str(&value);
        text = rest;
    }
    literal(text, out)
}

/// The variable `after` a `$` names, and the text past it. Unbraced, zsh reads more into some of
/// what follows: a second digit of a position, a `[subscript]` and a `:modifier`.
fn variable(after: &str) -> Option<(&str, &str)> {
    if let Some(braced) = after.strip_prefix('{') {
        let (name, rest) = braced.split_once('}')?;
        let digits = name.bytes().all(|b| b.is_ascii_digit());
        let identifier = !name.starts_with(|c: char| c.is_ascii_digit()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        return (!name.is_empty() && (digits || identifier)).then_some((name, rest));
    }
    let positional = after.starts_with(|c: char| c.is_ascii_digit());
    let len = if positional { 1 } else { after.bytes().take_while(|&b| b.is_ascii_alphanumeric() || b == b'_').count() };
    let (name, rest) = after.split_at(len);
    let more = if positional {
        rest.starts_with(|c: char| c.is_ascii_digit())
    } else {
        rest.starts_with(|c: char| c.is_alphanumeric())
    };
    let modified = rest.strip_prefix(':').is_some_and(|m| m.starts_with(|c: char| c.is_ascii_alphabetic() || c == '&'));
    (!name.is_empty() && !more && !modified && !rest.starts_with('[')).then_some((name, rest))
}
