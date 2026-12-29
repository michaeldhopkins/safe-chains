use super::cluster::{ClusterEnd, walk_cluster};
use super::{FlagSet, FlagTolerance};
use crate::parse::Token;
use crate::value_rules::{NextWords, short_value_words, value_words};

#[derive(Clone, Copy)]
pub(super) struct PositionalScan {
    pub(super) min_count: usize,
    pub(super) max_count: usize,
    pub(super) all_accepted: bool,
}

impl PositionalScan {
    fn empty() -> Self {
        Self { min_count: 0, max_count: 0, all_accepted: true }
    }

    fn one(accepted: bool) -> Self {
        Self { min_count: 1, max_count: 1, all_accepted: accepted }
    }

    fn push(&mut self, accepted: bool) {
        self.min_count += 1;
        self.max_count += 1;
        if !accepted {
            self.all_accepted = false;
        }
    }

    fn append(self, tail: Self) -> Self {
        Self {
            min_count: self.min_count + tail.min_count,
            max_count: self.max_count + tail.max_count,
            all_accepted: self.all_accepted && tail.all_accepted,
        }
    }

    fn stricter(self, other: Self) -> Self {
        Self {
            min_count: self.min_count.min(other.min_count),
            max_count: self.max_count.max(other.max_count),
            all_accepted: self.all_accepted && other.all_accepted,
        }
    }
}

struct FlagWalk<'a, S: FlagSet + ?Sized, V: FlagSet + ?Sized> {
    standalone: &'a S,
    valued: &'a V,
    tolerance: FlagTolerance,
}

enum Step {
    EndOfOptions,
    Next(usize),
    Positional,
    Either,
    Refused,
}

