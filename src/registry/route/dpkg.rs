//! `dpkg-query -Wf…` is `--show` with a format glued on. Rewritten before dispatch so the flag
//! grammar sees one spelling. Out of `registry/route.rs`.

use std::borrow::Cow;

use crate::parse::Token;

pub(super) fn rewritten<'a>(name: &str, tokens: &'a [Token]) -> Cow<'a, [Token]> {
    if name != "dpkg-query" {
        return Cow::Borrowed(tokens);
    }
    let mut changed = false;
    let out = tokens
        .iter()
        .map(|t| {
            let s = t.as_str();
            if s.len() > 3 && s.starts_with("-Wf") {
                changed = true;
                Token::from_raw("--show".to_string())
            } else {
                t.clone()
            }
        })
        .collect();
    if changed { Cow::Owned(out) } else { Cow::Borrowed(tokens) }
}

#[cfg(test)]
mod tests {
    use super::rewritten;
    use crate::parse::Token;

    fn is_glued_showformat(word: &str) -> bool {
        word.len() > 3 && word.starts_with("-Wf")
    }

    proptest::proptest! {
        /// A word longer than `-Wf` and starting with it becomes `--show`. Every other word is kept.
        /// Any other command name is left alone, and so is `dpkg-query` with no such word.
        #[test]
        fn a_glued_showformat_is_rewritten_and_every_other_word_is_kept(
            words in proptest::collection::vec("[ -~]{0,16}", 0..6),
            name in proptest::sample::select(vec!["dpkg-query", "dpkg", "apt", "apt-get"]),
        ) {
            let tokens: Vec<Token> = words.iter().map(|w| Token::from_test(w)).collect();
            let out = rewritten(name, &tokens);
            let expect_rewrite = name == "dpkg-query" && words.iter().any(|w| is_glued_showformat(w));
            proptest::prop_assert_eq!(matches!(out, std::borrow::Cow::Owned(_)), expect_rewrite);
            proptest::prop_assert_eq!(out.len(), words.len());
            for (got, word) in out.iter().zip(words.iter()) {
                let expect = if expect_rewrite && is_glued_showformat(word) { "--show" } else { word.as_str() };
                proptest::prop_assert_eq!(got.as_str(), expect);
            }
        }
    }
}
