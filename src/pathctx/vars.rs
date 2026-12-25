//! Variables bound for one classification: `for`/`while read` loop variables, which stand for a
//! set of items, and `VAR=value` assignments or function positionals, which hold one certain value.
//!
//! Both kinds share one precedence: the binding entered LAST wins, whichever kind it is. A loop
//! variable reassigned in its own body (`for f in ./*; do f=/etc/shadow; cat "$f"; done`) holds
//! the assigned value from then on, and an assignment rebound by an inner loop holds the loop's
//! items. Looking loops up first let the stale loop binding answer for the assignment.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};

/// A bound `for` loop variable: `$name` in the body inherits the loop's `in`-list locus (the
/// `find … {}`→path binding, one layer up). Read and write representatives can differ — a list
/// like `/etc/hosts ~/notes` reads worst at `~/notes` but writes worst at `/etc/hosts`.
struct LoopVar {
    name: String,
    read_repr: String,
    write_repr: String,
    seq: u64,
}

/// A bound `VAR=value` assignment or a function positional (`$1`). Unlike a loop var, a certain
/// literal value has ONE representative for both read and write.
struct VarBinding {
    name: String,
    value: String,
    seq: u64,
}

thread_local! {
    static LOOP_VARS: RefCell<Vec<LoopVar>> = const { RefCell::new(Vec::new()) };
    static VARS: RefCell<Vec<VarBinding>> = const { RefCell::new(Vec::new()) };
    static NEXT_SEQ: Cell<u64> = const { Cell::new(0) };
}

fn next_seq() -> u64 {
    NEXT_SEQ.with(|n| {
        let seq = n.get();
        n.set(seq.wrapping_add(1));
        seq
    })
}

/// What the innermost binding of a name holds.
pub(super) enum Bound {
    Loop { read_repr: String, write_repr: String },
    Value(String),
}

/// Variables bash or zsh sets by itself to a path, a word or command text, from their manuals.
/// A value the line gave one of them may be gone by the time it is read.
const SET_BY_THE_SHELL: &[&str] = &[
    "_", "BASH_ARGV", "BASH_ARGV0", "BASH_COMMAND", "BASH_REMATCH", "BASH_SOURCE", "COPROC", "DIRSTACK", "FUNCNAME", "MAPFILE", "OLDPWD",
    "OPTARG", "PWD", "READLINE_LINE", "dirstack",
];

/// Names zsh and bash set only when a script asks, so a script's own variable of the same name
/// keeps its value unless something in the line can ask. Each row: the names, the commands and
/// operators that set them, and the pattern flags that do.
type Asked = (&'static [&'static str], &'static [&'static str], &'static [&'static str]);

const SET_WHEN_ASKED: &[Asked] = &[
    (&["match", "MATCH"], &["=~", "-regex-match", "-pcre-match", "pcre_match", "zregexparse", "regexp-replace"], &["(#", "=~"]),
    (&["reply", "REPLY"], &["read", "select", "vared", "getln", "zselect", "ztcp", "zsocket", "zparseopts"], &[]),
    (&["argv"], &["set", "shift", "read", "vared", "zparseopts", "function"], &["()"]),
];

/// Words that run text the line does not show, which may ask for any of them.
const RUNS_UNSEEN: &[&str] = &["eval", "source", "emulate", "autoload", "trap", "zle"];

thread_local! {
    static ASKED: RefCell<Option<Vec<&'static str>>> = const { RefCell::new(None) };
}

fn has_zsh_pattern_flag(line: &str) -> bool {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if bytes[i] == b'(' && zsh_flag_hash_follows(bytes, i + 1) {
            return true;
        }
        i += 1;
    }
    false
}

fn zsh_flag_hash_follows(bytes: &[u8], mut i: usize) -> bool {
    while i < bytes.len() {
        match bytes[i] {
            b'#' => return true,
            b'\'' if bytes.get(i + 1) == Some(&b'\'') => i += 2,
            b'"' => {
                let start = i + 1;
                let Some(rel_end) = bytes[start..].iter().position(|&b| b == b'"') else {
                    return false;
                };
                let inner = &bytes[start..start + rel_end];
                if !inner.is_empty() && !inner.iter().any(|&b| matches!(b, b'$' | b'`')) {
                    return false;
                }
                i = start + rel_end + 1;
            }
            b'$' => match bytes.get(i + 1) {
                Some(b'\'') if bytes.get(i + 2) == Some(&b'\'') => i += 3,
                Some(b'{') => {
                    let Some(rel_end) = bytes[i + 2..].iter().position(|&b| b == b'}') else {
                        return false;
                    };
                    i += 2 + rel_end + 1;
                }
                Some(b'(') => {
                    let Some(rel_end) = bytes[i + 2..].iter().position(|&b| b == b')') else {
                        return false;
                    };
                    i += 2 + rel_end + 1;
                }
                Some(b) if b.is_ascii_alphabetic() || *b == b'_' => {
                    i += 2;
                    while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                        i += 1;
                    }
                }
                _ => return false,
            },
            _ => return false,
        }
    }
    false
}

