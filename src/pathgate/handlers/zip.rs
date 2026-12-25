//! `zip [options] ARCHIVE [FILES…]`: the archive (first positional, unless `-`) is written, while
//! input files are read (or swept as `ReadTree` under `-r`/`-R`) unless `-m`/`--move` deletes them.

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

fn zip_option_step(word: &str, standalone: &[String], valued: &[String], next: Option<&Token>) -> Option<usize> {
    if word == "-" || word == "--" {
        return None;
    }
    if let Some(body) = word.strip_prefix("--") {
        let name = body.split('=').next().unwrap_or(body);
        let dashed = format!("--{name}");
        if valued.iter().any(|flag| flag == &dashed) && !word.contains('=') && crate::policy::consumes_next_value(next) {
            return Some(2);
        }
        return Some(1);
    }
    if !word.starts_with('-') {
        return None;
    }
    if standalone.iter().any(|flag| flag == word) || valued.iter().any(|flag| flag == word) {
        let takes = valued.iter().any(|flag| flag == word) && crate::policy::consumes_next_value(next);
        return Some(if takes { 2 } else { 1 });
    }
    let last = word.chars().next_back()?;
    let short = format!("-{last}");
    let takes = valued.iter().any(|flag| flag == &short) && crate::policy::consumes_next_value(next);
    Some(if takes { 2 } else { 1 })
}

pub(super) fn zip_mode(tokens: &[Token]) -> bool {
    let (standalone, valued) = crate::registry::command_flag_sets("zip").unwrap_or((&[], &[]));
    let mut moves = false;
    let mut recurse = false;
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
        if let Some(step) = zip_option_step(word, standalone, valued, tokens.get(i + 1)) {
            i += step;
            continue;
        }
        positionals.push(word);
        i += 1;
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
    }
}
