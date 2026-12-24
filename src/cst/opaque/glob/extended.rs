use std::cell::RefCell;

use crate::cst::{Word, WordPart};

thread_local! {
    static EXTENDED_GLOBS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static EXEMPTED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

pub(crate) struct ExtendedGlobGuard(Option<usize>);

impl Drop for ExtendedGlobGuard {
    fn drop(&mut self) {
        if let Some(prev_len) = self.0 {
            EXTENDED_GLOBS.with(|cell| cell.borrow_mut().truncate(prev_len));
        }
    }
}

struct ExemptGuard;

impl Drop for ExemptGuard {
    fn drop(&mut self) {
        EXEMPTED.with(|cell| {
            cell.borrow_mut().pop();
        });
    }
}

pub(crate) fn enter_extended_globs(words: Vec<String>) -> ExtendedGlobGuard {
    if words.is_empty() {
        return ExtendedGlobGuard(None);
    }
    let prev = EXTENDED_GLOBS.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let prev = borrow.len();
        borrow.extend(words);
        prev
    });
    ExtendedGlobGuard(Some(prev))
}

pub(crate) fn without_extended_glob<T>(path: &str, f: impl FnOnce() -> T) -> T {
    EXEMPTED.with(|cell| cell.borrow_mut().push(path.to_string()));
    let _guard = ExemptGuard;
    f()
}

#[derive(Clone, Copy)]
pub(crate) enum TildeContext {
    Standard,
    AfterEquals { has_wildcard: bool },
}

impl TildeContext {
    pub(crate) fn from_flags(after_eq: bool, has_wildcard: bool) -> Self {
        if after_eq { Self::AfterEquals { has_wildcard } } else { Self::Standard }
    }
}

pub(crate) fn is_extended_glob_char(c: char, is_start: bool, is_end: bool, tilde: TildeContext) -> bool {
    let tilde_glob = match tilde {
        TildeContext::Standard => true,
        TildeContext::AfterEquals { has_wildcard } => has_wildcard,
    };
    c == '^' || (c == '#' && !is_start) || (c == '~' && !is_start && !is_end && tilde_glob)
}

fn text_has_wildcard(text: &str) -> bool {
    text.char_indices().any(|(i, c)| c == '*' || c == '?' || (c == '[' && text[i + 1..].contains(']')))
}

fn word_has_unquoted_wildcard(word: &Word) -> bool {
    let mut saw_bracket = false;
    for part in &word.0 {
        if let WordPart::Lit(text) = part {
            for c in text.chars() {
                if matches!(c, '*' | '?') || (c == ']' && saw_bracket) {
                    return true;
                }
                if c == '[' {
                    saw_bracket = true;
                }
            }
        }
    }
    false
}

pub(crate) fn word_has_extended_glob(word: &Word) -> bool {
    let total = word.0.len();
    let has_wildcard = word_has_unquoted_wildcard(word);
    let mut at_start = true;
    let mut after_eq = false;
    for (idx, part) in word.0.iter().enumerate() {
        match part {
            WordPart::Lit(text) => {
                for (byte_idx, c) in text.char_indices() {
                    let is_start = at_start && byte_idx == 0;
                    let is_end = idx + 1 == total && byte_idx + c.len_utf8() == text.len();
                    if is_extended_glob_char(c, is_start, is_end, TildeContext::from_flags(after_eq, has_wildcard)) {
                        return true;
                    }
                    after_eq = c == '=';
                }
                if !text.is_empty() {
                    at_start = false;
                }
            }
            _ => {
                at_start = false;
                after_eq = false;
            }
        }
    }
    false
}

pub(crate) fn starts_with_empty_quote(word: &Word) -> bool {
    match word.0.first() {
        Some(WordPart::SQuote(s)) => s.is_empty(),
        Some(WordPart::DQuote(inner)) => inner.0.is_empty(),
        _ => false,
    }
}

pub(crate) fn text_has_extended_glob(text: &str, empty_quote_prefix: bool) -> bool {
    let len = text.len();
    let has_wildcard = text_has_wildcard(text);
    let mut after_eq = false;
    for (idx, c) in text.char_indices() {
        let is_start = !empty_quote_prefix && idx == 0;
        let is_end = idx + c.len_utf8() == len;
        if is_extended_glob_char(c, is_start, is_end, TildeContext::from_flags(after_eq, has_wildcard)) {
            return true;
        }
        after_eq = c == '=';
    }
    false
}

pub(crate) fn extended_glob_words(word: &Word) -> Vec<String> {
    if !word_has_extended_glob(word) {
        return Vec::new();
    }
    let expanded = word.expand();
    if expanded.len() == 1 {
        return expanded;
    }
    let empty_prefix = starts_with_empty_quote(word);
    expanded.into_iter().filter(|s| text_has_extended_glob(s, empty_prefix)).collect()
}

