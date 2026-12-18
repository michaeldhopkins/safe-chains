//! The runtime hook: reading a harness's JSON envelope off stdin and answering in its dialect.
//!
//! The binary's half. `safe_chains::targets` knows each harness's format and what it can be told;
//! this drives one request through it — install the directory context, classify, log, and emit the
//! allow / deny / ask / context the harness understands.
//!
//! Split out of `main.rs` when the file-length gate went in: `main.rs` was over the limit, and the
//! hook is a self-contained surface that shares nothing with argument parsing but `process::exit`.

use std::io::{self, Read, Write};
use std::process;

use safe_chains::pathctx::anchor::FolderLevel;
use safe_chains::targets::{self, HookFormat};
use safe_chains::verdict::Verdict;

use crate::HOW_IT_WORKS_URL;

pub fn run_hook_for(
    target_name: &str,
    log_mode: safe_chains::decisionlog::Mode,
    unknown_folder: Option<FolderLevel>,
    sandboxed: bool,
) -> ! {
    let Some(target) = targets::find(target_name) else {
        eprintln!("Unknown tool: {target_name}. Run with --list-tools to see candidates.");
        process::exit(1);
    };
    let Some(default_format) = target.hook_format() else {
        eprintln!("{}: this target does not use a runtime hook (config-only integration).", target.display_name());
        process::exit(1);
    };
    let buf = read_stdin_or_abstain();
    // A harness that sends several hook events to the one command (Codex: PreToolUse and
    // PermissionRequest) is answered in the shape of the event the envelope names.
    let format = target.hook_format_for(&buf).unwrap_or(default_format);
    run_hook_on(format, target_name, &buf, log_mode, unknown_folder, sandboxed);
}

fn read_stdin_or_abstain() -> String {
    let mut buf = String::new();
    if io::stdin().read_to_string(&mut buf).is_err() {
        process::exit(0);
    }
    buf
}

/// The "outside the working directory" clause, NAMING the cwd when the harness reported one — so a
/// directory MISMATCH (the agent was launched from the wrong repo, a common and easy-to-forget
/// mistake) is visible in the message. Without naming it, the user can't tell "I meant to be
/// elsewhere" from "this command genuinely overreaches".
pub fn run_hook_format(format: &dyn HookFormat, target_name: &str, log_mode: safe_chains::decisionlog::Mode) -> ! {
    let buf = read_stdin_or_abstain();
    run_hook_on(format, target_name, &buf, log_mode, None, false);
}

