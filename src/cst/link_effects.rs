//! What commands on a line may create, copy, or move links, recorded into
//! `crate::pathctx::line_links` so later paths on the same line cannot trust them.

mod classify;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;

use super::{Cmd, ListOp, Pipeline, Redir, Script, SimpleCmd, Word, WordPart, WriteMode};
use crate::pathctx::line_links;
use classify::{LinkEffect, TransferKind, classify_words, has_dynamic_word};

const MAX_COPY_WALK_ENTRIES: usize = 2_000;

thread_local! {
    static FOR_GLOB: RefCell<Option<(String, Vec<String>)>> = const { RefCell::new(None) };
}

pub(super) struct ForGlobGuard(Option<(String, Vec<String>)>);

impl Drop for ForGlobGuard {
    fn drop(&mut self) {
        FOR_GLOB.with(|slot| *slot.borrow_mut() = self.0.take());
    }
}

pub(super) fn enter_for_glob(var: String, values: Vec<String>) -> ForGlobGuard {
    FOR_GLOB.with(|slot| ForGlobGuard(slot.borrow_mut().replace((var, values))))
}

pub(super) fn record_simple(cmd: &SimpleCmd, ran_inner: bool) {
    record_plain_redirects(&cmd.redirs);
    if cmd.words.is_empty() || (ran_inner && super::functions::calls_defined_function(cmd)) {
        return;
    }
    let (words, all_literal) = resolve_words(&cmd.words);
    let effect = classify_words(&words, !ran_inner);
    if !all_literal && !line_links::is_concurrent() && !matches!(effect, LinkEffect::None) && try_record_for_glob(&cmd.words, !ran_inner) {
        return;
    }
    match effect {
        LinkEffect::None => {}
        LinkEffect::PlainFiles(files) => {
            if all_literal && !line_links::is_concurrent() {
                for file in files {
                    line_links::record_plain_file(&file);
                }
            }
        }
        LinkEffect::Unpinned { moved } => {
            line_links::record_unpinned();
            if moved {
                line_links::record_moved_any();
            }
        }
        LinkEffect::Transfer { dest, sources, kind } => {
            if !(all_literal && !line_links::is_concurrent() && is_exempt(&sources, kind)) {
                line_links::record_named(&dest);
            }
            if kind == TransferKind::Move {
                if sources.is_empty() {
                    line_links::record_moved_any();
                } else {
                    for src in sources {
                        line_links::record_moved_source(&src);
                    }
                }
            }
        }
    }
}

fn try_record_for_glob(cmd_words: &[Word], strip_env: bool) -> bool {
    let Some((var, values)) = FOR_GLOB.with(|slot| slot.borrow().clone()) else {
        return false;
    };
    let mut moved_sources = Vec::new();
    for value in values {
        let _bound = crate::pathctx::enter_var(var.clone(), value);
        let (words, all_literal) = resolve_words(cmd_words);
        match classify_words(&words, strip_env) {
            LinkEffect::None => {}
            LinkEffect::Transfer { sources, kind, .. }
                if all_literal && kind != TransferKind::Link && !sources.is_empty() && sources.iter().all(|src| is_plain_file(src)) =>
            {
                if kind == TransferKind::Move {
                    moved_sources.extend(sources);
                }
            }
            _ => return false,
        }
    }
    for src in moved_sources {
        line_links::record_moved_source(&src);
    }
    true
}

fn resolve_words(cmd_words: &[Word]) -> (Vec<String>, bool) {
    let mut all_literal = true;
    let mut words = Vec::with_capacity(cmd_words.len());
    for word in cmd_words {
        if let Some(known) = super::opaque::known_words(word)
            && known.len() == 1
            && !has_dynamic_word(&known[0])
        {
            words.push(known.into_iter().next().unwrap_or_default());
        } else {
            all_literal = false;
            words.extend(word.expand());
        }
    }
    (words, all_literal)
}

