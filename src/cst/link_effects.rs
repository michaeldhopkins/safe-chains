//! What commands on a line may create, copy, or move links, recorded into
//! `crate::pathctx::line_links` so later paths on the same line cannot trust them.

mod classify;

use std::collections::VecDeque;
use std::path::PathBuf;

use super::{Cmd, ListOp, Redir, Script, SimpleCmd, Word, WordPart, WriteMode};
use crate::pathctx::line_links;
use classify::{LinkEffect, TransferKind, classify_words};

const MAX_COPY_WALK_ENTRIES: usize = 2_000;

pub(super) fn record_simple(cmd: &SimpleCmd, ran_inner: bool) {
    record_plain_redirects(&cmd.redirs);
    if cmd.words.is_empty() || (ran_inner && super::functions::calls_defined_function(cmd)) {
        return;
    }
    let all_literal = cmd.words.iter().all(word_is_literal_path);
    for words in expanded_invocations(&cmd.words) {
        match classify_words(&words, !ran_inner) {
            LinkEffect::None => {}
            LinkEffect::Unpinned { moved } => {
                line_links::record_unpinned();
                if moved {
                    line_links::record_moved_any();
                }
            }
            LinkEffect::Transfer { dest, sources, kind } => {
                if all_literal && !line_links::is_concurrent() && is_exempt(&sources, kind) {
                    continue;
                }
                line_links::record_named(&dest);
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
}

pub(super) fn record_plain_redirects(redirs: &[Redir]) {
    if line_links::is_concurrent() {
        return;
    }
    for r in redirs {
        if let Redir::Write { target, mode: WriteMode::Truncate | WriteMode::Clobber | WriteMode::TruncateBoth, .. } = r
            && word_is_literal_path(target)
        {
            line_links::record_plain_file(&target.eval());
        }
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

fn word_is_literal_path(word: &Word) -> bool {
    !word.0.is_empty() && word.0.iter().all(part_is_literal) && word.expand().len() == 1 && !word.eval().contains(['$', '*', '?', '['])
}

fn part_is_literal(part: &WordPart) -> bool {
    match part {
        WordPart::Lit(s) => !s.contains(['$', '*', '?', '[']),
        WordPart::SQuote(_) | WordPart::Escape(_) | WordPart::AnsiC(_) => true,
        WordPart::DQuote(inner) => inner.0.iter().all(|p| match p {
            WordPart::Lit(s) => !s.contains('$'),
            WordPart::Escape(_) => true,
            _ => false,
        }),
        WordPart::CmdSub(_) | WordPart::ProcSub(_) | WordPart::Backtick(_) | WordPart::Arith(_) => false,
    }
}

fn is_exempt(sources: &[String], kind: TransferKind) -> bool {
    if sources.is_empty() {
        return false;
    }
    match kind {
        TransferKind::Link => false,
        TransferKind::Move => sources.iter().all(|src| is_plain_file(src)),
        TransferKind::Copy => {
            let mut budget = MAX_COPY_WALK_ENTRIES;
            sources.iter().all(|src| is_plain_file(src) || is_link_free_folder(src, &mut budget))
        }
    }
}

fn is_plain_file(src: &str) -> bool {
    if line_links::is_plain_file_on_line(src) {
        return true;
    }
    if !line_links::is_untouched(src, false) {
        return false;
    }
    let Some(disk) = line_links::disk_path_for_exemption(src, false) else {
        return false;
    };
    std::fs::symlink_metadata(disk).is_ok_and(|meta| meta.file_type().is_file())
}

fn is_link_free_folder(src: &str, remaining: &mut usize) -> bool {
    if !line_links::is_untouched(src, true) {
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

fn expanded_invocations(words: &[Word]) -> Vec<Vec<String>> {
    let per_word: Vec<Vec<String>> = words.iter().map(Word::expand).collect();
    if !per_word.iter().any(|alts| alts.len() > 1) {
        return vec![per_word.into_iter().filter_map(|mut v| v.pop()).collect()];
    }
    let mut out = vec![Vec::new()];
    for alts in per_word {
        let mut next = Vec::new();
        for prefix in &out {
            for alt in &alts {
                let mut copy = prefix.clone();
                copy.push(alt.clone());
                next.push(copy);
                if next.len() >= 16 {
                    return vec![words.iter().map(Word::eval).collect()];
                }
            }
        }
        out = next;
    }
    out
}
