use serde::Deserialize;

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
}
