//! Where an untagged substitution may land, for every handler.
//!
//! [`substitution_refused`] offers each word to [`crate::cst::eval::substituted_word_may_land`].
//! Handlers that know a word is plain data say so. A word left unnamed is unknown and refuses.
//! The command name is always an effect: it is the program that runs.

use crate::cst::eval::{Slot, substituted_word_may_land};
use crate::parse::Token;

mod text;
mod vcs;

pub(crate) fn substitution_refused(tokens: &[Token]) -> bool {
    // A split probe keeps the substitution and inserts [`FLAG_PROBE`] beside it. That flag is not a
    // word the user wrote, and it must not shove the substitution into a slot the real operator
    // had already named (`[ $(wc) -lt 10 ]`). The handler still sees the flag.
    if tokens.iter().any(|token| crate::cst::opaque::is_flag_probe(token.as_str())) {
        let without: Vec<Token> = tokens.iter().filter(|token| !crate::cst::opaque::is_flag_probe(token.as_str())).cloned().collect();
        return refused(&without);
    }
    refused(tokens)
}

fn refused(tokens: &[Token]) -> bool {
    tokens
        .iter()
        .enumerate()
        .any(|(index, token)| !substituted_word_may_land(token.as_str(), word_slot(tokens, index)))
}

fn word_slot(tokens: &[Token], index: usize) -> Slot {
    if index == 0 {
        return Slot::Effect;
    }
    let Some(name) = tokens.first().map(|token| crate::registry::canonical_name(token.command_name())) else {
        return Slot::Unknown;
    };
    match name {
        "echo" | "printf" => Slot::Data,
        "test" | "[" => test_slot(tokens, index),
        "grep" | "egrep" | "fgrep" | "rgrep" => text::grep_slot(tokens, index),
        "awk" => text::awk_slot(tokens, index),
        "sed" => text::sed_slot(tokens, index),
        "git" => vcs::git_slot(tokens, index),
        "jj" => vcs::jj_slot(tokens, index),
        "find" => find_slot(tokens, index),
        "bash" | "sh" | "zsh" | "dash" | "ksh" => shell_slot(tokens, index),
        "ruby" => super::interpreter::ruby_word_slot(tokens, index),
        "python" | "python3" | "node" => program_slot(tokens, index),
        "export" | "declare" | "typeset" | "local" | "readonly" => assignment_slot(tokens, index),
        "launchctl" => launchctl_slot(tokens, index),
        _ => Slot::Unknown,
    }
}

fn test_slot(tokens: &[Token], index: usize) -> Slot {
    const FILE_UNARY: &[&str] =
        &["-b", "-c", "-d", "-e", "-f", "-g", "-G", "-h", "-L", "-k", "-O", "-p", "-r", "-s", "-S", "-u", "-w", "-x"];
    const STR_UNARY: &[&str] = &["-n", "-t", "-z"];
    const FILE_BIN: &[&str] = &["-ef", "-nt", "-ot"];
    const DATA_BIN: &[&str] = &["!=", "-eq", "-ge", "-gt", "-le", "-lt", "-ne", "=", "=="];
    let end = match (tokens.first().map(Token::as_str), tokens.last().map(Token::as_str)) {
        (Some("["), Some("]")) => tokens.len() - 1,
        _ => tokens.len(),
    };
    let mut i = 1;
    while i < end {
        let word = tokens[i].as_str();
        if matches!(word, "!" | "(" | ")" | "-a" | "-o") {
            i += 1;
            continue;
        }
        if FILE_UNARY.contains(&word) && i + 1 < end {
            if index == i + 1 {
                return Slot::Effect;
            }
            i += 2;
            continue;
        }
        if STR_UNARY.contains(&word) && i + 1 < end {
            if index == i + 1 {
                return Slot::Data;
            }
            i += 2;
            continue;
        }
        if i + 2 < end {
            let op = tokens[i + 1].as_str();
            if FILE_BIN.contains(&op) || DATA_BIN.contains(&op) {
                if index == i || index == i + 2 {
                    return if FILE_BIN.contains(&op) { Slot::Effect } else { Slot::Data };
                }
                i += 3;
                continue;
            }
        }
        if index == i {
            let later = end.saturating_sub(i);
            if later == 1 {
                return Slot::Data;
            }
            return Slot::Unknown;
        }
        i += 1;
    }
    Slot::Unknown
}

