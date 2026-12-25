//! The deny, ask, or deferred answer for a gated command.

use safe_chains::targets::{self, HookFormat};
use safe_chains::verdict::Verdict;

use super::{HookDecisionContext, HookOutcome};
use crate::HOW_IT_WORKS_URL;

pub(super) fn gated_response(
    ctx: &HookDecisionContext<'_>,
    input: &targets::HookInput,
    explanation: &safe_chains::cst::Explanation,
    confined_unknown: bool,
    budget: Option<Box<dyn std::any::Any>>,
) -> targets::HookResponse {
    let kind = command_gate_kind(&input.command, explanation, ctx.threshold, ctx.engine_level);
    let boundary = !confined_unknown && kind == safe_chains::explain_fix::gate::GateKind::Boundary;
    let overreach = safe_chains::workspace_overreach(&input.command).map(|(path, reason)| {
        let approved = |c: &str| {
            matches!(safe_chains::explain_with_coverage_at_level(c, ctx.engine_level).overall, Verdict::Allowed(l) if l <= ctx.threshold)
        };
        (path, reason.settled(&input.command, &approved))
    });
    let overreach_why = overreach
        .as_ref()
        .map(|(path, reason)| if boundary { reason.for_boundary(path) } else { reason.message(path) });
    let speak = |emitted| {
        if boundary { safe_chains::refusal::Outcome::Boundary } else { emitted }
    };
    drop(budget);
    match gated_policy(ctx.format, kind, input.permission_mode.as_deref()) {
        safe_chains::targets::GatedPolicy::Deny => {
            let remedy = folder_remedy_for(ctx, input, confined_unknown, boundary);
            let reason = refusal_message(
                speak(safe_chains::refusal::Outcome::DidNotRun),
                overreach_why.as_deref(),
                &input.command,
                explanation,
                ctx.engine_level,
                confined_unknown,
                remedy,
            );
            return ctx.format.render_deny(&reason);
        }
        safe_chains::targets::GatedPolicy::Ask => {
            if ctx.opts.deny_unapproved {
                return targets::HookResponse { stdout: String::new(), exit_code: 1 };
            }
            let remedy = folder_remedy_for(ctx, input, confined_unknown, boundary);
            let reason = refusal_message(
                speak(safe_chains::refusal::Outcome::GoesToHuman),
                overreach_why.as_deref(),
                &input.command,
                explanation,
                ctx.engine_level,
                confined_unknown,
                remedy,
            );
            return ctx.format.render_ask(&reason);
        }
        safe_chains::targets::GatedPolicy::Defer => {
            if ctx.opts.deny_unapproved {
                return targets::HookResponse { stdout: String::new(), exit_code: 1 };
            }
        }
    }

    finish_deferred(ctx.format, &input.command, explanation, ctx.engine_level, overreach, boundary, overreach_why.as_deref())
}

fn folder_remedy_for(
    ctx: &HookDecisionContext<'_>,
    input: &targets::HookInput,
    confined_unknown: bool,
    boundary: bool,
) -> Option<&'static str> {
    if boundary || confined_unknown {
        return None;
    }
    let remedy = ctx.format.folder_remedy()?;
    let roots = input.omitted_folder_roots().filter(|roots| !roots.is_empty())?;
    let all_approve = roots.iter().all(|root| {
        if !crate::hook_fail::has_time_for_recheck() {
            return false;
        }
        let retry = input.with_folder(root);
        let (dirs, _guard) = super::enter_hook_dirs(ctx, &retry);
        if dirs.is_confined_unknown() || safe_chains::pathctx::cwd().is_none_or(|cwd| safe_chains::pathctx::folder::is_unknown(&cwd)) {
            return false;
        }
        matches!(super::decide_in_entered_dirs(ctx, &retry, false), HookOutcome::Allowed { .. })
    });
    all_approve.then_some(remedy)
}

