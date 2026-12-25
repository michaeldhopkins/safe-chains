//! `gotestsum --raw-command` runs its positional words as a command in place of `go test`.

use crate::parse::Token;

/// pflag's spellings of a false boolean.
const OFF: &[&str] = &["0", "f", "F", "false", "FALSE", "False"];

pub(super) fn raw_command(tokens: &[Token]) -> bool {
    let mut raw = false;
    let mut i = 1;
    while let Some(word) = tokens.get(i).map(Token::as_str) {
        if word == "--" {
            i += 1;
            break;
        }
        if !word.starts_with('-') {
            break;
        }
        let (flag, value) = word.split_once('=').map_or((word, None), |(flag, value)| (flag, Some(value)));
        if flag == "--raw-command" {
            raw = !value.is_some_and(|value| OFF.contains(&value));
        }
        let takes_next = value.is_none() && !crate::registry::policy::declares_standalone("gotestsum", flag);
        i += if takes_next { 2 } else { 1 };
    }
    let command = tokens.get(i..).unwrap_or_default();
    if !raw || command.is_empty() {
        return false;
    }
    !crate::argv_verdict(&shell_words::join(command.iter().map(Token::as_str))).is_allowed()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn without_raw_command_the_words_are_left_to_the_path_gate(words in prop::collection::vec("[a-z./=]{1,6}", 0..5)) {
            let mut line = vec![Token::from_raw("gotestsum".to_string())];
            line.extend(words.into_iter().map(Token::from_raw));
            prop_assert!(!raw_command(&line));
        }
    }
}
