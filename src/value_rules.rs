use serde::Deserialize;

use crate::parse::Token;
use crate::policy::{FlagSet, consumes_next_value};

/// Where a program takes the value of a valued short letter from. `rest_of_word` is getopt.
/// `next_word` takes the following word and goes on reading letters from the same one, so only
/// digits may follow the letter. `first_letter` reads one option per word, so the letter counts
/// only where it opens the word.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ShortValue {
    #[default]
    RestOfWord,
    NextWord,
    FirstLetter,
}

/// How many following words a bare flag (without `=value`) takes from the next token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NextWords {
    None,
    One,
    Either,
    Refused,
}

impl NextWords {
    pub(crate) fn merge(self, other: Self) -> Self {
        match (self, other) {
            (Self::Refused, _) | (_, Self::Refused) => Self::Refused,
            (a, b) if a == b => a,
            _ => Self::Either,
        }
    }
}

/// How a command reads option values where getopt's rules would approve more than it does.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValueRules {
    #[serde(default)]
    pub short_value: ShortValue,
    /// Short flags whose value is optional and only ever glued: the next word is never it.
    #[serde(default)]
    pub glued: Vec<String>,
    /// Short flags that take only a glued number, if any; what follows it is more flags.
    #[serde(default)]
    pub glued_number: Vec<String>,
    /// Flags whose value must be a number, because the program reads what follows one as options.
    #[serde(default)]
    pub number: Vec<String>,
    /// Flags whose value ends at a `$`, after which the program reads options again.
    #[serde(default)]
    pub ends_at_dollar: Vec<String>,
    /// Named short options whose glued value may begin with `-`, ending the short-cluster path
    /// scan at `-` right after that option letter. Never inferred from `valued`; add an entry only
    /// when the tool's documentation or source proves the option consumes the rest of the word.
    #[serde(default)]
    pub glued_dash: Vec<String>,
    /// The program takes the next word as a valued flag's value even when it starts with `-`, so
    /// that word is no flag and the words after it are not the value.
    #[serde(default)]
    pub dashed_value: bool,
    #[serde(skip)]
    pub(crate) optional_valued: Vec<String>,
}

impl ValueRules {
    pub fn accepts(&self, flag: &str, value: &str) -> bool {
        let listed = |flags: &[String]| flags.iter().any(|f| f == flag);
        (!listed(&self.number) || is_number(value)) && (!listed(&self.ends_at_dollar) || ends_only_at_the_end(value))
    }

    pub(crate) fn allows_equals(&self) -> bool {
        self.short_value != ShortValue::FirstLetter
    }
}

fn is_number(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b',' | b'+' | b'-'))
}

fn ends_only_at_the_end(value: &str) -> bool {
    let unknown = value.contains(crate::cst::eval::TAGGED_PREFIX) || crate::cst::opaque::is_flag_probe(value);
    !unknown && value.find('$').is_none_or(|at| at + 1 == value.len())
}

/// How many of the following words `flag` (without `=value`) takes from `next`, given one flag
/// table. A `--` there is the value to getopt and the end of the options to every later reader,
/// so it is refused. Where `next` starts with `-` and the command has no `dashed_value` rule,
/// callers judge both readings and take the stricter answer.
pub(crate) fn value_words<S: FlagSet + ?Sized, V: FlagSet + ?Sized>(
    standalone: &S,
    valued: &V,
    rules: Option<&ValueRules>,
    flag: &str,
    next: Option<&Token>,
) -> NextWords {
    if flag.len() == 2 && rules.is_some_and(|r| r.glued_number.contains_short(flag.as_bytes()[1])) {
        return separate_number_words(next);
    }
    let joined_only =
        rules.is_some_and(|r| r.optional_valued.contains_flag(flag) || (flag.len() == 2 && r.glued.contains_short(flag.as_bytes()[1])));
    if joined_only {
        return NextWords::None;
    }
    let is_standalone = standalone.contains_flag(flag);
    let is_valued = valued.contains_flag(flag);
    if is_standalone && !is_valued {
        return NextWords::None;
    }
    let Some(word) = next else {
        return NextWords::None;
    };
    if is_standalone && is_valued {
        return if *word == "--" || consumes_next_value(Some(word)) { NextWords::Either } else { NextWords::None };
    }
    if !is_valued {
        return NextWords::Either;
    }
    if *word == "--" {
        return NextWords::Refused;
    }
    if rules.is_some_and(|r| r.dashed_value) || consumes_next_value(Some(word)) {
        return if rules.is_none_or(|r| r.accepts(flag, word.as_str())) { NextWords::One } else { NextWords::Refused };
    }
    if rules.is_some_and(|r| !r.accepts(flag, word.as_str())) {
        return NextWords::Refused;
    }
    NextWords::Either
}

