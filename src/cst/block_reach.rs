//! Whether a line an entry would approve could reach a blocked command. It scans the command line
//! letter by letter and only ever refuses, so it needs to understand no command: a refused entry
//! counts as absent, and the built-in rules judge the line or it asks.

use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::LazyLock;

use super::{Cmd, Pipeline, Script, Stmt, Word};
use crate::parse::Token;

#[derive(serde::Deserialize)]
struct StartsNothing {
    reads_or_prints: HashSet<String>,
    writes_files: HashSet<String>,
}

static STARTS_NOTHING: LazyLock<StartsNothing> = LazyLock::new(|| {
    toml::from_str::<StartsNothing>(include_str!("../../starts-nothing.toml")).expect("starts-nothing.toml is invalid TOML")
});

struct StmtEntry {
    text: String,
    skippable: bool,
}

struct LineState {
    raw: String,
    stmts: Vec<StmtEntry>,
    has_heredoc: bool,
    current_stmt: Option<usize>,
    walk_depth: usize,
}

impl LineState {
    fn from_script(raw: String, script: &Script) -> Self {
        let mut defined_funcs = HashSet::new();
        collect_functions(script, &mut defined_funcs);
        let stmts = script
            .0
            .iter()
            .map(|stmt| StmtEntry { text: stmt.pipeline.to_string(), skippable: is_skippable_neighbor(stmt, &defined_funcs) })
            .collect();
        let has_heredoc = has_heredoc_op(&raw);
        LineState { raw, stmts, has_heredoc, current_stmt: None, walk_depth: 0 }
    }

    fn is_unreadable(&self) -> bool {
        let Some(current) = self.current_stmt else {
            return unreadable(&self.raw);
        };
        if self.has_heredoc || !self.stmts.iter().enumerate().any(|(idx, stmt)| idx != current && stmt.skippable) {
            return unreadable(&self.raw);
        }
        self.stmts
            .iter()
            .enumerate()
            .any(|(idx, stmt)| (idx == current || !stmt.skippable) && unreadable(&stmt.text))
    }
}

thread_local! {
    static LINE: RefCell<Option<LineState>> = const { RefCell::new(None) };
}

#[must_use]
pub(crate) struct WholeLineGuard(bool);

impl Drop for WholeLineGuard {
    fn drop(&mut self) {
        if self.0 {
            LINE.with_borrow_mut(|line| *line = None);
        }
    }
}

#[must_use]
pub(super) struct WalkGuard(bool);

impl Drop for WalkGuard {
    fn drop(&mut self) {
        if self.0 {
            LINE.with_borrow_mut(|line| {
                if let Some(state) = line.as_mut() {
                    state.walk_depth = state.walk_depth.saturating_sub(1);
                    if state.walk_depth == 0 {
                        state.current_stmt = None;
                    }
                }
            });
        }
    }
}

#[must_use]
pub(super) struct StmtGuard(Option<Option<usize>>);

impl Drop for StmtGuard {
    fn drop(&mut self) {
        if let Some(prev) = self.0 {
            LINE.with_borrow_mut(|line| {
                if let Some(state) = line.as_mut() {
                    state.current_stmt = prev;
                }
            });
        }
    }
}

pub(crate) fn enter_line(input: &str, script: &Script) -> WholeLineGuard {
    LINE.with_borrow_mut(|line| {
        let outermost = line.is_none();
        if outermost {
            *line = Some(LineState::from_script(input.to_string(), script));
        }
        WholeLineGuard(outermost)
    })
}

pub(crate) fn enter_pipeline(pipeline: &Pipeline) -> WholeLineGuard {
    let script = Script(vec![Stmt { pipeline: pipeline.clone(), op: None }]);
    enter_line(&pipeline.to_string(), &script)
}

pub(super) fn enter_walk() -> WalkGuard {
    WalkGuard(LINE.with_borrow_mut(|line| {
        let Some(state) = line.as_mut() else { return false };
        state.walk_depth += 1;
        true
    }))
}

pub(super) fn enter_stmt(idx: usize) -> StmtGuard {
    StmtGuard(LINE.with_borrow_mut(|line| {
        let state = line.as_mut()?;
        (state.walk_depth == 1).then(|| state.current_stmt.replace(idx))
    }))
}

pub(crate) fn refuses(tokens: &[Token]) -> bool {
    let Some(name) = tokens.first() else { return false };
    if !crate::registry::has_deny_rules() || starts_nothing(name) {
        return false;
    }
    if super::stdin_fed::external_input() {
        return true;
    }
    LINE.with_borrow(|line| match line.as_ref() {
        Some(state) => may_reach_a_block(&state.raw, state.is_unreadable()),
        None => {
            let joined = tokens.iter().map(Token::as_str).collect::<Vec<_>>().join(" ");
            may_reach_a_block(&joined, unreadable(&joined))
        }
    })
}

