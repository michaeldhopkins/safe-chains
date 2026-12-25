use std::cell::RefCell;

use crate::cst::{Cmd, ListOp, Pipeline, Script, SimpleCmd, Stmt, Word};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RubySettingsMode {
    General,
    TestOrTestDb,
}

fn plain_word_is_safe(value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    !value.starts_with('-')
        && !value.contains("..")
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b',' | b'+' | b'@' | b'-'))
}

fn test_file_list_is_safe(value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    value.split(',').all(|part| {
        !part.is_empty()
            && !part.starts_with('-')
            && part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'/' | b'*' | b'-'))
            && crate::engine::resolve::execute_file_verdict(part).is_allowed()
    })
}

fn is_digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())
}

fn is_valid_test_name_filter(value: &str) -> bool {
    let inner = value.strip_prefix('/').and_then(|s| s.strip_suffix('/')).unwrap_or(value);
    !inner.is_empty() && inner.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn testopts_is_safe(value: &str) -> bool {
    if !value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'-' | b'_' | b'=' | b'/')) {
        return false;
    }
    let words: Vec<&str> = value.split(' ').filter(|w| !w.is_empty()).collect();
    let mut i = 0;
    while i < words.len() {
        match words[i] {
            "-v" | "--verbose" => i += 1,
            "-s" | "--seed" if words.get(i + 1).is_some_and(|v| is_digits(v)) => i += 2,
            "-n" | "--name" if words.get(i + 1).is_some_and(|v| is_valid_test_name_filter(v)) => i += 2,
            word if word.strip_prefix("--seed=").is_some_and(is_digits) => i += 1,
            word if word.strip_prefix("--name=").is_some_and(is_valid_test_name_filter) => i += 1,
            _ => return false,
        }
    }
    true
}

