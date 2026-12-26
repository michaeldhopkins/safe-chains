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
            let cmd_start = i + 1;
            let rest: Vec<&str> = tokens[cmd_start..].iter().map(Token::as_str).collect();
            match crate::handlers::coreutils::find::exec_terminator(&rest) {
                crate::handlers::coreutils::find::ExecEnd::Certain(rel_end) => {
                    let cmd_end = cmd_start + rel_end;
                    if index >= cmd_start && index < cmd_end {
                        return Slot::Effect;
                    }
                    i = cmd_end + 1;
                }
                crate::handlers::coreutils::find::ExecEnd::Ambiguous { cont, .. } => {
                    let cmd_end = cont.map_or(tokens.len(), |c| cmd_start + c);
                    if index >= cmd_start && index < cmd_end {
                        return Slot::Effect;
                    }
                    break;
                }
                crate::handlers::coreutils::find::ExecEnd::Unterminated => {
                    if index >= cmd_start {
                        return Slot::Effect;
                    }
                    break;
                }
            }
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
    script_slot(index, i)
}

/// The word at `at` is the script, the words after it are its arguments, and the words before it
/// are options. `cmp` keeps the three cases exact: no comparison operator to swap for `>=`.
pub(super) fn script_slot(index: usize, at: usize) -> Slot {
    match index.cmp(&at) {
        std::cmp::Ordering::Equal => Slot::Effect,
        std::cmp::Ordering::Greater => Slot::Data,
        std::cmp::Ordering::Less => Slot::Unknown,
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
    script_slot(index, i)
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
    // A `--` word was answered above, and a bare `-` has no letters to scan.
    let rest = word.strip_prefix('-')?;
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
    fn p9744_a_removed_split_probe_leaves_the_substitution_in_its_word_slot() {
        let sentinel = crate::cst::eval::UNPINNABLE;
        let probe = crate::cst::opaque::FLAG_PROBE;
        // Without the probe `cat $(x)` is an unnamed word and refuses. With the probe kept in the
        // list instead of removed, the probe alone would be judged and nothing would refuse.
        assert!(substitution_refused(&tokens(&["cat", sentinel, probe])));
        assert!(!substitution_refused(&tokens(&["echo", sentinel, probe])));
    }

    #[test]
    fn p9744_each_command_family_names_its_own_slots() {
        let cases: &[(&[&str], &str)] = &[
            (&["echo", "a", "b"], "DD"),
            (&["awk", "-v", "n=1", "p"], "UDE"),
            (&["python", "a.py", "arg"], "ED"),
            (&["python3", "a.py", "arg"], "ED"),
            (&["node", "a.js", "arg"], "ED"),
            (&["bash", "-x", "s", "a"], "UED"),
            (&["unknown", "a"], "U"),
            (&["export", "A=1"], "D"),
        ];
        for &(words, expected) in cases {
            assert_eq!(row(word_slot, words), expected, "{words:?}");
        }
        assert_eq!(word_slot(&tokens(&["unknown", "a"]), 0), Slot::Effect);
    }

    #[test]
    fn p9744_test_operands_are_data_or_files_by_their_operator() {
        let cases: &[(&[&str], &str)] = &[
            (&["[", "$", "]"], "DU"),
            (&["[", "-f", "]"], "DU"),
            (&["[", "-n", "]"], "DU"),
            (&["[", "-f", "a", "]"], "UEU"),
            (&["[", "-n", "a", "]"], "UDU"),
            (&["[", "-n", "a", "b", "]"], "UDDU"),
            (&["[", "-n", "-f", "x", "]"], "UDDU"),
            (&["[", "-f", "-n", "x", "]"], "UEDU"),
            (&["[", "-n", "a", "-a", "-f", "b", "]"], "UDUUEU"),
            (&["[", "-n", "x", "-a", "a", "-eq", "b", "]"], "UDUDUDU"),
            (&["[", "a", "-eq", "b", "]"], "DUDU"),
            (&["[", "a", "-nt", "b", "]"], "EUEU"),
            (&["[", "!", "a", "]"], "UDU"),
            (&["test", "-f", "a"], "UE"),
            (&["test", "a"], "D"),
            (&["test", "a", "b"], "UD"),
        ];
        for &(words, expected) in cases {
            assert_eq!(row(test_slot, words), expected, "{words:?}");
        }
    }

    #[test]
    fn p9744_find_names_a_pattern_as_data_and_the_exec_command_as_an_effect() {
        let cases: &[(&[&str], &str)] = &[
            (&["find", ".", "-name", "x", "-exec", "echo", "{}", ";", "-print"], "EUDUEEUU"),
            (&["find", "-name", "-exec", "x", ";"], "UDEE"),
            (&["find", "-exec", "echo"], "UE"),
            (&["find", "-exec", "a", "+", "b"], "UEEE"),
            (&["find", "-exec", "a", "{}", "+", "b"], "UEEUE"),
            (&["find", "-exec", "a", "+", "-name", "x", ";"], "UEEEEU"),
        ];
        for &(words, expected) in cases {
            assert_eq!(row(find_slot, words), expected, "{words:?}");
        }
    }

    #[test]
    fn p9744_a_shell_script_is_an_effect_and_its_arguments_are_data() {
        let cases: &[(&[&str], &str)] = &[
            (&["bash", "-x", "s", "a"], "UED"),
            (&["bash", "-x"], "U"),
            (&["bash", "--", "s", "a"], "UED"),
            (&["bash", "-", "s"], "UE"),
            (&["bash", "--norc", "s"], "UE"),
            (&["bash", "+", "x"], "ED"),
            (&["bash", "+x", "s"], "UE"),
            (&["bash", "+o", "x"], "UE"),
            (&["bash", "-o", "noglob", "s"], "UDE"),
            (&["bash", "-xo", "opt", "s"], "UDE"),
        ];
        for &(words, expected) in cases {
            assert_eq!(row(shell_slot, words), expected, "{words:?}");
        }
    }

    #[test]
    fn p9744_an_interpreter_program_flag_is_an_effect_and_a_script_is_an_effect() {
        let cases: &[(&[&str], &str)] = &[
            (&["python3", "-c", "code", "arg"], "UEE"),
            (&["python3", "-x"], "U"),
            (&["python3", "--", "s", "a"], "UED"),
            (&["python3", "-x", "s", "a"], "UED"),
            (&["node", "-pe", "x", "y"], "EED"),
            (&["node", "-e", "x"], "UE"),
            (&["node", "-ex", "y"], "EE"),
            (&["node", "-xe", "y"], "UE"),
            (&["node", "--eval", "x"], "UE"),
            (&["node", "--eval=x", "y"], "EE"),
            (&["node", "--print=x", "y"], "EE"),
            (&["node", "--require=x", "y"], "EE"),
            (&["node", "--foo", "x"], "UE"),
            (&["node", "-", "x"], "UE"),
        ];
        for &(words, expected) in cases {
            assert_eq!(row(program_slot, words), expected, "{words:?}");
        }
    }

    #[test]
    fn p9744_a_word_index_past_the_options_is_the_script_slot() {
        // The loops step off the end of a line of only options; an index there is the missing
        // script, and a loop bound one too wide would read past the last word.
        assert_eq!(shell_slot(&tokens(&["bash", "-x"]), 2), Slot::Effect);
        assert_eq!(program_slot(&tokens(&["python3", "-x"]), 2), Slot::Effect);
        assert_eq!(shell_slot(&tokens(&["bash", "-x"]), 3), Slot::Data);
        assert_eq!(program_slot(&tokens(&["python3", "-x"]), 3), Slot::Data);
        // A loop bound one too wide reads tokens[len] and panics before it answers.
        assert_eq!(find_slot(&tokens(&["find", "-x"]), 9), Slot::Unknown);
        assert_eq!(test_slot(&tokens(&["test", "-x"]), 9), Slot::Unknown);
        // An operator with no right-hand operand is not a binary test: its left word is not data.
        assert_eq!(test_slot(&tokens(&["test", "a", "="]), 1), Slot::Unknown);
        // A test operator's operand is skipped whole: a unary or binary operator name that follows
        // as an operand is a word, not an operator, and the lone last word is data.
        assert_eq!(test_slot(&tokens(&["test", "-e", "-e", "x"]), 3), Slot::Data);
        assert_eq!(test_slot(&tokens(&["test", "a", "=", "-e", "f"]), 4), Slot::Data);
        assert_eq!(test_slot(&tokens(&["[", "a", "=", "]"]), 1), Slot::Unknown);
        assert_eq!(launchctl_slot(&tokens(&["launchctl", "-v"]), 9), Slot::Unknown);
        assert_eq!(super::text::sed_slot(&tokens(&["sed", "-n"]), 9), Slot::Unknown);
        assert_eq!(super::text::awk_slot(&tokens(&["awk", "-x"]), 9), Slot::Unknown);
        assert_eq!(super::text::grep_slot(&tokens(&["grep", "-i"]), 9), Slot::Unknown);
    }

    #[test]
    fn p9744_only_a_well_formed_assignment_name_makes_data() {
        let hidden = format!("{}=1", crate::cst::eval::UNPINNABLE);
        let value_hidden = format!("A={}", crate::cst::eval::UNPINNABLE);
        let cases: &[(&str, Slot)] = &[
            ("A=1", Slot::Data),
            ("_a_1=x", Slot::Data),
            ("-p", Slot::Unknown),
            ("A", Slot::Unknown),
            ("=x", Slot::Unknown),
            ("1a=x", Slot::Unknown),
            ("a-b=x", Slot::Unknown),
            (hidden.as_str(), Slot::Unknown),
            (value_hidden.as_str(), Slot::Data),
        ];
        for &(word, expected) in cases {
            assert_eq!(assignment_slot(&tokens(&["export", word]), 1), expected, "{word}");
        }
        for name in ["A", "_", "_a", "a_b", "a1", "Z9_"] {
            assert!(ident(name), "{name}");
        }
        for name in ["", "1a", "a-b", "a b", "-"] {
            assert!(!ident(name), "{name}");
        }
    }

    #[test]
    fn p9744_launchctl_print_disabled_takes_a_data_domain_after_its_options() {
        let cases: &[(&[&str], &str)] = &[
            (&["launchctl", "print-disabled", "gui/501"], "UD"),
            (&["launchctl", "-v", "print-disabled", "x"], "UUD"),
            (&["launchctl", "print", "x"], "UU"),
        ];
        for &(words, expected) in cases {
            assert_eq!(row(launchctl_slot, words), expected, "{words:?}");
        }
    }
}
