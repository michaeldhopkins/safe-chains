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
    // A `--` word was answered above, and a bare `-` has no letters to scan.
    let rest = word.strip_prefix('-')?;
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
        // `sed_flag` answers for every word that starts with `-` except `-` itself, so a word
        // reaching here is a program or a file.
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

    #[test]
    fn p9744_grep_names_the_pattern_as_data_and_every_later_word_as_a_file() {
        let cases: &[(&[&str], &str)] = &[
            (&["grep", "--", "pat", "file"], "UDE"),
            (&["grep", "-e", "p", "--", "f"], "UDUE"),
            (&["grep", "a", "--", "b"], "DUE"),
            (&["grep", "-e", "pat", "file"], "UDE"),
            (&["grep", "-i", "pat", "file"], "UDE"),
            (&["grep", "pat", "-i", "file"], "DEE"),
            (&["grep", "-e", "-x", "f"], "UDE"),
            (&["grep", "-epat", "f"], "DE"),
            (&["grep", "-ie", "pat", "f"], "UDE"),
            (&["grep", "-f", "pats", "x"], "UEE"),
            (&["grep", "--file=p", "x"], "EE"),
            (&["grep", "--file", "p", "x"], "UEE"),
            (&["grep", "--exclude-from=p", "x"], "EE"),
            (&["grep", "--regexp=p", "f"], "DE"),
            (&["grep", "--regexp", "p", "f"], "UDE"),
            (&["grep", "-A", "3", "pat", "f"], "UDDE"),
            (&["grep", "-A3", "pat"], "DD"),
            (&["grep", "--context=3", "p", "f"], "DDE"),
        ];
        for &(words, expected) in cases {
            assert_eq!(row(grep_slot, words), expected, "{words:?}");
        }
    }

    #[test]
    fn p9744_awk_steps_past_a_glued_option_to_the_next_option() {
        // The `-v` after a glued `-F:` is still an option: it is skipped, and its value is data.
        assert_eq!(row(awk_slot, &["awk", "-F:", "-v", "x=1", "{print}"]), "DUDE");
    }

    #[test]
    fn p9744_awk_takes_assignments_as_data_and_the_program_and_files_as_effects() {
        let cases: &[(&[&str], &str)] = &[
            (&["awk", "-v", "n=1", "p", "f"], "UDEE"),
            (&["awk", "-F", "-v", "prog"], "UDE"),
            (&["awk", "-vn=1", "p"], "DE"),
            (&["awk", "-F:", "p"], "DE"),
            (&["awk", "--assign=x=1", "p"], "DE"),
            (&["awk", "--field-separator=:", "p"], "DE"),
            (&["awk", "--assign", "x=1", "p"], "UDE"),
            (&["awk", "-x", "p"], "UE"),
            (&["awk", "-x", "-y", "p"], "UUE"),
            (&["awk", "-", "p"], "EE"),
            (&["awk", "--", "-x"], "UE"),
            (&["awk", "p", "-v", "x"], "EEE"),
        ];
        for &(words, expected) in cases {
            assert_eq!(row(awk_slot, words), expected, "{words:?}");
        }
    }

    #[test]
    fn p9744_a_glued_awk_option_carries_its_value_in_the_word() {
        for glued in ["-vn=1", "-v1", "-F:", "-Fx", "--assign=x=1", "--field-separator=,"] {
            assert!(awk_glued(glued), "{glued}");
        }
        for apart in ["-v", "-F", "--assign", "--field-separator", "-x", "p", "-"] {
            assert!(!awk_glued(apart), "{apart}");
        }
    }

    #[test]
    fn p9744_sed_names_its_program_and_files_as_effects() {
        assert_eq!(row(sed_slot, &["sed", "-n"]), "U");
        let cases: &[(&[&str], &str)] = &[
            (&["sed", "-n", "s/a/b/", "f"], "UEE"),
            (&["sed", "-", "p"], "EE"),
            (&["sed", "--posix", "p"], "UE"),
            (&["sed", "--posix", "p", "f"], "UEE"),
            (&["sed", "-e", "p", "f"], "UEE"),
            (&["sed", "-ep", "f"], "EE"),
            (&["sed", "--expression", "p", "f"], "UEE"),
            (&["sed", "--expression=p", "f"], "EE"),
            (&["sed", "--file", "s", "f"], "UEE"),
            (&["sed", "--file=s", "f"], "EE"),
            (&["sed", "--line-length", "5", "p"], "UDE"),
            (&["sed", "--line-length=5", "p"], "DE"),
            (&["sed", "-l", "80", "p"], "UDE"),
            (&["sed", "-l80", "p"], "DE"),
            (&["sed", "-f", "s", "x"], "UEE"),
            (&["sed", "-n", "-e", "p"], "UUE"),
            (&["sed", "-ni", "p"], "UE"),
            (&["sed", "-ne", "p", "f"], "UEE"),
        ];
        for &(words, expected) in cases {
            assert_eq!(row(sed_slot, words), expected, "{words:?}");
        }
        assert_eq!(sed_slot(&tokens(&["sed", "-n"]), 9), Slot::Unknown);
    }
}
