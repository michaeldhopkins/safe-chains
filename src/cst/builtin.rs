use super::Word;
use crate::parse::Token;

pub(crate) fn real_command_start(words: &[Word]) -> Option<usize> {
    let mut i = 0;
    while i < words.len() {
        let name = Token::from_raw(words[i].eval()).command_name().to_string();
        match name.as_str() {
            "builtin" => {
                let mut next = i + 1;
                if words.get(next).is_some_and(|w| w.eval() == "--") {
                    next += 1;
                }
                if next >= words.len() {
                    return Some(i);
                }
                i = next;
            }
            "command" => {
                let mut next = i + 1;
                let mut lookup = false;
                while let Some(w) = words.get(next) {
                    let text = w.eval();
                    if text == "--" {
                        next += 1;
                        break;
                    }
                    if text.len() > 1 && text.starts_with('-') && !text.starts_with("--") {
                        if text[1..].bytes().all(|b| b == b'p') {
                            next += 1;
                            continue;
                        }
                        lookup = true;
                        break;
                    }
                    if text.starts_with("--") {
                        lookup = true;
                        break;
                    }
                    break;
                }
                if lookup || next >= words.len() {
                    return Some(i);
                }
                i = next;
            }
            _ => return Some(i),
        }
    }
    None
}

pub(crate) fn real_command(words: &[Word]) -> Option<(String, &[Word])> {
    let start = real_command_start(words)?;
    Some((words[start].eval(), &words[start + 1..]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn repeated_command_and_builtin_prefixes_unwrap_to_the_inner_builtin(
            prefixes in prop::collection::vec(
                prop::sample::select(vec![
                    vec!["command"],
                    vec!["command", "-p"],
                    vec!["command", "--"],
                    vec!["command", "-p", "--"],
                    vec!["builtin"],
                    vec!["builtin", "--"],
                ]),
                0..4,
            ),
            target in prop::sample::select(vec!["export", "declare", "typeset", "local", "readonly", "read", "unset"]),
            arg in "[A-Z]{1,6}=1",
        ) {
            let mut words: Vec<Word> = prefixes.into_iter().flatten().map(Word::literal).collect();
            let expected_start = words.len();
            words.push(Word::literal(target));
            words.push(Word::literal(&arg));
            prop_assert_eq!(real_command_start(&words), Some(expected_start));
            let (name, args) = real_command(&words).expect("command");
            prop_assert_eq!(name, target);
            prop_assert_eq!(args.len(), 1);
            prop_assert_eq!(args[0].eval(), arg);
        }

        #[test]
        fn command_lookup_flags_stop_unwrapping_at_command(
            flag in prop::sample::select(vec!["-v", "-V", "-pv", "-pV", "--help"]),
            target in prop::sample::select(vec!["export", "declare", "read", "unset"]),
        ) {
            let words = vec![Word::literal("command"), Word::literal(flag), Word::literal(target)];
            prop_assert_eq!(real_command_start(&words), Some(0));
            let (name, args) = real_command(&words).expect("command");
            prop_assert_eq!(name, "command");
            prop_assert_eq!(args.len(), 2);
        }
    }
}
