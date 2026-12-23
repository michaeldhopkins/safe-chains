//! Function definitions: `name() { … }`, `name() ( … )` and `function name [()] { … }`.

use super::super::{Cmd, Pipeline, Script, Stmt};
use super::{
    backtrack, blank, brace_group, case_cmd, double_bracket_cmd, eat_keyword, for_cmd, if_cmd, run, simple_cmd, subshell, until_cmd,
    while_cmd, ws,
};
use winnow::ModalResult;
use winnow::combinator::{alt, opt};
use winnow::prelude::*;

/// `name() { body }` / `name() ( body )` (POSIX form) or `function name [()] { body }` (bash form).
/// Tried before `simple_cmd`; a bare `name` with no `()` and no `function` keyword backtracks so an
/// ordinary command is not misread as a definition.
pub(super) fn function_def(input: &mut &str) -> ModalResult<Cmd> {
    let had_keyword = opt_function_keyword(input);
    let name = function_name(input)?;
    ws.parse_next(input)?;
    let has_parens = opt_paren_pair(input);
    if (!had_keyword && !has_parens) || name.starts_with('-') {
        return backtrack();
    }
    let body = function_body(input, had_keyword, has_parens)?;
    Ok(Cmd::FunctionDef { name, body })
}

/// Consume a leading `function` keyword (must be followed by whitespace, else it's a command named
/// `function`). Returns whether it was present; only commits `*input` when it was.
fn opt_function_keyword(input: &mut &str) -> bool {
    let mut probe = *input;
    if eat_keyword(&mut probe, "function").is_ok() && probe.starts_with([' ', '\t', '\n']) && ws.parse_next(&mut probe).is_ok() {
        *input = probe;
        return true;
    }
    false
}

/// Consume a `(` ws `)` function-def paren pair. Commits `*input` only on a full match.
fn opt_paren_pair(input: &mut &str) -> bool {
    let mut probe = *input;
    if let Some(rest) = probe.strip_prefix('(') {
        probe = rest;
        if ws.parse_next(&mut probe).is_ok()
            && let Some(rest) = probe.strip_prefix(')')
        {
            *input = rest;
            return true;
        }
    }
    false
}

fn function_name(input: &mut &str) -> ModalResult<String> {
    run(input, |c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':' | '+' | '/')).map(String::from)
}

/// The compound or single-command body of a function. A redirect written after a compound applies
/// on every call (`f() { echo hi; } > ~/.bashrc; f` truncates the file), so a body carrying one keeps
/// the compound whole, redirect included, as a body of one statement.
///
/// After the `function` keyword only a brace group or a subshell is read: zsh takes every word
/// there as one more name, so in `function a echo { … }` the braces are the body of both `a` and
/// `echo`. Without `()` the body must be a brace group: zsh reads `function /bin/ls(echo c,+sh)`
/// as a file pattern whose qualifiers run code, not as a subshell body.
fn function_body(input: &mut &str, had_keyword: bool, has_parens: bool) -> ModalResult<Script> {
    let mut after_ws = *input;
    ws.parse_next(&mut after_ws)?;
    let mut after_blank = *input;
    blank(&mut after_blank)?;
    let compound =
        alt((brace_group, subshell, for_cmd, while_cmd, until_cmd, if_cmd, case_cmd, double_bracket_cmd)).parse_next(&mut after_blank);
    let parsed = match compound {
        Ok(cmd) => {
            *input = after_blank;
            cmd
        }
        Err(_) if !had_keyword && !super::super::reserved::opens_compound(after_ws) && !after_ws.starts_with('(') => {
            let cmd = opt(simple_cmd.map(Cmd::Simple))
                .parse_next(&mut after_ws)?
                .ok_or_else(|| winnow::error::ErrMode::Backtrack(winnow::error::ContextError::new()))?;
            *input = after_ws;
            cmd
        }
        Err(err) => return Err(err),
    };
    let grouped = matches!(parsed, Cmd::BraceGroup { .. }) || has_parens && matches!(parsed, Cmd::Subshell { .. });
    if had_keyword && !grouped {
        return backtrack();
    }
    match parsed {
        Cmd::BraceGroup { body, redirs } | Cmd::Subshell { body, redirs } if redirs.is_empty() => Ok(body),
        cmd => Ok(Script(vec![Stmt { pipeline: Pipeline { bang: false, commands: vec![cmd] }, op: None }])),
    }
}
