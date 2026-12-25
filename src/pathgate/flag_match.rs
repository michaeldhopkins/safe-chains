use std::collections::HashMap;

use super::Role;
use crate::parse::Token;
use crate::policy::ClusterEnd;
use crate::registry::policy::ShortToken;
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

pub(super) trait FlagLookup {
    fn next_words(&self, flag: &str, next: Option<&Token>) -> Option<NextWords>;
    fn short_token<'a>(&self, token: &'a str) -> Option<ShortToken<'a>>;
    fn passes_argv_after(&self) -> Option<usize> {
        None
    }
}

#[derive(Clone, Copy)]
pub(super) struct RegistryLookup<'a> {
    cmd: &'a str,
    sub: Option<&'a str>,
    sub_in_tokens: bool,
}

impl<'a> RegistryLookup<'a> {
    pub(super) const fn command(cmd: &'a str) -> Self {
        Self { cmd, sub: None, sub_in_tokens: false }
    }

    pub(super) const fn subcommand(cmd: &'a str, sub: &'a str) -> Self {
        Self { cmd, sub: Some(sub), sub_in_tokens: false }
    }

    pub(super) fn for_tokens(cmd: &'a str, tokens: &'a [Token]) -> Self {
        if let Some((c, s)) = cmd.split_once(' ') {
            return Self { cmd: c, sub: Some(s), sub_in_tokens: false };
        }
        let sub = tokens
            .get(1)
            .map(Token::as_str)
            .filter(|s| !s.starts_with('-') && crate::registry::policy::has_named_sub(cmd, s));
        Self { cmd, sub, sub_in_tokens: sub.is_some() }
    }
}

impl FlagLookup for RegistryLookup<'_> {
    fn next_words(&self, flag: &str, next: Option<&Token>) -> Option<NextWords> {
        match self.sub {
            Some(sub) => crate::registry::policy::sub_flag_next_words(self.cmd, sub, flag, next),
            None => crate::registry::policy::flag_next_words(self.cmd, flag, next),
        }
    }

    fn short_token<'a>(&self, token: &'a str) -> Option<ShortToken<'a>> {
        crate::registry::policy::classify_short_token(self.cmd, self.sub, token)
    }

    fn passes_argv_after(&self) -> Option<usize> {
        crate::registry::policy::passes_argv(self.cmd, self.sub).then_some(if self.sub_in_tokens { 2 } else { 1 })
    }
}

fn has_short_flag(flags: &HashMap<String, Role>) -> bool {
    flags.keys().any(|flag| flag.len() == 2 && flag.starts_with('-') && !flag.starts_with("--"))
}

