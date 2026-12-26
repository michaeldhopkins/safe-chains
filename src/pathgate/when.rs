use std::collections::HashMap;

use super::flag_match::{FlagLookup, cluster_prefix, strip_value_delimiter};
use super::{Role, RoleSpec, Token, role};
use crate::value_rules::NextWords;

pub(super) fn flag_step(lookup: &dyn FlagLookup, t: &str, next: Option<&Token>) -> Option<NextWords> {
    if let Some(words) = lookup.next_words(t, next) {
        return Some(words);
    }
    if t.starts_with("--") || !t.starts_with('-') || t.len() <= 2 || lookup.is_declared_whole_option(t) {
        return None;
    }
    let last = format!("-{}", char::from(*t.as_bytes().last()?));
    match lookup.next_words(&last, next) {
        Some(NextWords::One | NextWords::Either | NextWords::Refused) => Some(NextWords::Either),
        _ => None,
    }
}

fn clause_lowers(spec: &RoleSpec, clause: &role::WhenClause) -> bool {
    clause.positional.is_some_and(|r| r.restrictiveness() < spec.positional.restrictiveness())
        || clause
            .flags
            .iter()
            .any(|(flag, &r)| spec.flags.get(flag).is_some_and(|&base| r.restrictiveness() < base.restrictiveness()))
}

enum ClauseMatch<'a> {
    No,
    Separate,
    Glued(&'a str),
    Present,
}

fn match_clause_token<'a>(clause: &role::WhenClause, t: &'a str, lookup: &dyn FlagLookup, lowering: bool) -> ClauseMatch<'a> {
    if clause.flag.iter().any(|f| t == f.as_str()) {
        return if clause.value.is_empty() { ClauseMatch::Present } else { ClauseMatch::Separate };
    }
    for f in &clause.flag {
        let rest = if lowering {
            t.strip_prefix(f.as_str()).and_then(|r| r.strip_prefix('='))
        } else {
            t.strip_prefix(f.as_str()).and_then(strip_value_delimiter)
        };
        if let Some(v) = rest {
            return ClauseMatch::Glued(v);
        }
    }
    if !t.starts_with("--") && t.starts_with('-') && t.len() > 2 && !lookup.is_declared_whole_option(t) {
        let cluster = &t[1..];
        let prefix = cluster_prefix(cluster, lookup);
        for f in &clause.flag {
            if f.len() != 2 || !f.starts_with('-') {
                continue;
            }
            if lowering {
                if let Some(rest) = cluster.strip_prefix(&f[1..])
                    && !rest.is_empty()
                {
                    return ClauseMatch::Glued(rest);
                }
            } else {
                let mut fallback: Option<ClauseMatch<'a>> = None;
                for (p, _) in prefix.match_indices(&f[1..]) {
                    if clause.value.is_empty() {
                        return ClauseMatch::Present;
                    }
                    let rest = &cluster[p + 1..];
                    if rest.is_empty() {
                        fallback = Some(ClauseMatch::Separate);
                    } else {
                        let v = strip_value_delimiter(rest).unwrap_or(rest);
                        if clause.value.iter().any(|w| w == v) {
                            return ClauseMatch::Glued(v);
                        }
                        if fallback.is_none() {
                            fallback = Some(ClauseMatch::Glued(v));
                        }
                    }
                }
                if let Some(found) = fallback {
                    return found;
                }
            }
        }
    }
    ClauseMatch::No
}

fn clause_holds(clause: &role::WhenClause, tokens: &[Token], lookup: &dyn FlagLookup, lowering: bool) -> bool {
    let n = tokens.len();
    let mut dp = vec![[false, true]; n + 1];
    for k in (1..n).rev() {
        let t = tokens[k].as_str();
        if t == "--" {
            dp[k] = [false, true];
            continue;
        }
        let next = tokens.get(k + 1);
        match match_clause_token(clause, t, lookup, lowering) {
            ClauseMatch::Present => {
                let step = match flag_step(lookup, t, next) {
                    Some(NextWords::One) => 2,
                    _ => 1,
                };
                let val = dp[(k + step).min(n)][1];
                dp[k] = [val, val];
            }
            ClauseMatch::Separate => {
                let matched = next.is_some_and(|v| clause.value.iter().any(|w| w == v.as_str()));
                let val = dp[(k + 2).min(n)][usize::from(matched)];
                dp[k] = [val, val];
            }
            ClauseMatch::Glued(v) => {
                let matched = clause.value.is_empty() || clause.value.iter().any(|w| w == v);
                let val = dp[k + 1][usize::from(matched)];
                dp[k] = [val, val];
            }
            ClauseMatch::No => {
                if t.starts_with('-') && t != "-" {
                    match flag_step(lookup, t, next) {
                        Some(NextWords::One) => dp[k] = dp[(k + 2).min(n)],
                        Some(NextWords::Either | NextWords::Refused) => {
                            let a = dp[k + 1];
                            let b = dp[(k + 2).min(n)];
                            dp[k] = if lowering { [a[0] && b[0], a[1] && b[1]] } else { [a[0] || b[0], a[1] || b[1]] };
                        }
                        Some(NextWords::None) | None => dp[k] = dp[k + 1],
                    }
                } else {
                    dp[k] = dp[k + 1];
                }
            }
        }
    }
    dp[1][0]
}

