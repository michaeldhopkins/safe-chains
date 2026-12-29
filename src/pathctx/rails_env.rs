use std::cell::RefCell;

use crate::cst::{Cmd, ListOp, Pipeline, Script, SimpleCmd, Stmt, Word};
use crate::handlers::ruby::runner;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RubySettingsMode {
    General,
    TestOrTestDb,
}

pub(crate) const DB_HOST_VARS: &[&str] = &["PGHOST", "PGHOSTADDR", "MYSQL_HOST"];

pub(crate) const DB_CLIENT_OVERRIDE_VARS: &[&str] = &[
    "PGPORT", "PGDATABASE", "PGUSER", "PGOPTIONS", "PGSERVICE", "PGSERVICEFILE", "PGPASSFILE", "PGPASSWORD", "MYSQL_TCP_PORT", "MYSQL_PWD",
    "MYSQL_UNIX_PORT", "MYSQL_DEFAULTS_FILE",
];

fn is_local_db_host(value: &str) -> bool {
    value.is_empty() || value == "::1" || (!value.contains(['/', '\\', '?', '#', '@']) && crate::netloc::is_loopback(value))
}

pub(crate) fn is_db_client_var(name: &str) -> bool {
    DB_HOST_VARS.contains(&name) || DB_CLIENT_OVERRIDE_VARS.contains(&name)
}

