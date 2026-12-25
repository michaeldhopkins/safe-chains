//! The deny, ask, or deferred answer for a gated command.

use safe_chains::targets::{self, HookFormat};
use safe_chains::verdict::Verdict;

use crate::HOW_IT_WORKS_URL;

pub(super) fn gated_response(
    format: &dyn HookFormat,
    input: &targets::HookInput,
    explanation: &safe_chains::cst::Explanation,
    threshold: safe_chains::SafetyLevel,
    engine_level: Option<&'static safe_chains::engine::level::Level>,
    deny_unapproved: bool,
    confined_unknown: bool,
) -> targets::HookResponse {
    // GATED command. What the hook emits depends on the harness's capabilities
    // (docs/design/harness-capability-model.md):
    //  - Deny (e.g. Codex): no interactive approval, so VETO it (silence would just run it — its
    //    sandbox even permits broad reads). Escape valve is a config-level exception.
    //  - Ask  (e.g. Antigravity): escalate to an in-the-moment human prompt.
    //  - Defer (e.g. Claude): fall through to context/nudge/silent so the harness's own prompt decides.
    // When the command was gated because it reaches OUTSIDE the workspace, fold that specific reason
    // into the Deny/Ask message so the human/model sees *why* — Defer surfaces it via render_context
    // below, but Deny/Ask exit here, so without this they'd get only the generic reason.
    let kind = command_gate_kind(&input.command, explanation, threshold, engine_level);
    let boundary = !confined_unknown && kind == safe_chains::explain_fix::gate::GateKind::Boundary;
    let overreach = safe_chains::workspace_overreach(&input.command).map(|(path, reason)| {
        let approved =
            |c: &str| matches!(safe_chains::explain_with_coverage_at_level(c, engine_level).overall, Verdict::Allowed(l) if l <= threshold);
        (path, reason.settled(&input.command, &approved))
    });
    let overreach_why = overreach
        .as_ref()
        .map(|(path, reason)| if boundary { reason.for_boundary(path) } else { reason.message(path) });
    let speak = |emitted| {
        if boundary { safe_chains::refusal::Outcome::Boundary } else { emitted }
    };
    match gated_policy(format, kind, input.permission_mode.as_deref()) {
        safe_chains::targets::GatedPolicy::Deny => {
            // The copy follows what we EMIT, not which harness this is: here we emit deny and the
            // harness honours it, so "the command did not run" is accurate. On the Ask arm below
            // the same refusal must not say that. A boundary says it did not run either, and that
            // nothing the agent can change will lift the limit. See docs/design/refusal-copy.md rule 1.
            // No `HOW_IT_WORKS_URL` appended. The builder already closes with the issues link for an
            // unknown command, and two trailing URLs read as boilerplate — the reader skips both.
            // The reach cause carries its own remedy in `ReachReason::message`, except a boundary,
            // whose reason does not suggest a config change.
            let reason = refusal_message(
                speak(safe_chains::refusal::Outcome::DidNotRun),
                overreach_why.as_deref(),
                &input.command,
                explanation,
                engine_level,
                confined_unknown,
            );
            return format.render_deny(&with_folder_remedy(format, &input.command, threshold, engine_level, confined_unknown, reason));
        }
        safe_chains::targets::GatedPolicy::Ask => {
            if deny_unapproved {
                return targets::HookResponse { stdout: String::new(), exit_code: 1 };
            }
            // Same refusal, different EMISSION: the harness will run its own approval flow, so
            // this must not claim the command was stopped. A boundary still tells the agent the
            // limit is deliberate and to stop.
            // No `HOW_IT_WORKS_URL` appended. The builder already closes with the issues link for an
            // unknown command, and two trailing URLs read as boilerplate — the reader skips both.
            // The reach cause carries its own remedy in `ReachReason::message`, except a boundary,
            // whose reason does not suggest a config change.
            let reason = refusal_message(
                speak(safe_chains::refusal::Outcome::GoesToHuman),
                overreach_why.as_deref(),
                &input.command,
                explanation,
                engine_level,
                confined_unknown,
            );
            return format.render_ask(&with_folder_remedy(format, &input.command, threshold, engine_level, confined_unknown, reason));
        }
        safe_chains::targets::GatedPolicy::Defer => {
            if deny_unapproved {
                return targets::HookResponse { stdout: String::new(), exit_code: 1 };
            }
        }
    }

    finish_deferred(format, &input.command, explanation, engine_level, overreach, boundary, overreach_why.as_deref())
}

fn with_folder_remedy(
    format: &dyn HookFormat,
    command: &str,
    threshold: safe_chains::SafetyLevel,
    engine_level: Option<&'static safe_chains::engine::level::Level>,
    confined_unknown: bool,
    reason: String,
) -> String {
    match format
        .folder_remedy()
        .filter(|_| !confined_unknown && refused_for_unknown_folder(command, threshold, engine_level))
    {
        Some(remedy) => format!("{reason} {remedy}"),
        None => reason,
    }
}

fn refused_for_unknown_folder(
    command: &str,
    threshold: safe_chains::SafetyLevel,
    engine_level: Option<&'static safe_chains::engine::level::Level>,
) -> bool {
    if !safe_chains::pathctx::cwd().is_some_and(|cwd| safe_chains::pathctx::folder::is_unknown(&cwd)) {
        return false;
    }
    let dir = match safe_chains::pathctx::root() {
        safe_chains::pathctx::Root::Known(root) if !root.is_empty() && !safe_chains::pathctx::folder::is_unknown(&root) => root,
        safe_chains::pathctx::Root::Known(_) | safe_chains::pathctx::Root::Unknown => "/safe-chains-named-folder".to_string(),
    };
    let _ctx =
        safe_chains::pathctx::enter(safe_chains::pathctx::PathCtx::new(Some(dir.clone()), safe_chains::pathctx::Root::Known(dir), None));
    let _folder = safe_chains::pathctx::folder::clear();
    safe_chains::command_verdict_ceilinged(command, threshold, engine_level).is_allowed()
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
        let reason = refusal_message(safe_chains::refusal::Outcome::Boundary, boundary_why, command, explanation, engine_level, false);
        return format.render_context(&reason);
    }
    // Every segment refused used to stay silent, and a mixed chain named the allowed segment
    // without a fix. Several refused segments are what the reader can act on.
    if several_refused(explanation) {
        let reason = refusal_message(safe_chains::refusal::Outcome::GoesToHuman, None, command, explanation, engine_level, false);
        return format.render_context(&reason);
    }

    if explanation.should_surface() {
        return format.render_context(&explanation.render_context());
    }

    // Outside the workspace: say so, and how to allow it, instead of a silent prompt. Harnesses
    // without additionalContext degrade to a plain prompt.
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
) -> String {
    if several_refused(explanation) {
        let fixes = safe_chains::explain_fix::fixes_for(command, explanation, engine_level);
        return safe_chains::refusal::render_many(outcome, &fixes);
    }
    safe_chains::refusal::Refusal { outcome, cause: refusal_cause(overreach_why, command, engine_level, confined_unknown) }.render()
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