impl<S: FlagSet + ?Sized, V: FlagSet + ?Sized> FlagWalk<'_, S, V> {
    fn step_one(&self, tokens: &[Token], i: usize) -> Step {
        let t = &tokens[i];
        if *t == "--" {
            return Step::EndOfOptions;
        }
        if self.tolerance.reads_commands.plus && t.starts_with('+') && !t[1..].bytes().all(|b| b.is_ascii_digit()) {
            return Step::Refused;
        }
        if !t.starts_with('-') || (*t == "-" && !self.standalone.contains_flag(t)) {
            return Step::Positional;
        }
        if self.tolerance.numeric_dash && t.len() > 1 && t[1..].bytes().all(|b| b.is_ascii_digit()) {
            return Step::Next(1);
        }
        if self.standalone.contains_flag(t) || self.valued.contains_flag(t) {
            return match value_words(self.standalone, self.valued, self.tolerance.values, t.as_str(), tokens.get(i + 1)) {
                NextWords::None => Step::Next(1),
                NextWords::One => Step::Next(2),
                NextWords::Refused => Step::Refused,
                NextWords::Either => Step::Either,
            };
        }
        if let Some((flag, value)) = t.as_str().split_once('=') {
            if self.tolerance.values.is_some_and(|rules| !rules.allows_equals()) {
                return Step::Refused;
            }
            if self.valued.contains_flag(flag) {
                if self.tolerance.values.is_some_and(|rules| !rules.accepts(flag, value)) {
                    return Step::Refused;
                }
                return Step::Next(1);
            }
            return if self.tolerance.unknown.allows_long() { Step::Positional } else { Step::Refused };
        }
        let long = t.starts_with("--");
        if long || (self.tolerance.single_dash_words && t.len() > 1) {
            let ok = if long { self.tolerance.unknown.allows_long() } else { self.tolerance.unknown.allows_short() };
            return if ok { Step::Positional } else { Step::Refused };
        }
        self.scan_cluster(t.as_str(), tokens.get(i + 1))
    }

    fn scan_from_either(
        &self,
        tokens: &[Token],
        split: usize,
        prefix: PositionalScan,
        accept: &mut dyn FnMut(&str) -> bool,
    ) -> Option<PositionalScan> {
        let n = tokens.len();
        let mut dp: Vec<Option<PositionalScan>> = vec![None; n + 1];
        dp[n] = Some(PositionalScan::empty());
        let mut dd_ok = true;
        for k in (split + 1..n).rev() {
            let tok_ok = accept(tokens[k].as_str());
            dp[k] = match self.step_one(tokens, k) {
                Step::EndOfOptions => Some(PositionalScan { min_count: n - k - 1, max_count: n - k - 1, all_accepted: dd_ok }),
                Step::Positional => dp[k + 1].map(|tail| PositionalScan::one(tok_ok).append(tail)),
                Step::Next(words) => dp[(k + words).min(n)],
                Step::Either => dp[k + 1].zip(dp[(k + 2).min(n)]).map(|(a, b)| a.stricter(b)),
                Step::Refused => None,
            };
            dd_ok = dd_ok && tok_ok;
        }
        let skip_zero = dp[split + 1]?;
        let skip_one = dp[(split + 2).min(n)]?;
        Some(prefix.append(skip_zero.stricter(skip_one)))
    }

    fn scan(&self, tokens: &[Token], accept: &mut dyn FnMut(&str) -> bool) -> Option<PositionalScan> {
        let mut i = 1;
        let mut scan = PositionalScan::empty();
        while i < tokens.len() {
            match self.step_one(tokens, i) {
                Step::EndOfOptions => {
                    for rest in &tokens[i + 1..] {
                        scan.push(accept(rest.as_str()));
                    }
                    break;
                }
                Step::Positional => {
                    scan.push(accept(tokens[i].as_str()));
                    i += 1;
                }
                Step::Next(words) => i += words,
                Step::Either => return self.scan_from_either(tokens, i, scan, accept),
                Step::Refused => return None,
            }
        }
        Some(scan)
    }

    fn first_positionals<'a>(&self, tokens: &'a [Token]) -> Vec<(usize, &'a str)> {
        let mut i = 1;
        while i < tokens.len() {
            match self.step_one(tokens, i) {
                Step::EndOfOptions => return tokens.get(i + 1).map(|t| vec![(i + 1, t.as_str())]).unwrap_or_default(),
                Step::Positional => return vec![(i, tokens[i].as_str())],
                Step::Next(words) => i += words,
                Step::Refused => return Vec::new(),
                Step::Either => return self.first_positionals_branched(tokens, i),
            }
        }
        Vec::new()
    }

    fn first_positionals_branched<'a>(&self, tokens: &'a [Token], split: usize) -> Vec<(usize, &'a str)> {
        let n = tokens.len();
        let mut visited = vec![false; n + 1];
        let mut stack = vec![(split + 2).min(n), split + 1];
        let mut found = Vec::new();
        while let Some(mut i) = stack.pop() {
            while i < n && !visited[i] {
                visited[i] = true;
                match self.step_one(tokens, i) {
                    Step::EndOfOptions => {
                        if let Some(t) = tokens.get(i + 1) {
                            found.push((i + 1, t.as_str()));
                        }
                        break;
                    }
                    Step::Positional => {
                        found.push((i, tokens[i].as_str()));
                        break;
                    }
                    Step::Next(words) => i += words,
                    Step::Either => {
                        stack.push((i + 2).min(n));
                        stack.push(i + 1);
                        break;
                    }
                    Step::Refused => break,
                }
            }
        }
        found.sort_by_key(|&(idx, _)| idx);
        found.dedup_by_key(|&mut (idx, _)| idx);
        found
    }

    fn scan_cluster(&self, token: &str, next: Option<&Token>) -> Step {
        match walk_cluster(self.standalone, self.valued, self.tolerance.values, token).end {
            ClusterEnd::AllStandalone => Step::Next(1),
            ClusterEnd::TrailingGluedNumber { letter, .. } => {
                let flag = format!("-{}", char::from(letter));
                match value_words(self.standalone, self.valued, self.tolerance.values, &flag, next) {
                    NextWords::None => Step::Next(1),
                    NextWords::One => Step::Next(2),
                    NextWords::Either => Step::Either,
                    NextWords::Refused => Step::Refused,
                }
            }
            ClusterEnd::Valued { glued_only: true, .. } => Step::Next(1),
            ClusterEnd::Valued { at, glued_only: false, .. } => {
                match short_value_words(self.standalone, self.valued, self.tolerance.values, token, at, next) {
                    NextWords::None => Step::Next(1),
                    NextWords::One => Step::Next(2),
                    NextWords::Either => Step::Either,
                    NextWords::Refused => Step::Refused,
                }
            }
            ClusterEnd::Unknown { .. } => {
                if self.tolerance.unknown.allows_short() {
                    Step::Positional
                } else {
                    Step::Refused
                }
            }
        }
    }
    fn token_is_unvalued(&self, tokens: &[Token], i: usize) -> bool {
        let t = tokens[i].as_str();
        if t == "--" || !t.starts_with('-') || t == "-" {
            return false;
        }
        let next = tokens.get(i + 1);
        if self.valued.contains_flag(t) && !self.standalone.contains_flag(t) {
            let joined_only = self
                .tolerance
                .values
                .is_some_and(|r| r.optional_valued.contains_flag(t) || (t.len() == 2 && r.glued.contains_short(t.as_bytes()[1])));
            return !joined_only && value_words(self.standalone, self.valued, self.tolerance.values, t, next) != NextWords::One;
        }
        if t.starts_with("--") || t.contains('=') || self.tolerance.single_dash_words || self.standalone.contains_flag(t) {
            return false;
        }
        matches!(
            walk_cluster(self.standalone, self.valued, self.tolerance.values, t).end,
            ClusterEnd::Valued { at, rest: "", glued_only: false, .. }
                if short_value_words(self.standalone, self.valued, self.tolerance.values, t, at, next) != NextWords::One
        )
    }

    fn has_unvalued_flag(&self, tokens: &[Token]) -> bool {
        let n = tokens.len();
        let mut visited = vec![false; n + 1];
        let mut stack = vec![1];
        while let Some(mut i) = stack.pop() {
            while i < n && !visited[i] {
                visited[i] = true;
                if self.token_is_unvalued(tokens, i) {
                    return true;
                }
                match self.step_one(tokens, i) {
                    Step::EndOfOptions => break,
                    Step::Refused => return true,
                    Step::Positional => i += 1,
                    Step::Next(words) => i += words,
                    Step::Either => {
                        stack.push((i + 2).min(n));
                        stack.push(i + 1);
                        break;
                    }
                }
            }
        }
        false
    }

    fn token_matches_wanted(&self, t: &str, wanted: &[String]) -> bool {
        if wanted.iter().any(|w| w == t) {
            return true;
        }
        if !t.starts_with('-') || t == "-" {
            return false;
        }
        if let Some((name, _)) = t.split_once('=') {
            if self.tolerance.values.is_some_and(|r| !r.allows_equals()) {
                return false;
            }
            if t.starts_with("--") || self.valued.contains_flag(name) {
                return wanted.iter().any(|w| w == name);
            }
        }
        if t.starts_with("--") || self.tolerance.single_dash_words || self.standalone.contains_flag(t) || self.valued.contains_flag(t) {
            return false;
        }
        let walk = walk_cluster(self.standalone, self.valued, self.tolerance.values, t);
        for &b in &walk.letters {
            if wanted.iter().any(|w| w.as_bytes() == [b'-', b]) {
                return true;
            }
            if self.valued.contains_short(b) {
                return false;
            }
        }
        match walk.end {
            ClusterEnd::Valued { letter, .. } | ClusterEnd::TrailingGluedNumber { letter, .. } => {
                wanted.iter().any(|w| w.as_bytes() == [b'-', letter])
            }
            ClusterEnd::AllStandalone | ClusterEnd::Unknown { .. } => false,
        }
    }

    fn flag_given(&self, tokens: &[Token], wanted: &[String]) -> bool {
        let mut i = 1;
        while i < tokens.len() {
            let t = tokens[i].as_str();
            if t == "--" {
                return false;
            }
            if self.token_matches_wanted(t, wanted) {
                return true;
            }
            match self.step_one(tokens, i) {
                Step::EndOfOptions | Step::Refused => return false,
                Step::Positional => i += 1,
                Step::Next(words) => i += words,
                Step::Either => return self.flag_given_from_either(tokens, i, wanted),
            }
        }
        false
    }

    fn flag_given_from_either(&self, tokens: &[Token], split: usize, wanted: &[String]) -> bool {
        self.flag_from_either(tokens, split, wanted, false)
    }

    fn flag_may_be_given(&self, tokens: &[Token], wanted: &[String]) -> bool {
        let mut i = 1;
        while i < tokens.len() {
            let t = tokens[i].as_str();
            if t == "--" {
                return false;
            }
            if self.token_matches_wanted(t, wanted) {
                return true;
            }
            match self.step_one(tokens, i) {
                Step::EndOfOptions | Step::Refused => return false,
                Step::Positional => i += 1,
                Step::Next(words) => i += words,
                Step::Either => return self.flag_from_either(tokens, i, wanted, true),
            }
        }
        false
    }

    fn flag_from_either(&self, tokens: &[Token], split: usize, wanted: &[String], any_parse: bool) -> bool {
        let n = tokens.len();
        let mut dp = vec![false; n + 1];
        for k in (split + 1..n).rev() {
            let t = tokens[k].as_str();
            dp[k] = if t == "--" {
                false
            } else if self.token_matches_wanted(t, wanted) {
                true
            } else {
                match self.step_one(tokens, k) {
                    Step::EndOfOptions | Step::Refused => false,
                    Step::Positional => dp[k + 1],
                    Step::Next(words) => dp[(k + words).min(n)],
                    Step::Either if any_parse => dp[k + 1] || dp[(k + 2).min(n)],
                    Step::Either => dp[k + 1] && dp[(k + 2).min(n)],
                }
            };
        }
        if any_parse { dp[split + 1] || dp[(split + 2).min(n)] } else { dp[split + 1] && dp[(split + 2).min(n)] }
    }
}

