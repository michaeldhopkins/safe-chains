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

pub(super) fn strip_value_delimiter(glued: &str) -> Option<&str> {
    glued.strip_prefix('=').or_else(|| glued.strip_prefix(':'))
}

pub(super) fn cluster_prefix<'a>(cluster: &'a str, lookup: &dyn FlagLookup) -> &'a str {
    let bytes = cluster.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'-' && i > 0 {
            let prev = bytes[i - 1];
            if prev.is_ascii() && !matches!(prev, b'-' | b'=') {
                let flag = [b'-', prev];
                if let Ok(short) = std::str::from_utf8(&flag)
                    && lookup.allows_glued_dash(short)
                {
                    return &cluster[..i];
                }
            }
        }
    }
    cluster
}

fn short_attached(glued: &str) -> FlagValues<'_> {
    match strip_value_delimiter(glued) {
        Some(stripped) => FlagValues::both(glued, stripped),
        None => FlagValues::one(glued),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Consumed {
    Fixed(usize),
    Either,
}

impl Consumed {
    fn merge(self, other: Self) -> Self {
        match (self, other) {
            (Self::Fixed(a), Self::Fixed(b)) if a == b => Self::Fixed(a),
            _ => Self::Either,
        }
    }
}

pub(super) trait FlagLookup {
    fn next_words(&self, flag: &str, next: Option<&Token>) -> Option<NextWords>;
    fn is_declared_whole_option(&self, _token: &str) -> bool {
        false
    }
    fn allows_glued_dash(&self, _flag: &str) -> bool {
        false
    }
}

#[derive(Clone, Copy)]
pub(super) struct RegistryLookup<'a> {
    cmd: &'a str,
    sub: Option<&'a str>,
}

impl<'a> RegistryLookup<'a> {
    pub(super) const fn command(cmd: &'a str) -> Self {
        Self { cmd, sub: None }
    }

    pub(super) const fn subcommand(cmd: &'a str, sub: &'a str) -> Self {
        Self { cmd, sub: Some(sub) }
    }

    pub(super) fn for_tokens(cmd: &'a str, tokens: &'a [Token]) -> Self {
        if let Some((c, s)) = cmd.split_once(' ') {
            return Self { cmd: c, sub: Some(s) };
        }
        let sub = tokens
            .get(1)
            .map(Token::as_str)
            .filter(|s| !s.starts_with('-') && crate::registry::policy::has_named_sub(cmd, s));
        Self { cmd, sub }
    }
}

impl FlagLookup for RegistryLookup<'_> {
    fn next_words(&self, flag: &str, next: Option<&Token>) -> Option<NextWords> {
        match self.sub {
            Some(sub) => crate::registry::policy::sub_flag_next_words(self.cmd, sub, flag, next),
            None => crate::registry::policy::flag_next_words(self.cmd, flag, next),
        }
    }

    fn is_declared_whole_option(&self, token: &str) -> bool {
        crate::registry::policy::is_declared_whole_option(self.cmd, self.sub, token)
    }

    fn allows_glued_dash(&self, flag: &str) -> bool {
        crate::registry::policy::allows_glued_dash(self.cmd, self.sub, flag)
    }
}

