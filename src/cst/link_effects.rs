//! What commands on a line may create, copy, or move links, recorded into
//! `crate::pathctx::line_links` so later paths on the same line cannot trust them.

mod classify;

use std::collections::VecDeque;
use std::path::PathBuf;

use super::{Cmd, ListOp, Pipeline, Redir, Script, SimpleCmd, Word, WordPart, WriteMode};
use crate::pathctx::line_links;
use crate::verdict::Verdict;
use classify::{LinkEffect, TransferKind, classify_words, has_dynamic_word};

const MAX_COPY_WALK_ENTRIES: usize = 2_000;

pub(super) fn record_simple(cmd: &SimpleCmd, ran_inner: bool) {
    record_plain_redirects(&cmd.redirs);
    if cmd.words.is_empty() || (ran_inner && super::functions::calls_defined_function(cmd)) {
        return;
    }
    let (words, all_literal) = resolve_words(&cmd.words);
    match classify_words(&words, !ran_inner) {
        LinkEffect::None => {}
        LinkEffect::PlainFiles(files) if all_literal && !line_links::is_concurrent() => {
            files.iter().for_each(|f| line_links::record_plain_file(f));
        }
        LinkEffect::PlainFiles(_) => {}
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
                    sources.iter().for_each(|src| line_links::record_moved_source(src));
                }
            }
        }
    }
}

fn literal_single(word: &Word) -> Option<String> {
    let mut known = super::opaque::known_words(word)?;
    (known.len() == 1 && !has_dynamic_word(&known[0])).then(|| known.swap_remove(0))
}

fn resolve_words(cmd_words: &[Word]) -> (Vec<String>, bool) {
    let (mut all_literal, mut words) = (true, Vec::with_capacity(cmd_words.len()));
    for word in cmd_words {
        if let Some(one) = literal_single(word) {
            words.push(one);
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
            && let Some(one) = literal_single(target)
        {
            line_links::record_plain_file(&one);
        }
    }
}

pub(super) fn eval_pipeline_verdict(
    pipeline: &Pipeline,
    mut run: impl FnMut(&mut dyn FnMut(usize, &mut dyn FnMut() -> Verdict) -> Verdict) -> Verdict,
) -> Verdict {
    let (base, base_ver) = (line_links::snapshot(), line_links::effect_version());
    let conc = line_links::enter_concurrent();
    let mut deltas = Vec::with_capacity(pipeline.commands.len());
    let first = run(&mut |_, stage| {
        line_links::restore(base.clone());
        let verdict = stage();
        deltas.push((line_links::effect_version() != base_ver).then(line_links::snapshot));
        verdict
    });
    if deltas.iter().all(Option::is_none) {
        drop(conc);
        if !line_links::is_concurrent() {
            pipeline.commands.iter().filter_map(cmd_redirs).for_each(record_plain_redirects);
        }
        return first;
    }
    let mut all = base.clone();
    deltas.iter().flatten().for_each(|snap| all.merge(snap.clone()));
    if !first.is_allowed() || !super::check::charge_classify_work(1) {
        line_links::restore(all);
        return Verdict::Denied;
    }
    let second = run(&mut |idx, stage| {
        let state = if is_stdin_copy_stage(idx, &pipeline.commands[idx]) {
            let mut state = base.clone();
            for (j, snap) in deltas.iter().enumerate() {
                if j != idx
                    && let Some(s) = snap
                {
                    state.merge(s.clone());
                }
            }
            state
        } else {
            all.clone()
        };
        line_links::restore(state);
        let verdict = stage();
        all.merge(line_links::snapshot());
        verdict
    });
    line_links::restore(all);
    first.combine(second)
}

fn is_stdin_copy_stage(idx: usize, cmd: &Cmd) -> bool {
    let Cmd::Simple(s) = cmd else {
        return false;
    };
    if idx == 0
        || s.words.is_empty()
        || super::functions::calls_defined_function(s)
        || s.env.iter().any(|(_, w)| super::check::has_substitution(w))
        || s.redirs.iter().any(redir_disqualifies_stdin_copy)
    {
        return false;
    }
    let (words, all_literal) = resolve_words(&s.words);
    all_literal && classify::is_stdin_copy(&words)
}

fn redir_disqualifies_stdin_copy(redir: &Redir) -> bool {
    match redir {
        Redir::Write { fd, target, .. } => *fd == 0 || super::check::has_substitution(target),
        Redir::DupFd { src, .. } => *src == 0,
        Redir::Read { .. } | Redir::ReadWrite { .. } | Redir::HereStr(_) | Redir::HereDoc { .. } => true,
    }
}

fn cmd_redirs(cmd: &Cmd) -> Option<&[Redir]> {
    match cmd {
        Cmd::Simple(s) => Some(&s.redirs),
        Cmd::Subshell { redirs, .. }
        | Cmd::BraceGroup { redirs, .. }
        | Cmd::For { redirs, .. }
        | Cmd::While { redirs, .. }
        | Cmd::Until { redirs, .. }
        | Cmd::If { redirs, .. }
        | Cmd::Case { redirs, .. }
        | Cmd::DoubleBracket { redirs, .. } => Some(redirs),
        Cmd::FunctionDef { .. } => None,
    }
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

pub(super) fn eval_concurrent_verdict(run: impl FnMut() -> Verdict) -> Verdict {
    let _conc = line_links::enter_concurrent();
    judge_twice(run, Verdict::combine, || Verdict::Denied)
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
    sources
        .iter()
        .all(|src| line_links::is_untouched(src) && (is_plain_file(src) || is_link_free_folder(src, &mut budget)))
}

fn is_plain_file(src: &str) -> bool {
    if line_links::is_plain_file_on_line(src) {
        return true;
    }
    line_links::disk_path_for_exemption(src, false)
        .is_some_and(|disk| std::fs::symlink_metadata(disk).is_ok_and(|m| m.file_type().is_file()))
}

fn is_link_free_folder(src: &str, remaining: &mut usize) -> bool {
    let Some(disk) = line_links::disk_path_for_exemption(src, true) else {
        return false;
    };
    if !std::fs::symlink_metadata(&disk).is_ok_and(|m| m.file_type().is_dir()) {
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