pub(super) fn scan_positionals<S: FlagSet + ?Sized, V: FlagSet + ?Sized>(
    tokens: &[Token],
    standalone: &S,
    valued: &V,
    tolerance: FlagTolerance,
    mut accept: impl FnMut(&str) -> bool,
) -> Option<PositionalScan> {
    let walk = FlagWalk { standalone, valued, tolerance };
    walk.scan(tokens, &mut accept)
}

pub(super) fn first_positionals<'a, S: FlagSet + ?Sized, V: FlagSet + ?Sized>(
    tokens: &'a [Token],
    standalone: &S,
    valued: &V,
    tolerance: FlagTolerance,
) -> Vec<(usize, &'a str)> {
    let walk = FlagWalk { standalone, valued, tolerance };
    walk.first_positionals(tokens)
}

pub(super) fn has_unvalued_flag<S: FlagSet + ?Sized, V: FlagSet + ?Sized>(
    tokens: &[Token],
    standalone: &S,
    valued: &V,
    tolerance: FlagTolerance,
) -> bool {
    FlagWalk { standalone, valued, tolerance }.has_unvalued_flag(tokens)
}

pub(super) fn flag_given<S: FlagSet + ?Sized, V: FlagSet + ?Sized>(
    tokens: &[Token],
    standalone: &S,
    valued: &V,
    tolerance: FlagTolerance,
    wanted: &[String],
) -> bool {
    FlagWalk { standalone, valued, tolerance }.flag_given(tokens, wanted)
}

pub(super) fn flag_may_be_given<S: FlagSet + ?Sized, V: FlagSet + ?Sized>(
    tokens: &[Token],
    standalone: &S,
    valued: &V,
    tolerance: FlagTolerance,
    wanted: &[String],
) -> bool {
    FlagWalk { standalone, valued, tolerance }.flag_may_be_given(tokens, wanted)
}
