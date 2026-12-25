//! The one answer to "does a `deny` rule stop this line": [`is_denied`]. A deny beats every allow,
//! so it also reaches the command a wrapper runs, whether an entry or a built-in rule speaks for
//! the wrapper.
//!
//! What a wrapper runs is read by the code that judges the wrapper. While a line is read here,
//! each command a handler passes to [`command_verdict`](super::command_verdict) or `argv_verdict`
//! is looked up in the deny rules instead of being judged, and answered as approved so that the
//! handler goes on to the next one. A handler that may stop before it reaches the command it runs
//! says so first with [`runs`].

use std::cell::Cell;

use super::{Cmd, Redir, Script, SimpleCmd, Word, WordPart};
use crate::parse::Token;
use crate::registry::{denied_as_spelled, has_deny_rules};
use crate::verdict::{SafetyLevel, Verdict};

const SHELLS: &[&str] = &["bash", "sh", "zsh", "dash", "ksh", "fish"];

#[derive(Clone, Copy, Default)]
struct Seen {
    denied: bool,
    /// Whether the command being read was found to run another one.
    runs: bool,
}

thread_local! {
    /// `None` while lines are judged as usual.
    static SEEN: Cell<Option<Seen>> = const { Cell::new(None) };
}

pub(crate) fn is_denied(tokens: &[Token]) -> bool {
    if !has_deny_rules() {
        return false;
    }
    if reading() {
        return denied_as_spelled(tokens);
    }
    SEEN.set(Some(Seen::default()));
    read(tokens);
    SEEN.take().is_some_and(|seen| seen.denied)
}

fn reading() -> bool {
    SEEN.get().is_some()
}

fn found_denied() {
    SEEN.set(Some(Seen { denied: true, runs: true }));
}

/// The words of a command the line being read runs. Outside a reading it does nothing.
pub(crate) fn runs<'a>(words: impl IntoIterator<Item = &'a str>) {
    if reading() {
        run(&words.into_iter().map(|word| Token::from_raw(word.to_string())).collect::<Vec<_>>());
    }
}

/// While a line is read, the commands of a script it runs; `None` when lines are judged as usual.
/// A script that does not parse, or one past the budget, may run anything.
pub(super) fn read_script(script: Option<&Script>) -> Option<Verdict> {
    if !reading() {
        return None;
    }
    match script {
        Some(script) => in_script(script),
        None => found_denied(),
    }
    Some(Verdict::Allowed(SafetyLevel::Inert))
}

/// A command run by another. One whose name is only known at run time may be a denied one.
fn run(tokens: &[Token]) {
    let Some(first) = tokens.first() else { return };
    let name = crate::pathctx::expand_vars(first.as_str(), false).into_owned();
    if name.contains('$') || super::check::is_opaque_value(&name) || denied_as_spelled(tokens) {
        return found_denied();
    }
    // An unquoted variable is split at blanks, so its first word is the command.
    let words = name.split_whitespace().map(|word| Token::from_raw(word.to_string()));
    read(&words.chain(tokens[1..].iter().cloned()).collect::<Vec<_>>());
    if let Some(seen) = SEEN.get() {
        SEEN.set(Some(Seen { runs: true, ..seen }));
    }
}

fn read(tokens: &[Token]) {
    let Some(first) = tokens.first() else { return };
    if denied_as_spelled(tokens) {
        return found_denied();
    }
    let Some(seen) = SEEN.get().filter(|seen| !seen.denied) else { return };
    SEEN.set(Some(Seen { runs: false, ..seen }));
    let name = crate::registry::name_of(first);
    let understood = match name {
        "eval" => {
            text(&tokens[1..].iter().map(Token::as_str).collect::<Vec<_>>().join(" "));
            true
        }
        "sudo" | "doas" => match crate::engine::resolve::privileged_command(tokens) {
            Ok(inner) => {
                if let Some((words, _)) = inner {
                    // `sudo A=b cmd` sets a variable for `cmd`.
                    let start = words.iter().position(|word| !word.as_str().contains('=')).unwrap_or(words.len());
                    run(&words[start..]);
                }
                true
            }
            Err(_) => false,
        },
        // Every word it is given can be a command line (`hyperfine --prepare CMD CMD`), and it
        // stops judging at a flag it does not know.
        "hyperfine" => {
            tokens[1..].iter().for_each(|word| text(word.as_str()));
            true
        }
        _ if SHELLS.contains(&name) => {
            if let Some(source) = command_string(tokens) {
                text(source);
            }
            true
        }
        _ => {
            crate::registry::read_entry(tokens);
            crate::handlers::runs_unreviewed_after_a_separator(name, tokens);
            if let Some(inner) = crate::handlers::perl::alarm_exec_inner(tokens) {
                run(inner);
            }
            let word = crate::engine::resolve::dispatch_name(first);
            crate::handlers::builtin_verdict(word, tokens).is_some_and(|verdict| verdict.is_allowed())
        }
    };
    let ran = SEEN.get().is_some_and(|seen| seen.runs);
    if !understood && !ran && only_runs_a_command(name) && mentions_a_denied_command(tokens) {
        found_denied();
    }
}