pub(super) fn record_plain_redirects(redirs: &[Redir]) {
    if line_links::is_concurrent() {
        return;
    }
    for r in redirs {
        if let Redir::Write { target, mode: WriteMode::Truncate | WriteMode::Clobber | WriteMode::TruncateBoth, .. } = r
            && let Some(known) = super::opaque::known_words(target)
            && known.len() == 1
            && !has_dynamic_word(&known[0])
        {
            line_links::record_plain_file(&known[0]);
        }
    }
}

pub(super) fn eval_pipeline_verdict(pipeline: &Pipeline, run: impl FnMut() -> crate::verdict::Verdict) -> crate::verdict::Verdict {
    let before = line_links::effect_version();
    let verdict = eval_concurrent_verdict(run);
    if !line_links::is_concurrent() && line_links::effect_version() == before {
        for cmd in &pipeline.commands {
            let redirs = match cmd {
                Cmd::Simple(s) => Some(s.redirs.as_slice()),
                Cmd::Subshell { redirs, .. }
                | Cmd::BraceGroup { redirs, .. }
                | Cmd::For { redirs, .. }
                | Cmd::While { redirs, .. }
                | Cmd::Until { redirs, .. }
                | Cmd::If { redirs, .. }
                | Cmd::Case { redirs, .. }
                | Cmd::DoubleBracket { redirs, .. } => Some(redirs.as_slice()),
                Cmd::FunctionDef { .. } => None,
            };
            if let Some(redirs) = redirs {
                record_plain_redirects(redirs);
            }
        }
    }
    verdict
}

pub(crate) fn judge_twice<T>(mut judge: impl FnMut() -> T, combine: impl FnOnce(T, T) -> T, on_over_budget: impl FnOnce() -> T) -> T {
    let before = line_links::effect_version();
    let first = judge();
    if line_links::effect_version() == before {
        return first;
    }
    if !super::check::charge_classify_work(1) {
        return on_over_budget();
    }
    let second = judge();
    combine(first, second)
}

pub(super) fn eval_script_walk<T>(script: &Script, mut walk: impl FnMut() -> Vec<T>, merge: &impl Fn(T, T) -> T) -> Vec<T> {
    let has_async = script_has_concurrency(script);
    if has_async {
        line_links::mark_saw_async();
    }
    let _conc = has_async.then(line_links::enter_concurrent);
    let before = line_links::effect_version();
    let first = walk();
    if !(has_async || line_links::saw_async()) || line_links::effect_version() == before {
        return first;
    }
    if !super::check::charge_classify_work(1) {
        super::scope_budget::mark_spent();
        return Vec::new();
    }
    let second = walk();
    first.into_iter().zip(second).map(|(a, b)| merge(a, b)).collect()
}

pub(super) fn eval_concurrent_verdict(run: impl FnMut() -> crate::verdict::Verdict) -> crate::verdict::Verdict {
    let _conc = line_links::enter_concurrent();
    judge_twice(run, crate::verdict::Verdict::combine, || crate::verdict::Verdict::Denied)
}

pub(super) fn eval_across_starts<S, T>(starts: &[S], mut run: impl FnMut(&S) -> T, merge: impl Fn(T, T) -> T) -> Option<T> {
    if starts.len() <= 1 {
        return starts.first().map(run);
    }
    let base = line_links::snapshot();
    let mut after = base.clone();
    let mut acc: Option<T> = None;
    for cwd in starts {
        line_links::restore(base.clone());
        let res = run(cwd);
        after.merge(line_links::snapshot());
        acc = Some(match acc {
            Some(prev) => merge(prev, res),
            None => res,
        });
    }
    line_links::restore(after);
    acc
}

pub(super) fn script_has_concurrency(script: &Script) -> bool {
    script
        .0
        .iter()
        .any(|stmt| stmt.op == Some(ListOp::Amp) || stmt.pipeline.commands.iter().any(cmd_has_concurrency))
}