fn trusted_name(name: &Token) -> Option<&str> {
    let word = name.as_str();
    (!word.contains('/') || crate::engine::resolve::trusted_command_path(word)).then(|| crate::registry::name_of(name))
}

fn starts_nothing(name: &Token) -> bool {
    trusted_name(name).is_some_and(|n| STARTS_NOTHING.reads_or_prints.contains(n) || STARTS_NOTHING.writes_files.contains(n))
}

fn reads_or_prints(name: &Token) -> bool {
    trusted_name(name).is_some_and(|n| STARTS_NOTHING.reads_or_prints.contains(n))
}

fn folded_chars(text: &str) -> Vec<char> {
    crate::engine::resolve::regions::unicode_spelling::fold_name(text).chars().collect()
}

fn may_reach_a_block(raw: &str, is_unreadable: bool) -> bool {
    if is_unreadable {
        return true;
    }
    let chars = folded_chars(raw);
    crate::registry::deny_rules().any(|rule| steps_on_chars(&crate::registry::rule_steps(rule), &chars))
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.')
}

fn skip_glue(chars: &[char], mut idx: usize) -> usize {
    while idx < chars.len() {
        match chars[idx] {
            '\'' | '"' | '(' | ')' | '[' | ']' => idx += 1,
            '\\' => {
                idx += 1;
                if chars.get(idx) == Some(&'\n') {
                    idx += 1;
                }
            }
            _ => break,
        }
    }
    idx
}

fn is_short_flag_prefix(chars: &[char], start: usize) -> bool {
    let mut idx = start;
    while idx > 0 && chars[idx - 1].is_alphanumeric() {
        idx -= 1;
    }
    idx > 0 && chars[idx - 1] == '-' && (idx == 1 || !is_ident_char(chars[idx - 2]))
}

fn is_start_boundary(chars: &[char], start: usize) -> bool {
    start == 0 || !is_ident_char(chars[start - 1]) || (start >= 2 && chars[start - 2] == '\\') || is_short_flag_prefix(chars, start)
}

fn is_end_boundary(chars: &[char], end: usize) -> bool {
    chars.get(end).is_none_or(|&next| !is_ident_char(next))
}

fn match_word_at(chars: &[char], start: usize, needle: &[char]) -> bool {
    if !is_start_boundary(chars, start) {
        return false;
    }
    let mut pos = start;
    for (idx, &want) in needle.iter().enumerate() {
        if idx > 0 {
            pos = skip_glue(chars, pos);
        }
        let Some(&got) = chars.get(pos) else {
            return false;
        };
        if got != want {
            return false;
        }
        pos += 1;
    }
    is_end_boundary(chars, pos)
}

fn name_on_chars(chars: &[char], name: &str) -> bool {
    let mut words = name.split_whitespace().peekable();
    words.peek().is_some()
        && words.all(|word| {
            let base = word.trim_end_matches('/').rsplit('/').next().unwrap_or("");
            let needle = folded_chars(base);
            !needle.is_empty() && (0..chars.len()).any(|start| match_word_at(chars, start, &needle))
        })
}

fn steps_on_chars(steps: &[Vec<String>], chars: &[char]) -> bool {
    !steps.is_empty() && steps.iter().all(|names| names.iter().any(|name| name_on_chars(chars, name)))
}

fn has_letter_escape(text: &str) -> bool {
    text.as_bytes()
        .windows(2)
        .any(|w| w[0] == b'\\' && matches!(w[1], b'x' | b'u' | b'U' | b'0'..=b'9'))
}

fn has_paren_alternation(text: &str) -> bool {
    let mut open_has_pipe = Vec::new();
    for ch in text.chars() {
        match ch {
            '(' => open_has_pipe.push(false),
            '|' => {
                if let Some(top) = open_has_pipe.last_mut() {
                    *top = true;
                }
            }
            ')' if open_has_pipe.pop() == Some(true) => return true,
            _ => {}
        }
    }
    false
}

fn has_inline_glob(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes
        .windows(2)
        .any(|w| (matches!(w[0], b'!' | b'@' | b'+' | b'?' | b'*') && w[1] == b'(') || (w[0] == b')' && w[1] == b'#'))
        || bytes.windows(3).any(|w| {
            (w[0] == b'(' && w[1] == b'#' && w[2].is_ascii_alphabetic())
                || (matches!(w[1], b'^' | b'#' | b'~')
                    && (w[0].is_ascii_alphabetic() || w[0] == b')')
                    && (w[2].is_ascii_alphabetic() || w[2] == b'('))
        })
        || has_paren_alternation(text)
}