pub(crate) fn setting_is_safe(name: &str, value: &str, mode: RubySettingsMode) -> bool {
    let (base, appends) = name.strip_suffix('+').map_or((name, false), |stripped| (stripped, true));
    if matches!(base, "RAILS_ENV" | "RACK_ENV" | "DATABASE_URL") {
        return match mode {
            RubySettingsMode::General => true,
            RubySettingsMode::TestOrTestDb => {
                if appends || crate::cst::check::is_opaque_value(value) || value.contains("__SAFE_CHAINS_") {
                    return false;
                }
                base != "DATABASE_URL" && value == "test"
            }
        };
    }
    if crate::envvars::shape_of(base).is_some() {
        return crate::envvars::assignment_verdict(name, value).is_allowed();
    }
    if appends || crate::cst::check::is_opaque_value(value) || value.contains("__SAFE_CHAINS_") {
        return false;
    }
    match base {
        "TEST" | "SPEC" => test_file_list_is_safe(value),
        "TESTOPTS" => testopts_is_safe(value),
        _ => plain_word_is_safe(value),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(crate) struct RailsDbEnv {
    opaque: bool,
    allexport: bool,
    exported: Vec<String>,
    settings: Vec<(String, String)>,
}

impl RailsDbEnv {
    pub(crate) fn apply(&mut self, name: &str, value: &str) {
        self.settings.push((name.to_string(), value.to_string()));
    }

    pub(crate) fn mark_opaque(&mut self) {
        self.opaque = true;
    }

    fn mark_exported(&mut self, name: &str) {
        if !self.exported.iter().any(|existing| existing == name) {
            self.exported.push(name.to_string());
        }
    }

    fn reaches_child(&self, name: &str) -> bool {
        let base = name.strip_suffix('+').unwrap_or(name);
        self.allexport
            || self.exported.iter().any(|existing| existing == base)
            || base.bytes().any(|b| b.is_ascii_uppercase())
            || crate::envvars::shape_of(base).is_some()
    }

    pub(crate) fn is_safe_for(&self, extra: &[(&str, &str)], mode: RubySettingsMode) -> bool {
        if self.opaque {
            return false;
        }
        self.settings
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .chain(extra.iter().copied())
            .all(|(name, value)| setting_is_safe(name, value, mode))
    }
}

thread_local! {
    static STACK: RefCell<Vec<RailsDbEnv>> = const { RefCell::new(Vec::new()) };
}

pub(crate) struct RailsDbEnvGuard;

impl Drop for RailsDbEnvGuard {
    fn drop(&mut self) {
        STACK.with(|stack| {
            stack.borrow_mut().pop();
        });
    }
}

fn stacked() -> RailsDbEnv {
    STACK.with(|stack| stack.borrow().last().cloned().unwrap_or_default())
}

#[must_use]
fn push(env: RailsDbEnv) -> RailsDbEnvGuard {
    STACK.with(|stack| stack.borrow_mut().push(env));
    RailsDbEnvGuard
}

#[must_use]
pub(crate) fn enter_assignments<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> RailsDbEnvGuard {
    let mut next = stacked();
    for (name, value) in pairs {
        next.apply(name, value);
    }
    push(next)
}

#[must_use]
pub(crate) fn enter_cmd_env(env: &[(String, Word)]) -> RailsDbEnvGuard {
    let mut next = stacked();
    for (name, value) in env {
        let base = name.strip_suffix('+').unwrap_or(name);
        let evaluated = if crate::envvars::shape_of(base).is_some() { value.eval() } else { crate::cst::check::certain_value(value) };
        next.apply(name, &evaluated);
    }
    push(next)
}

#[must_use]
pub(crate) fn enter_opaque() -> RailsDbEnvGuard {
    let mut next = stacked();
    next.mark_opaque();
    push(next)
}

fn is_allexport_option(name: &str) -> bool {
    let folded: String = name.chars().filter(|c| *c != '_').map(|c| c.to_ascii_lowercase()).collect();
    folded == "allexport"
}

fn allexport_change(simple: &SimpleCmd) -> Option<bool> {
    let first = simple.words.first().map(Word::eval)?;
    let words: Vec<String> = simple.words[1..].iter().map(Word::eval).collect();
    match first.as_str() {
        "set" => {
            let (mut change, mut i) = (None, 0);
            while let Some(word) = words.get(i).map(String::as_str) {
                if matches!(word, "--" | "-" | "+") {
                    break;
                }
                if word.len() > 1 && word.starts_with(['-', '+']) && !word.starts_with("--") {
                    let enabling = word.starts_with('-');
                    if word[1..].contains('a') {
                        change = Some(enabling);
                    }
                    if word[1..].ends_with('o') {
                        if words.get(i + 1).is_some_and(|opt| is_allexport_option(opt)) {
                            change = Some(enabling);
                        }
                        i += 2;
                        continue;
                    }
                }
                i += 1;
            }
            change
        }
        "setopt" => words.iter().any(|w| is_allexport_option(w)).then_some(true),
        "unsetopt" => words.iter().any(|w| is_allexport_option(w)).then_some(false),
        _ => None,
    }
}

fn simple_exports_vars(simple: &SimpleCmd) -> bool {
    let Some(first) = simple.words.first().map(Word::eval) else {
        return false;
    };
    if allexport_change(simple) == Some(true) {
        return true;
    }
    match first.as_str() {
        "export" => true,
        "declare" | "typeset" => simple.words[1..].iter().map(Word::eval).any(|w| w.starts_with('-') && w[1..].contains('x')),
        _ => false,
    }
}

fn pipeline_exports_vars(pipeline: &Pipeline) -> bool {
    pipeline.commands.iter().any(cmd_exports_vars)
}

fn script_exports_vars(script: &Script) -> bool {
    script.0.iter().any(|stmt| pipeline_exports_vars(&stmt.pipeline))
}

fn cmd_exports_vars(cmd: &Cmd) -> bool {
    match cmd {
        Cmd::Simple(simple) => simple_exports_vars(simple),
        Cmd::BraceGroup { body, .. } | Cmd::For { body, .. } => script_exports_vars(body),
        Cmd::While { cond, body, .. } | Cmd::Until { cond, body, .. } => script_exports_vars(cond) || script_exports_vars(body),
        Cmd::If { branches, else_body, .. } => {
            branches.iter().any(|b| script_exports_vars(&b.cond) || script_exports_vars(&b.body))
                || else_body.as_ref().is_some_and(script_exports_vars)
        }
        Cmd::Case { arms, .. } => arms.iter().any(|a| script_exports_vars(&a.body)),
        Cmd::Subshell { .. } | Cmd::DoubleBracket { .. } | Cmd::FunctionDef { .. } => false,
    }
}

fn record_declare_like(simple: &SimpleCmd, first: &str, next: &mut RailsDbEnv, handled: &mut Vec<String>) {
    let mut after_sep = false;
    let mut exporting = first == "export";
    for word in &simple.words[1..] {
        let text = word.eval();
        if !after_sep && matches!(text.as_str(), "--" | "-" | "+") {
            after_sep = true;
            continue;
        }
        if !after_sep && text.len() > 1 && text.starts_with(['-', '+']) {
            if first == "export" && text.starts_with('-') && text[1..].contains('n') {
                exporting = false;
            } else if first != "export" {
                if text.starts_with('-') && text[1..].contains('x') {
                    exporting = true;
                } else if text.starts_with('+') && text[1..].contains('x') {
                    exporting = false;
                }
            }
            continue;
        }
        if word.expand().len() != 1 {
            next.mark_opaque();
            continue;
        }
        if let Some((raw_name, raw_val)) = text.split_once('=') {
            let base = raw_name.trim_end_matches('+');
            if exporting {
                next.mark_exported(base);
            }
            if exporting || next.reaches_child(base) {
                let resolved = if crate::envvars::shape_of(base).is_some() {
                    raw_val.to_string()
                } else if crate::pathctx::names_a_loop_var(raw_val) {
                    "__SAFE_CHAINS_CMDSUB__".to_string()
                } else {
                    let expanded = crate::pathctx::expand_vars(raw_val, false).into_owned();
                    if expanded.contains('$') { "__SAFE_CHAINS_CMDSUB__".to_string() } else { expanded }
                };
                next.apply(raw_name, &resolved);
            }
            handled.push(base.to_string());
        } else {
            if exporting {
                next.mark_exported(&text);
                let bound = match crate::pathctx::binding(&text) {
                    crate::pathctx::Binding::Value(val) => val,
                    crate::pathctx::Binding::Unbound | crate::pathctx::Binding::Loop => "__SAFE_CHAINS_CMDSUB__".to_string(),
                };
                next.apply(&text, &bound);
            }
            handled.push(text);
        }
    }
}

#[must_use]
pub(crate) fn enter_statement(
    previous: Option<ListOp>,
    rest: &[Stmt],
    assigned: &[(String, String)],
    effect_vars: &[String],
) -> RailsDbEnvGuard {
    let mut next = stacked();
    let conditional = |op: &Option<ListOp>| matches!(op, Some(ListOp::And | ListOp::Or));
    let list_end = rest.iter().map(|stmt| stmt.op).find(|op| !conditional(op));
    let uncertain_branch = previous == Some(ListOp::Or) || list_end == Some(Some(ListOp::Amp));

    let raw_env: Option<&[(String, Word)]> = rest.first().and_then(|stmt| match stmt.pipeline.commands.as_slice() {
        [Cmd::Simple(simple)] if simple.words.is_empty() => Some(simple.env.as_slice()),
        _ => None,
    });
    for (idx, (name, value)) in assigned.iter().enumerate() {
        if !next.reaches_child(name) {
            continue;
        }
        let base = name.strip_suffix('+').unwrap_or(name);
        if uncertain_branch {
            next.apply(name, "__SAFE_CHAINS_CMDSUB__");
        } else if crate::envvars::shape_of(base).is_some()
            && let Some((_, raw_word)) = raw_env.and_then(|env| env.get(idx))
        {
            next.apply(name, &raw_word.eval());
        } else {
            next.apply(name, value);
        }
    }

    let mut handled: Vec<String> = Vec::new();
    let mut is_unset_cmd = false;
    let mut compound_exports = false;
    if let Some(stmt) = rest.first() {
        if let [Cmd::Simple(simple)] = stmt.pipeline.commands.as_slice() {
            if let Some(change) = allexport_change(simple) {
                if change {
                    next.allexport = true;
                } else if !uncertain_branch {
                    next.allexport = false;
                }
            }
            if let Some(first) = simple.words.first().map(Word::eval) {
                if first == "unset" {
                    is_unset_cmd = true;
                } else if !uncertain_branch && matches!(first.as_str(), "export" | "declare" | "typeset") {
                    record_declare_like(simple, &first, &mut next, &mut handled);
                } else if uncertain_branch && simple_exports_vars(simple) {
                    compound_exports = true;
                }
            }
        } else if pipeline_exports_vars(&stmt.pipeline) {
            compound_exports = true;
        }
    }

    if !is_unset_cmd {
        for name in effect_vars {
            if !handled.iter().any(|h| h == name) && (compound_exports || next.reaches_child(name)) {
                next.apply(name, "__SAFE_CHAINS_CMDSUB__");
            }
        }
    }

    push(next)
}

fn inherited_env_is_dangerous(mode: RubySettingsMode, mut get: impl FnMut(&str) -> Option<String>) -> bool {
    if get("RAKEOPT").as_deref().is_some_and(|v| !v.is_empty()) {
        return true;
    }
    mode == RubySettingsMode::TestOrTestDb
        && (["RAILS_ENV", "RACK_ENV"]
            .into_iter()
            .any(|n| get(n).as_deref().is_some_and(|v| !v.is_empty() && v != "test"))
            || get("DATABASE_URL").as_deref().is_some_and(|v| !v.is_empty()))
}

pub(crate) fn settings_are_safe(extra: &[(&str, &str)], mode: RubySettingsMode) -> bool {
    if crate::process_home::reads_ambient_env() && inherited_env_is_dangerous(mode, |name| std::env::var(name).ok()) {
        return false;
    }
    stacked().is_safe_for(extra, mode)
}

#[cfg(test)]
#[path = "rails_env_tests.rs"]
mod tests;
