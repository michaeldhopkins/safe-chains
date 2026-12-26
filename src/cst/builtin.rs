use super::Word;
use crate::parse::Token;
use crate::verdict::{SafetyLevel, Verdict};

const STATELESS_BUILTINS: &[&str] = &["echo", "printf", "test", "[", "pwd", "true", "false"];

const SHELL_BUILTINS: &[&str] = &[
    ":", ".", "-", "[", "alias", "autoload", "bg", "bind", "bindkey", "break", "builtin", "bye", "caller", "cd", "chdir", "command",
    "compadd", "comparguments", "compcall", "compctl", "compdescribe", "compfiles", "compgen", "compgroups", "complete", "compopt",
    "compquote", "compset", "comptags", "comptry", "compvalues", "continue", "declare", "dirs", "disable", "disown", "echo", "echotc",
    "echoti", "emulate", "enable", "eval", "exec", "exit", "export", "false", "fc", "fg", "float", "functions", "getln", "getopts", "hash",
    "help", "history", "integer", "jobs", "kill", "let", "limit", "local", "log", "logout", "mapfile", "nocorrect", "noglob", "popd",
    "print", "printf", "private", "pushd", "pushln", "pwd", "r", "read", "readarray", "readonly", "rehash", "return", "sched", "set",
    "setopt", "shift", "shopt", "source", "suspend", "test", "times", "trap", "true", "ttyctl", "type", "typeset", "ulimit", "umask",
    "unalias", "unfunction", "unhash", "unlimit", "unset", "unsetopt", "vared", "wait", "whence", "where", "which", "zcompile", "zformat",
    "zle", "zmodload", "zparseopts", "zregexparse", "zstyle",
];

const SHELL_KEYWORDS: &[&str] = &[
    "!", "[[", "]]", "{", "}", "case", "coproc", "do", "done", "elif", "else", "end", "esac", "fi", "for", "foreach", "function", "if",
    "in", "repeat", "select", "then", "time", "until", "while",
];

pub(crate) fn allowed_behind_command(target: &str) -> bool {
    if target.is_empty() || target.contains('=') || SHELL_KEYWORDS.contains(&target) {
        return false;
    }
    if target.contains('/') || STATELESS_BUILTINS.contains(&target) {
        return true;
    }
    !SHELL_BUILTINS.contains(&target)
}

pub(crate) fn command_builtin_verdict(tokens: &[Token]) -> Verdict {
    let mut i = 1;
    let mut lookup = false;
    let mut help = false;
    while i < tokens.len() {
        let tok = tokens[i].as_str();
        if tok == "--" {
            i += 1;
            break;
        }
        if matches!(tok, "--help" | "--version" | "-h") {
            help = true;
            i += 1;
            continue;
        }
        if tok.len() > 1 && tok.starts_with('-') && !tok.starts_with("--") {
            if tok[1..].bytes().all(|b| matches!(b, b'p' | b'v' | b'V')) {
                lookup |= tok[1..].contains(['v', 'V']);
                i += 1;
                continue;
            }
            return Verdict::Denied;
        }
        if tok.starts_with("--") {
            return Verdict::Denied;
        }
        break;
    }
    if lookup {
        return Verdict::Allowed(SafetyLevel::Inert);
    }
    if i >= tokens.len() {
        return if help { Verdict::Allowed(SafetyLevel::Inert) } else { Verdict::Denied };
    }
    if help || !allowed_behind_command(tokens[i].as_str()) {
        return Verdict::Denied;
    }
    let inner = shell_words::join(tokens[i..].iter().map(Token::as_str));
    crate::argv_verdict(&inner)
}

fn has_unquoted_brace(word: &Word) -> bool {
    word.expand().as_slice() != [word.eval().as_str()]
}

pub(crate) fn has_braced_command_prefix(words: &[Word]) -> bool {
    let mut i = 0;
    while i < words.len() {
        if has_unquoted_brace(&words[i]) {
            return true;
        }
        let name = Token::from_raw(words[i].eval()).command_name().to_string();
        match name.as_str() {
            "command" | "time" | "noglob" | "nocorrect" | "exec" => {
                i += 1;
                while i < words.len() {
                    if has_unquoted_brace(&words[i]) {
                        return true;
                    }
                    let text = words[i].eval();
                    if text == "--" {
                        i += 1;
                        break;
                    }
                    if text.len() > 1 && text.starts_with('-') {
                        i += 1;
                        continue;
                    }
                    break;
                }
            }
            "builtin" => {
                i += 1;
                if words.get(i).is_some_and(has_unquoted_brace) {
                    return true;
                }
                if words.get(i).is_some_and(|w| w.eval() == "--") {
                    i += 1;
                }
            }
            _ => return false,
        }
    }
    false
}

pub(crate) fn command_stateless_target_start(words: &[Word]) -> Option<usize> {
    let mut start = 0;
    while let Some(w) = words.get(start) {
        if Token::from_raw(w.eval()).command_name() == "time" {
            start += 1;
            while words.get(start).is_some_and(|flag| flag.eval() == "-p") {
                start += 1;
            }
            if words.get(start).is_some_and(|flag| flag.eval() == "--") {
                start += 1;
            }
            continue;
        }
        break;
    }
    let first = words.get(start)?;
    if Token::from_raw(first.eval()).command_name() != "command" {
        return Some(start);
    }
    let mut i = start + 1;
    while let Some(w) = words.get(i) {
        let text = w.eval();
        if text == "--" {
            i += 1;
            break;
        }
        if text.len() > 1 && text.starts_with('-') && !text.starts_with("--") && text[1..].bytes().all(|b| b == b'p') {
            i += 1;
            continue;
        }
        if text.starts_with('-') {
            return Some(start);
        }
        break;
    }
    let target = words.get(i)?;
    let name = target.eval();
    if STATELESS_BUILTINS.contains(&name.as_str()) { Some(i) } else { Some(start) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn only_stateless_builtins_and_non_builtins_pass_behind_command(
            builtin in prop::sample::select(SHELL_BUILTINS),
            external in "[a-z]{3,10}_tool",
        ) {
            let expected = STATELESS_BUILTINS.contains(&builtin);
            prop_assert_eq!(allowed_behind_command(builtin), expected, "{}", builtin);
            prop_assert!(allowed_behind_command(&external), "{}", external);
            let abs = format!("/usr/bin/{builtin}");
            prop_assert!(allowed_behind_command(&abs));
        }

        #[test]
        fn braced_word_before_or_at_command_name_is_always_flagged(
            prefix in prop::sample::select(vec![
                vec![],
                vec!["command"],
                vec!["command", "-p"],
                vec!["command", "--"],
                vec!["builtin"],
                vec!["time"],
            ]),
            braced in prop::sample::select(vec!["{export,X=1}", "{-p,echo}", "{l..l}s", "ech{o,o}"]),
        ) {
            let mut words: Vec<Word> = prefix.into_iter().map(Word::literal).collect();
            words.push(Word::literal(braced));
            prop_assert!(has_braced_command_prefix(&words));

            let plain_with_braced_arg = vec![Word::literal("echo"), Word::literal("{a,b}")];
            prop_assert!(!has_braced_command_prefix(&plain_with_braced_arg));
        }
    }
}