/// The names in [`SET_WHEN_ASKED`] that `line` can ask the shell to set. It reads the words and
/// not the tree, so quoted text counts too.
fn asked_for(line: &str) -> Vec<&'static str> {
    let (mut words, mut unseen, mut starts) = (Vec::new(), false, true);
    for raw in line.split_whitespace() {
        let word: String = raw.chars().filter(|c| !matches!(c, '\'' | '"' | '\\')).collect();
        let bare = word.trim_matches(|c| matches!(c, ';' | '{' | '}' | '(' | ')' | '&' | '|'));
        unseen |= starts && (bare == "." || bare.starts_with('$')) || RUNS_UNSEEN.contains(&bare);
        starts = word.ends_with([';', '|', '&', '{', '(', ')'])
            || matches!(bare, "then" | "do" | "else" | "builtin" | "command")
            || starts && bare.contains('=');
        words.push(bare.to_string());
    }
    SET_WHEN_ASKED
        .iter()
        .filter(|(_, commands, flags)| {
            unseen
                || words.iter().any(|w| commands.contains(&w.as_str()))
                || flags.iter().any(|f| if *f == "(#" { has_zsh_pattern_flag(line) } else { line.contains(f) })
        })
        .flat_map(|(names, ..)| names.iter().copied())
        .collect()
}

/// Read the whole line once, for the outermost walk: an inner script is part of its text.
pub(crate) fn read_shell_setters(line: &impl std::fmt::Display) {
    ASKED.with(|a| *a.borrow_mut() = Some(asked_for(&line.to_string())));
}

pub(crate) fn forget_shell_setters() {
    ASKED.with(|a| *a.borrow_mut() = None);
}

fn set_by_the_shell(name: &str) -> bool {
    SET_BY_THE_SHELL.contains(&name)
        || SET_WHEN_ASKED.iter().any(|(names, ..)| names.contains(&name))
            && ASKED.with(|a| a.borrow().as_ref().is_none_or(|asked| asked.contains(&name)))
}

/// zsh keeps each pair as one value: an assignment to either name changes both.
const TIED: &[(&str, &str)] = &[
    ("CDPATH", "cdpath"),
    ("FIGNORE", "fignore"),
    ("FPATH", "fpath"),
    ("MAILPATH", "mailpath"),
    ("MANPATH", "manpath"),
    ("MODULE_PATH", "module_path"),
    ("PATH", "path"),
    ("PSVAR", "psvar"),
    ("WATCH", "watch"),
    ("ZSH_EVAL_CONTEXT", "zsh_eval_context"),
];

/// The binding of `name` entered last, of either kind. A bound name the shell changes by itself,
/// or whose tied partner was bound after it, holds text nobody knows.
pub(super) fn lookup(name: &str) -> Option<Bound> {
    let (seq, bound) = latest(name)?;
    let partner = TIED.iter().find_map(|&(a, b)| if name == a { Some(b) } else { (name == b).then_some(a) });
    let replaced = set_by_the_shell(name) || partner.and_then(latest).is_some_and(|(later, _)| later > seq);
    Some(if replaced { Bound::Value(crate::cst::eval::PATH_STANDIN.to_string()) } else { bound })
}

fn latest(name: &str) -> Option<(u64, Bound)> {
    let looped = LOOP_VARS.with(|v| {
        v.borrow()
            .iter()
            .rev()
            .find(|l| l.name == name)
            .map(|l| (l.seq, Bound::Loop { read_repr: l.read_repr.clone(), write_repr: l.write_repr.clone() }))
    });
    let valued = VARS.with(|v| v.borrow().iter().rev().find(|b| b.name == name).map(|b| (b.seq, Bound::Value(b.value.clone()))));
    match (looped, valued) {
        (Some((l, loop_bound)), Some((v, value))) => Some(if l > v { (l, loop_bound) } else { (v, value) }),
        (Some(only), None) | (None, Some(only)) => Some(only),
        (None, None) => None,
    }
}

/// Every name bound so far, of either kind.
pub(super) fn bound_names() -> Vec<String> {
    let loops: Vec<String> = LOOP_VARS.with(|v| v.borrow().iter().map(|l| l.name.clone()).collect());
    VARS.with(|v| loops.into_iter().chain(v.borrow().iter().map(|b| b.name.clone())).collect())
}

/// Whether any loop variable is bound.
pub(super) fn any_loop() -> bool {
    LOOP_VARS.with(|v| !v.borrow().is_empty())
}

/// Bind `name` to a CERTAIN literal `value` (a `VAR=/path` assignment, or `$1` at a function call)
/// for the duration of the guard. The latest binding of a name wins, loop or not. The caller binds
/// only values it is certain of — an uncertain value (`VAR=$(cmd)`, `VAR=$UNBOUND`) is bound to the
/// unpinnable sentinel so `$VAR` still fail-closes rather than resolving to a stale or dropped value.
#[must_use]
pub fn enter_var(name: String, value: String) -> VarGuard {
    let seq = next_seq();
    VARS.with(|v| v.borrow_mut().push(VarBinding { name, value, seq }));
    VarGuard
}

