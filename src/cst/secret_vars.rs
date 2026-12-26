use std::cell::RefCell;
use std::collections::BTreeSet;

mod tied;

use super::{Cmd, Redir, Script, SimpleCmd, Word, WordPart};
use tied::collect_tied;

const SECRET_WORDS: &[&str] = &[
    "KEY", "KEYS", "APIKEY", "TOKEN", "TOKENS", "SECRET", "SECRETS", "PASSWORD", "PASSWORDS", "PASSWD", "PASSPHRASE", "PASS", "CREDENTIAL",
    "CREDENTIALS", "CREDS", "COOKIE",
];

const SECRET_ENDINGS: &[&str] = &["TOKEN", "SECRET", "PASSWORD", "PASSWD", "PASSPHRASE", "APIKEY", "ACCESSKEY", "SECRETKEY", "PRIVATEKEY"];

const NOT_THE_SECRET: &[&str] =
    &["FILE", "PATH", "DIR", "ID", "NAME", "URL", "HOST", "PORT", "TYPE", "ENV", "MODE", "HELPER", "COMMAND", "CMD", "SOCK", "TTY"];

const QUIET_COMMANDS: &[&str] = &[":", "true", "false"];

const DECLARING_COMMANDS: &[&str] = &["export", "declare", "local", "typeset", "readonly"];

const LAST_ARGUMENT: &str = "_";

pub(crate) fn looks_like_secret(name: &str) -> bool {
    let segments = segments(name);
    if segments == ["MYSQL", "PWD"] {
        return true;
    }
    if segments.last().is_some_and(|last| NOT_THE_SECRET.contains(&last.as_str())) || segments.ends_with(&["PUBLIC".into(), "KEY".into()]) {
        return false;
    }
    if segments.len() > 1 && segments.iter().any(|s| s == "PAT") {
        return true;
    }
    segments
        .iter()
        .any(|s| SECRET_WORDS.contains(&s.as_str()) || SECRET_ENDINGS.iter().any(|end| s.len() > end.len() && s.ends_with(end)))
}

