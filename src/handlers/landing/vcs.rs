//! Slots for git and jj. A commit message is data. A repository path or a message file is an effect.
//! `git branch -m` renames a branch; it is not a message.

use crate::cst::eval::Slot;
use crate::parse::Token;

struct ValueFlag {
    width: usize,
    value: Option<Slot>,
    glued: bool,
    slot: Slot,
}

pub(super) fn git_slot(tokens: &[Token], index: usize) -> Slot {
    let (sub_at, early) = walk_git_globals(tokens, index);
    if let Some(slot) = early {
        return slot;
    }
    let sub = tokens.get(sub_at).map(Token::as_str).unwrap_or("");
    let message = matches!(sub, "cherry-pick" | "commit" | "merge" | "revert" | "tag");
    let mut i = sub_at + 1;
    while i < tokens.len() {
        let word = tokens[i].as_str();
        if let Some(flag) = message_flag(word, message) {
            let at = if flag.glued { i } else { i + 1 };
            if index == at {
                return flag.slot;
            }
            if index == i {
                return Slot::Unknown;
            }
            i += flag.width;
            continue;
        }
        if index == i {
            return Slot::Unknown;
        }
        i += 1;
    }
    Slot::Unknown
}

fn walk_git_globals(tokens: &[Token], index: usize) -> (usize, Option<Slot>) {
    let mut i = 1;
    while i < tokens.len() {
        let word = tokens[i].as_str();
        if word == "--" {
            return (i + 1, None);
        }
        if let Some(flag) = git_global(word) {
            let at = if flag.glued { i } else { i + 1 };
            if index == at && flag.value.is_some() {
                return (i, flag.value);
            }
            if index == i {
                return (i, Some(Slot::Unknown));
            }
            i += flag.width;
            continue;
        }
        if word.starts_with('-') {
            if index == i {
                return (i, Some(Slot::Unknown));
            }
            i += 1;
            continue;
        }
        return (i, None);
    }
    (i, None)
}

fn git_global(word: &str) -> Option<ValueFlag> {
    const PATHS: &[&str] = &["config-env", "exec-path", "git-dir", "namespace", "super-prefix", "work-tree"];
    if let Some(rest) = word.strip_prefix("-C") {
        return Some(short_global(rest, Slot::Effect));
    }
    if let Some(rest) = word.strip_prefix("-c") {
        return Some(short_global(rest, Slot::Unknown));
    }
    let body = word.strip_prefix("--")?;
    let (name, glued) = match body.split_once('=') {
        Some((name, _)) => (name, true),
        None => (body, false),
    };
    if !PATHS.contains(&name) {
        return None;
    }
    Some(ValueFlag { width: if glued { 1 } else { 2 }, value: Some(Slot::Effect), glued, slot: Slot::Effect })
}

fn short_global(rest: &str, slot: Slot) -> ValueFlag {
    if rest.is_empty() {
        ValueFlag { width: 2, value: Some(slot), glued: false, slot }
    } else {
        ValueFlag { width: 1, value: Some(slot), glued: true, slot }
    }
}

fn message_flag(word: &str, message: bool) -> Option<ValueFlag> {
    if word == "--" {
        return None;
    }
    if let Some(body) = word.strip_prefix("--") {
        let (name, glued) = match body.split_once('=') {
            Some((name, _)) => (name, true),
            None => (body, false),
        };
        let slot = match (message, name) {
            (true, "message") => Slot::Data,
            (true, "file") => Slot::Effect,
            _ => return None,
        };
        return Some(ValueFlag { width: if glued { 1 } else { 2 }, value: Some(slot), glued, slot });
    }
    if !message {
        return None;
    }
    let rest = word.strip_prefix('-')?;
    if rest.is_empty() || rest.starts_with('-') {
        return None;
    }
    for (at, byte) in rest.bytes().enumerate() {
        let slot = match byte {
            b'm' => Slot::Data,
            b'F' => Slot::Effect,
            _ => continue,
        };
        let glued = at + 1 < rest.len();
        return Some(ValueFlag { width: if glued { 1 } else { 2 }, value: Some(slot), glued, slot });
    }
    None
}

pub(super) fn jj_slot(tokens: &[Token], index: usize) -> Slot {
    let sub = jj_subcommand(tokens);
    let message = matches!(sub, "commit" | "describe" | "new" | "squash");
    let mut i = 1;
    while i < tokens.len() {
        let word = tokens[i].as_str();
        if let Some(flag) = jj_flag(word, message) {
            let at = if flag.glued { i } else { i + 1 };
            if index == at {
                return flag.slot;
            }
            if index == i {
                return Slot::Unknown;
            }
            i += flag.width;
            continue;
        }
        if index == i {
            return Slot::Unknown;
        }
        i += 1;
    }
    Slot::Unknown
}

fn jj_subcommand(tokens: &[Token]) -> &str {
    let mut i = 1;
    while i < tokens.len() {
        let word = tokens[i].as_str();
        if word == "--" {
            return tokens.get(i + 1).map(Token::as_str).unwrap_or("");
        }
        if word == "-R" || word == "--repository" {
            i += 2;
            continue;
        }
        if word.starts_with("--repository=") || (word.starts_with("-R") && word.len() > 2) {
            i += 1;
            continue;
        }
        if word.starts_with('-') {
            i += 1;
            continue;
        }
        return word;
    }
    ""
}

fn jj_flag(word: &str, message: bool) -> Option<ValueFlag> {
    if word == "-R" {
        return Some(ValueFlag { width: 2, value: Some(Slot::Effect), glued: false, slot: Slot::Effect });
    }
    if word.starts_with("-R") && word.len() > 2 && !word[2..].starts_with('-') {
        return Some(ValueFlag { width: 1, value: Some(Slot::Effect), glued: true, slot: Slot::Effect });
    }
    if let Some(flag) = message_flag(word, message) {
        return Some(flag);
    }
    if let Some(body) = word.strip_prefix("--repository") {
        let glued = body.starts_with('=');
        if body.is_empty() || glued {
            return Some(ValueFlag { width: if glued { 1 } else { 2 }, value: Some(Slot::Effect), glued, slot: Slot::Effect });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::Token;

    fn tokens(words: &[&str]) -> Vec<Token> {
        words.iter().copied().map(|word| Token::from_raw(word.to_string())).collect()
    }

    #[test]
    fn p9744_a_message_is_data_and_a_path_is_an_effect() {
        let git = tokens(&["git", "commit", "-m", "msg", "-F", "file"]);
        assert_eq!(git_slot(&git, 3), Slot::Data);
        assert_eq!(git_slot(&git, 5), Slot::Effect);
        let jj = tokens(&["jj", "describe", "-m", "msg"]);
        assert_eq!(jj_slot(&jj, 3), Slot::Data);
        let repo = tokens(&["jj", "-R", "./repo", "log"]);
        assert_eq!(jj_slot(&repo, 2), Slot::Effect);
    }
}
