//! Judging a command under each reading of its links that applies.

use super::{Reading, reading};

/// Judges under each reading that applies. `listed` names the operands and what lies below them: a
/// command read both ways lists the tree once, as followed, since through the link it reaches all
/// that the link itself does, and judges the operands alone on the link.
pub(crate) fn judged_walk<T>(
    tokens: &[crate::parse::Token],
    operands: &[&str],
    listed: impl Fn() -> Vec<String>,
    judge: impl Fn(&String) -> T,
) -> Vec<T> {
    let walked = || listed().iter().map(&judge).collect::<Vec<T>>();
    let named = || operands.iter().map(|p| judge(&(*p).to_string())).collect::<Vec<T>>();
    match reading(&tokens.iter().map(crate::parse::Token::as_str).collect::<Vec<_>>()) {
        Reading::Follow => walked(),
        Reading::OnLink => crate::pathctx::on_the_link(walked),
        Reading::Either => {
            let mut judged = walked();
            judged.extend(crate::pathctx::on_the_link(named));
            judged
        }
    }
}

/// Evaluates `judge` under each applicable `reading`, combining results when BSD and GNU differ.
fn judged_reading<T>(reading: Reading, mut judge: impl FnMut() -> T, combine: impl FnOnce(T, T) -> T) -> T {
    match reading {
        Reading::Follow => judge(),
        Reading::OnLink => crate::pathctx::on_the_link(judge),
        Reading::Either => {
            let followed = judge();
            let linked = crate::pathctx::on_the_link(judge);
            combine(followed, linked)
        }
    }
}

/// Evaluates `judge` under each applicable link reading, combining results when BSD and GNU differ.
fn judged_each<T>(tokens: &[crate::parse::Token], judge: impl FnMut() -> T, combine: impl FnOnce(T, T) -> T) -> T {
    let words: Vec<&str> = tokens.iter().map(crate::parse::Token::as_str).collect();
    judged_reading(reading(&words), judge, combine)
}

/// Returns whether `denies` holds under the applicable link reading (or either when ambiguous).
pub(crate) fn denies(tokens: &[crate::parse::Token], denies: impl FnMut() -> bool) -> bool {
    judged_each(tokens, denies, |a, b| a || b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::Token;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn a_reading_denies_when_a_way_it_applies_denies(followed: bool, linked: bool) {
            let either = |reading| {
                let mut answers = [followed, linked].into_iter();
                judged_reading(reading, || answers.next().unwrap_or(false), |a, b| a || b)
            };
            prop_assert_eq!(either(Reading::Either), followed || linked);
            prop_assert_eq!(either(Reading::Follow), followed);
        }

        #[test]
        fn every_listed_name_is_judged_first_whatever_the_line(
            words in proptest::collection::vec("-[a-zA-Z]{1,3}|[a-z]{1,6}", 0..6),
            names in proptest::collection::vec("[a-z/]{1,8}", 0..5),
        ) {
            let tokens: Vec<Token> = words.into_iter().map(Token::from_raw).collect();
            let judged = judged_walk(&tokens, &["operand"], || names.clone(), String::clone);
            prop_assert!(judged.starts_with(&names));
        }
    }
}