fn run_hook_on(
    format: &dyn HookFormat,
    target_name: &str,
    buf: &str,
    log_mode: safe_chains::decisionlog::Mode,
    unknown_folder: Option<FolderLevel>,
    sandboxed: bool,
) -> ! {
    // Claude's own permission files are trust ONLY when Claude is the harness being served.
    // Every other target gets safe-chains' own classification and nothing borrowed.
    if target_name == "claude" {
        safe_chains::trust_claude_config();
    }

    let Ok(input) = format.parse_input(buf) else {
        process::exit(0);
    };

    // HP-19: install the harness cwd/root so relative paths resolve against the real
    // directory for the whole evaluation (verdict and explainer). `evaluation_dirs` owns the
    // defaults, including a harness whose reported cwd is not where the command runs.
    let (cwd, root) = targets::evaluation_dirs(format, &input);
    let _ctx = safe_chains::pathctx::enter(safe_chains::pathctx::PathCtx { cwd, root, session_id: input.session_id.clone() });
    // A call whose own directory could not be read (`targets::declared_cwd`) leaves the project
    // root as the only folder the harness named: it is kept as a hint, never as where the command runs.
    let cwd_unplaced = input.cwd.as_deref() == Some(targets::UNKNOWN_WORKDIR);
    match (cwd_unplaced, &input.root) {
        (true, Some(root)) => safe_chains::pathctx::note_reported_cwd(Some(root.clone()), false),
        _ => safe_chains::pathctx::note_reported_cwd(input.cwd.clone(), format.cwd_is_the_commands()),
    }
    // Only a caller that declares its commands run in a sandbox (`--sandboxed`) may honour `repository_roots`.
    let _sandboxed = sandboxed.then(safe_chains::pathctx::consumer::enter_sandboxed_consumer);
    let _folder = targets::unknown_folder_level(format, unknown_folder).map(safe_chains::pathctx::folder::enter);
    // The auto-approve ceiling comes from the write-protected user config (`~/.config/safe-chains.toml`,
    // `level = "…"`). Absent → the default developer band. An UPPER level (network-admin) RAISES it —
    // git push / bulk-object-read become reachable; a LOWER level (reader/editor) TIGHTENS it — a read-
    // only or no-destroy plan, gating writes the default would allow. Both funnel through the same
    // `<= threshold` gate as the CLI's `--level`. The pathctx (cwd/root) is already installed above.
    let (threshold, engine_level) = safe_chains::configured_hook_ceiling();
    let verdict = safe_chains::command_verdict_ceilinged(&input.command, threshold, engine_level);

    // The decision log (`--log` / `--log-everything`, off otherwise). Recorded at each point an
    // outcome becomes FINAL, never before: the coverage fallback below can still turn a denial into
    // an approval, so a single call up here would mislabel every command the user's own grants
    // cover. `record` checks the mode before building anything, so under `--log` the two approval
    // sites cost a comparison.
    // The level in force, in the SAME vocabulary `--explain` uses. Taking `threshold.to_string()`
    // here recorded the legacy band name (`safe-write`) for a run `--explain` called `developer`.
    let log_level = engine_level.map_or_else(|| safe_chains::engine::bridge::default_band_top_name().to_string(), |l| l.name.clone());
    let log_ctx = safe_chains::decisionlog::Context {
        command: &input.command,
        cwd: input.cwd.as_deref(),
        root: input.root.as_deref(),
        session_id: input.session_id.as_deref(),
        harness: target_name,
        level: &log_level,
    };
    use safe_chains::decisionlog::{Outcome as LogOutcome, record as log_decision};

    // `respond` owns the grant rule, including that a BLANK command grants nothing: it classifies
    // as inert, but inert-about-nothing is not something to approve. Routed through the shared seam
    // so the rule cannot be bypassed by reaching for `render_response` directly.
    if let Some(response) = targets::respond(format, &input.command, verdict) {
        log_decision(log_mode, LogOutcome::Allowed, &log_ctx, None);
        let _ = io::stdout().write_all(response.stdout.as_bytes());
        process::exit(response.exit_code);
    }
    if verdict.is_allowed() {
        // Allowed but not GRANTABLE (a blank command): safe-chains says nothing and the harness
        // decides. Recorded as an abstain rather than an approval, because that is what it is —
        // `may_grant` exists precisely because approving nothing is not an approval.
        log_decision(log_mode, LogOutcome::Abstained, &log_ctx, None);
        process::exit(0);
    }

    // Coverage fallback: the built-in/pattern classifier (also honoring the user's own
    // `~/.claude/settings.json` `permissions.allow` grants), computed UNDER the configured engine level
    // so a covered command respects that level's rule (an `editor` plan's forbidden worktree destroy
    // classifies denied here too). Its REAL level in `overall` is then held under the SAME `<=
    // threshold` ceiling — so a lower `level` (reader) can't have the write it just gated re-admitted.
    // At the default band both are no-ops (no engine level, coverage `<= SafeWrite`).
    let _budget = safe_chains::enter_classify_budget(&input.command);
    let explanation = safe_chains::explain_with_coverage_at_level(&input.command, engine_level);

    if let Verdict::Allowed(level) = explanation.overall
        && level <= threshold
    {
        // Through `respond`, like the first grant: on a harness whose safe answer is a real grant
        // (Codex's PermissionRequest), this is one too.
        if let Some(response) = targets::respond(format, &input.command, Verdict::Allowed(level)) {
            log_decision(log_mode, LogOutcome::Allowed, &log_ctx, Some(&explanation));
            let _ = io::stdout().write_all(response.stdout.as_bytes());
            process::exit(response.exit_code);
        }
    }

    // Past this point every exit is a non-approval — Deny, Ask, a surfaced explanation, the
    // overreach nudge, or a silent fall-through to the harness's own prompt. They differ in what
    // the HARNESS is told, not in what safe-chains decided, so the log records once here rather
    // than at each of the five. A parse failure is kept distinct: it is a correct refusal, but a
    // RISE in them is how a parser regression shows up in the field, and nothing else surfaces it.
    let outcome = if explanation.parsed { LogOutcome::Denied } else { LogOutcome::Unparseable };
    log_decision(log_mode, outcome, &log_ctx, Some(&explanation));

    // GATED command. What the hook emits depends on the harness's capabilities
    // (docs/design/harness-capability-model.md):
    //  - Deny (e.g. Codex): no interactive approval, so VETO it (silence would just run it — its
    //    sandbox even permits broad reads). Escape valve is a config-level exception.
    //  - Ask  (e.g. Antigravity): escalate to an in-the-moment human prompt.
    //  - Defer (e.g. Claude): fall through to context/nudge/silent so the harness's own prompt decides.
    // When the command was gated because it reaches OUTSIDE the workspace, fold that specific reason
    // into the Deny/Ask message so the human/model sees *why* — Defer surfaces it via render_context
    // below, but Deny/Ask exit here, so without this they'd get only the generic reason.
    let overreach = safe_chains::workspace_overreach(&input.command).map(|(path, reason)| {
        let approved =
            |c: &str| matches!(safe_chains::explain_with_coverage_at_level(c, engine_level).overall, Verdict::Allowed(l) if l <= threshold);
        (path, reason.settled(&input.command, &approved))
    });
    let overreach_why = overreach.as_ref().map(|(path, reason)| reason.message(path));
    match gated_policy(format, &input.command, &explanation, input.permission_mode.as_deref(), threshold, engine_level) {
        safe_chains::targets::GatedPolicy::Deny => {
            // The copy follows what we EMIT, not which harness this is: here we emit deny and the
            // harness honours it, so "the command did not run" is accurate. On the Ask arm below
            // the same refusal must not say that. See docs/design/refusal-copy.md rule 1.
            // No `HOW_IT_WORKS_URL` appended. The builder already closes with the issues link for an
            // unknown command, and two trailing URLs read as boilerplate — the reader skips both.
            // The reach cause carries its own remedy in `ReachReason::message`.
            let reason = refusal_message(
                safe_chains::refusal::Outcome::DidNotRun,
                overreach_why.as_deref(),
                &input.command,
                &explanation,
                engine_level,
            );
            write_and_exit(format.render_deny(&reason));
        }
        safe_chains::targets::GatedPolicy::Ask => {
            // Same refusal, different EMISSION: the harness will run its own approval flow, so
            // this must not claim the command was stopped.
            // No `HOW_IT_WORKS_URL` appended. The builder already closes with the issues link for an
            // unknown command, and two trailing URLs read as boilerplate — the reader skips both.
            // The reach cause carries its own remedy in `ReachReason::message`.
            let reason = refusal_message(
                safe_chains::refusal::Outcome::GoesToHuman,
                overreach_why.as_deref(),
                &input.command,
                &explanation,
                engine_level,
            );
            write_and_exit(format.render_ask(&reason));
        }
        safe_chains::targets::GatedPolicy::Defer => {}
    }

    finish_deferred(format, &input.command, &explanation, engine_level, overreach);
}

