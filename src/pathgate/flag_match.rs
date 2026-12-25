use std::collections::HashMap;

use super::Role;
use crate::parse::Token;
use crate::value_rules::{NextWords, value_words};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FlagValues<'a> {
    primary: Option<&'a str>,
    secondary: Option<&'a str>,
}

impl<'a> FlagValues<'a> {
    pub(super) const fn none() -> Self {
        Self { primary: None, secondary: None }
    }

    pub(super) const fn one(value: &'a str) -> Self {
        Self { primary: Some(value), secondary: None }
    }

    pub(super) const fn both(first: &'a str, second: &'a str) -> Self {
        Self { primary: Some(first), secondary: Some(second) }
    }

    pub(super) fn any(self, mut predicate: impl FnMut(&'a str) -> bool) -> bool {
        self.primary.is_some_and(&mut predicate) || self.secondary.is_some_and(predicate)
    }
}

fn short_attached(glued: &str) -> FlagValues<'_> {
    match glued.strip_prefix('=') {
        Some(stripped) => FlagValues::both(glued, stripped),
        None => FlagValues::one(glued),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Consumed {
    Fixed(usize),
    Either,
}

pub(super) type FlagWords<'a> = &'a dyn Fn(&str, Option<&Token>) -> Option<NextWords>;

/// If `tokens[i]` is one of `spec`'s mapped flags in any form — `-o V`, `--output=V`, glued
/// `-oV`, or clustered `-qO/etc/x` — return its (role, values, tokens-consumed). A short flag
/// followed by `=V` (`-f=V` or `-nf=V`) yields both `=V` (POSIX/GNU getopt) and `V` (parsers that
/// strip `=`), so the caller judges both readings.
pub(super) fn match_flag<'a>(
    flags: &HashMap<String, Role>,
    tokens: &'a [Token],
    i: usize,
    flag_words: FlagWords<'_>,
) -> Option<(Role, FlagValues<'a>, Consumed)> {
    let t = tokens[i].as_str();
    for (flag, &role) in flags {
        if t == flag {
            return Some(separate_value(role, flag, tokens, i, flag_words));
        }
        if let Some(v) = t.strip_prefix(flag.as_str()).and_then(|r| r.strip_prefix('=')) {
            let values = if flag.len() == 2 && flag.starts_with('-') { FlagValues::both(&t[2..], v) } else { FlagValues::one(v) };
            return Some((role, values, Consumed::Fixed(1)));
        }
    }
    if t.starts_with('-')
        && !t.starts_with("--")
        && let Some((role, glued)) = flags
            .iter()
            .filter(|(flag, role)| flag.len() > 2 && flag.starts_with('-') && !flag.starts_with("--") && **role != Role::Ignore)
            .filter_map(|(flag, &role)| t.strip_prefix(flag.as_str()).filter(|rest| !rest.is_empty()).map(|rest| (flag.len(), role, rest)))
            .max_by_key(|&(len, _, _)| len)
            .map(|(_, role, rest)| (role, rest))
    {
        return Some((role, short_attached(glued), 1));
    }
    let cluster = t.strip_prefix('-').filter(|c| !c.starts_with('-') && !c.is_empty())?;
    flags
        .iter()
        .filter(|(flag, _)| flag.len() == 2 && flag.starts_with('-'))
        .filter_map(|(flag, &role)| cluster.find(&flag[1..]).map(|p| (p, flag, role)))
        .min_by_key(|&(p, _, _)| p)
        .map(|(p, flag, role)| match &cluster[p + 1..] {
            "" => separate_value(role, flag, tokens, i, flag_words),
            glued => (role, short_attached(glued), Consumed::Fixed(1)),
        })
}

fn separate_value<'a>(
    role: Role,
    flag: &str,
    tokens: &'a [Token],
    i: usize,
    flag_words: FlagWords<'_>,
) -> (Role, FlagValues<'a>, Consumed) {
    let Some(next) = tokens.get(i + 1) else {
        return (role, FlagValues::one(""), Consumed::Fixed(2));
    };
    let words =
        flag_words(flag, Some(next)).unwrap_or_else(|| value_words(&[] as &[String], &[flag.to_string()][..], None, flag, Some(next)));
    match words {
        NextWords::None | NextWords::Refused => (role, FlagValues::none(), Consumed::Fixed(1)),
        NextWords::One => (role, FlagValues::one(next.as_str()), Consumed::Fixed(2)),
        NextWords::Either => (role, FlagValues::one(next.as_str()), Consumed::Either),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use proptest::prelude::*;

    use super::{Consumed, FlagValues, match_flag};
    use crate::parse::Token;
    use crate::pathgate::Role;
    use crate::value_rules::NextWords;

    fn toks(words: &[&str]) -> Vec<Token> {
        words.iter().map(|w| Token::from_raw((*w).to_string())).collect()
    }

    proptest! {
        #[test]
        fn every_spelling_of_a_mapped_flag_yields_the_same_value(
            letter in "[a-z]",
            booleans in "[A-Z]{0,3}",
            value in "[a-z0-9./~][a-z0-9./~-]{0,8}",
        ) {
            let short = format!("-{letter}");
            let flags = HashMap::from([(short.clone(), Role::Write)]);
            let valued = |_: &str, _: Option<&Token>| None;
            let separate = toks(&["cmd", &short, &value]);
            let equals_str = format!("={value}");
            let equals = toks(&["cmd", &format!("{short}={value}")]);
            let glued = toks(&["cmd", &format!("{short}{value}")]);
            let clustered = toks(&["cmd", &format!("-{booleans}{letter}"), &value]);
            let clustered_equals = toks(&["cmd", &format!("-{booleans}{letter}={value}")]);
            prop_assert_eq!(match_flag(&flags, &separate, 1, &valued), Some((Role::Write, FlagValues::one(value.as_str()), Consumed::Fixed(2))));
            prop_assert_eq!(
                match_flag(&flags, &equals, 1, &valued),
                Some((Role::Write, FlagValues::both(equals_str.as_str(), value.as_str()), Consumed::Fixed(1)))
            );
            prop_assert_eq!(
                match_flag(&flags, &clustered_equals, 1, &valued),
                Some((Role::Write, FlagValues::both(equals_str.as_str(), value.as_str()), Consumed::Fixed(1)))
            );
            prop_assert_eq!(match_flag(&flags, &clustered, 1, &valued), Some((Role::Write, FlagValues::one(value.as_str()), Consumed::Fixed(2))));
            prop_assert_eq!(match_flag(&flags, &glued, 1, &valued).map(|(r, _, _)| r), Some(Role::Write));
        }

        #[test]
        fn a_flag_that_may_stand_alone_and_gates_nothing_takes_only_a_glued_value(
            letter in "[a-z]",
            booleans in "[A-Z]{0,3}",
            value in "[a-z0-9./~][a-z0-9./~-]{0,8}",
        ) {
            let short = format!("-{letter}");
            let long = format!("--{letter}{letter}");
            let flags = HashMap::from([(short.clone(), Role::Ignore), (long.clone(), Role::Ignore)]);
            let standalone = |f: &str, _: Option<&Token>| (f == short || f == long).then_some(NextWords::None);
            let ambiguous = |f: &str, _: Option<&Token>| (f == short || f == long).then_some(NextWords::Either);
            let equals_str = format!("={value}");
            let short_sep = toks(&["cmd", &short, &value]);
            let short_eq = toks(&["cmd", &format!("{short}={value}")]);
            let long_sep = toks(&["cmd", &long, &value]);
            let long_eq = toks(&["cmd", &format!("{long}={value}")]);
            prop_assert_eq!(match_flag(&flags, &short_sep, 1, &standalone), Some((Role::Ignore, FlagValues::none(), Consumed::Fixed(1))));
            prop_assert_eq!(
                match_flag(&flags, &short_eq, 1, &standalone),
                Some((Role::Ignore, FlagValues::both(equals_str.as_str(), value.as_str()), Consumed::Fixed(1)))
            );
            prop_assert_eq!(match_flag(&flags, &long_sep, 1, &standalone), Some((Role::Ignore, FlagValues::none(), Consumed::Fixed(1))));
            prop_assert_eq!(match_flag(&flags, &long_eq, 1, &standalone), Some((Role::Ignore, FlagValues::one(value.as_str()), Consumed::Fixed(1))));
            let clustered = toks(&["cmd", &format!("-{booleans}{letter}"), &value]);
            prop_assert_eq!(match_flag(&flags, &clustered, 1, &standalone), Some((Role::Ignore, FlagValues::none(), Consumed::Fixed(1))));
            let glued = toks(&["cmd", &format!("{short}{value}")]);
            prop_assert_eq!(match_flag(&flags, &glued, 1, &standalone).map(|(r, _, _)| r), Some(Role::Ignore));
            let judged = HashMap::from([(short.clone(), Role::Write)]);
            let separate = toks(&["cmd", &short, &value]);
            prop_assert_eq!(match_flag(&judged, &separate, 1, &ambiguous), Some((Role::Write, FlagValues::one(value.as_str()), Consumed::Either)));
        }

        #[test]
        fn a_word_spelling_a_flag_is_judged_and_branches_both_readings(
            letter in "[a-z]",
            booleans in "[A-Z]{0,3}",
            next in "--?[a-zA-Z][a-zA-Z0-9-]{0,6}",
        ) {
            let short = format!("-{letter}");
            let flags = HashMap::from([(short.clone(), Role::Write)]);
            let valued = |_: &str, _: Option<&Token>| None;
            let separate = toks(&["cmd", &short, &next]);
            let clustered = toks(&["cmd", &format!("-{booleans}{letter}"), &next]);
            prop_assert_eq!(match_flag(&flags, &separate, 1, &valued), Some((Role::Write, FlagValues::one(next.as_str()), Consumed::Either)));
            prop_assert_eq!(match_flag(&flags, &clustered, 1, &valued), Some((Role::Write, FlagValues::one(next.as_str()), Consumed::Either)));
        }

        #[test]
        fn a_long_flag_the_map_does_not_name_never_matches_a_short_letter_inside_it(
            letter in "[a-z]",
            before in "[a-z]{0,3}",
            after in "[a-z]{0,3}",
            value in "[a-z0-9./~][a-z0-9./~-]{0,8}",
        ) {
            let short = format!("-{letter}");
            let long = format!("--{before}{letter}{after}");
            let flags = HashMap::from([(short, Role::Write)]);
            let valued = |_: &str, _: Option<&Token>| None;
            let spelled_long = toks(&["cmd", &long, &value]);
            let dash = toks(&["cmd", "-"]);
            prop_assert_eq!(match_flag(&flags, &spelled_long, 1, &valued), None);
            prop_assert_eq!(match_flag(&flags, &dash, 1, &valued), None);
        }

        #[test]
        fn only_a_short_flag_is_read_out_of_a_cluster(
            name in "[a-z]{2,6}",
            booleans in "[A-Z]{1,3}",
            value in "[a-z0-9./~][a-z0-9./~-]{0,8}",
        ) {
            let flags = HashMap::from([(format!("--{name}"), Role::Write)]);
            let valued = |_: &str, _: Option<&Token>| None;
            let clustered = toks(&["cmd", &format!("-{booleans}-{name}"), &value]);
            prop_assert_eq!(match_flag(&flags, &clustered, 1, &valued), None);
        }
    }
}
