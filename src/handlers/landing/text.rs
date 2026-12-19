//! Slots for the text tools whose words are a program, a pattern, or a file.

use crate::cst::eval::Slot;
use crate::parse::Token;

pub(super) fn grep_slot(tokens: &[Token], index: usize) -> Slot {
    let mut i = 1;
    let mut patterned = false;
    let mut seen_pattern = false;
    while i < tokens.len() {
        let word = tokens[i].as_str();
        if word == "--" {
            i += 1;
            while i < tokens.len() {
                if index == i {
                    return if patterned || seen_pattern { Slot::Effect } else { Slot::Data };
                }
                if !patterned {
                    seen_pattern = true;
                }
                i += 1;
            }
            break;
        }
        if let Some(flag) = grep_flag(word) {
            if flag.patterns {
                patterned = true;
            }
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
        if word.starts_with('-') && !patterned && !seen_pattern {
            if index == i {
                return Slot::Unknown;
            }
            i += 1;
            continue;
        }
        if index == i {
            return if patterned || seen_pattern { Slot::Effect } else { Slot::Data };
        }
        seen_pattern = true;
        i += 1;
    }
    Slot::Unknown
}

struct GrepFlag {
    width: usize,
    slot: Slot,
    glued: bool,
    patterns: bool,
}

fn grep_flag(word: &str) -> Option<GrepFlag> {
    if let Some(body) = word.strip_prefix("--") {
        let (name, glued) = match body.split_once('=') {
            Some((name, _)) => (name, true),
            None => (body, false),
        };
        let (slot, patterns) = match name {
            "regexp" => (Slot::Data, true),
            "file" | "exclude-from" => (Slot::Effect, true),
            "after-context" | "before-context" | "context" | "max-count" | "include" | "exclude" | "exclude-dir" | "label"
            | "group-separator" | "binary-files" | "devices" | "directories" | "color" | "colour" => (Slot::Data, false),
            _ => return None,
        };
        return Some(GrepFlag { width: if glued { 1 } else { 2 }, slot, glued, patterns });
    }
    let rest = word.strip_prefix('-')?;
    if rest.is_empty() || rest.starts_with('-') {
        return None;
    }
    for (at, byte) in rest.bytes().enumerate() {
        let (slot, patterns) = match byte {
            b'e' => (Slot::Data, true),
            b'f' => (Slot::Effect, true),
            b'A' | b'B' | b'C' | b'm' => (Slot::Data, false),
            _ => continue,
        };
        let glued = at + 1 < rest.len();
        return Some(GrepFlag { width: if glued { 1 } else { 2 }, slot, glued, patterns });
    }
    None
}

pub(super) fn awk_slot(tokens: &[Token], index: usize) -> Slot {
    let mut i = 1;
    let mut options = true;
    while i < tokens.len() {
        let word = tokens[i].as_str();
        if options && word == "--" {
            options = false;
            i += 1;
            continue;
        }
        if options && matches!(word, "-v" | "-F" | "--assign" | "--field-separator") {
            if index == i + 1 {
                return Slot::Data;
            }
            i += 2;
            continue;
        }
        if options && awk_glued(word) {
            if index == i {
                return Slot::Data;
            }
            i += 1;
            continue;
        }
        if options && word.starts_with('-') && word != "-" {
            if index == i {
                return Slot::Unknown;
            }
            i += 1;
            continue;
        }
        if index == i {
            return Slot::Effect;
        }
        options = false;
        i += 1;
    }
    Slot::Unknown
}

fn awk_glued(word: &str) -> bool {
    (word.starts_with("-v") && word != "-v")
        || (word.starts_with("-F") && word != "-F")
        || word.starts_with("--assign=")
        || word.starts_with("--field-separator=")
}

pub(super) fn sed_slot(tokens: &[Token], index: usize) -> Slot {
    let mut i = 1;
    while i < tokens.len() {
        let word = tokens[i].as_str();
        if let Some(flag) = sed_flag(word) {
            if let Some(slot) = flag.value {
                let at = if flag.glued { i } else { i + 1 };
                if index == at {
                    return slot;
                }
            }
            if index == i {
                return Slot::Unknown;
            }
            i += flag.width;
            continue;
        }
        if word.starts_with('-') && word != "-" {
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

struct SedFlag {
    width: usize,
    value: Option<Slot>,
    glued: bool,
}

fn sed_flag(word: &str) -> Option<SedFlag> {
    if let Some(body) = word.strip_prefix("--") {
        let (name, glued) = match body.split_once('=') {
            Some((name, _)) => (name, true),
            None => (body, false),
        };
        let value = match name {
            "expression" | "file" => Some(Slot::Effect),
            "line-length" => Some(Slot::Data),
            _ => None,
        };
        let width = if value.is_some() && !glued { 2 } else { 1 };
        return Some(SedFlag { width, value, glued });
    }
    let rest = word.strip_prefix('-')?;
    if rest.is_empty() {
        return None;
    }
    for (at, byte) in rest.bytes().enumerate() {
        if byte == b'i' {
            return Some(SedFlag { width: 1, value: None, glued: false });
        }
        if matches!(byte, b'e' | b'f' | b'l') {
            let glued = at + 1 < rest.len();
            let value = Some(if byte == b'l' { Slot::Data } else { Slot::Effect });
            return Some(SedFlag { width: if glued { 1 } else { 2 }, value, glued });
        }
    }
    Some(SedFlag { width: 1, value: None, glued: false })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::Token;

    fn tokens(words: &[&str]) -> Vec<Token> {
        words.iter().copied().map(|word| Token::from_raw(word.to_string())).collect()
    }

    #[test]
    fn p9744_a_pattern_or_a_number_is_data_and_a_program_or_a_file_is_an_effect() {
        let grep = tokens(&["grep", "pat", "file"]);
        assert_eq!(grep_slot(&grep, 1), Slot::Data);
        assert_eq!(grep_slot(&grep, 2), Slot::Effect);
        let awk = tokens(&["awk", "-v", "n=1", "{print n}", "file"]);
        assert_eq!(awk_slot(&awk, 2), Slot::Data);
        assert_eq!(awk_slot(&awk, 3), Slot::Effect);
        assert_eq!(awk_slot(&awk, 4), Slot::Effect);
        let sed = tokens(&["sed", "-l", "80", "s/a/b/", "file"]);
        assert_eq!(sed_slot(&sed, 2), Slot::Data);
        assert_eq!(sed_slot(&sed, 3), Slot::Effect);
        assert_eq!(sed_slot(&sed, 4), Slot::Effect);
    }
}
