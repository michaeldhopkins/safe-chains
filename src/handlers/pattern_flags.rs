use crate::parse::Token;

const PATTERN_LONG_FLAGS: &[&str] = &["regexp", "regex", "file", "match"];

pub(crate) fn supplies_pattern(tokens: &[Token]) -> bool {
    tokens.iter().skip(1).take_while(|t| t.as_str() != "--").any(|t| is_pattern_flag(t.as_str()))
}

fn is_cluster_char(b: u8) -> bool {
    b.is_ascii_alphabetic() || matches!(b, b'.' | b'0')
}

fn is_pattern_flag(token: &str) -> bool {
    if let Some(long) = token.strip_prefix("--") {
        let name = long.split('=').next().unwrap_or(long);
        return !name.is_empty() && PATTERN_LONG_FLAGS.iter().any(|flag| flag.starts_with(name));
    }
    token
        .strip_prefix('-')
        .is_some_and(|cluster| cluster.bytes().take_while(|&b| is_cluster_char(b)).any(|b| b == b'e' || b == b'f'))
}

/// How many leading positionals name the pattern. The words after them are what the search reads.
///
/// A pattern taken from `-e`/`-f` or a prefix of `--regexp`/`--regex`/`--file`/`--match` leaves
/// none, and so does `rg --files`, which lists paths and takes no pattern. `ag -f` and `ag --follow`
/// only follow links, so the pattern stays.
pub(crate) fn leading_pattern_words(tokens: &[Token]) -> usize {
    let cmd = tokens.first().map(Token::command_name).unwrap_or("");
    let supplied = if cmd == "ag" {
        tokens
            .iter()
            .skip(1)
            .take_while(|token| token.as_str() != "--")
            .any(|token| supplies_pattern_word(cmd, token.as_str()))
    } else {
        supplies_pattern(tokens)
            || tokens
                .iter()
                .skip(1)
                .take_while(|token| token.as_str() != "--")
                .any(|token| removes_pattern(cmd, token.as_str()))
    };
    usize::from(!supplied)
}

fn removes_pattern(cmd: &str, token: &str) -> bool {
    cmd == "rg" && token == "--files"
}

fn supplies_pattern_word(cmd: &str, token: &str) -> bool {
    if cmd == "ag" && ag_follow_not_pattern(token) {
        return false;
    }
    is_pattern_flag(token)
}