fn segments(name: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut previous_lower = false;
    for c in name.chars() {
        if c == '_' {
            out.push(std::mem::take(&mut current));
            previous_lower = false;
            continue;
        }
        if c.is_ascii_uppercase() && previous_lower {
            out.push(std::mem::take(&mut current));
        }
        previous_lower = c.is_ascii_lowercase() || c.is_ascii_digit();
        current.push(c.to_ascii_uppercase());
    }
    out.push(current);
    out.into_iter()
        .map(|s| s.trim_end_matches(|c: char| c.is_ascii_digit()).to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

thread_local! {
    static TAINTED: RefCell<Option<BTreeSet<String>>> = const { RefCell::new(None) };
}

pub(crate) struct TaintScope {
    outermost: bool,
}

impl Drop for TaintScope {
    fn drop(&mut self) {
        if self.outermost {
            TAINTED.with(|t| *t.borrow_mut() = None);
        }
    }
}

pub(crate) fn enter_taint(script: &Script) -> TaintScope {
    let mut bindings = Vec::new();
    collect_script(script, &mut bindings);
    TAINTED.with(|t| {
        let mut slot = t.borrow_mut();
        let outermost = slot.is_none();
        let set = slot.get_or_insert_with(BTreeSet::new);
        loop {
            let before = set.len();
            for (name, value) in &bindings {
                if !set.contains(name) && value.iter().any(|w| reveals_with(w, set)) {
                    set.insert(name.clone());
                }
            }
            if set.len() == before {
                break;
            }
        }
        TaintScope { outermost }
    })
}

fn collect_script(script: &Script, out: &mut Vec<(String, Vec<Word>)>) {
    for stmt in &script.0 {
        for cmd in &stmt.pipeline.commands {
            collect_cmd(cmd, out);
        }
    }
}

fn collect_cmd(cmd: &Cmd, out: &mut Vec<(String, Vec<Word>)>) {
    match cmd {
        Cmd::Simple(s) => collect_simple(s, out),
        Cmd::Subshell { body, .. } | Cmd::BraceGroup { body, .. } | Cmd::FunctionDef { body, .. } => collect_script(body, out),
        Cmd::For { var, items, body, .. } => {
            out.push((var.clone(), items.clone()));
            collect_script(body, out);
        }
        Cmd::While { cond, body, .. } | Cmd::Until { cond, body, .. } => {
            collect_script(cond, out);
            collect_script(body, out);
        }
        Cmd::If { branches, else_body, .. } => {
            for branch in branches {
                collect_script(&branch.cond, out);
                collect_script(&branch.body, out);
            }
            if let Some(body) = else_body {
                collect_script(body, out);
            }
        }
        Cmd::Case { arms, .. } => {
            for arm in arms {
                collect_script(&arm.body, out);
            }
        }
        Cmd::DoubleBracket { words, .. } => out.push((LAST_ARGUMENT.into(), words.clone())),
    }
}

fn collect_simple(s: &SimpleCmd, out: &mut Vec<(String, Vec<Word>)>) {
    for (name, value) in &s.env {
        out.push((name.clone(), vec![value.clone()]));
    }
    out.push((LAST_ARGUMENT.into(), s.words.clone()));
    let Some(first) = s.words.first().map(Word::eval) else { return };
    if !DECLARING_COMMANDS.contains(&first.as_str()) {
        return;
    }
    let args = &s.words[1..];
    for word in args {
        if let Some((name, value)) = split_declaration(word) {
            out.push((name, vec![value]));
        }
    }
    collect_tied(args, out);
}

fn split_declaration(word: &Word) -> Option<(String, Word)> {
    let Some(WordPart::Lit(first)) = word.0.first() else {
        return None;
    };
    let eq = first.find('=')?;
    let name = first[..eq].trim_end_matches('+');
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let mut parts = vec![WordPart::Lit(first[eq + 1..].to_string())];
    parts.extend(word.0[1..].iter().cloned());
    Some((name.to_string(), Word(parts)))
}

fn with_tainted<T>(judge: impl FnOnce(&BTreeSet<String>) -> T) -> T {
    TAINTED.with(|t| {
        let empty = BTreeSet::new();
        let slot = t.borrow();
        judge(slot.as_ref().unwrap_or(&empty))
    })
}

pub(crate) fn is_secret_in_scope(name: &str) -> bool {
    with_tainted(|tainted| is_secret(name, tainted))
}

pub(crate) fn simple_reveals(cmd: &SimpleCmd) -> bool {
    with_tainted(|tainted| simple_reveals_with(cmd, tainted))
}

/// A redirect on any command, compound ones included, hands its word to the command's input.
pub(crate) fn redirs_reveal(redirs: &[Redir]) -> bool {
    with_tainted(|tainted| redirs.iter().any(|r| redir_reveals(r, tainted)))
}

fn simple_reveals_with(cmd: &SimpleCmd, tainted: &BTreeSet<String>) -> bool {
    let Some(first) = cmd.words.first() else {
        return false;
    };
    let name = first.eval();
    if name == "test" || name == "[" {
        return test_reveals(&cmd.words[1..], name == "[", tainted);
    }
    if QUIET_COMMANDS.contains(&name.as_str()) {
        return false;
    }
    let declaring = DECLARING_COMMANDS.contains(&name.as_str());
    cmd.words.iter().any(|w| !(declaring && split_declaration(w).is_some()) && reveals_with(w, tainted))
}

/// `test` and `[` print an operand they cannot use (`[: sk-…: integer expected`), so a secret may
/// stand only where it is read as a string: alone, after `-n` or `-z`, or beside `=`, `==` or `!=`,
/// joined by `!`, `-a` and `-o`.
fn test_reveals(args: &[Word], bracket: bool, tainted: &BTreeSet<String>) -> bool {
    let args: Vec<&Word> = args.iter().collect();
    let args = if bracket {
        match args.split_last() {
            Some((last, rest)) if last.eval() == "]" => rest.to_vec(),
            _ => return args.iter().any(|w| reveals_with(w, tainted)),
        }
    } else {
        args
    };
    if !args.iter().any(|w| reveals_with(w, tainted)) {
        return false;
    }
    let test = TestArgs { args: &args, tainted };
    test.expression(0) != Some(args.len())
}

struct TestArgs<'a> {
    args: &'a [&'a Word],
    tainted: &'a BTreeSet<String>,
}

impl TestArgs<'_> {
    fn secret(&self, i: usize) -> bool {
        self.args.get(i).is_some_and(|w| reveals_with(w, self.tainted))
    }

    fn operator(&self, i: usize) -> Option<String> {
        let word = self.args.get(i)?;
        (!self.secret(i)).then(|| word.eval())
    }

    fn expression(&self, i: usize) -> Option<usize> {
        let next = self.primary(i)?;
        match self.operator(next).as_deref() {
            Some("-a" | "-o") => self.expression(next + 1),
            _ => Some(next),
        }
    }

    fn primary(&self, i: usize) -> Option<usize> {
        self.args.get(i)?;
        let op = self.operator(i);
        if op.as_deref() == Some("!") {
            return self.primary(i + 1);
        }
        if self.args.get(i + 2).is_some() {
            match self.operator(i + 1).as_deref() {
                Some("=" | "==" | "!=") => return Some(i + 3),
                Some(binary) if is_binary(binary) => return (!self.secret(i) && !self.secret(i + 2)).then_some(i + 3),
                _ => {}
            }
        }
        match op.as_deref() {
            Some("-n" | "-z") if self.args.get(i + 1).is_some() => Some(i + 2),
            Some(unary) if is_unary(unary) && self.args.get(i + 1).is_some() => (!self.secret(i + 1)).then_some(i + 2),
            _ => Some(i + 1),
        }
    }
}