/// If `tokens[i]` is one of `spec`'s mapped flags in any form — `-o V`, `--output=V`, glued
/// `-oV`, or clustered `-qO/etc/x` — return every matching `(role, values)` and the combined
/// tokens consumed. A short flag followed by `=V` or `:V` yields both the raw suffix and the
/// stripped value so the caller judges both readings. A short cluster judges every mapped short
/// flag in its leading flag prefix, and widens any trailing match behind another letter to
/// `Consumed::Either` so neither reading of the prefix letter can drop a judgment.
pub(super) fn match_flag<'a>(
    flags: &HashMap<String, Role>,
    tokens: &'a [Token],
    i: usize,
    lookup: &dyn FlagLookup,
) -> Option<(Vec<(Role, FlagValues<'a>)>, Consumed)> {
    let t = tokens[i].as_str();
    for (flag, &role) in flags {
        if t == flag {
            let (role, values, consumed) = separate_value(role, flag, tokens, i, lookup);
            return Some((vec![(role, values)], consumed));
        }
        if flag.len() > 2
            && let Some(v) = t.strip_prefix(flag.as_str()).and_then(strip_value_delimiter)
        {
            return Some((vec![(role, FlagValues::one(v))], Consumed::Fixed(1)));
        }
    }
    let cluster = t.strip_prefix('-').filter(|c| !c.starts_with('-') && !c.is_empty())?;
    if t.len() > 2 && lookup.is_declared_whole_option(t) {
        return None;
    }
    if let Some((role, glued)) = flags
        .iter()
        .filter(|(flag, role)| flag.len() > 2 && flag.starts_with('-') && !flag.starts_with("--") && **role != Role::Ignore)
        .filter_map(|(flag, &role)| t.strip_prefix(flag.as_str()).filter(|rest| !rest.is_empty()).map(|rest| (flag.len(), role, rest)))
        .max_by_key(|&(len, _, _)| len)
        .map(|(_, role, rest)| (role, rest))
    {
        return Some((vec![(role, short_attached(glued))], Consumed::Fixed(1)));
    }
    let prefix = cluster_prefix(cluster, lookup);
    let mut matches: Vec<(usize, &str, Role)> = flags
        .iter()
        .filter(|(flag, _)| flag.len() == 2 && flag.starts_with('-'))
        .flat_map(|(flag, &role)| prefix.match_indices(&flag[1..]).map(move |(p, _)| (p, flag.as_str(), role)))
        .collect();
    if matches.is_empty() {
        return None;
    }
    matches.sort_by_key(|&(p, flag, _)| (p, flag));
    let mut judged = Vec::with_capacity(matches.len());
    let mut consumed: Option<Consumed> = None;
    for (p, flag, role) in matches {
        let (r, values, step) = match &cluster[p + 1..] {
            "" => {
                let (r, values, step) = separate_value(role, flag, tokens, i, lookup);
                let step = if p > 0 && step == Consumed::Fixed(2) { Consumed::Either } else { step };
                (r, values, step)
            }
            glued => (role, short_attached(glued), Consumed::Fixed(1)),
        };
        judged.push((r, values));
        consumed = Some(match consumed {
            Some(prev) => prev.merge(step),
            None => step,
        });
    }
    Some((judged, consumed.unwrap_or(Consumed::Fixed(1))))
}

fn separate_value<'a>(role: Role, flag: &str, tokens: &'a [Token], i: usize, lookup: &dyn FlagLookup) -> (Role, FlagValues<'a>, Consumed) {
    let Some(next) = tokens.get(i + 1) else {
        if role == Role::Ignore && lookup.next_words(flag, None) == Some(NextWords::None) {
            return (role, FlagValues::none(), Consumed::Fixed(1));
        }
        return (role, FlagValues::one(""), Consumed::Fixed(2));
    };
    let words = lookup
        .next_words(flag, Some(next))
        .unwrap_or_else(|| value_words(&[] as &[String], &[flag.to_string()][..], None, flag, Some(next)));
    match words {
        NextWords::None => (role, FlagValues::none(), Consumed::Fixed(1)),
        NextWords::One => (role, FlagValues::one(next.as_str()), Consumed::Fixed(2)),
        NextWords::Either | NextWords::Refused => (role, FlagValues::one(next.as_str()), Consumed::Either),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use proptest::prelude::*;

    use super::{Consumed, FlagLookup, FlagValues, match_flag};
    use crate::parse::Token;
    use crate::pathgate::Role;
    use crate::policy::FlagSet;
    use crate::value_rules::{NextWords, value_words};

    fn toks(words: &[&str]) -> Vec<Token> {
        words.iter().map(|w| Token::from_raw((*w).to_string())).collect()
    }

    struct PolicyLookup {
        standalone: Vec<String>,
        valued: Vec<String>,
        glued_dash: Vec<String>,
    }

    impl PolicyLookup {
        fn new(standalone: &[String], valued: &[String]) -> Self {
            Self { standalone: standalone.to_vec(), valued: valued.to_vec(), glued_dash: Vec::new() }
        }

        fn with_glued_dash(standalone: &[String], valued: &[String], glued_dash: &[String]) -> Self {
            Self { standalone: standalone.to_vec(), valued: valued.to_vec(), glued_dash: glued_dash.to_vec() }
        }
    }

    impl FlagLookup for PolicyLookup {
        fn next_words(&self, flag: &str, next: Option<&Token>) -> Option<NextWords> {
            (self.standalone.contains_flag(flag) || self.valued.contains_flag(flag))
                .then(|| value_words(&self.standalone, &self.valued, None, flag, next))
        }

        fn is_declared_whole_option(&self, token: &str) -> bool {
            token.len() > 2 && (self.standalone.contains_flag(token) || self.valued.contains_flag(token))
        }

        fn allows_glued_dash(&self, flag: &str) -> bool {
            self.glued_dash.iter().any(|f| f == flag)
        }
    }

    fn upper_booleans() -> Vec<String> {
        ('A'..='Z').map(|c| format!("-{c}")).collect()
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
            let lookup = PolicyLookup::new(&upper_booleans(), std::slice::from_ref(&short));
            let separate = toks(&["cmd", &short, &value]);
            let equals_str = format!("={value}");
            let equals = toks(&["cmd", &format!("{short}={value}")]);
            let glued = toks(&["cmd", &format!("{short}{value}")]);
            let clustered = toks(&["cmd", &format!("-{booleans}{letter}"), &value]);
            let clustered_equals = toks(&["cmd", &format!("-{booleans}{letter}={value}")]);
            let expected_cluster_step = if booleans.is_empty() { Consumed::Fixed(2) } else { Consumed::Either };
            prop_assert_eq!(
                match_flag(&flags, &separate, 1, &lookup),
                Some((vec![(Role::Write, FlagValues::one(value.as_str()))], Consumed::Fixed(2)))
            );
            let expected_eq_step = if value.ends_with(letter.as_str()) { Consumed::Either } else { Consumed::Fixed(1) };
            let eq_match = match_flag(&flags, &equals, 1, &lookup).expect("equals must match");
            prop_assert_eq!(eq_match.0[0], (Role::Write, FlagValues::both(equals_str.as_str(), value.as_str())));
            prop_assert_eq!(eq_match.0.len(), 1 + value.matches(letter.as_str()).count());
            prop_assert_eq!(eq_match.1, expected_eq_step);
            let ceq_match = match_flag(&flags, &clustered_equals, 1, &lookup).expect("clustered equals must match");
            prop_assert_eq!(ceq_match.0[0], (Role::Write, FlagValues::both(equals_str.as_str(), value.as_str())));
            prop_assert_eq!(ceq_match.0.len(), 1 + value.matches(letter.as_str()).count());
            prop_assert_eq!(ceq_match.1, expected_eq_step);
            prop_assert_eq!(
                match_flag(&flags, &clustered, 1, &lookup),
                Some((vec![(Role::Write, FlagValues::one(value.as_str()))], expected_cluster_step))
            );
            prop_assert_eq!(match_flag(&flags, &glued, 1, &lookup).map(|(m, _)| m[0].0), Some(Role::Write));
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
            let mut stand_list = upper_booleans();
            stand_list.push(short.clone());
            stand_list.push(long.clone());
            let standalone = PolicyLookup::new(&stand_list, &[]);
            let ambiguous = PolicyLookup::new(&stand_list, &[short.clone(), long.clone()]);
            let equals_str = format!("={value}");
            let short_sep = toks(&["cmd", &short, &value]);
            let short_eq = toks(&["cmd", &format!("{short}={value}")]);
            let long_sep = toks(&["cmd", &long, &value]);
            let long_eq = toks(&["cmd", &format!("{long}={value}")]);
            prop_assert_eq!(
                match_flag(&flags, &short_sep, 1, &standalone),
                Some((vec![(Role::Ignore, FlagValues::none())], Consumed::Fixed(1)))
            );
            let short_eq_match = match_flag(&flags, &short_eq, 1, &standalone).expect("short_eq must match");
            prop_assert_eq!(short_eq_match.0[0], (Role::Ignore, FlagValues::both(equals_str.as_str(), value.as_str())));
            prop_assert_eq!(short_eq_match.0.len(), 1 + value.matches(letter.as_str()).count());
            prop_assert_eq!(short_eq_match.1, Consumed::Fixed(1));
            prop_assert_eq!(
                match_flag(&flags, &long_sep, 1, &standalone),
                Some((vec![(Role::Ignore, FlagValues::none())], Consumed::Fixed(1)))
            );
            prop_assert_eq!(
                match_flag(&flags, &long_eq, 1, &standalone),
                Some((vec![(Role::Ignore, FlagValues::one(value.as_str()))], Consumed::Fixed(1)))
            );
            let clustered = toks(&["cmd", &format!("-{booleans}{letter}"), &value]);
            prop_assert_eq!(
                match_flag(&flags, &clustered, 1, &standalone),
                Some((vec![(Role::Ignore, FlagValues::none())], Consumed::Fixed(1)))
            );
            let judged = HashMap::from([(short.clone(), Role::Write)]);
            let separate = toks(&["cmd", &short, &value]);
            prop_assert_eq!(
                match_flag(&judged, &separate, 1, &ambiguous),
                Some((vec![(Role::Write, FlagValues::one(value.as_str()))], Consumed::Either))
            );
        }

        #[test]
        fn a_word_spelling_a_flag_is_judged_and_branches_both_readings(
            letter in "[a-z]",
            booleans in "[A-Z]{0,3}",
            next in "--?[a-zA-Z][a-zA-Z0-9-]{0,6}",
        ) {
            let short = format!("-{letter}");
            let flags = HashMap::from([(short.clone(), Role::Write)]);
            let lookup = PolicyLookup::new(&upper_booleans(), std::slice::from_ref(&short));
            let separate = toks(&["cmd", &short, &next]);
            let clustered = toks(&["cmd", &format!("-{booleans}{letter}"), &next]);
            prop_assert_eq!(
                match_flag(&flags, &separate, 1, &lookup),
                Some((vec![(Role::Write, FlagValues::one(next.as_str()))], Consumed::Either))
            );
            prop_assert_eq!(
                match_flag(&flags, &clustered, 1, &lookup),
                Some((vec![(Role::Write, FlagValues::one(next.as_str()))], Consumed::Either))
            );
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
            let flags = HashMap::from([(short.clone(), Role::Write)]);
            let lookup = PolicyLookup::new(&upper_booleans(), std::slice::from_ref(&short));
            let spelled_long = toks(&["cmd", &long, &value]);
            let dash = toks(&["cmd", "-"]);
            prop_assert_eq!(match_flag(&flags, &spelled_long, 1, &lookup), None);
            prop_assert_eq!(match_flag(&flags, &dash, 1, &lookup), None);
        }

        #[test]
        fn only_a_short_flag_is_read_out_of_a_cluster(
            name in "[a-z]{2,6}",
            booleans in "[A-Z]{1,3}",
            value in "[a-z0-9./~][a-z0-9./~-]{0,8}",
        ) {
            let flags = HashMap::from([(format!("--{name}"), Role::Write)]);
            let lookup = PolicyLookup::new(&upper_booleans(), &[]);
            let clustered = toks(&["cmd", &format!("-{booleans}-{name}"), &value]);
            prop_assert_eq!(match_flag(&flags, &clustered, 1, &lookup), None);
        }

        #[test]
        fn any_front_letter_in_a_cluster_still_judges_a_mapped_short_flag_unless_exact_whole_option(
            front in "[a-zA-Z0-9+!@/_.,:$%^~<>]",
            target in "[a-z]",
            value in "[a-z0-9./~][a-z0-9./~-]{0,8}",
        ) {
            prop_assume!(front != target);
            let short = format!("-{target}");
            let whole = format!("-{front}{target}");
            let flags = HashMap::from([(short.clone(), Role::Write)]);
            let front_valued = PolicyLookup::new(&[], &[format!("-{front}"), short.clone()]);
            let separate = toks(&["cmd", &whole, &value]);
            let glued = toks(&["cmd", &format!("{whole}{value}")]);
            let sep_match = match_flag(&flags, &separate, 1, &front_valued).expect("must judge target behind front");
            prop_assert_eq!(sep_match.0, vec![(Role::Write, FlagValues::one(value.as_str()))]);
            prop_assert_eq!(sep_match.1, Consumed::Either);
            let glued_match = match_flag(&flags, &glued, 1, &front_valued).expect("must judge glued target behind front");
            prop_assert_eq!(glued_match.0[0].0, Role::Write);
            let declared_whole = PolicyLookup::new(std::slice::from_ref(&whole), std::slice::from_ref(&short));
            prop_assert_eq!(match_flag(&flags, &separate, 1, &declared_whole), None);
        }

        #[test]
        fn dash_stops_a_cluster_only_after_an_explicit_glued_dash_grant_and_equals_never_stops(
            front in "[A-Z]",
            target in "[a-z]",
            sep in prop_oneof![Just("-"), Just("--"), Just("=")],
            value in "[a-z0-9./~][a-z0-9./~-]{0,8}",
        ) {
            let short = format!("-{target}");
            let front_flag = format!("-{front}");
            let flags = HashMap::from([(short.clone(), Role::Write)]);
            let standalone = PolicyLookup::new(std::slice::from_ref(&front_flag), std::slice::from_ref(&short));
            let undeclared = PolicyLookup::new(&[], std::slice::from_ref(&short));
            let valued = PolicyLookup::new(&[], &[front_flag.clone(), short.clone()]);
            let granted = PolicyLookup::with_glued_dash(&[], &[front_flag.clone(), short.clone()], std::slice::from_ref(&front_flag));
            let token = format!("-{front}{sep}{target}");
            let separate = toks(&["cmd", &token, &value]);
            let glued = toks(&["cmd", &format!("{token}{value}")]);
            for lookup in [&standalone, &undeclared, &valued] {
                let sep_match = match_flag(&flags, &separate, 1, lookup).expect("must judge target without explicit grant");
                prop_assert_eq!(sep_match.0, vec![(Role::Write, FlagValues::one(value.as_str()))]);
                prop_assert_eq!(sep_match.1, Consumed::Either);
                let glued_match = match_flag(&flags, &glued, 1, lookup).expect("must judge glued target without explicit grant");
                prop_assert_eq!(glued_match.0[0].0, Role::Write);
            }
            if sep == "=" {
                let sep_match = match_flag(&flags, &separate, 1, &granted).expect("equals never stops scan");
                prop_assert_eq!(sep_match.0, vec![(Role::Write, FlagValues::one(value.as_str()))]);
                let glued_match = match_flag(&flags, &glued, 1, &granted).expect("equals never stops glued scan");
                prop_assert_eq!(glued_match.0[0].0, Role::Write);
            } else {
                prop_assert_eq!(match_flag(&flags, &separate, 1, &granted), None);
                prop_assert_eq!(match_flag(&flags, &glued, 1, &granted), None);
            }
            let repeated = toks(&["cmd", &format!("-{target}{sep}{target}"), &value]);
            let rep_match = match_flag(&flags, &repeated, 1, &valued).expect("must judge repeated path letter");
            prop_assert_eq!(rep_match.0.len(), 2);
            prop_assert_eq!(rep_match.0[1], (Role::Write, FlagValues::one(value.as_str())));
        }

        #[test]
        fn single_dash_long_flag_with_equals_matches_its_value(
            name in "[a-z]{2,8}",
            value in "[a-z0-9./~=-]{1,12}",
        ) {
            let flag = format!("-{name}");
            let flags = HashMap::from([(flag.clone(), Role::Write)]);
            let lookup = PolicyLookup::new(&[], std::slice::from_ref(&flag));
            let token = toks(&["cmd", &format!("{flag}={value}")]);
            prop_assert_eq!(
                match_flag(&flags, &token, 1, &lookup),
                Some((vec![(Role::Write, FlagValues::one(value.as_str()))], Consumed::Fixed(1)))
            );
        }
    }
}