pub(crate) fn setting_is_safe(name: &str, value: &str, mode: RubySettingsMode) -> bool {
    let (base, appends) = name.strip_suffix('+').map_or((name, false), |s| (s, true));
    let opaque = crate::cst::check::is_opaque_value(value) || value.contains("__SAFE_CHAINS_");
    if matches!(base, "RAILS_ENV" | "RACK_ENV" | "DATABASE_URL") {
        if appends || opaque || base == "DATABASE_URL" {
            return false;
        }
        return match mode {
            RubySettingsMode::TestOrTestDb => value == "test",
            RubySettingsMode::General => matches!(value, "development" | "test"),
        };
    }
    if DB_HOST_VARS.contains(&base) {
        return !appends && !opaque && is_local_db_host(value);
    }
    if DB_CLIENT_OVERRIDE_VARS.contains(&base) {
        return !appends && !opaque && value.is_empty();
    }
    if crate::envvars::shape_of(base).is_some() {
        return crate::envvars::assignment_verdict(name, value).is_allowed();
    }
    if appends || opaque {
        return false;
    }
    match base {
        "TMPDIR" => !value.is_empty() && crate::engine::resolve::write_target_verdict(value).is_allowed(),
        "TEST" | "SPEC" => value.is_empty() || runner::code_glob_is_safe(value),
        "TESTOPTS" => runner::testopts_is_safe(value),
        "SPEC_OPTS" => runner::rspec_options_str_is_safe(value),
        "N" => runner::plain_word_is_safe(value) || runner::is_valid_test_name_filter(value),
        _ => runner::ordinary_setting_value(value),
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

    fn mark_exported(&mut self, name: &str) {
        if !self.exported.iter().any(|e| e == name) {
            self.exported.push(name.to_string());
        }
    }

    fn reaches_child(&self, name: &str) -> bool {
        let base = name.strip_suffix('+').unwrap_or(name);
        self.allexport
            || self.exported.iter().any(|e| e == base)
            || runner::is_ruby_tool_var(base)
            || crate::envvars::shape_of(base).is_some()
    }

    pub(crate) fn is_safe_for(&self, extra: &[(&str, &str)], mode: RubySettingsMode) -> bool {
        !self.opaque
            && self
                .settings
                .iter()
                .map(|(n, v)| (n.as_str(), v.as_str()))
                .chain(extra.iter().copied())
                .all(|(n, v)| setting_is_safe(n, v, mode))
    }
}

thread_local! {
    static STACK: RefCell<Vec<RailsDbEnv>> = const { RefCell::new(Vec::new()) };
}

pub(crate) struct RailsDbEnvGuard;

impl Drop for RailsDbEnvGuard {
    fn drop(&mut self) {
        STACK.with(|s| {
            s.borrow_mut().pop();
        });
    }
}

#[must_use]
fn with_next(f: impl FnOnce(&mut RailsDbEnv)) -> RailsDbEnvGuard {
    let mut next = STACK.with(|s| s.borrow().last().cloned().unwrap_or_default());
    f(&mut next);
    STACK.with(|s| s.borrow_mut().push(next));
    RailsDbEnvGuard
}

#[must_use]
pub(crate) fn enter_assignments<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> RailsDbEnvGuard {
    with_next(|next| pairs.into_iter().for_each(|(n, v)| next.apply(n, v)))
}

#[must_use]
pub(crate) fn enter_cmd_env(env: &[(String, Word)]) -> RailsDbEnvGuard {
    with_next(|next| {
        for (name, value) in env {
            let base = name.strip_suffix('+').unwrap_or(name);
            let eval = if crate::envvars::shape_of(base).is_some() { value.eval() } else { crate::cst::check::certain_value(value) };
            next.apply(name, &eval);
        }
    })
}

#[must_use]
pub(crate) fn enter_opaque() -> RailsDbEnvGuard {
    with_next(|next| next.opaque = true)
}

#[must_use]
pub(crate) fn enter_carried(scripts: &[&Script], effect_vars: &[String]) -> RailsDbEnvGuard {
    with_next(|next| {
        let exports = scripts.iter().any(|s| s.0.iter().any(|st| pipeline_exports(&st.pipeline)));
        for name in effect_vars {
            if exports || next.reaches_child(name) {
                next.apply(name, "__SAFE_CHAINS_CMDSUB__");
            }
        }
    })
}

fn is_allexport(name: &str) -> bool {
    name.bytes().filter(|&b| b != b'_').map(|b| b.to_ascii_lowercase()).eq(*b"allexport")
}

fn allexport_change(simple: &SimpleCmd) -> Option<bool> {
    let first = simple.words.first().map(Word::eval)?;
    let mut it = simple.words[1..].iter().map(Word::eval);
    match first.as_str() {
        "setopt" => it.any(|w| is_allexport(&w)).then_some(true),
        "unsetopt" => it.any(|w| is_allexport(&w)).then_some(false),
        "set" => {
            let mut change = None;
            while let Some(w) = it.next().filter(|w| !matches!(w.as_str(), "--" | "-" | "+")) {
                if w.len() > 1 && w.starts_with(['-', '+']) && !w.starts_with("--") {
                    let on = w.starts_with('-');
                    if w[1..].contains('a') || (w[1..].ends_with('o') && it.next().is_some_and(|o| is_allexport(&o))) {
                        change = Some(on);
                    }
                }
            }
            change
        }
        _ => None,
    }
}

fn simple_exports(simple: &SimpleCmd) -> bool {
    allexport_change(simple) == Some(true)
        || simple.words.first().map(Word::eval).as_deref().is_some_and(|f| {
            f == "export"
                || (matches!(f, "declare" | "typeset")
                    && simple.words[1..].iter().map(Word::eval).any(|w| w.starts_with('-') && w[1..].contains('x')))
        })
}

fn pipeline_exports(pipeline: &Pipeline) -> bool {
    let se = |s: &Script| s.0.iter().any(|st| pipeline_exports(&st.pipeline));
    pipeline.commands.iter().any(|cmd| match cmd {
        Cmd::Simple(s) => simple_exports(s),
        Cmd::BraceGroup { body, .. } | Cmd::For { body, .. } => se(body),
        Cmd::While { cond, body, .. } | Cmd::Until { cond, body, .. } => se(cond) || se(body),
        Cmd::If { branches, else_body, .. } => branches.iter().any(|b| se(&b.cond) || se(&b.body)) || else_body.as_ref().is_some_and(se),
        Cmd::Case { arms, .. } => arms.iter().any(|a| se(&a.body)),
        Cmd::Subshell { .. } | Cmd::DoubleBracket { .. } | Cmd::FunctionDef { .. } => false,
    })
}

fn record_declare_like(args: &[Word], first: &str, next: &mut RailsDbEnv, handled: &mut Vec<String>) {
    let (mut after_sep, mut exporting) = (false, first == "export");
    for word in args {
        let text = word.eval();
        if !after_sep && matches!(text.as_str(), "--" | "-" | "+") {
            after_sep = true;
            continue;
        }
        if !after_sep && text.len() > 1 && text.starts_with(['-', '+']) {
            if first == "export" && text.starts_with('-') && text[1..].contains('n') {
                exporting = false;
            } else if first != "export" && text[1..].contains('x') {
                exporting = text.starts_with('-');
            }
            continue;
        }
        if word.expand().len() != 1 {
            next.opaque = true;
            continue;
        }
        if let Some((raw_name, raw_val)) = text.split_once('=') {
            let base = raw_name.trim_end_matches('+');
            if exporting {
                next.mark_exported(base);
            }
            if exporting || next.reaches_child(base) {
                let val = if crate::envvars::shape_of(base).is_some() {
                    raw_val.to_string()
                } else if crate::pathctx::names_a_loop_var(raw_val) {
                    "__SAFE_CHAINS_CMDSUB__".to_string()
                } else {
                    let exp = crate::pathctx::expand_vars(raw_val, false).into_owned();
                    if exp.contains('$') { "__SAFE_CHAINS_CMDSUB__".to_string() } else { exp }
                };
                next.apply(raw_name, &val);
            }
            handled.push(base.to_string());
        } else {
            if exporting {
                next.mark_exported(&text);
                let bound = match crate::pathctx::binding(&text) {
                    crate::pathctx::Binding::Value(val) => val,
                    _ => "__SAFE_CHAINS_CMDSUB__".to_string(),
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
    with_next(|next| {
        let backgrounded = rest.iter().map(|s| s.op).find(|op| !matches!(op, Some(ListOp::And | ListOp::Or))) == Some(Some(ListOp::Amp));
        let uncertain = previous == Some(ListOp::Or) || backgrounded;
        let raw_env = rest.first().and_then(|s| match s.pipeline.commands.as_slice() {
            [Cmd::Simple(simple)] if simple.words.is_empty() => Some(simple.env.as_slice()),
            _ => None,
        });
        for (idx, (name, value)) in assigned.iter().enumerate() {
            if !next.reaches_child(name) {
                continue;
            }
            let base = name.strip_suffix('+').unwrap_or(name);
            let val = if uncertain {
                "__SAFE_CHAINS_CMDSUB__".to_string()
            } else if crate::envvars::shape_of(base).is_some()
                && let Some((_, w)) = raw_env.and_then(|env| env.get(idx))
            {
                w.eval()
            } else {
                value.clone()
            };
            next.apply(name, &val);
        }
        let (mut handled, mut is_unset, mut compound_exports) = (Vec::new(), false, false);
        match rest.first().map(|s| s.pipeline.commands.as_slice()) {
            Some([Cmd::Simple(simple)]) => {
                if let Some(change) = allexport_change(simple)
                    && (change || !uncertain)
                {
                    next.allexport = change;
                }
                match simple.words.first().map(Word::eval).as_deref() {
                    Some("unset") => {
                        is_unset = true;
                    }
                    Some(f @ ("export" | "declare" | "typeset")) if !uncertain => {
                        record_declare_like(&simple.words[1..], f, next, &mut handled);
                    }
                    _ if uncertain && simple_exports(simple) => compound_exports = true,
                    _ => {}
                }
            }
            Some(_) if rest.first().is_some_and(|s| pipeline_exports(&s.pipeline)) => compound_exports = true,
            _ => {}
        }
        if !is_unset {
            for name in effect_vars {
                if !handled.iter().any(|h| h == name) && (compound_exports || next.reaches_child(name)) {
                    next.apply(name, "__SAFE_CHAINS_CMDSUB__");
                }
            }
        }
    })
}

fn inherited_env_is_dangerous(mode: RubySettingsMode, mut get: impl FnMut(&str) -> Option<String>) -> bool {
    let env_allowed = |v: &str| match mode {
        RubySettingsMode::TestOrTestDb => v == "test",
        RubySettingsMode::General => matches!(v, "development" | "test"),
    };
    get("RAKEOPT").as_deref().is_some_and(|v| !v.is_empty())
        || ["RAILS_ENV", "RACK_ENV"]
            .into_iter()
            .any(|n| get(n).as_deref().is_some_and(|v| !v.is_empty() && !env_allowed(v)))
        || get("DATABASE_URL").as_deref().is_some_and(|v| !v.is_empty())
        || DB_HOST_VARS.iter().any(|n| get(n).as_deref().is_some_and(|v| !is_local_db_host(v)))
        || DB_CLIENT_OVERRIDE_VARS.iter().any(|n| get(n).as_deref().is_some_and(|v| !v.is_empty()))
}

pub(crate) fn settings_are_safe(extra: &[(&str, &str)], mode: RubySettingsMode) -> bool {
    !(crate::process_home::reads_ambient_env() && inherited_env_is_dangerous(mode, |n| std::env::var(n).ok()))
        && STACK.with(|s| s.borrow().last().cloned().unwrap_or_default()).is_safe_for(extra, mode)
}

#[cfg(test)]
#[path = "rails_env_tests.rs"]
mod tests;