pub(super) fn resolve_when_roles(spec: &RoleSpec, tokens: &[Token], lookup: &dyn FlagLookup) -> (Role, Option<HashMap<String, Role>>) {
    let positional_role = if !spec.write_when.is_empty()
        && tokens[1..].iter().any(|t| {
            let t = t.as_str();
            spec.write_when
                .iter()
                .any(|w| t == w.as_str() || t.strip_prefix(w.as_str()).is_some_and(|r| r.starts_with('=')))
        }) {
        Role::Write
    } else {
        spec.positional
    };
    let holding: Vec<&role::WhenClause> = spec
        .when
        .iter()
        .filter(|clause| clause_holds(clause, tokens, lookup, clause_lowers(spec, clause)))
        .collect();
    let positional_role = holding
        .iter()
        .filter_map(|clause| clause.positional)
        .max_by_key(|role| role.restrictiveness())
        .unwrap_or(positional_role);
    if !holding.iter().any(|c| !c.flags.is_empty()) {
        return (positional_role, None);
    }
    let mut overlay: HashMap<String, Role> = HashMap::new();
    for clause in &holding {
        for (flag, &role) in &clause.flags {
            overlay
                .entry(flag.clone())
                .and_modify(|held| {
                    if role.restrictiveness() > held.restrictiveness() {
                        *held = role;
                    }
                })
                .or_insert(role);
        }
    }
    let mut flags = spec.flags.clone();
    flags.extend(overlay);
    (positional_role, Some(flags))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use proptest::prelude::*;

    use super::{FlagLookup, Role, RoleSpec, Token, resolve_when_roles};
    use crate::pathgate::Shape;
    use crate::value_rules::NextWords;

    struct ValuedFlag {
        valued: &'static str,
        glued_dash: Option<&'static str>,
    }

    impl ValuedFlag {
        const fn plain(valued: &'static str) -> Self {
            Self { valued, glued_dash: None }
        }

        const fn granted(valued: &'static str) -> Self {
            Self { valued, glued_dash: Some(valued) }
        }
    }

    impl FlagLookup for ValuedFlag {
        fn next_words(&self, flag: &str, next: Option<&Token>) -> Option<NextWords> {
            if flag != self.valued {
                return None;
            }
            Some(match next.map(Token::as_str) {
                None => NextWords::None,
                Some("--") => NextWords::Refused,
                Some(w) if w.starts_with('-') => NextWords::Either,
                Some(_) => NextWords::One,
            })
        }

        fn allows_glued_dash(&self, flag: &str) -> bool {
            self.glued_dash == Some(flag)
        }
    }

    fn toks(words: &[String]) -> Vec<Token> {
        words.iter().map(|w| Token::from_raw(w.clone())).collect()
    }

    proptest! {
        #[test]
        fn a_lowering_clause_never_fires_as_a_valued_flags_argument(
            clause_flag in "--[a-z]{2,6}",
            val in "[a-z]{2,6}",
            plain in "[a-z0-9]{1,6}",
        ) {
            let mut spec = RoleSpec::simple(Role::Write, Shape::Plain);
            spec.when.push(super::role::WhenClause {
                flag: vec![clause_flag.clone()],
                value: vec![val.clone()],
                positional: Some(Role::Read),
                flags: HashMap::new(),
            });
            let lookup = ValuedFlag::plain("-l");
            let shadowed = toks(&["cmd".into(), "-l".into(), format!("{clause_flag}={val}")]);
            let separated = toks(&["cmd".into(), "-l".into(), plain, format!("{clause_flag}={val}")]);
            prop_assert_eq!(resolve_when_roles(&spec, &shadowed, &lookup).0, Role::Write);
            prop_assert_eq!(resolve_when_roles(&spec, &separated, &lookup).0, Role::Read);
        }

        #[test]
        fn a_raising_clause_matches_behind_any_non_delimiter_front_char(
            front in "[a-zA-Z0-9+!@/_.,:$%^~<>]",
            target in "[a-z]",
        ) {
            prop_assume!(front != target);
            let mut spec = RoleSpec::simple(Role::Read, Shape::Plain);
            spec.when.push(super::role::WhenClause {
                flag: vec![format!("-{target}")],
                value: Vec::new(),
                positional: Some(Role::Write),
                flags: HashMap::new(),
            });
            let lookup = ValuedFlag::plain("-l");
            let clustered = toks(&["cmd".into(), format!("-{front}{target}"), "a".into()]);
            prop_assert_eq!(resolve_when_roles(&spec, &clustered, &lookup).0, Role::Write);
        }

        #[test]
        fn a_raising_clause_stops_at_dash_only_after_an_explicit_glued_dash_grant(
            front in "[A-Z]",
            target in "[a-z]",
            sep in prop_oneof![Just("-"), Just("--"), Just("=")],
        ) {
            let mut spec = RoleSpec::simple(Role::Read, Shape::Plain);
            spec.when.push(super::role::WhenClause {
                flag: vec![format!("-{target}")],
                value: Vec::new(),
                positional: Some(Role::Write),
                flags: HashMap::new(),
            });
            let plain_valued = ValuedFlag::plain("-M");
            let granted = ValuedFlag::granted("-M");
            prop_assume!(front != "M");
            let behind_undeclared = toks(&["cmd".into(), format!("-{front}{sep}{target}"), "a".into()]);
            prop_assert_eq!(resolve_when_roles(&spec, &behind_undeclared, &granted).0, Role::Write);
            let behind_m = toks(&["cmd".into(), format!("-M{sep}{target}"), "a".into()]);
            prop_assert_eq!(resolve_when_roles(&spec, &behind_m, &plain_valued).0, Role::Write);
            let want_granted = if sep == "=" { Role::Write } else { Role::Read };
            prop_assert_eq!(resolve_when_roles(&spec, &behind_m, &granted).0, want_granted);
        }
    }
}