/// A Defer harness does not veto. Several refused segments are named here, each with its own fix.
/// One refused segment keeps the checklist, then the overreach nudge, that already shipped.
fn finish_deferred(
    format: &dyn HookFormat,
    command: &str,
    explanation: &safe_chains::cst::Explanation,
    engine_level: Option<&'static safe_chains::engine::level::Level>,
    overreach: Option<(String, safe_chains::ReachReason)>,
) -> ! {
    // Every segment refused used to stay silent, and a mixed chain named the allowed segment
    // without a fix. Several refused segments are what the reader can act on.
    if several_refused(explanation) {
        let reason = refusal_message(safe_chains::refusal::Outcome::GoesToHuman, None, command, explanation, engine_level);
        write_and_exit(format.render_context(&reason));
    }

    if explanation.should_surface() {
        write_and_exit(format.render_context(&explanation.render_context()));
    }

    // Outside the workspace: say so, and how to allow it, instead of a silent prompt. Harnesses
    // without additionalContext degrade to a plain prompt.
    if let Some((path, reason)) = overreach {
        let nudge = format!(
            "safe-chains did not auto-approve this: {}. {} {HOW_IT_WORKS_URL}",
            reason.message(&path),
            safe_chains::refusal::EXPLAIN_HINT
        );
        write_and_exit(format.render_context(&nudge));
    }

    process::exit(0);
}