fn cmd_has_concurrency(cmd: &Cmd) -> bool {
    match cmd {
        Cmd::Simple(s) => {
            s.words.iter().any(word_has_procsub) || s.env.iter().any(|(_, w)| word_has_procsub(w)) || redirs_have_procsub(&s.redirs)
        }
        Cmd::Subshell { body, redirs } | Cmd::BraceGroup { body, redirs } => redirs_have_procsub(redirs) || script_has_concurrency(body),
        Cmd::For { items, body, redirs, .. } => {
            redirs_have_procsub(redirs) || items.iter().any(word_has_procsub) || script_has_concurrency(body)
        }
        Cmd::While { cond, body, redirs } | Cmd::Until { cond, body, redirs } => {
            redirs_have_procsub(redirs) || script_has_concurrency(cond) || script_has_concurrency(body)
        }
        Cmd::If { branches, else_body, redirs } => {
            redirs_have_procsub(redirs)
                || branches.iter().any(|b| script_has_concurrency(&b.cond) || script_has_concurrency(&b.body))
                || else_body.as_ref().is_some_and(script_has_concurrency)
        }
        Cmd::Case { subject, arms, redirs } => {
            redirs_have_procsub(redirs)
                || word_has_procsub(subject)
                || arms.iter().any(|a| a.patterns.iter().any(word_has_procsub) || script_has_concurrency(&a.body))
        }
        Cmd::DoubleBracket { words, redirs } => redirs_have_procsub(redirs) || words.iter().any(word_has_procsub),
        Cmd::FunctionDef { body, .. } => script_has_concurrency(body),
    }
}

fn redirs_have_procsub(redirs: &[Redir]) -> bool {
    redirs.iter().any(|r| match r {
        Redir::Write { target, .. } | Redir::Read { target, .. } | Redir::ReadWrite { target, .. } => word_has_procsub(target),
        Redir::HereStr(w) | Redir::HereDoc { body: w, .. } => word_has_procsub(w),
        Redir::DupFd { .. } => false,
    })
}

fn word_has_procsub(word: &Word) -> bool {
    word.0.iter().any(|part| match part {
        WordPart::ProcSub(_) => true,
        WordPart::CmdSub(inner) => script_has_concurrency(inner),
        WordPart::DQuote(inner) | WordPart::Arith(inner) => word_has_procsub(inner),
        _ => false,
    })
}

fn is_exempt(sources: &[String], kind: TransferKind) -> bool {
    if sources.is_empty() || kind == TransferKind::Link {
        return false;
    }
    let mut budget = MAX_COPY_WALK_ENTRIES;
    sources.iter().all(|src| is_plain_file(src) || is_link_free_folder(src, &mut budget))
}

fn is_plain_file(src: &str) -> bool {
    if !line_links::is_untouched(src) {
        return false;
    }
    if line_links::is_plain_file_on_line(src) {
        return true;
    }
    let Some(disk) = line_links::disk_path_for_exemption(src, false) else {
        return false;
    };
    std::fs::symlink_metadata(disk).is_ok_and(|meta| meta.file_type().is_file())
}

fn is_link_free_folder(src: &str, remaining: &mut usize) -> bool {
    if !line_links::is_untouched(src) {
        return false;
    }
    let Some(disk) = line_links::disk_path_for_exemption(src, true) else {
        return false;
    };
    let Ok(meta) = std::fs::symlink_metadata(&disk) else {
        return false;
    };
    if !meta.file_type().is_dir() {
        return false;
    }
    let mut queue = VecDeque::from([PathBuf::from(disk)]);
    while let Some(dir) = queue.pop_front() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return false;
        };
        for entry in entries {
            let Some(next) = remaining.checked_sub(1) else {
                return false;
            };
            *remaining = next;
            let Ok(entry) = entry else {
                return false;
            };
            let Ok(ft) = entry.file_type() else {
                return false;
            };
            if ft.is_symlink() {
                return false;
            }
            if ft.is_dir() {
                queue.push_back(entry.path());
            } else if !ft.is_file() {
                return false;
            }
        }
    }
    true
}
