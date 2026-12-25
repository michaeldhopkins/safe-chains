//! What commands on a line may create, copy, move, or unpack links, recorded into
//! `crate::pathctx::line_links` so later paths on the same line cannot trust them.

mod classify;
mod opaque_cmds;

use super::{Cmd, Pipeline, Script, SimpleCmd, Word};
use crate::pathctx::line_links::{self, LineLinks};
pub(crate) use classify::{LinkEffect, classify_words, inline_shell_script};

pub(super) fn record_simple(cmd: &SimpleCmd, ran_inner: bool) {
    if cmd.words.is_empty() {
        return;
    }
    if ran_inner && super::functions::calls_defined_function(cmd) {
        return;
    }
    for words in expanded_invocations(&cmd.words) {
        if !ran_inner && let Some(inner) = inline_shell_script(&words) {
            if let Some(script) = super::parse(&inner) {
                scan_script(&script);
            } else {
                line_links::record_opaque_anywhere();
            }
            continue;
        }
        apply_effect(classify_words(&words));
    }
}

pub(super) fn apply_effect(effect: LinkEffect) {
    match effect {
        LinkEffect::None => {}
        LinkEffect::Named(dests) => {
            for dest in dests {
                line_links::record_named(&dest);
            }
        }
        LinkEffect::UnpinnedNamed => line_links::record_unpinned(),
        LinkEffect::OpaqueIn(dir) => line_links::record_opaque_in(dir.as_deref()),
        LinkEffect::OpaqueAnywhere => line_links::record_opaque_anywhere(),
    }
}

pub(super) fn scan_script(script: &Script) {
    let mut seen = Vec::new();
    scan_script_depth(script, super::check::MAX_CD_SCAN_DEPTH, &mut seen);
}

fn scan_script_depth(script: &Script, depth: usize, seen: &mut Vec<String>) {
    for stmt in &script.0 {
        for cmd in &stmt.pipeline.commands {
            scan_cmd_depth(cmd, depth, seen);
        }
    }
}

fn scan_cmd_depth(cmd: &Cmd, depth: usize, seen: &mut Vec<String>) {
    let Some(depth) = depth.checked_sub(1) else {
        line_links::record_opaque_anywhere();
        return;
    };
    match cmd {
        Cmd::Simple(s) => {
            if s.words.is_empty() {
                return;
            }
            let name = s.words[0].eval();
            if let Some(body) = super::check::lookup_function(&name) {
                let key = s.words.iter().map(Word::eval).collect::<Vec<_>>().join(" ");
                if !seen.contains(&key) {
                    seen.push(key);
                    let written = super::functions::body_as_called(s, &body);
                    scan_script_depth(written.as_ref().unwrap_or(&body), depth, seen);
                }
                return;
            }
            for words in expanded_invocations(&s.words) {
                if let Some(inner) = inline_shell_script(&words) {
                    if let Some(script) = super::parse(&inner) {
                        scan_script_depth(&script, depth, seen);
                    } else {
                        line_links::record_opaque_anywhere();
                    }
                } else {
                    apply_effect(classify_words(&words));
                }
            }
        }
        Cmd::Subshell { body, .. } | Cmd::BraceGroup { body, .. } | Cmd::For { body, .. } => scan_script_depth(body, depth, seen),
        Cmd::While { cond, body, .. } | Cmd::Until { cond, body, .. } => {
            scan_script_depth(cond, depth, seen);
            scan_script_depth(body, depth, seen);
        }
        Cmd::If { branches, else_body, .. } => {
            for b in branches {
                scan_script_depth(&b.cond, depth, seen);
                scan_script_depth(&b.body, depth, seen);
            }
            if let Some(eb) = else_body {
                scan_script_depth(eb, depth, seen);
            }
        }
        Cmd::Case { arms, .. } => {
            for arm in arms {
                scan_script_depth(&arm.body, depth, seen);
            }
        }
        Cmd::FunctionDef { .. } | Cmd::DoubleBracket { .. } => {}
    }
}

/// Evaluate one statement across one or more candidate working directories, keeping the pre-statement
/// `LineLinks` identical for each candidate and merging all produced effects afterwards.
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

/// Evaluate each stage of a multi-stage pipeline with sibling stages' link effects visible
/// (stages run concurrently in Unix), while never tainting a stage with its own effects.
pub(super) fn eval_multi_stage_pipeline<T>(
    pipeline: &Pipeline,
    mut judge_stage: impl FnMut(usize, &Cmd) -> T,
    mut combine: impl FnMut(T, T) -> T,
    init: T,
) -> T {
    let base = line_links::snapshot();
    let stage_effects: Vec<LineLinks> = pipeline
        .commands
        .iter()
        .map(|cmd| {
            line_links::clear();
            let mut seen = Vec::new();
            scan_cmd_depth(cmd, super::check::MAX_CD_SCAN_DEPTH, &mut seen);
            line_links::snapshot()
        })
        .collect();
    let mut after_all = base.clone();
    let mut acc = init;
    for (stage, cmd) in pipeline.commands.iter().enumerate() {
        let mut for_stage = base.clone();
        for (other, fx) in stage_effects.iter().enumerate() {
            if other != stage {
                for_stage.merge(fx.clone());
            }
        }
        line_links::restore(for_stage);
        let res = judge_stage(stage, cmd);
        after_all.merge(line_links::snapshot());
        acc = combine(acc, res);
    }
    line_links::restore(after_all);
    acc
}

/// Evaluate mutually exclusive branches (`case` arms) from the same snapshot and merge all produced
/// effects once all branches finish.
pub(super) fn eval_branches<I, T>(items: I, mut judge: impl FnMut(I::Item) -> T, mut combine: impl FnMut(T, T) -> T, init: T) -> T
where
    I: IntoIterator,
{
    let base = line_links::snapshot();
    let mut after = base.clone();
    let mut acc = init;
    for item in items {
        line_links::restore(base.clone());
        let res = judge(item);
        after.merge(line_links::snapshot());
        acc = combine(acc, res);
    }
    line_links::restore(after);
    acc
}

fn expanded_invocations(words: &[Word]) -> Vec<Vec<String>> {
    let per_word: Vec<Vec<String>> = words.iter().map(Word::expand).collect();
    let has_branch = per_word.iter().any(|alts| alts.len() > 1);
    if !has_branch {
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