fn write_and_exit(response: safe_chains::targets::HookResponse) -> ! {
    let _ = io::stdout().write_all(response.stdout.as_bytes());
    process::exit(response.exit_code);
}

/// What `format` does with this gated command. A Defer harness never splits by kind, so telling
/// the kinds apart is spared there, which is every Claude Code call.
fn gated_policy(
    format: &dyn HookFormat,
    command: &str,
    explanation: &safe_chains::cst::Explanation,
    permission_mode: Option<&str>,
    threshold: safe_chains::SafetyLevel,
    engine_level: Option<&'static safe_chains::engine::level::Level>,
) -> targets::GatedPolicy {
    if !format.splits_by_kind() {
        return format.gated_policy();
    }
    let approved =
        |c: &str| matches!(safe_chains::explain_with_coverage_at_level(c, engine_level).overall, Verdict::Allowed(l) if l <= threshold);
    let by_default = |c: &str| engine_level.is_some() && safe_chains::explain_with_coverage_at_level(c, None).is_allowed();
    format.gated_policy_for(safe_chains::explain_fix::gate::gate_kind(command, explanation, &approved, &by_default), permission_mode)
}

fn several_refused(explanation: &safe_chains::cst::Explanation) -> bool {
    explanation.parsed && explanation.segments.iter().filter(|segment| !segment.verdict.is_allowed()).count() >= 2
}

/// The refusal the hook hands the harness. One refused segment is `Refusal::render`, byte for byte.
/// Several are named in chain order, each with its own fix, including a repeat.
fn refusal_message(
    outcome: safe_chains::refusal::Outcome,
    overreach_why: Option<&str>,
    command: &str,
    explanation: &safe_chains::cst::Explanation,
    engine_level: Option<&'static safe_chains::engine::level::Level>,
) -> String {
    if several_refused(explanation) {
        let fixes = safe_chains::explain_fix::fixes_for(command, explanation, engine_level);
        return safe_chains::refusal::render_many(outcome, &fixes);
    }
    safe_chains::refusal::Refusal { outcome, cause: refusal_cause(overreach_why, command, engine_level) }.render()
}

fn refusal_cause(
    overreach_why: Option<&str>,
    command: &str,
    engine_level: Option<&'static safe_chains::engine::level::Level>,
) -> safe_chains::refusal::Cause {
    match overreach_why {
        Some(why) => safe_chains::refusal::Cause::Reach(why.to_string()),
        None => {
            let _level = engine_level.map(safe_chains::engine::bridge::enter_eval_level);
            safe_chains::refusal::Cause::for_command(command)
        }
    }
}