pub(crate) fn is_active_extended_glob(path: &str) -> bool {
    if !path.contains(['#', '^', '~']) {
        return false;
    }
    if EXEMPTED.with(|cell| cell.borrow().iter().any(|exempt| exempt == path)) {
        return false;
    }
    EXTENDED_GLOBS.with(|cell| cell.borrow().iter().any(|entry| matches_operand(entry, path)))
}

fn matches_operand(entry: &str, path: &str) -> bool {
    entry == path
        || path.strip_prefix(entry).is_some_and(|rest| rest.starts_with('/'))
        || entry
            .split_once('=')
            .is_some_and(|(_, value)| value == path || path.strip_prefix(value).is_some_and(|rest| rest.starts_with('/')))
        || (entry.starts_with('-') && !entry.starts_with("--") && entry.ends_with(path))
        || crate::engine::resolve::locus::url::file_url_local(entry)
            .is_some_and(|local| local == path || path.strip_prefix(local).is_some_and(|rest| rest.starts_with('/')))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn quoted_or_escaped_extended_glob_chars_are_never_flagged(
            prefix in "[a-z0-9./]{0,8}",
            ch in prop::sample::select(&['#', '^', '~'][..]),
            suffix in "[a-z0-9./]{0,8}",
            quoting in 0u8..3,
        ) {
            let quoted = match quoting {
                0 => Word(vec![WordPart::SQuote(format!("{prefix}{ch}{suffix}"))]),
                1 => Word(vec![WordPart::DQuote(Word(vec![WordPart::Lit(format!("{prefix}{ch}{suffix}"))]))]),
                _ => Word(vec![WordPart::Lit(prefix), WordPart::Escape(ch), WordPart::Lit(suffix)]),
            };
            prop_assert!(!word_has_extended_glob(&quoted));
        }

        #[test]
        fn unquoted_extended_glob_chars_are_flagged_except_leading_hash_and_boundary_tilde(
            prefix in "[a-z0-9./]{1,6}",
            suffix in "[a-z0-9./]{1,6}",
        ) {
            for flagged in [
                format!("{prefix}#{suffix}"),
                format!("{prefix}#"),
                format!("^{suffix}"),
                format!("{prefix}^{suffix}"),
                format!("{prefix}^"),
                format!("{prefix}~{suffix}"),
            ] {
                prop_assert!(word_has_extended_glob(&Word::literal(&flagged)), "{}", flagged);
            }
            for unflagged in [format!("{prefix}~"), format!("~/{prefix}"), format!("~/{prefix}~")] {
                prop_assert!(!word_has_extended_glob(&Word::literal(&unflagged)), "{}", unflagged);
            }
        }

        #[test]
        fn tilde_after_equals_only_flags_with_shell_glob_trigger(
            flag in "(--[a-z-]{1,10}|[A-Z_]{1,6}|-[a-z])",
            path in "([.a-z0-9_/-]{1,12})?",
        ) {
            let unflagged = format!("{flag}=~/{path}");
            prop_assert!(!word_has_extended_glob(&Word::literal(&unflagged)), "{}", unflagged);
            prop_assert!(!text_has_extended_glob(&unflagged, false), "{}", unflagged);

            for flagged in [
                format!("{flag}=*~/{path}"),
                format!("*=~/{path}"),
                format!("{flag}=?~/{path}"),
                format!("{flag}=[a]~/{path}"),
                format!("{flag}=~/{path}*"),
                format!("{flag}=~/{path}1~2"),
                format!("{flag}=~/{path}1#"),
                format!("{flag}=^~/{path}"),
            ] {
                prop_assert!(word_has_extended_glob(&Word::literal(&flagged)), "{}", flagged);
                prop_assert!(text_has_extended_glob(&flagged, false), "{}", flagged);
            }
        }
    }

    #[test]
    fn equals_tilde_cases_match_shell_glob_rules() {
        for ok in
            ["--target-directory=~/.config", "dd=~/.zshrc", "jj=~/notes", "--env=FOO=~/.config", "--flag=~", "--flag=~user", "=~/.config"]
        {
            assert!(!word_has_extended_glob(&Word::literal(ok)), "{ok}");
            assert!(!text_has_extended_glob(ok, false), "{ok}");
        }
        for glob in ["--flag=*~/.config", "*=~/.config", "--flag=~/Cargo*", "--flag=~/.config~x", "--flag=a~/.config", "a=1~2"] {
            assert!(word_has_extended_glob(&Word::literal(glob)), "{glob}");
            assert!(text_has_extended_glob(glob, false), "{glob}");
        }
        let quoted_prefix =
            Word(vec![WordPart::Lit("--flag=".to_string()), WordPart::DQuote(Word(vec![])), WordPart::Lit("~/.config".to_string())]);
        assert!(word_has_extended_glob(&quoted_prefix));
    }
}