pub(crate) fn unreadable(text: &str) -> bool {
    text.contains(['$', '`', '*', '?', '[', '{'])
        || text.contains("__SAFE_CHAINS")
        || super::check::is_opaque_value(text)
        || has_letter_escape(text)
        || has_inline_glob(text)
}

pub(crate) fn words_could_reach(steps: &[Vec<String>], words: &[Token]) -> bool {
    let text = words
        .iter()
        .map(|word| crate::pathctx::expand_vars(word.as_str(), false))
        .collect::<Vec<_>>()
        .join(" ");
    unreadable(&text) || steps_on_chars(steps, &folded_chars(&text))
}

fn is_skippable_neighbor(stmt: &Stmt, defined_funcs: &HashSet<String>) -> bool {
    let [Cmd::Simple(simple)] = stmt.pipeline.commands.as_slice() else {
        return false;
    };
    if !simple.env.is_empty()
        || !simple.redirs.is_empty()
        || super::check::has_any_substitution(simple)
        || simple.words.iter().any(|word| has_param_assignment(&word.to_string()))
    {
        return false;
    }
    let Some(first) = simple.words.first() else {
        return false;
    };
    if unreadable(&first.to_string()) || first.expand().len() != 1 {
        return false;
    }
    let cmd_word = first.eval();
    let base = cmd_word.rsplit('/').next().unwrap_or(&cmd_word);
    if [cmd_word.as_str(), base]
        .into_iter()
        .any(|n| defined_funcs.contains(n) || super::functions::ever_defined(n))
    {
        return false;
    }
    reads_or_prints(&Token::from_raw(cmd_word.clone())) || (cmd_word == "cd" && cd_has_operand(&simple.words[1..]))
}

fn has_param_assignment(text: &str) -> bool {
    let mut rest = text;
    while let Some(pos) = rest.find("${") {
        let after = &rest[pos + 2..];
        let Some(end) = after.find('}') else { return true };
        if after[..end].contains('=') {
            return true;
        }
        rest = &after[end + 1..];
    }
    false
}

fn cd_has_operand(args: &[Word]) -> bool {
    let mut after_end = false;
    args.iter().any(|arg| {
        let val = arg.eval();
        if after_end {
            !val.is_empty()
        } else if val == "--" {
            after_end = true;
            false
        } else {
            (val == "-" || !val.starts_with('-')) && !val.is_empty()
        }
    })
}

fn has_heredoc_op(text: &str) -> bool {
    let bytes = text.as_bytes();
    (0..bytes.len().saturating_sub(1))
        .any(|i| bytes[i] == b'<' && bytes[i + 1] == b'<' && bytes.get(i + 2) != Some(&b'<') && (i == 0 || bytes[i - 1] != b'<'))
}

fn collect_functions(script: &Script, out: &mut HashSet<String>) {
    for stmt in &script.0 {
        for cmd in &stmt.pipeline.commands {
            match cmd {
                Cmd::FunctionDef { name, body } => {
                    out.insert(name.clone());
                    collect_functions(body, out);
                }
                Cmd::BraceGroup { body, .. } | Cmd::For { body, .. } => collect_functions(body, out),
                Cmd::While { cond, body, .. } | Cmd::Until { cond, body, .. } => {
                    collect_functions(cond, out);
                    collect_functions(body, out);
                }
                Cmd::If { branches, else_body, .. } => {
                    for b in branches {
                        collect_functions(&b.cond, out);
                        collect_functions(&b.body, out);
                    }
                    if let Some(body) = else_body {
                        collect_functions(body, out);
                    }
                }
                Cmd::Case { arms, .. } => arms.iter().for_each(|a| collect_functions(&a.body, out)),
                Cmd::Simple(_) | Cmd::Subshell { .. } | Cmd::DoubleBracket { .. } => {}
            }
        }
    }
}

#[cfg(test)]
pub(super) fn skippable_neighbor_commands() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = STARTS_NOTHING.reads_or_prints.iter().map(String::as_str).collect();
    names.sort_unstable();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_said_to_start_nothing_is_built_in() {
        assert!(STARTS_NOTHING.reads_or_prints.is_disjoint(&STARTS_NOTHING.writes_files));
        let unknown: Vec<&String> = STARTS_NOTHING
            .reads_or_prints
            .iter()
            .chain(&STARTS_NOTHING.writes_files)
            .filter(|name| !crate::handlers::is_built_in(name))
            .collect();
        assert!(unknown.is_empty(), "{unknown:?}");
    }
}