/// If `tokens[i]` is one of `spec`'s mapped flags in any form — `-o V`, `--output=V`, glued
/// `-oV`, or clustered `-qO/etc/x` — return its (role, values, tokens-consumed). A short flag
/// followed by `=V` (`-f=V` or `-nf=V`) yields both `=V` (POSIX/GNU getopt) and `V` (parsers that
/// strip `=`), so the caller judges both readings.
pub(super) fn match_flag<'a>(
    flags: &HashMap<String, Role>,
    tokens: &'a [Token],
    i: usize,
    lookup: &dyn FlagLookup,
) -> Option<(Role, FlagValues<'a>, Consumed)> {
    let t = tokens[i].as_str();
    for (flag, &role) in flags {
        if t == flag {
            return Some(separate_value(role, flag, tokens, i, lookup));
        }
        if let Some(v) = t.strip_prefix(flag.as_str()).and_then(strip_value_delimiter) {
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
        return Some((role, short_attached(glued), Consumed::Fixed(1)));
    }
    if t.starts_with("--") || !t.starts_with('-') || t.len() <= 2 {
        return None;
    }
    let Some(classified) = lookup.short_token(t) else {
        let prefix = &t[..2];
        return flags.get(prefix).map(|&role| (role, short_attached(&t[2..]), Consumed::Fixed(1)));
    };
    match classified {
        ShortToken::WholeFlag => None,
        ShortToken::Cluster(walk) => {
            for b in walk.letters {
                let short = format!("-{}", char::from(b));
                if flags.get(&short) == Some(&Role::Refused) {
                    return Some((Role::Refused, FlagValues::one(""), Consumed::Fixed(1)));
                }
            }
            match walk.end {
                ClusterEnd::AllStandalone => None,
                ClusterEnd::TrailingGluedNumber { letter, .. } => {
                    let flag = format!("-{}", char::from(letter));
                    let &role = flags.get(&flag)?;
                    Some(separate_value(role, &flag, tokens, i, lookup))
                }
                ClusterEnd::Valued { letter, rest, .. } => {
                    let flag = format!("-{}", char::from(letter));
                    let &role = flags.get(&flag)?;
                    if rest.is_empty() {
                        Some(separate_value(role, &flag, tokens, i, lookup))
                    } else {
                        Some((role, short_attached(rest), Consumed::Fixed(1)))
                    }
                }
                ClusterEnd::Unknown { .. } => {
                    has_short_flag(flags).then_some((Role::Refused, FlagValues::one(""), Consumed::Fixed(1)))
                }
            }
        }
    }
}

fn separate_value<'a>(
    role: Role,
    flag: &str,
    tokens: &'a [Token],
    i: usize,
    lookup: &dyn FlagLookup,
) -> (Role, FlagValues<'a>, Consumed) {
    let Some(next) = tokens.get(i + 1) else {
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

    use super::{Consumed, FlagLookup, FlagValues, RegistryLookup, match_flag};
    use crate::parse::Token;
    use crate::pathgate::Role;
    use crate::policy::{ClusterEnd, FlagSet};
    use crate::registry::policy::ShortToken;
    use crate::value_rules::{NextWords, value_words};

    fn toks(words: &[&str]) -> Vec<Token> {
        words.iter().map(|w| Token::from_raw((*w).to_string())).collect()
    }

    struct PolicyLookup {
        standalone: Vec<String>,
        valued: Vec<String>,
    }

    impl PolicyLookup {
        fn new(standalone: &[String], valued: &[String]) -> Self {
            Self { standalone: standalone.to_vec(), valued: valued.to_vec() }
        }
    }

    impl FlagLookup for PolicyLookup {
        fn next_words(&self, flag: &str, next: Option<&Token>) -> Option<NextWords> {
            (self.standalone.contains_flag(flag) || self.valued.contains_flag(flag))
                .then(|| value_words(&self.standalone, &self.valued, None, flag, next))
        }

        fn short_token<'a>(&self, token: &'a str) -> Option<ShortToken<'a>> {
            if self.standalone.contains_flag(token) || self.valued.contains_flag(token) {
                Some(ShortToken::WholeFlag)
            } else {
                Some(ShortToken::Cluster(crate::policy::walk_cluster(&self.standalone, &self.valued, None, token)))
            }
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
            prop_assert_eq!(match_flag(&flags, &separate, 1, &lookup), Some((Role::Write, FlagValues::one(value.as_str()), Consumed::Fixed(2))));
            prop_assert_eq!(
                match_flag(&flags, &equals, 1, &lookup),
                Some((Role::Write, FlagValues::both(equals_str.as_str(), value.as_str()), Consumed::Fixed(1)))
            );
            prop_assert_eq!(
                match_flag(&flags, &clustered_equals, 1, &lookup),
                Some((Role::Write, FlagValues::both(equals_str.as_str(), value.as_str()), Consumed::Fixed(1)))
            );
            prop_assert_eq!(match_flag(&flags, &clustered, 1, &lookup), Some((Role::Write, FlagValues::one(value.as_str()), Consumed::Fixed(2))));
            prop_assert_eq!(match_flag(&flags, &glued, 1, &lookup).map(|(r, _, _)| r), Some(Role::Write));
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
            prop_assert_eq!(match_flag(&flags, &short_sep, 1, &standalone), Some((Role::Ignore, FlagValues::none(), Consumed::Fixed(1))));
            prop_assert_eq!(
                match_flag(&flags, &short_eq, 1, &standalone),
                Some((Role::Ignore, FlagValues::both(equals_str.as_str(), value.as_str()), Consumed::Fixed(1)))
            );
            prop_assert_eq!(match_flag(&flags, &long_sep, 1, &standalone), Some((Role::Ignore, FlagValues::none(), Consumed::Fixed(1))));
            prop_assert_eq!(match_flag(&flags, &long_eq, 1, &standalone), Some((Role::Ignore, FlagValues::one(value.as_str()), Consumed::Fixed(1))));
            let clustered = toks(&["cmd", &format!("-{booleans}{letter}"), &value]);
            if booleans.is_empty() {
                prop_assert_eq!(match_flag(&flags, &clustered, 1, &standalone), Some((Role::Ignore, FlagValues::none(), Consumed::Fixed(1))));
            } else {
                prop_assert_eq!(match_flag(&flags, &clustered, 1, &standalone), None);
            }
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
            let lookup = PolicyLookup::new(&upper_booleans(), std::slice::from_ref(&short));
            let separate = toks(&["cmd", &short, &next]);
            let clustered = toks(&["cmd", &format!("-{booleans}{letter}"), &next]);
            prop_assert_eq!(match_flag(&flags, &separate, 1, &lookup), Some((Role::Write, FlagValues::one(next.as_str()), Consumed::Either)));
            prop_assert_eq!(match_flag(&flags, &clustered, 1, &lookup), Some((Role::Write, FlagValues::one(next.as_str()), Consumed::Either)));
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
        fn path_gate_and_policy_walk_read_a_random_cluster_the_same_way(
            cmd_idx in any::<prop::sample::Index>(),
            raw in "[a-zA-Z0-9]{1,5}",
        ) {
            let mut entries: Vec<(&str, Option<&str>, &HashMap<String, Role>)> = Vec::new();
            for (key, spec) in &crate::pathgate::GATES.roles {
                if spec.flags.is_empty() {
                    continue;
                }
                let (cmd, sub) = match key.split_once(' ') {
                    Some((c, s)) => (c, Some(s)),
                    None => (key.as_str(), None),
                };
                entries.push((cmd, sub, &spec.flags));
            }
            for cmd in crate::registry::toml_command_names() {
                if let Some(spec) = crate::registry::command_path_gate(cmd)
                    && !spec.flags.is_empty()
                {
                    entries.push((cmd, None, &spec.flags));
                }
            }
            entries.sort_by_key(|&(c, s, _)| (c, s));
            prop_assert!(entries.len() > 50, "too few path-gated commands: {}", entries.len());
            let (cmd, sub, flags) = *cmd_idx.get(&entries);
            let lookup = match sub {
                Some(s) => RegistryLookup::subcommand(cmd, s),
                None => RegistryLookup::command(cmd),
            };
            let cluster = format!("-{raw}");
            let tokens = toks(&[cmd, &cluster, "operand"]);
            let matched = match_flag(flags, &tokens, 1, &lookup);
            if let Some(ShortToken::Cluster(walk)) = lookup.short_token(&cluster) {
                match walk.end {
                    ClusterEnd::AllStandalone => {
                        let refused_in_cluster = walk
                            .letters
                            .iter()
                            .any(|&b| flags.get(&format!("-{}", char::from(b))) == Some(&Role::Refused));
                        if !refused_in_cluster {
                            prop_assert_eq!(matched, None, "{} {:?} {}", cmd, sub, cluster);
                        }
                    }
                    ClusterEnd::Valued { letter, rest, .. } => {
                        let flag = format!("-{}", char::from(letter));
                        match flags.get(&flag) {
                            Some(&role) if rest.is_empty() => {
                                prop_assert_eq!(matched.map(|(r, _, _)| r), Some(role), "{} {:?} {}", cmd, sub, cluster);
                            }
                            Some(&role) => {
                                prop_assert_eq!(matched.map(|(r, _, c)| (r, c)), Some((role, Consumed::Fixed(1))), "{} {:?} {}", cmd, sub, cluster);
                            }
                            None => {
                                let refused_before = walk
                                    .letters
                                    .iter()
                                    .any(|&b| flags.get(&format!("-{}", char::from(b))) == Some(&Role::Refused));
                                if !refused_before {
                                    prop_assert_eq!(matched, None, "{} {:?} {}", cmd, sub, cluster);
                                }
                            }
                        }
                    }
                    ClusterEnd::TrailingGluedNumber { letter, .. } => {
                        let flag = format!("-{}", char::from(letter));
                        prop_assert_eq!(matched.map(|(r, _, _)| r), flags.get(&flag).copied(), "{} {:?} {}", cmd, sub, cluster);
                    }
                    ClusterEnd::Unknown { .. } => {
                        let has_short = flags.keys().any(|f| f.len() == 2 && f.starts_with('-') && !f.starts_with("--"));
                        if has_short && cluster.len() > 2 {
                            prop_assert_eq!(matched.map(|(r, _, _)| r), Some(Role::Refused), "{} {:?} {}", cmd, sub, cluster);
                        }
                    }
                }
            }
        }
    }
}
