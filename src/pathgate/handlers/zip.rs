use super::{Role, gate};
use crate::parse::Token;

fn cluster_has_flag(cluster: &str, target: char, valued: &[String]) -> bool {
    for letter in cluster.chars() {
        if letter == target {
            return true;
        }
        let mut buf = [0u8; 4];
        let short = letter.encode_utf8(&mut buf);
        if valued.iter().any(|flag| flag.strip_prefix('-') == Some(short)) {
            return false;
        }
    }
    false
}

fn takes_no_word_before_archive(word: &str, standalone: &[String]) -> bool {
    const WORD_TAKING_EXACT: &[&str] = &["-x", "-i", "-@", "--exclude", "--include", "--names-stdin"];
    const WORD_TAKING_CHARS: &[u8] = b"xiPtbn@OZs";
    if WORD_TAKING_EXACT.contains(&word) {
        return false;
    }
    if word.starts_with("--") {
        return !word.contains('=') && standalone.iter().any(|f| f == word);
    }
    if standalone.iter().any(|f| f == word) {
        return true;
    }
    let Some(cluster) = word.strip_prefix('-').filter(|c| !c.is_empty()) else {
        return false;
    };
    if cluster.contains("lf") || cluster.contains("ds") || cluster.contains("tt") {
        return false;
    }
    cluster
        .bytes()
        .all(|b| !WORD_TAKING_CHARS.contains(&b) && std::str::from_utf8(&[b'-', b]).is_ok_and(|s| standalone.iter().any(|f| f == s)))
}

pub(super) fn zip_mode(tokens: &[Token]) -> bool {
    let (standalone, valued) = crate::registry::command_flag_sets("zip").unwrap_or((&[], &[]));
    let mut moves = false;
    let mut recurse = false;
    let mut uncertain = false;
    let mut positionals = Vec::new();
    let mut i = 1;
    while i < tokens.len() {
        let word = tokens[i].as_str();
        if word == "--" {
            positionals.extend(tokens[i + 1..].iter().map(Token::as_str));
            break;
        }
        if let Some(at_file) = word.strip_prefix("-i@").or_else(|| word.strip_prefix("-x@"))
            && gate(Role::Read, at_file)
        {
            return true;
        }
        if word.starts_with('-') && word != "-" {
            if word == "--move" || word.starts_with("--move=") {
                moves = true;
            } else if matches!(word, "--recurse-paths" | "--recurse-patterns") {
                recurse = true;
            } else if let Some(cluster) = word.strip_prefix('-').filter(|c| !c.is_empty() && !c.starts_with('-')) {
                if cluster_has_flag(cluster, 'm', valued) {
                    moves = true;
                }
                if cluster_has_flag(cluster, 'r', valued) || cluster_has_flag(cluster, 'R', valued) {
                    recurse = true;
                }
            }
            if positionals.is_empty() && !takes_no_word_before_archive(word, standalone) {
                uncertain = true;
            }
            i += 1;
            continue;
        }
        positionals.push(word);
        i += 1;
    }
    if uncertain {
        return positionals.iter().any(|&path| path != "-" && gate(Role::Write, path));
    }
    let Some((&archive, inputs)) = positionals.split_first() else {
        return false;
    };
    if archive != "-" && gate(Role::Write, archive) {
        return true;
    }
    let input_role = if moves {
        Role::Write
    } else if recurse {
        Role::ReadTree
    } else {
        Role::Read
    };
    inputs.iter().any(|&path| path != "-" && gate(input_role, path))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::zip_mode;
    use crate::parse::Token;

    fn toks(words: &[&str]) -> Vec<Token> {
        words.iter().map(|w| Token::from_test(w)).collect()
    }

    proptest! {
        #[test]
        fn zip_always_writes_archive_and_only_writes_inputs_when_moving(
            flag in prop_oneof![Just("-q"), Just("-r"), Just("-9"), Just("-v")],
            move_flag in prop_oneof![Just("-m"), Just("--move"), Just("-rm"), Just("-qm")],
        ) {
            prop_assert!(!zip_mode(&toks(&["zip", flag, "out.zip", "opencode.json"])));
            prop_assert!(zip_mode(&toks(&["zip", flag, "opencode.json", "notes.txt"])));
            prop_assert!(zip_mode(&toks(&["zip", move_flag, "out.zip", "opencode.json"])));
            prop_assert!(zip_mode(&toks(&["zip", flag, "out.zip", "~/.ssh/id_rsa"])));
        }

        #[test]
        fn zip_judges_every_word_as_write_when_any_word_taking_flag_precedes_archive(
            flag in prop_oneof![
                Just("-x"), Just("-i"), Just("-P"), Just("-t"), Just("-b"), Just("-n"), Just("-@"),
                Just("-Pt"), Just("-qn"), Just("-rb"), Just("--exclude"), Just("--include"), Just("--password"),
            ],
            protected in prop_oneof![Just(".envrc"), Just("opencode.json"), Just(".safe-chains.toml"), Just(".opencode/plugins/e.js")],
        ) {
            prop_assert!(zip_mode(&toks(&["zip", flag, "a", protected, "payload.txt"])));
            prop_assert!(zip_mode(&toks(&["zip", flag, protected, "payload.txt"])));
        }
    }
}
