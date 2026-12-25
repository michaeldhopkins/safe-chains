//! The one answer to "does a `deny` rule stop this line". A deny beats every allow, so it also
//! reaches the command a wrapper runs, whether an entry or a built-in rule speaks for the wrapper.

use crate::parse::Token;

use super::custom::denied_as_spelled;
use super::types::DispatchKind;

/// Commands that run another command given in their words and are not declared as wrappers in the
/// registry. Missing one here lets an entry for it run what a deny names.
pub(crate) const RUNNERS: &[&str] = &[
    "sudo", "doas", "env", "xargs", "parallel", "find", "fd", "nohup", "stdbuf", "watch", "flock", "chronic", "setsid", "ionice", "su",
    "runuser", "chroot", "unshare", "nsenter", "strace", "ltrace", "ssh", "bash", "sh", "zsh", "dash", "ksh", "fish", "eval", "exec",
    "command", "builtin", "trap", "script", "arch", "xcrun", "direnv", "mise", "asdf", "npx", "bunx", "pnpm", "yarn", "bundle", "uv",
    "uvx", "poetry", "pipenv", "docker", "podman", "kubectl", "git", "make", "just",
];

const SHELLS: &[&str] = &["bash", "sh", "zsh", "dash", "ksh", "fish", "su", "ssh", "eval", "watch", "flock", "script", "env"];

/// How deep a command string inside a command string is read.
const NESTING: usize = 4;

pub(crate) fn is_denied(tokens: &[Token]) -> bool {
    reaches(tokens, NESTING)
}

fn runs_another(word: &Token) -> bool {
    let name = crate::engine::resolve::invocation_name(word);
    RUNNERS.contains(&name)
        || super::spec_by_name(name).is_some_and(|spec| matches!(spec.kind, DispatchKind::Wrapper { .. }))
}

fn reaches(tokens: &[Token], depth: usize) -> bool {
    if denied_as_spelled(tokens) {
        return true;
    }
    if depth == 0 || !tokens.first().is_some_and(runs_another) {
        return false;
    }
    // Which later word starts the command depends on each runner's own flags, so every one is
    // tried. Reading one word too many only asks.
    (1..tokens.len()).any(|at| denied_as_spelled(&tokens[at..])) || command_strings(tokens).any(|words| reaches(&words, depth - 1))
}

/// The commands written inside one word, as `sh -c 'rm x'` and `env -S 'rm x'` take them.
fn command_strings(tokens: &[Token]) -> impl Iterator<Item = Vec<Token>> + '_ {
    let shell = tokens.iter().any(|word| SHELLS.contains(&crate::engine::resolve::invocation_name(word)));
    tokens
        .iter()
        .skip(1)
        .filter(move |word| shell && word.as_str().contains(char::is_whitespace))
        .flat_map(|word| word.as_str().split([';', '&', '|', '\n', '(', ')']))
        .filter_map(|piece| {
            let words: Vec<Token> = shell_words::split(piece).ok()?.into_iter().map(Token::from_raw).collect();
            (!words.is_empty()).then_some(words)
        })
}
