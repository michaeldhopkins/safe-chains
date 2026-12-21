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
    // The walk starts at the subcommand word itself: `message` is true only for a named
    // subcommand, and a word that is not a flag matches no message flag, so it is one more plain
    // word and answers Unknown, as falling off the end did.
    let mut i = sub_at;
    while i < tokens.len() {
        let word = tokens[i].as_str();
        // After `--` git reads every word as a pathspec, `-m` included: none is a message.
        if word == "--" {
            return Slot::Unknown;
        }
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
        // `--repository=x` and `-Rx` are one word each, so the generic option step below skips them.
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

    /// One letter per word after the command: `D` data, `E` effect, `U` unknown.
    fn row(slot: fn(&[Token], usize) -> Slot, words: &[&str]) -> String {
        let all = tokens(words);
        (1..all.len())
            .map(|index| match slot(&all, index) {
                Slot::Data => 'D',
                Slot::Effect => 'E',
                Slot::Unknown => 'U',
            })
            .collect()
    }

    /// Review of P9744. After `--` git reads every word as a pathspec, `-m` included, so no word
    /// there is a message. The CLI allowed `git commit -- -m "$(cat x)"` while it refused
    /// `git commit -- "$(cat x)"`.
    #[test]
    fn review_p9744_a_message_flag_after_double_dash_is_a_pathspec() {
        assert_eq!(row(git_slot, &["git", "commit", "--", "-m", "x"]), "UUUU");
        assert_eq!(row(git_slot, &["git", "commit", "-m", "x", "--", "-m", "y"]), "UUDUUU");
    }

    #[test]
    fn p9744_git_names_a_message_as_data_and_a_path_as_an_effect() {
        let cases: &[(&[&str], &str)] = &[
            (&["git", "commit", "-m", "msg", "-F", "f"], "UUDUE"),
            (&["git", "commit", "-mmsg", "x"], "UDU"),
            (&["git", "commit", "-am", "msg"], "UUD"),
            (&["git", "log", "-m", "x"], "UUU"),
            (&["git", "commit", "--message=hi"], "UD"),
            (&["git", "commit", "--message", "hi"], "UUD"),
            (&["git", "commit", "--file=p"], "UE"),
            (&["git", "commit", "--file", "p"], "UUE"),
            (&["git", "log", "--message", "hi"], "UUU"),
            (&["git", "commit", "--other", "x"], "UUU"),
            (&["git", "-m", "commit", "x"], "UUU"),
            (&["git", "-C", "dir", "status"], "UEU"),
            (&["git", "-Cdir", "status"], "EU"),
            (&["git", "-c", "k=v", "commit", "-m", "x"], "UUUUD"),
            (&["git", "-ck=v", "commit", "-m", "x"], "UUUD"),
            (&["git", "--git-dir=x", "status"], "EU"),
            (&["git", "--git-dir", "x", "status"], "UEU"),
            (&["git", "--bare", "status"], "UU"),
            (&["git", "--bare", "commit", "-m", "x"], "UUUD"),
            (&["git", "--", "commit", "-m", "x"], "UUUD"),
        ];
        for &(words, expected) in cases {
            assert_eq!(row(git_slot, words), expected, "{words:?}");
        }
        // An index past the last word must not read past it.
        assert_eq!(git_slot(&tokens(&["git", "-x"]), 9), Slot::Unknown);
        assert_eq!(git_slot(&tokens(&["git", "commit", "-x"]), 9), Slot::Unknown);
    }

    #[test]
    fn p9744_git_global_options_name_their_value_kinds() {
        for name in ["config-env", "exec-path", "git-dir", "namespace", "super-prefix", "work-tree"] {
            let apart = git_global(&format!("--{name}")).expect(name);
            assert_eq!((apart.width, apart.glued, apart.value, apart.slot), (2, false, Some(Slot::Effect), Slot::Effect), "{name}");
            let glued = git_global(&format!("--{name}=v")).expect(name);
            assert_eq!((glued.width, glued.glued, glued.value, glued.slot), (1, true, Some(Slot::Effect), Slot::Effect), "{name}");
        }
        for word in ["--bare", "--other=1", "-x", "status", "-"] {
            assert!(git_global(word).is_none(), "{word}");
        }
        let repo = git_global("-C").expect("-C");
        assert_eq!((repo.width, repo.glued, repo.slot), (2, false, Slot::Effect));
        let repo = git_global("-Cdir").expect("-Cdir");
        assert_eq!((repo.width, repo.glued, repo.slot), (1, true, Slot::Effect));
        let config = git_global("-c").expect("-c");
        assert_eq!((config.width, config.glued, config.slot), (2, false, Slot::Unknown));
        let config = git_global("-ck=v").expect("-ck=v");
        assert_eq!((config.width, config.glued, config.slot), (1, true, Slot::Unknown));
    }

    #[test]
    fn p9744_a_message_flag_is_known_only_where_the_command_takes_a_message() {
        let shape = |word: &str, message: bool| message_flag(word, message).map(|flag| (flag.width, flag.glued, flag.slot));
        assert_eq!(shape("--message", true), Some((2, false, Slot::Data)));
        assert_eq!(shape("--message=x", true), Some((1, true, Slot::Data)));
        assert_eq!(shape("--file", true), Some((2, false, Slot::Effect)));
        assert_eq!(shape("--file=x", true), Some((1, true, Slot::Effect)));
        assert_eq!(shape("-m", true), Some((2, false, Slot::Data)));
        assert_eq!(shape("-F", true), Some((2, false, Slot::Effect)));
        assert_eq!(shape("-mx", true), Some((1, true, Slot::Data)));
        assert_eq!(shape("-Fx", true), Some((1, true, Slot::Effect)));
        assert_eq!(shape("-am", true), Some((2, false, Slot::Data)));
        for (word, message) in [
            ("--", true),
            ("--other", true),
            ("--message", false),
            ("--file", false),
            ("-m", false),
            ("-F", false),
            ("-", true),
            ("-a", true),
            ("--m", true),
            ("m", true),
        ] {
            assert_eq!(shape(word, message), None, "{word} {message}");
        }
    }

    #[test]
    fn p9744_jj_names_a_message_as_data_and_a_repository_as_an_effect() {
        let cases: &[(&[&str], &str)] = &[
            (&["jj", "describe", "-m", "msg"], "UUD"),
            (&["jj", "commit", "-mmsg", "x"], "UDU"),
            (&["jj", "log", "-m", "x"], "UUU"),
            (&["jj", "-R", "repo", "log"], "UEU"),
            (&["jj", "-Rrepo", "log"], "EU"),
            (&["jj", "--repository", "r", "log"], "UEU"),
            (&["jj", "--repository=r", "log"], "EU"),
            (&["jj", "--repositoryx", "log"], "UU"),
            (&["jj", "-R-x", "log"], "UU"),
            (&["jj", "-R", "r", "describe", "-m", "x"], "UEUUD"),
            (&["jj", "-Rr", "describe", "-m", "x"], "EUUD"),
            (&["jj", "--repository=r", "describe", "-m", "x"], "EUUD"),
            (&["jj", "--repository", "r", "new", "-m", "x"], "UEUUD"),
            (&["jj", "--", "describe", "-m", "x"], "UUUD"),
            (&["jj", "--color", "always", "describe", "-m", "x"], "UUUUU"),
            (&["jj", "squash", "--message", "x"], "UUD"),
        ];
        for &(words, expected) in cases {
            assert_eq!(row(jj_slot, words), expected, "{words:?}");
        }
        assert_eq!(jj_slot(&tokens(&["jj", "-x"]), 9), Slot::Unknown);
        assert_eq!(jj_subcommand(&tokens(&["jj", "-R", "describe"])), "");
        assert_eq!(jj_subcommand(&tokens(&["jj", "-x"])), "");
        assert_eq!(jj_subcommand(&tokens(&["jj", "--", "new"])), "new");
    }
}