/// Commands that exist to run the one they are given.
fn only_runs_a_command(name: &str) -> bool {
    matches!(name, "sudo" | "doas" | "env" | "xargs" | "command") || crate::registry::is_wrapper(name)
}

/// For a wrapper whose own flags hide which word starts the command: whether any could. Asking
/// about one word too many is the answer to not knowing.
fn mentions_a_denied_command(tokens: &[Token]) -> bool {
    let line = tokens[1..].iter().map(Token::as_str).collect::<Vec<_>>().join(" ");
    let words: Vec<Token> = line
        .split(|c: char| c.is_whitespace() || ";&|()'\"=".contains(c))
        .filter(|word| !word.is_empty())
        .map(|word| Token::from_raw(word.to_string()))
        .collect();
    (0..words.len()).any(|at| denied_as_spelled(&words[at..]))
}

/// What a shell runs from its own words: the first operand after a flag cluster holding `c`.
fn command_string(tokens: &[Token]) -> Option<&str> {
    let mut words = tokens[1..].iter().map(Token::as_str);
    let mut from_words = false;
    while let Some(word) = words.next() {
        if let Some(text) = word.strip_prefix("--command=").or_else(|| word.strip_prefix("--init-command=")) {
            return Some(text);
        }
        match word {
            "--command" | "--init-command" => return words.next(),
            "--rcfile" | "--init-file" => {
                words.next();
            }
            _ if word.len() > 1 && word.starts_with(['-', '+']) => {
                if !word.starts_with("--") {
                    from_words |= word.contains(['c', 'C']) && word.starts_with('-');
                    (0..word.matches(['o', 'O']).count()).for_each(|_| {
                        words.next();
                    });
                }
            }
            _ => return from_words.then_some(word),
        }
    }
    None
}

fn text(source: &str) {
    super::command_verdict(source);
}

fn in_script(script: &Script) {
    script.0.iter().flat_map(|stmt| &stmt.pipeline.commands).for_each(in_command);
}

fn in_command(cmd: &Cmd) {
    match cmd {
        Cmd::Simple(simple) => in_simple(simple),
        Cmd::Subshell { body, redirs } | Cmd::BraceGroup { body, redirs } => {
            in_script(body);
            in_redirects(redirs);
        }
        Cmd::For { items, body, redirs, .. } => {
            in_words(items);
            in_script(body);
            in_redirects(redirs);
        }
        Cmd::While { cond, body, redirs } | Cmd::Until { cond, body, redirs } => {
            in_script(cond);
            in_script(body);
            in_redirects(redirs);
        }
        Cmd::If { branches, else_body, redirs } => {
            for branch in branches {
                in_script(&branch.cond);
                in_script(&branch.body);
            }
            else_body.iter().for_each(in_script);
            in_redirects(redirs);
        }
        Cmd::DoubleBracket { words, redirs } => {
            in_words(words);
            in_redirects(redirs);
        }
        Cmd::Case { subject, arms, redirs } => {
            in_word(subject);
            for arm in arms {
                in_words(&arm.patterns);
                in_script(&arm.body);
            }
            in_redirects(redirs);
        }
        Cmd::FunctionDef { body, .. } => in_script(body),
    }
}

fn in_simple(cmd: &SimpleCmd) {
    for (name, value) in &cmd.env {
        in_word(value);
        crate::envvars::assignment_verdict(name, &value.eval());
    }
    in_words(&cmd.words);
    in_redirects(&cmd.redirs);
    run(&cmd.words.iter().flat_map(Word::expand).map(Token::from_raw).collect::<Vec<_>>());
}

fn in_redirects(redirs: &[Redir]) {
    for redir in redirs {
        match redir {
            Redir::Write { target: word, .. }
            | Redir::Read { target: word, .. }
            | Redir::ReadWrite { target: word, .. }
            | Redir::HereStr(word)
            | Redir::HereDoc { body: word, .. } => in_word(word),
            Redir::DupFd { .. } => {}
        }
    }
}

fn in_words(words: &[Word]) {
    words.iter().for_each(in_word);
}

fn in_word(word: &Word) {
    for part in &word.0 {
        match part {
            WordPart::CmdSub(script) | WordPart::ProcSub(script) => in_script(script),
            WordPart::Backtick(raw) => match super::escape::parse_backtick(raw) {
                Some(script) => in_script(&script),
                None => found_denied(),
            },
            WordPart::DQuote(inner) | WordPart::Arith(inner) => in_word(inner),
            WordPart::Lit(_) | WordPart::Escape(_) | WordPart::SQuote(_) | WordPart::AnsiC(_) => {}
        }
    }
}
