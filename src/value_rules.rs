use serde::Deserialize;

use crate::parse::Token;
use crate::policy::consumes_next_value;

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
    /// The program takes the next word as a valued flag's value even when it starts with `-`, so
    /// that word is no flag and the words after it are not the value.
    #[serde(default)]
    pub dashed_value: bool,
}

impl ValueRules {
    pub fn accepts(&self, flag: &str, value: &str) -> bool {
        let listed = |flags: &[String]| flags.iter().any(|f| f == flag);
        (!listed(&self.number) || is_number(value)) && (!listed(&self.ends_at_dollar) || ends_only_at_the_end(value))
    }
}

fn is_number(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b',' | b'+' | b'-'))
}

fn ends_only_at_the_end(value: &str) -> bool {
    let unknown = value.contains(crate::cst::eval::TAGGED_PREFIX) || crate::cst::opaque::is_flag_probe(value);
    !unknown && value.find('$').is_none_or(|at| at + 1 == value.len())
}

/// How many of the following words the valued `flag` takes, or `None` where the line cannot be
/// read. A `--` there is the value to getopt and the end of the options to every later reader, so
/// it is read as neither.
pub(crate) fn value_words(rules: Option<&ValueRules>, flag: &str, next: Option<&Token>) -> Option<usize> {
    if next.is_some_and(|word| *word == "--") {
        return None;
    }
    match next {
        Some(word) if rules.is_some_and(|r| r.dashed_value) || consumes_next_value(next) => {
            rules.is_none_or(|r| r.accepts(flag, word.as_str())).then_some(1)
        }
        _ => Some(0),
    }
}

/// [`value_words`] for the valued letter at byte `at` of the joined word `token`.
pub(crate) fn short_value_words(rules: Option<&ValueRules>, token: &str, at: usize, next: Option<&Token>) -> Option<usize> {
    let flag = format!("-{}", char::from(token.as_bytes()[at]));
    let rest = &token[at + 1..];
    match rules.map(|r| r.short_value) {
        Some(ShortValue::FirstLetter) if at != 1 => return None,
        Some(ShortValue::NextWord) if !rest.is_empty() => return rest.bytes().all(|b| b.is_ascii_digit()).then_some(0),
        _ => {}
    }
    if rest.is_empty() { value_words(rules, &flag, next) } else { rules.is_none_or(|r| r.accepts(&flag, rest)).then_some(0) }
}

/// How many words a flag that takes an optional number takes from the next one. A word that opens
/// with a digit is that flag's, and what follows the digits in it is read as more flags (`lsof -o
/// 5v` runs `-v`), so anything but a whole number is not read.
pub(crate) fn separate_number_words(next: Option<&Token>) -> Option<usize> {
    let Some(word) = next.map(Token::as_str).filter(|word| word.starts_with(|c: char| c.is_ascii_digit())) else {
        return Some(0);
    };
    word.bytes().all(|b| b.is_ascii_digit()).then_some(1)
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