fn find_slot(tokens: &[Token], index: usize) -> Slot {
    const DATA: &[&str] = &["-iname", "-ipath", "-iregex", "-iwholename", "-name", "-path", "-regex", "-wholename"];
    const EXEC: &[&str] = &["-exec", "-execdir", "-ok", "-okdir"];
    let mut i = 1;
    while i < tokens.len() {
        let word = tokens[i].as_str();
        if DATA.contains(&word) {
            if index == i + 1 {
                return Slot::Data;
            }
            i += 2;
            continue;
        }
        if EXEC.contains(&word) {
            i += 1;
            while i < tokens.len() && !matches!(tokens[i].as_str(), "+" | ";") {
                if index == i {
                    return Slot::Effect;
                }
                i += 1;
            }
            i += 1;
            continue;
        }
        if word.starts_with('-') {
            if index == i {
                return Slot::Unknown;
            }
            i += 1;
            continue;
        }
        if index == i {
            return Slot::Effect;
        }
        i += 1;
    }
    Slot::Unknown
}

fn shell_slot(tokens: &[Token], index: usize) -> Slot {
    let mut i = 1;
    while i < tokens.len() {
        let word = tokens[i].as_str();
        if word == "--" || word == "-" {
            i += 1;
            break;
        }
        if word.starts_with("--") {
            if index == i {
                return Slot::Unknown;
            }
            i += 1;
            continue;
        }
        if word.len() > 1 && (word.starts_with('-') || word.starts_with('+')) {
            let letters = &word.as_bytes()[1..];
            let option_name = word.starts_with('-') && letters.last() == Some(&b'o');
            if option_name && index == i + 1 {
                return Slot::Data;
            }
            if index == i {
                return Slot::Unknown;
            }
            i += 1 + usize::from(option_name);
            continue;
        }
        break;
    }
    if index == i {
        Slot::Effect
    } else if index > i {
        Slot::Data
    } else {
        Slot::Unknown
    }
}

struct ProgramFlag {
    width: usize,
    glued: bool,
    slot: Slot,
}

fn program_slot(tokens: &[Token], index: usize) -> Slot {
    let mut i = 1;
    while i < tokens.len() {
        let word = tokens[i].as_str();
        if word == "--" {
            i += 1;
            break;
        }
        if let Some(flag) = program_flag(word) {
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
        if word.starts_with('-') {
            if index == i {
                return Slot::Unknown;
            }
            i += 1;
            continue;
        }
        break;
    }
    if index == i {
        Slot::Effect
    } else if index > i {
        Slot::Data
    } else {
        Slot::Unknown
    }
}

fn program_flag(word: &str) -> Option<ProgramFlag> {
    if let Some(body) = word.strip_prefix("--") {
        let (name, glued) = match body.split_once('=') {
            Some((name, _)) => (name, true),
            None => (body, false),
        };
        let slot = match name {
            "eval" | "print" | "require" => Slot::Effect,
            _ => return None,
        };
        return Some(ProgramFlag { width: if glued { 1 } else { 2 }, glued, slot });
    }
    let rest = word.strip_prefix('-')?;
    if rest.is_empty() || rest.starts_with('-') {
        return None;
    }
    for (at, byte) in rest.bytes().enumerate() {
        if !matches!(byte, b'c' | b'e' | b'm' | b'p' | b'r') {
            continue;
        }
        let glued = at + 1 < rest.len();
        return Some(ProgramFlag { width: if glued { 1 } else { 2 }, glued, slot: Slot::Effect });
    }
    None
}

fn assignment_slot(tokens: &[Token], index: usize) -> Slot {
    let word = tokens[index].as_str();
    if word.starts_with('-') {
        return Slot::Unknown;
    }
    let Some((name, _)) = word.split_once('=') else {
        return Slot::Unknown;
    };
    if name.is_empty() || crate::cst::eval::argument_hides_a_substitution(name) || !ident(name) {
        return Slot::Unknown;
    }
    Slot::Data
}

fn ident(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c == '_' || c.is_ascii_alphabetic() => {}
        _ => return false,
    }
    chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

fn launchctl_slot(tokens: &[Token], index: usize) -> Slot {
    let mut i = 1;
    while i < tokens.len() && tokens[i].as_str().starts_with('-') {
        i += 1;
    }
    if tokens.get(i).is_some_and(|token| token.as_str() == "print-disabled") && index == i + 1 { Slot::Data } else { Slot::Unknown }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(words: &[&str]) -> Vec<Token> {
        words.iter().copied().map(|word| Token::from_raw(word.to_string())).collect()
    }

    #[test]
    fn p9744_a_split_probe_keeps_a_binary_test_operand_as_data() {
        let sentinel = crate::cst::eval::UNPINNABLE;
        let probe = crate::cst::opaque::FLAG_PROBE;
        let split = tokens(&["[", sentinel, probe, "-lt", "10", "]"]);
        assert!(!substitution_refused(&split));
        let written = tokens(&["[", sentinel, "-lt", "10", "]"]);
        assert!(!substitution_refused(&written));
        let file = tokens(&["[", "-f", sentinel, "]"]);
        assert!(substitution_refused(&file));
    }
}
