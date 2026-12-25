//! Which words of a command line every implementation reads as flags. BSD programs stop at the
//! first operand and GNU programs read flags anywhere, and which one runs is unknown. So a flag that
//! loosens an answer counts only inside this region, and a flag that tightens one counts wherever it
//! is. Every command with such a flag asks here.

/// What the region needs to know of a command: the flags whose value is the next word, and, where a
/// dash word can be an operand, the only letters a flag word holds (`chmod -w` is a mode).
#[derive(Clone, Copy)]
pub(crate) struct Grammar<'a> {
    pub valued_short: &'a [u8],
    pub valued_long: &'a [&'a str],
    pub letters: Option<&'a [u8]>,
}

/// How many of `words`, those after the command's name, come before the first operand or `--`.
pub(crate) fn leading(words: &[&str], grammar: Grammar) -> usize {
    let mut at = 0;
    while let Some(word) = words.get(at) {
        if let Some(long) = word.strip_prefix("--") {
            if long.is_empty() {
                break;
            }
            let takes_next = grammar.valued_long.iter().any(|f| f.strip_prefix("--") == Some(long));
            at += 1 + usize::from(takes_next);
            continue;
        }
        let Some(cluster) = word.strip_prefix('-').filter(|c| !c.is_empty()) else { break };
        let mut takes_next = false;
        for (i, b) in cluster.bytes().enumerate() {
            if grammar.valued_short.contains(&b) {
                takes_next = i + 1 == cluster.len();
                break;
            }
            if grammar.letters.is_some_and(|letters| !letters.contains(&b)) {
                return at;
            }
        }
        at += 1 + usize::from(takes_next);
    }
    at.min(words.len())
}

#[cfg(test)]
mod tests {
    use super::{Grammar, leading};
    use proptest::prelude::*;

    const PLAIN: Grammar = Grammar { valued_short: b"", valued_long: &[], letters: None };

    #[test]
    fn a_value_is_part_of_the_region_and_a_mode_ends_it() {
        let valued = Grammar { valued_short: b"t", valued_long: &["--reference"], letters: None };
        assert_eq!(leading(&["-t", "dir", "-P", "a"], valued), 3);
        assert_eq!(leading(&["-tdir", "a", "-P"], valued), 1);
        assert_eq!(leading(&["--reference", "f", "-R", "a"], valued), 3);
        assert_eq!(leading(&["--reference=f", "a"], valued), 1);
        assert_eq!(leading(&["-t"], valued), 1);
        assert_eq!(leading(&["-", "-P"], valued), 0);
        assert_eq!(leading(&["--", "-P"], valued), 0);
        let chmod = Grammar { letters: Some(b"Rh"), ..PLAIN };
        assert_eq!(leading(&["-R", "-w", "-h"], chmod), 1);
        assert_eq!(leading(&["-Rh", "755", "-h"], chmod), 1);
    }

    proptest! {
        /// Nothing written after an operand is in the region.
        #[test]
        fn an_operand_ends_the_region(
            flags in prop::collection::vec("-[a-zA-Z]{1,3}", 0..4),
            operand in "[a-z./]{1,6}",
            after in prop::collection::vec("-{0,2}[a-zA-Z]{0,4}", 0..4),
        ) {
            let words: Vec<&str> =
                flags.iter().map(String::as_str).chain([operand.as_str()]).chain(after.iter().map(String::as_str)).collect();
            prop_assert_eq!(leading(&words, PLAIN), flags.len());
        }
    }
}
