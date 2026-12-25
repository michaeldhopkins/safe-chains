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

enum ClusterStep {
    Next(usize),
    Positional,
    Either,
    Refused,
}

impl<S: FlagSet + ?Sized, V: FlagSet + ?Sized> FlagWalk<'_, S, V> {
    fn scan_memo(
        &self,
        tokens: &[Token],
        start: usize,
        accept: &mut dyn FnMut(&str) -> bool,
        memo: &mut Vec<Option<Option<PositionalScan>>>,
    ) -> Option<PositionalScan> {
        if let Some(cached) = memo[start] {
            return cached;
        }
        let result = self.scan(tokens, start, accept, memo);
        memo[start] = Some(result);
        result
    }

    fn branch_both(
        &self,
        tokens: &[Token],
        i: usize,
        prefix: PositionalScan,
        accept: &mut dyn FnMut(&str) -> bool,
        memo: &mut Vec<Option<Option<PositionalScan>>>,
    ) -> Option<PositionalScan> {
        if memo.is_empty() {
            memo.resize(tokens.len() + 1, None);
        }
        let skip_zero = self.scan_memo(tokens, i + 1, accept, memo)?;
        let skip_one = self.scan_memo(tokens, i + 2, accept, memo)?;
        Some(prefix.append(skip_zero.stricter(skip_one)))
    }

    fn scan(
        &self,
        tokens: &[Token],
        start: usize,
        accept: &mut dyn FnMut(&str) -> bool,
        memo: &mut Vec<Option<Option<PositionalScan>>>,
    ) -> Option<PositionalScan> {
        let mut i = start;
        let mut scan = PositionalScan::empty();
        while i < tokens.len() {
            let t = &tokens[i];

            if *t == "--" {
                for rest in &tokens[i + 1..] {
                    scan.push(accept(rest.as_str()));
                }
                break;
            }

            if self.tolerance.reads_commands.plus && t.starts_with('+') && !t[1..].bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }

            if !t.starts_with('-') || (*t == "-" && !self.standalone.contains_flag(t)) {
                scan.push(accept(t.as_str()));
                i += 1;
                continue;
            }

            if self.tolerance.numeric_dash && t.len() > 1 && t[1..].bytes().all(|b| b.is_ascii_digit()) {
                i += 1;
                continue;
            }

            if self.standalone.contains_flag(t) || self.valued.contains_flag(t) {
                match value_words(self.standalone, self.valued, self.tolerance.values, t.as_str(), tokens.get(i + 1)) {
                    NextWords::None => i += 1,
                    NextWords::One => i += 2,
                    NextWords::Refused => return None,
                    NextWords::Either => return self.branch_both(tokens, i, scan, accept, memo),
                }
                continue;
            }

            if let Some((flag, value)) = t.as_str().split_once('=')
                && self.tolerance.values.is_none_or(|rules| rules.allows_equals(flag))
            {
                if self.valued.contains_flag(flag) {
                    if self.tolerance.values.is_some_and(|rules| !rules.accepts(flag, value)) {
                        return None;
                    }
                    i += 1;
                    continue;
                }
                if self.tolerance.unknown.allows_long() {
                    scan.push(accept(t.as_str()));
                    i += 1;
                    continue;
                }
                return None;
            }

            let long = t.starts_with("--");
            if long || (self.tolerance.single_dash_words && t.len() > 1) {
                if !(if long { self.tolerance.unknown.allows_long() } else { self.tolerance.unknown.allows_short() }) {
                    return None;
                }
                scan.push(accept(t.as_str()));
                i += 1;
                continue;
            }

            match self.scan_cluster(t.as_str(), tokens.get(i + 1)) {
                ClusterStep::Next(words) => i += words,
                ClusterStep::Positional => {
                    scan.push(accept(t.as_str()));
                    i += 1;
                }
                ClusterStep::Either => return self.branch_both(tokens, i, scan, accept, memo),
                ClusterStep::Refused => return None,
            }
        }
        Some(scan)
    }

    fn scan_cluster(&self, token: &str, next: Option<&Token>) -> ClusterStep {
        let bytes = token.as_bytes();
        let mut j = 1;
        while j < bytes.len() {
            let b = bytes[j];
            if self.tolerance.values.is_some_and(|rules| rules.glued_number.contains_short(b)) {
                let digits = bytes[j + 1..].iter().take_while(|d| d.is_ascii_digit()).count();
                if j + 1 == bytes.len() {
                    let flag = format!("-{}", char::from(b));
                    return match value_words(self.standalone, self.valued, self.tolerance.values, &flag, next) {
                        NextWords::None => ClusterStep::Next(1),
                        NextWords::One => ClusterStep::Next(2),
                        NextWords::Either => ClusterStep::Either,
                        NextWords::Refused => ClusterStep::Refused,
                    };
                }
                j += 1 + digits;
                continue;
            }
            let glued = self.tolerance.values.is_some_and(|rules| rules.glued.contains_short(b));
            if !glued && self.standalone.contains_short(b) {
                j += 1;
                continue;
            }
            if self.valued.contains_short(b) {
                if glued {
                    return ClusterStep::Next(1);
                }
                return match short_value_words(self.standalone, self.valued, self.tolerance.values, token, j, next) {
                    NextWords::None => ClusterStep::Next(1),
                    NextWords::One => ClusterStep::Next(2),
                    NextWords::Either => ClusterStep::Either,
                    NextWords::Refused => ClusterStep::Refused,
                };
            }
            return if self.tolerance.unknown.allows_short() { ClusterStep::Positional } else { ClusterStep::Refused };
        }
        ClusterStep::Next(1)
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
    walk.scan(tokens, 1, &mut accept, &mut Vec::new())
}