fn ag_follow_not_pattern(token: &str) -> bool {
    if token == "--follow" || token.starts_with("--follow=") {
        return true;
    }
    let Some(cluster) = token.strip_prefix('-').filter(|cluster| !cluster.is_empty() && !cluster.starts_with('-')) else {
        return false;
    };
    let letters: Vec<u8> = cluster.bytes().take_while(u8::is_ascii_alphabetic).collect();
    letters.contains(&b'f') && !letters.contains(&b'e')
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PatternWord {
    Pattern,
    Read,
}

pub(crate) fn takes_next_word(token: &str) -> Option<PatternWord> {
    if let Some(name) = token.strip_prefix("--") {
        if name.is_empty() || name.contains('=') {
            return None;
        }
        if "file".starts_with(name) {
            return Some(PatternWord::Read);
        }
        return ["regexp", "regex", "match"].iter().any(|f| f.starts_with(name)).then_some(PatternWord::Pattern);
    }
    let cluster = token.strip_prefix('-')?;
    let at = cluster.bytes().take_while(|&b| is_cluster_char(b)).position(|b| b == b'e' || b == b'f')?;
    if at + 1 != cluster.len() {
        return None;
    }
    Some(if at > 0 || cluster.as_bytes()[at] == b'f' { PatternWord::Read } else { PatternWord::Pattern })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PatternStep {
    Next(usize),
    Deny,
}

pub(crate) fn step_over(tokens: &[Token], i: usize, read_denied: impl Fn(&str) -> bool) -> Option<PatternStep> {
    let token = tokens.get(i)?.as_str();
    // `ag -f` follows links. The next word is the pattern, so it stays for the path walk.
    if tokens.first().is_some_and(|cmd| cmd.command_name() == "ag") && ag_follow_not_pattern(token) {
        return None;
    }
    let word = takes_next_word(token)?;
    if word == PatternWord::Read && tokens.get(i + 1).is_some_and(|t| read_denied(t.as_str())) {
        return Some(PatternStep::Deny);
    }
    Some(PatternStep::Next(i + 2))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{
        PatternStep, PatternWord, ag_follow_not_pattern, is_pattern_flag, leading_pattern_words, step_over, supplies_pattern,
        takes_next_word,
    };
    use crate::parse::Token;

    fn toks(words: &[&str]) -> Vec<Token> {
        words.iter().map(|w| Token::from_raw((*w).to_string())).collect()
    }

    #[test]
    fn the_pattern_flags_are_recognised_in_every_spelling() {
        for flag in [
            "-e", "-ex", "-ie", "-.e", "-0e", "-.epat", "-0epat", "-f", "-fpats", "-if", "-.f", "-0f", "--regexp", "--regexp=x", "--reg=x",
            "--file=p", "--regex=x", "--match",
        ] {
            assert!(is_pattern_flag(flag), "{flag}");
        }
        for flag in ["-i", "-n", "-r", "-A3", "-E", "-F", "-.", "-0", "--ignore-case", "--", "-", "--color=always", "--context=3"] {
            assert!(!is_pattern_flag(flag), "{flag}");
        }
    }

    #[test]
    fn a_pattern_flag_spelled_alone_takes_the_next_word() {
        for flag in ["-e", "--regexp", "--regex", "--reg", "--match", "--m"] {
            assert_eq!(takes_next_word(flag), Some(PatternWord::Pattern), "{flag}");
        }
        for flag in ["-f", "-if", "-ie", "-wie", "-re", "-ge", "-.e", "-0e", "-.f", "-0f", "--file", "--fi"] {
            assert_eq!(takes_next_word(flag), Some(PatternWord::Read), "{flag}");
        }
        for flag in [
            "-ex", "-fpats", "-ei", "-.epat", "-0fpats", "--regexp=x", "--file=p", "-i", "-A3", "-.", "-0", "--", "-", "--ignore-case", "x",
        ] {
            assert_eq!(takes_next_word(flag), None, "{flag}");
        }
    }

    #[test]
    fn only_a_pattern_file_is_judged_as_a_read() {
        let secret = |p: &str| p.contains(".ssh");
        let tokens = toks(&["rg", "-e", "~/.ssh/id_rsa", "-f", "~/.ssh/id_rsa", "-f", "pats", "-i", "-e"]);
        assert_eq!(step_over(&tokens, 1, secret), Some(PatternStep::Next(3)));
        assert_eq!(step_over(&tokens, 3, secret), Some(PatternStep::Deny));
        assert_eq!(step_over(&tokens, 5, secret), Some(PatternStep::Next(7)));
        assert_eq!(step_over(&tokens, 7, secret), None);
        assert_eq!(step_over(&tokens, 8, secret), Some(PatternStep::Next(10)));
        assert_eq!(step_over(&tokens, 10, secret), None);
    }

    #[test]
    fn a_pattern_flag_after_the_double_dash_is_an_operand() {
        assert!(!supplies_pattern(&toks(&["rg", "--", "-e", "x"])));
        assert!(supplies_pattern(&toks(&["rg", "-e", "x", "--", "-e"])));
    }

    #[test]
    fn the_command_name_is_not_read_as_a_flag() {
        assert!(!supplies_pattern(&toks(&["-e", "x", "file"])));
        assert!(supplies_pattern(&toks(&["rg", "x", "file", "-e", "y"])));
    }

    proptest! {
        #[test]
        fn a_cluster_carrying_e_or_f_supplies_a_pattern(
            before in "[a-dg-zA-Z.0]{0,3}",
            letter in prop::sample::select(vec!['e', 'f']),
            glued in "[a-z0-9./~]{0,8}",
        ) {
            let flag = format!("-{before}{letter}{glued}");
            prop_assert!(is_pattern_flag(&flag), "{flag}");
        }

        #[test]
        fn every_prefix_of_a_pattern_long_flag_supplies_a_pattern(
            flag in prop::sample::select(vec!["regexp", "regex", "file", "match"]),
            cut in 1usize..7,
            value in proptest::option::of("[a-z/~.]{0,6}"),
        ) {
            let name = &flag[..cut.min(flag.len())];
            let token = match &value {
                Some(v) => format!("--{name}={v}"),
                None => format!("--{name}"),
            };
            prop_assert!(is_pattern_flag(&token), "{token}");
        }

        #[test]
        fn a_letter_before_the_pattern_flag_gates_the_next_word_as_a_read(
            before in "[a-zA-Z.0]{1,3}",
            letter in prop::sample::select(vec!['e', 'f']),
        ) {
            let flag = format!("-{before}{letter}");
            prop_assume!(takes_next_word(&flag).is_some());
            prop_assert_eq!(takes_next_word(&flag), Some(PatternWord::Read), "{}", flag);
            let tokens = toks(&["rg", &flag, "~/.ssh/id_rsa"]);
            prop_assert_eq!(step_over(&tokens, 1, |p| p.contains(".ssh")), Some(PatternStep::Deny));
        }

        #[test]
        fn a_bare_word_never_supplies_a_pattern(words in proptest::collection::vec("[a-z0-9./~][a-z0-9./~-]{0,8}", 0..6)) {
            let mut all = vec!["rg".to_string()];
            all.extend(words);
            let tokens: Vec<Token> = all.into_iter().map(Token::from_raw).collect();
            prop_assert!(!supplies_pattern(&tokens));
        }

        /// Every spelling of a flag that supplies or removes the pattern agrees with the others,
        /// and a different flag does not inherit that answer. Long prefixes, joined values and
        /// clusters are the spellings these tools share; `rg` takes `--files` only in full.
        #[test]
        fn no_spelling_of_a_pattern_flag_changes_how_many_leading_words_are_the_pattern(
            cmd in prop::sample::select(vec!["rg", "ag", "ack", "ugrep", "pt", "pdfgrep", "pcre2grep", "sift"]),
            before in "[a-zA-Z]{0,3}",
            letter in prop::sample::select(vec!['e', 'f']),
            glued in "[a-z0-9.]{0,5}",
            flag in prop::sample::select(vec!["regexp", "regex", "file", "match"]),
            cut in 1usize..8,
            value in "[a-z0-9./~]{0,6}",
        ) {
            let cluster = format!("-{before}{letter}{glued}");
            let name = &flag[..cut.min(flag.len())];
            let long = format!("--{name}");
            let joined = format!("--{name}={value}");
            let bare = leading_pattern_words(&toks(&[cmd, "needle", "src"]));
            for token in [&cluster, &long, &joined] {
                let got = leading_pattern_words(&toks(&[cmd, token, "needle", "src"]));
                let supplies = is_pattern_flag(token) && !(cmd == "ag" && ag_follow_not_pattern(token));
                let want = if supplies { 0 } else { bare };
                prop_assert_eq!(got, want, "{} {}", cmd, token);
            }
            if cmd == "rg" {
                prop_assert_eq!(leading_pattern_words(&toks(&["rg", "--files", "src"])), 0);
                prop_assert_eq!(leading_pattern_words(&toks(&["rg", "--files-with-matches", "needle", "src"])), bare);
                let files_joined = format!("--files={value}");
                prop_assert_eq!(leading_pattern_words(&toks(&["rg", &files_joined, "needle"])), bare, "{}", files_joined);
                prop_assert_eq!(leading_pattern_words(&toks(&["rg", "--file", "pats", "src"])), 0);
            }
        }
    }

    #[test]
    fn files_and_follow_spellings_keep_their_own_leading_count() {
        let count = |words: &[&str]| leading_pattern_words(&toks(words));
        assert_eq!(count(&["rg", "--files", "~/.ssh"]), 0);
        assert_eq!(count(&["rg", "--files", "/etc/shadow"]), 0);
        assert_eq!(count(&["rg", "foo", "./src"]), 1);
        assert_eq!(count(&["rg", "--files-with-matches", "foo", "./src"]), 1);
        assert_eq!(count(&["rg", "--file", "pats", "./src"]), 0);
        assert_eq!(count(&["rg", "--files=./src"]), 1);
        assert_eq!(count(&["rg", "-e", "foo", "./src"]), 0);
        assert_eq!(count(&["rg", "--regexp=foo", "./src"]), 0);
        assert_eq!(count(&["ag", "-f", "foo", "./src"]), 1);
        assert_eq!(step_over(&toks(&["ag", "-f", "needle", "/etc/shadow"]), 1, |_| false), None);
        assert_eq!(step_over(&toks(&["ag", "-if", "needle", "/etc/shadow"]), 1, |_| false), None);
        assert_eq!(step_over(&toks(&["rg", "-f", "pats", "./src"]), 1, |_| false), Some(PatternStep::Next(3)));
        assert_eq!(count(&["ag", "--follow", "foo", "./src"]), 1);
        assert_eq!(count(&["ag", "-if", "foo", "./src"]), 1);
        assert_eq!(count(&["ag", "-ef", "foo", "./src"]), 0);
        assert_eq!(count(&["ack", "-f", "./src"]), 0);
        assert_eq!(count(&["ack", "-xf", "./src"]), 0);
        assert_eq!(count(&["ack", "--match", "foo", "./src"]), 0);
        assert_eq!(count(&["ack", "--mat", "foo", "./src"]), 0);
    }
}
