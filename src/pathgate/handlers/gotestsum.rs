//! `gotestsum --raw-command` runs its positional words as a command in place of `go test`.

use crate::parse::Token;
use crate::value_rules::NextWords;

const OFF: &[&str] = &["0", "f", "F", "false", "FALSE", "False"];

pub(super) fn raw_command(tokens: &[Token]) -> bool {
    let mut visited = vec![[false; 2]; tokens.len() + 1];
    let mut stack = vec![(1usize, false)];
    while let Some((mut i, mut raw)) = stack.pop() {
        let mut branched = false;
        while let Some(word) = tokens.get(i).map(Token::as_str) {
            let slot = usize::from(raw);
            if visited[i][slot] {
                branched = true;
                break;
            }
            visited[i][slot] = true;
            if word == "--" {
                i += 1;
                break;
            }
            if !word.starts_with('-') {
                break;
            }
            let (flag, value) = word.split_once('=').map_or((word, None), |(flag, value)| (flag, Some(value)));
            if flag == "--raw-command" && !value.is_some_and(|value| OFF.contains(&value)) {
                raw = true;
            }
            if value.is_some() {
                i += 1;
                continue;
            }
            let next = tokens.get(i + 1);
            let fallback = if next.is_some() { NextWords::Either } else { NextWords::None };
            match crate::registry::policy::flag_next_words("gotestsum", flag, next).unwrap_or(fallback) {
                NextWords::None => i += 1,
                NextWords::One => i += 2,
                NextWords::Refused => return true,
                NextWords::Either => {
                    stack.push(((i + 2).min(tokens.len()), raw));
                    stack.push((i + 1, raw));
                    branched = true;
                    break;
                }
            }
        }
        if branched {
            continue;
        }
        let command = tokens.get(i..).unwrap_or_default();
        if raw && !command.is_empty() && !crate::argv_verdict(&shell_words::join(command.iter().map(Token::as_str))).is_allowed() {
            return true;
        }
    }
    false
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

    #[test]
    fn thousands_of_ambiguous_flags_answer_quickly_without_overflowing_the_stack() {
        let handle = std::thread::Builder::new()
            .stack_size(512 * 1024)
            .spawn(|| {
                let mut line = vec![Token::from_raw("gotestsum".to_string())];
                line.extend(std::iter::repeat_n(Token::from_raw("--format".to_string()), 4000));
                line.push(Token::from_raw("--raw-command".to_string()));
                line.push(Token::from_raw("git".to_string()));
                line.push(Token::from_raw("push".to_string()));
                let started = std::time::Instant::now();
                assert!(raw_command(&line));
                assert!(started.elapsed() < std::time::Duration::from_secs(2), "took {:?}", started.elapsed());
            })
            .expect("spawn small-stack thread");
        handle.join().expect("gotestsum raw_command must not overflow the stack");
    }
}