/// [`value_words`] for the valued letter at byte `at` of the joined word `token`.
pub(crate) fn short_value_words<S: FlagSet + ?Sized, V: FlagSet + ?Sized>(
    standalone: &S,
    valued: &V,
    rules: Option<&ValueRules>,
    token: &str,
    at: usize,
    next: Option<&Token>,
) -> NextWords {
    let flag = format!("-{}", char::from(token.as_bytes()[at]));
    let rest = &token[at + 1..];
    match rules.map(|r| r.short_value) {
        Some(ShortValue::FirstLetter) if at != 1 => return NextWords::Refused,
        Some(ShortValue::FirstLetter) if !rest.is_empty() => {
            return if is_number(rest) { NextWords::None } else { NextWords::Refused };
        }
        Some(ShortValue::NextWord) if !rest.is_empty() => {
            return if rest.bytes().all(|b| b.is_ascii_digit()) { NextWords::None } else { NextWords::Refused };
        }
        _ => {}
    }
    if rest.is_empty() {
        value_words(standalone, valued, rules, &flag, next)
    } else if rules.is_none_or(|r| r.accepts(&flag, rest)) {
        NextWords::None
    } else {
        NextWords::Refused
    }
}

/// How many words a flag that takes an optional number takes from the next one. A word that opens
/// with a digit is that flag's, and what follows the digits in it is read as more flags (`lsof -o
/// 5v` runs `-v`), so anything but a whole number is not read.
fn separate_number_words(next: Option<&Token>) -> NextWords {
    let Some(word) = next.map(Token::as_str).filter(|word| word.starts_with(|c: char| c.is_ascii_digit())) else {
        return NextWords::None;
    };
    if word.bytes().all(|b| b.is_ascii_digit()) { NextWords::One } else { NextWords::Refused }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn a_number_followed_by_an_option_is_never_accepted(number in "[0-9]{1,4}", rest in "[a-zA-Z =$][a-zA-Z0-9/ ]{0,8}") {
            let rules = ValueRules { number: vec!["-b".into()], ..ValueRules::default() };
            prop_assert!(rules.accepts("-b", &number));
            let joined = format!("{number}{rest}");
            prop_assert!(!rules.accepts("-b", &joined));
        }

        #[test]
        fn nothing_may_follow_a_dollar(head in "[a-z]{0,6}", tail in "[a-z0-9/$-]{1,8}") {
            let rules = ValueRules { ends_at_dollar: vec!["-P".into()], ..ValueRules::default() };
            let anchored = format!("{head}$");
            let followed = format!("{head}${tail}");
            prop_assert!(rules.accepts("-P", &anchored));
            prop_assert!(!rules.accepts("-P", &followed));
            prop_assert!(rules.accepts("-x", &followed));
        }
    }

    #[test]
    fn a_substituted_value_may_hold_anything_past_a_dollar() {
        let rules = ValueRules { ends_at_dollar: vec!["-P".into()], ..ValueRules::default() };
        assert!(!rules.accepts("-P", &format!("{}0__", crate::cst::eval::TAGGED_PREFIX)));
    }
}