pub struct VarGuard;

impl Drop for VarGuard {
    fn drop(&mut self) {
        VARS.with(|v| {
            v.borrow_mut().pop();
        });
    }
}

/// Bind loop variable `name` to its list's representative items for the duration of the guard
/// (the loop body's classification). Nested loops stack; the latest binding of a name wins.
#[must_use]
pub fn enter_loop_var(name: String, read_repr: String, write_repr: String) -> LoopGuard {
    let seq = next_seq();
    LOOP_VARS.with(|v| v.borrow_mut().push(LoopVar { name, read_repr, write_repr, seq }));
    LoopGuard
}

/// Pops the loop binding when dropped.
pub struct LoopGuard;

impl Drop for LoopGuard {
    fn drop(&mut self) {
        LOOP_VARS.with(|v| {
            v.borrow_mut().pop();
        });
    }
}

/// Expand any bound variable (`$name` / `${name}`) in `path` to its value, or a loop variable to
/// its representative list item — the read representative when `want_write` is false, the write
/// representative when true. Unbound `$…` is left untouched (so it still fail-closes to machine).
/// Returns `path` unchanged when nothing is bound.
pub fn expand_vars(path: &str, want_write: bool) -> Cow<'_, str> {
    if !path.contains('$') || bound_names().is_empty() {
        return Cow::Borrowed(path);
    }
    expand_with(path, want_write).map_or(Cow::Borrowed(path), Cow::Owned)
}

fn expand_with(path: &str, want_write: bool) -> Option<String> {
    let mut out = String::with_capacity(path.len());
    let mut rest = path;
    let mut replaced = false;
    while let Some(dollar) = rest.find('$') {
        out.push_str(&rest[..dollar]);
        let after = &rest[dollar + 1..];
        match parse_var(after) {
            Some((name, consumed)) => {
                match lookup(name) {
                    Some(Bound::Loop { read_repr, write_repr }) => out.push_str(if want_write { &write_repr } else { &read_repr }),
                    Some(Bound::Value(value)) => out.push_str(&value),
                    None => {
                        out.push('$');
                        out.push_str(&after[..consumed]);
                        rest = &after[consumed..];
                        continue;
                    }
                }
                replaced = true;
                rest = &after[consumed..];
            }
            None => {
                out.push('$');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    replaced.then_some(out)
}

/// Whether `text` refers to a loop variable whose items are not known: its representative stands in
/// for a locus, not for the text the shell will hold, so a copy of it is not a known value.
pub fn names_a_loop_var(text: &str) -> bool {
    let mut rest = text;
    while let Some(dollar) = rest.find('$') {
        let after = &rest[dollar + 1..];
        match parse_var(after) {
            Some((name, consumed)) => {
                if matches!(lookup(name), Some(Bound::Loop { .. })) {
                    return true;
                }
                rest = &after[consumed..];
            }
            None => rest = after,
        }
    }
    false
}

/// Parse a shell variable name immediately after a `$`: `name`, `{name}`, a single-digit positional
/// (`$1`; bash reads `$12` as `$1` then `2`), or a braced positional (`${10}`). Returns the name and
/// how many bytes of `after` it consumed, or `None` if it isn't a variable reference.
fn parse_var(after: &str) -> Option<(&str, usize)> {
    if let Some(braced) = after.strip_prefix('{') {
        let close = braced.find('}')?;
        let name = &braced[..close];
        is_var_name(name).then_some((name, close + 2))
    } else if after.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        Some((&after[..1], 1))
    } else {
        let len = after.bytes().take_while(|&b| b.is_ascii_alphanumeric() || b == b'_').count();
        let name = &after[..len];
        is_var_name(name).then_some((name, len))
    }
}

/// A `${…}` interior is a variable name — an identifier (`[A-Za-z_][A-Za-z0-9_]*`) OR an all-digit
/// positional (`${10}`).
fn is_var_name(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    if s.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    let mut bytes = s.bytes();
    matches!(bytes.next(), Some(b) if b.is_ascii_alphabetic() || b == b'_') && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latest_binding_wins_whichever_kind_it_is() {
        let _loop = enter_loop_var("f".into(), "./a".into(), "./a".into());
        {
            let _assigned = enter_var("f".into(), "/etc/shadow".into());
            assert_eq!(expand_vars("$f", false), "/etc/shadow");
            assert!(matches!(lookup("f"), Some(Bound::Value(v)) if v == "/etc/shadow"));
            {
                let _inner = enter_loop_var("f".into(), "./b".into(), "./c".into());
                assert_eq!(expand_vars("$f", true), "./c");
                assert!(matches!(lookup("f"), Some(Bound::Loop { .. })));
            }
            assert_eq!(expand_vars("$f", false), "/etc/shadow");
        }
        assert_eq!(expand_vars("$f", false), "./a");
    }
}