/// A Defer harness does not veto. Several refused segments are named here, each with its own fix.
/// One refused segment keeps the checklist, then the overreach nudge, that already shipped.
fn finish_deferred(
    format: &dyn HookFormat,
    command: &str,
    explanation: &safe_chains::cst::Explanation,
    engine_level: Option<&'static safe_chains::engine::level::Level>,
    overreach: Option<(String, safe_chains::ReachReason)>,
    boundary: bool,
    boundary_why: Option<&str>,
) -> targets::HookResponse {
    if boundary {
        let reason =
            refusal_message(safe_chains::refusal::Outcome::Boundary, boundary_why, command, explanation, engine_level, false, None);
        return format.render_context(&reason);
    }
    if several_refused(explanation) {
        let reason = refusal_message(safe_chains::refusal::Outcome::GoesToHuman, None, command, explanation, engine_level, false, None);
        return format.render_context(&reason);
    }

    if explanation.should_surface() {
        return format.render_context(&explanation.render_context());
    }

    if let Some((path, reason)) = overreach {
        let nudge = format!(
            "safe-chains did not auto-approve this: {}. {} {HOW_IT_WORKS_URL}",
            reason.message(&path),
            safe_chains::refusal::EXPLAIN_HINT
        );
        return format.render_context(&nudge);
    }

    targets::HookResponse { stdout: String::new(), exit_code: 0 }
}

/// What `format` does with this gated command. The kind is already decided. A harness that does
/// not split ignores it, so its decision stays the one `gated_policy` gave before the split.
fn gated_policy(
    format: &dyn HookFormat,
    kind: safe_chains::explain_fix::gate::GateKind,
    permission_mode: Option<&str>,
) -> targets::GatedPolicy {
    if !format.splits_by_kind() {
        return format.gated_policy();
    }
    format.gated_policy_for(kind, permission_mode)
}

fn command_gate_kind(
    command: &str,
    explanation: &safe_chains::cst::Explanation,
    threshold: safe_chains::SafetyLevel,
    engine_level: Option<&'static safe_chains::engine::level::Level>,
) -> safe_chains::explain_fix::gate::GateKind {
    let approved =
        |c: &str| matches!(safe_chains::explain_with_coverage_at_level(c, engine_level).overall, Verdict::Allowed(l) if l <= threshold);
    let by_default = |c: &str| engine_level.is_some() && safe_chains::explain_with_coverage_at_level(c, None).is_allowed();
    safe_chains::explain_fix::gate::gate_kind(command, explanation, &approved, &by_default)
}

fn several_refused(explanation: &safe_chains::cst::Explanation) -> bool {
    explanation.parsed && explanation.segments.iter().filter(|segment| !segment.verdict.is_allowed()).count() >= 2
}

/// The refusal the hook hands the harness. One refused segment is `Refusal::render`, byte for byte,
/// including a confined unknown directory. Several are named in chain order, each with its own fix,
/// including a repeat. That list is what a chain of refusals shows, and it outranks one reach sentence.
fn refusal_message(
    outcome: safe_chains::refusal::Outcome,
    overreach_why: Option<&str>,
    command: &str,
    explanation: &safe_chains::cst::Explanation,
    engine_level: Option<&'static safe_chains::engine::level::Level>,
    confined_unknown: bool,
    remedy: Option<&str>,
) -> String {
    if several_refused(explanation) {
        let fixes = safe_chains::explain_fix::fixes_for(command, explanation, engine_level);
        return safe_chains::refusal::render_many_with_remedy(outcome, &fixes, remedy);
    }
    safe_chains::refusal::Refusal { outcome, cause: refusal_cause(overreach_why, command, engine_level, confined_unknown) }
        .render_with_remedy(remedy)
}

fn refusal_cause(
    overreach_why: Option<&str>,
    command: &str,
    engine_level: Option<&'static safe_chains::engine::level::Level>,
    confined_unknown: bool,
) -> safe_chains::refusal::Cause {
    match overreach_why {
        Some(why) => safe_chains::refusal::Cause::Reach(why.to_string()),
        None if confined_unknown => {
            safe_chains::refusal::Cause::Reach("its working directory is missing, unreadable, or outside the configured root".to_string())
        }
        None => {
            let _level = engine_level.map(safe_chains::engine::bridge::enter_eval_level);
            safe_chains::refusal::Cause::for_command(command)
        }
    }
}
