use super::FlagSet;
use crate::value_rules::ValueRules;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClusterEnd<'a> {
    AllStandalone,
    TrailingGluedNumber { letter: u8, at: usize },
    Valued { letter: u8, at: usize, rest: &'a str, glued_only: bool },
    Unknown { byte: u8, at: usize },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ClusterWalk<'a> {
    pub(crate) letters: Vec<u8>,
    pub(crate) end: ClusterEnd<'a>,
}

pub(crate) fn walk_cluster<'a, S: FlagSet + ?Sized, V: FlagSet + ?Sized>(
    standalone: &S,
    valued: &V,
    rules: Option<&ValueRules>,
    token: &'a str,
) -> ClusterWalk<'a> {
    let bytes = token.as_bytes();
    let mut letters = Vec::new();
    let mut j = 1;
    while j < bytes.len() {
        let b = bytes[j];
        if rules.is_some_and(|r| r.glued_number.contains_short(b)) {
            if j + 1 == bytes.len() {
                return ClusterWalk { letters, end: ClusterEnd::TrailingGluedNumber { letter: b, at: j } };
            }
            letters.push(b);
            let digits = bytes[j + 1..].iter().take_while(|d| d.is_ascii_digit()).count();
            j += 1 + digits;
            continue;
        }
        let glued = rules.is_some_and(|r| r.glued.contains_short(b));
        if !glued && standalone.contains_short(b) {
            letters.push(b);
            j += 1;
            continue;
        }
        if valued.contains_short(b) {
            return ClusterWalk {
                letters,
                end: ClusterEnd::Valued { letter: b, at: j, rest: &token[j + 1..], glued_only: glued },
            };
        }
        return ClusterWalk { letters, end: ClusterEnd::Unknown { byte: b, at: j } };
    }
    ClusterWalk { letters, end: ClusterEnd::AllStandalone }
}
