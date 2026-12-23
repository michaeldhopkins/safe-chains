use super::SimpleCmd;
use crate::parse::Token;

const SHELL_BUILTINS: &[&str] = &[
    ".", "autoload", "bg", "bind", "bindkey", "break", "builtin", "caller", "chdir", "compgen", "complete", "compopt", "continue", "dirs",
    "disable", "disown", "emulate", "enable", "eval", "exec", "fc", "fg", "float", "functions", "getopts", "help", "history", "integer",
    "jobs", "let", "limit", "local", "logout", "mapfile", "nocorrect", "noglob", "popd", "print", "private", "pushd", "readarray",
    "readonly", "rehash", "repeat", "return", "sched", "set", "setopt", "shift", "source", "suspend", "times", "trap", "ulimit", "umask",
    "unalias", "unfunction", "unhash", "unlimit", "unsetopt", "vared", "whence", "where", "zle", "zmodload", "zstyle",
];

/// Programs whose names are common for a line's own helper. A certain definition of one of these
/// is what a direct call runs; a wrapped call, or one the definition may not reach, is judged or
/// refused as for any other name.
const HELPER_NAMES: &[&str] = &["log", "say", "size", "open", "view"];

/// Whether defining a function named `name` shadows any program, builtin, or script that `cmd` invokes.
pub(crate) fn shadows_callable(cmd: &SimpleCmd, name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let program = !HELPER_NAMES.contains(&name) && (crate::suggest::is_known(name) || crate::suggest::is_known(&lower));
    if name.contains('/') || program || SHELL_BUILTINS.contains(&lower.as_str())
    {
        return true;
    }
    if crate::allowlist::matches_in_force(cmd) {
        return true;
    }
    let tokens: Vec<Token> = cmd.words.iter().flat_map(|w| w.expand().into_iter().map(Token::from_raw)).collect();
    !tokens.is_empty() && crate::registry::custom_dispatch(&tokens).is_some()
}

/// Whether `cmd` is the shell keyword `time` running a target whose name is currently defined as a function.
pub(crate) fn time_target_defined(cmd: &SimpleCmd, name: &str) -> bool {
    if name != "time" || super::functions::names_a_function(name) {
        return false;
    }
    let mut words = cmd.words.iter().skip(1);
    while let Some(word) = words.next() {
        let text = word.eval();
        if text == "-p" {
            continue;
        }
        if text == "--" {
            return words
                .next()
                .is_some_and(|target| target.expand().iter().any(|alt| super::functions::names_a_function(alt)));
        }
        if text.starts_with('-') {
            continue;
        }
        return word.expand().iter().any(|alt| super::functions::names_a_function(alt));
    }
    false
}

#[cfg(test)]
mod tests {
    use super::shadows_callable;
    use crate::cst::{SimpleCmd, Word, WordPart};
    use proptest::prelude::*;

    fn simple(name: &str) -> SimpleCmd {
        SimpleCmd { env: Vec::new(), words: vec![Word(vec![WordPart::Lit(name.to_string())])], redirs: Vec::new() }
    }

    proptest! {
        #[test]
        fn documented_commands_and_script_paths_always_shadow(
            prefix in prop::sample::select(&["./", "scripts/", "bin/", "/usr/local/bin/"][..]),
            script in "[a-z][a-z0-9_-]{1,8}",
            helper in "fn_helper_[a-z]{1,6}",
        ) {
            let path = format!("{prefix}{script}");
            prop_assert!(shadows_callable(&simple(&path), &path));
            prop_assert!(!shadows_callable(&simple(&helper), &helper));
            for builtin in ["eval", "source", ".", "set", "exec", "builtin"] {
                prop_assert!(shadows_callable(&simple(builtin), builtin));
            }
            for cmd in crate::registry::toml_command_names().into_iter().step_by(23).filter(|c| !super::HELPER_NAMES.contains(c)) {
                prop_assert!(shadows_callable(&simple(cmd), cmd), "missing built-in command: {}", cmd);
            }
        }
    }
}