fn is_binary(op: &str) -> bool {
    matches!(op, "-eq" | "-ne" | "-lt" | "-le" | "-gt" | "-ge" | "-nt" | "-ot" | "-ef" | "<" | ">" | "=~")
}

fn is_unary(op: &str) -> bool {
    op.len() == 2 && op.starts_with('-') && op.as_bytes()[1].is_ascii_alphabetic() && op != "-a" && op != "-o"
}

fn redir_reveals(redir: &Redir, tainted: &BTreeSet<String>) -> bool {
    match redir {
        Redir::Write { target, .. } | Redir::Read { target, .. } | Redir::ReadWrite { target, .. } => reveals_with(target, tainted),
        Redir::HereStr(word) => reveals_with(word, tainted),
        Redir::HereDoc { body, .. } => reveals_with(body, tainted),
        Redir::DupFd { .. } => false,
    }
}

fn reveals_with(word: &Word, tainted: &BTreeSet<String>) -> bool {
    word.0.iter().any(|part| part_reveals(part, tainted))
}

fn part_reveals(part: &WordPart, tainted: &BTreeSet<String>) -> bool {
    match part {
        WordPart::Lit(text) => text.starts_with('$') && dollar_reveals(&text[1..], tainted),
        WordPart::DQuote(inner) => reveals_with(inner, tainted),
        WordPart::Arith(inner) => arith_reveals(inner, tainted),
        WordPart::Escape(_)
        | WordPart::SQuote(_)
        | WordPart::AnsiC(_)
        | WordPart::CmdSub(_)
        | WordPart::ProcSub(_)
        | WordPart::Backtick(_) => false,
    }
}

fn is_secret(name: &str, tainted: &BTreeSet<String>) -> bool {
    looks_like_secret(name) || tainted.contains(name)
}

fn leading_name(text: &str) -> &str {
    let mut end = 0;
    for (i, c) in text.char_indices() {
        let ok = if i == 0 { c.is_ascii_alphabetic() || c == '_' } else { c.is_ascii_alphanumeric() || c == '_' };
        if !ok {
            break;
        }
        end = i + c.len_utf8();
    }
    &text[..end]
}

fn dollar_reveals(after: &str, tainted: &BTreeSet<String>) -> bool {
    if let Some(inner) = after.strip_prefix('{') {
        return braced_reveals(inner, tainted);
    }
    if let Some(inner) = after.strip_prefix('[') {
        return !inner.contains(']') || identifiers(inner).any(|n| is_secret(n, tainted));
    }
    is_secret(leading_name(strip_zsh_flags(after)), tainted)
}

fn strip_zsh_flags(text: &str) -> &str {
    text.trim_start_matches(['=', '~', '^'])
}

fn braced_reveals(inner: &str, tainted: &BTreeSet<String>) -> bool {
    let inner = strip_zsh_flags(inner);
    if let Some(nested) = inner.strip_prefix('$') {
        return dollar_reveals(nested, tainted);
    }
    if let Some(rest) = inner.strip_prefix('#') {
        let name = leading_name(rest);
        if !name.is_empty() {
            return false;
        }
    }
    if let Some(rest) = inner.strip_prefix('!') {
        let name = leading_name(rest);
        let tail = &rest[name.len()..];
        if tail.starts_with('*') || tail.starts_with('@') || tail.starts_with('[') {
            return false;
        }
        return !tail.starts_with('}') || name.is_empty() || indirect_target(name).is_none_or(|target| is_secret(&target, tainted));
    }
    if let Some(rest) = inner.strip_prefix('(') {
        let Some(close) = rest.find(')') else {
            return true;
        };
        if rest[..close].contains('P') {
            return true;
        }
        return braced_reveals(&rest[close + 1..], tainted);
    }
    let name = leading_name(inner);
    if !is_secret(name, tainted) {
        return false;
    }
    let operator = &inner[name.len()..];
    !(operator.starts_with(":+") || operator.starts_with('+'))
}

fn indirect_target(name: &str) -> Option<String> {
    if looks_like_secret(name) {
        return None;
    }
    let reference = format!("${name}");
    let value = crate::pathctx::expand_vars(&reference, false);
    (value != reference && !value.is_empty() && leading_name(&value) == value).then(|| value.into_owned())
}

fn arith_reveals(inner: &Word, tainted: &BTreeSet<String>) -> bool {
    inner.0.iter().any(|part| match part {
        WordPart::Lit(text) if text.starts_with('$') => dollar_reveals(&text[1..], tainted),
        WordPart::Lit(text) => identifiers(text).any(|n| is_secret(n, tainted)),
        other => part_reveals(other, tainted),
    })
}

fn identifiers(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|s| s.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_'))
}

#[cfg(test)]
#[path = "secret_vars_tests.rs"]
mod tests;
