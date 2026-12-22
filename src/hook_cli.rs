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
use safe_chains::targets::{self, HookFormat, RefusalCause};
use safe_chains::verdict::Verdict;

use crate::HOW_IT_WORKS_URL;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HookMode {
    Classify,
    PrintCwd,
}

pub struct HookOptions {
    pub log_mode: safe_chains::decisionlog::Mode,
    pub level: Option<(safe_chains::SafetyLevel, Option<&'static safe_chains::engine::level::Level>)>,
    pub unknown_folder: Option<FolderLevel>,
    pub sandboxed: bool,
    pub deny_unapproved: bool,
    pub root: Option<String>,
    pub mode: HookMode,
}

pub fn run_hook_for(target_name: &str, opts: HookOptions) -> ! {
    let Some(target) = targets::find(target_name) else {
        eprintln!("Unknown tool: {target_name}. Run with --list-tools to see candidates.");
        process::exit(1);
    };
    let Some(default_format) = target.hook_format() else {
        eprintln!("{}: this target does not use a runtime hook (config-only integration).", target.display_name());
        process::exit(1);
    };
    if opts.mode == HookMode::PrintCwd {
        let buf = crate::hook_fail::read_stdin(None);
        let format = target.hook_format_for(&buf).unwrap_or(default_format);
        let accepted = format.parse_dirs_input(&buf).ok().and_then(|input| {
            targets::hook_dirs(format, &input, opts.root.as_deref())
                .accepted_cwd()
                .map(|c| c.as_str().to_string())
        });
        let out = serde_json::json!({ "cwd": accepted }).to_string();
        let _ = io::stdout().write_all(format!("{out}\n").as_bytes());
        process::exit(0);
    }
    if opts.deny_unapproved && target.hook_format_for_mode("", true).is_none() {
        eprintln!("{}: this target does not support --deny-unapproved.", target.display_name());
        process::exit(1);
    }
    if target_name == "antigravity" {
        run_antigravity(target.as_ref(), &opts);
    }
    let buf = crate::hook_fail::read_stdin(Some(default_format));
    // Armed before format selection so a panic inside `hook_format_for` still refuses.
    // The event's own format replaces this when selection returns.
    arm_failure_deny(default_format);
    #[cfg(any(test, feature = "test-home"))]
    if std::env::var_os("SAFE_CHAINS_TEST_PANIC_FORMAT").is_some() {
        let command = &buf;
        panic!("format selection panicked: {command}");
    }
    let Some(format) = target.hook_format_for_mode(&buf, opts.deny_unapproved) else {
        eprintln!("{}: this hook event does not support --deny-unapproved.", target.display_name());
        process::exit(1);
    };
    run_hook_on(format, target_name, &buf, &opts);
}

fn run_antigravity(target: &dyn targets::Target, opts: &HookOptions) -> ! {
    use safe_chains::targets::agy::EnvelopeJudgment;
    let format = target.hook_format_for_mode("", opts.deny_unapproved).expect("antigravity hook format");
    arm_failure_deny(format);
    let mut bytes = Vec::new();
    match safe_chains::targets::agy::judge_envelope(io::stdin().read_to_end(&mut bytes).map(|_| bytes.as_slice())) {
        EnvelopeJudgment::Silent => process::exit(0),
        EnvelopeJudgment::Unreadable => antigravity_exit(safe_chains::targets::agy::unreadable_response(format)),
        EnvelopeJudgment::Ready(ready) => classify_hook(format, "antigravity", safe_chains::targets::agy::input_from(ready), opts),
    }
}

fn antigravity_exit(response: targets::HookResponse) -> ! {
    let _ = io::stdout().write_all(response.stdout.as_bytes());
    process::exit(response.exit_code);
}

fn arm_failure_deny(format: &dyn HookFormat) {
    crate::hook_fail::arm(format.render_failure(RefusalCause::Crashed));
}

#[cfg(any(test, feature = "test-home"))]
fn panic_if_the_classify_seam_is_set(command: &str) {
    if std::env::var_os("SAFE_CHAINS_TEST_PANIC_CLASSIFY").is_some() {
        panic!("classification panicked: {command}");
    }
}

/// The "outside the working directory" clause, NAMING the cwd when the harness reported one — so a
/// directory MISMATCH (the agent was launched from the wrong repo, a common and easy-to-forget
/// mistake) is visible in the message. Without naming it, the user can't tell "I meant to be
/// elsewhere" from "this command genuinely overreaches".
pub fn run_hook_format(format: &dyn HookFormat, target_name: &str, log_mode: safe_chains::decisionlog::Mode) -> ! {
    let buf = crate::hook_fail::read_stdin(Some(format));
    let opts = HookOptions {
        log_mode,
        level: None,
        unknown_folder: None,
        sandboxed: false,
        deny_unapproved: false,
        root: None,
        mode: HookMode::Classify,
    };
    run_hook_on(format, target_name, &buf, &opts);
}

fn run_hook_on(format: &dyn HookFormat, target_name: &str, buf: &str, opts: &HookOptions) -> ! {
    arm_failure_deny(format);
    let input = crate::hook_fail::parsed_or_refuse(format, buf);
    classify_hook(format, target_name, input, opts)
}

fn classify_hook(format: &dyn HookFormat, target_name: &str, input: targets::HookInput, opts: &HookOptions) -> ! {
    arm_failure_deny(format);
    // Claude's own permission files are trust ONLY when Claude is the harness being served.
    // Every other target gets safe-chains' own classification and nothing borrowed.
    if target_name == "claude" {
        safe_chains::trust_claude_config();
    }
    // Antigravity installs the named workspace root only. None named reads no project file.
    // A named root that cannot be used asks, and does not fall back to this process's directory.
    if target_name == "antigravity"
        && safe_chains::registry::install_project_search(input.named_root()) == safe_chains::registry::ProjectRoot::Unusable
    {
        antigravity_exit(safe_chains::targets::agy::unreadable_response(format));
    }

    // HP-19: decide the harness cwd/root once via `hook_dirs` so PathCtx, note_reported_cwd,
    // and the decision log all read from the same authority.
    let dirs = targets::hook_dirs(format, &input, opts.root.as_deref());
    let confined_unknown = dirs.is_confined_unknown();
    let _ctx = safe_chains::pathctx::enter(dirs.path_ctx(input.session_id.clone()));
    let (reported, runs_there) = dirs.reported_cwd();
    safe_chains::pathctx::note_reported_cwd(reported, runs_there);
    // Only a caller that declares its commands run in a sandbox (`--sandboxed`) may honour `repository_roots`.
    let _sandboxed = opts.sandboxed.then(safe_chains::pathctx::consumer::enter_sandboxed_consumer);
    let _folder = targets::unknown_folder_level(format, opts.unknown_folder).map(safe_chains::pathctx::folder::enter);
    // The auto-approve ceiling comes from the write-protected user config (`~/.config/safe-chains.toml`,
    // `level = "…"`). Absent → the default developer band. An UPPER level (network-admin) RAISES it —
    // git push / bulk-object-read become reachable; a LOWER level (reader/editor) TIGHTENS it — a read-
    // only or no-destroy plan, gating writes the default would allow. Both funnel through the same
    // `<= threshold` gate as the CLI's `--level`. The pathctx (cwd/root) is already installed above.
    let (threshold, engine_level) = opts.level.unwrap_or_else(safe_chains::configured_hook_ceiling);
    // `cargo test` spawns this binary without `cfg(test)`. The `test-home` feature is what that
    // build turns on, and a release build leaves it off, so the variable exists only there.
    #[cfg(any(test, feature = "test-home"))]
    panic_if_the_classify_seam_is_set(&input.command);
    let verdict =
        if confined_unknown { Verdict::Denied } else { safe_chains::command_verdict_ceilinged(&input.command, threshold, engine_level) };

    // The decision log (`--log` / `--log-everything`, off otherwise). Recorded at each point an
    // outcome becomes FINAL, never before: the coverage fallback below can still turn a denial into
    // an approval, so a single call up here would mislabel every command the user's own grants
    // cover. `record` checks the mode before building anything, so under `--log` the two approval
    // sites cost a comparison.
    // The level in force, in the SAME vocabulary `--explain` uses. Taking `threshold.to_string()`
    // here recorded the legacy band name (`safe-write`) for a run `--explain` called `developer`.
    let log_level = engine_level.map_or_else(|| safe_chains::engine::bridge::default_band_top_name().to_string(), |l| l.name.clone());
    let (log_cwd, log_root) = dirs.log_dirs();
    let log_ctx = safe_chains::decisionlog::Context {
        command: &input.command,
        cwd: log_cwd,
        root: log_root,
        session_id: input.session_id.as_deref(),
        harness: target_name,
        level: &log_level,
    };
    use safe_chains::decisionlog::{Outcome as LogOutcome, record as log_decision};

    // `respond` owns the grant rule, including that a BLANK command grants nothing: it classifies
    // as inert, but inert-about-nothing is not something to approve. Routed through the shared seam
    // so the rule cannot be bypassed by reaching for `render_response` directly.
    if let Some(response) = targets::respond(format, &input.command, verdict) {
        log_decision(opts.log_mode, LogOutcome::Allowed, &log_ctx, None);
        let _ = io::stdout().write_all(response.stdout.as_bytes());
        process::exit(response.exit_code);
    }
    if verdict.is_allowed() {
        // Allowed but not GRANTABLE (a blank command, or a folder the hook cannot vouch for): it
        // is recorded as an abstain, because approving nothing is not an approval, and the format
        // answers. By default that is silence and the harness decides; a harness that fails
        // closed refuses, since to it silence is an allow.
        log_decision(opts.log_mode, LogOutcome::Abstained, &log_ctx, None);
        crate::hook_fail::emit_abstain(
            format,
            "safe-chains has nothing to approve here: the command is blank or its folder is not one it can vouch for",
        );
    }

    // Coverage fallback: the built-in/pattern classifier (also honoring the user's own
    // `~/.claude/settings.json` `permissions.allow` grants), computed UNDER the configured engine level
    // so a covered command respects that level's rule (an `editor` plan's forbidden worktree destroy
    // classifies denied here too). Its REAL level in `overall` is then held under the SAME `<=
    // threshold` ceiling — so a lower `level` (reader) can't have the write it just gated re-admitted.
    // At the default band both are no-ops (no engine level, coverage `<= SafeWrite`).
    let _budget = safe_chains::enter_classify_budget(&input.command);
    let explanation = safe_chains::explain_with_coverage_at_level(&input.command, engine_level);

    if !confined_unknown
        && let Verdict::Allowed(level) = explanation.overall
        && level <= threshold
    {
        // Through `respond`, like the first grant: on a harness whose safe answer is a real grant
        // (Codex's PermissionRequest), this is one too.
        if let Some(response) = targets::respond(format, &input.command, Verdict::Allowed(level)) {
            log_decision(opts.log_mode, LogOutcome::Allowed, &log_ctx, Some(&explanation));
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
    log_decision(opts.log_mode, outcome, &log_ctx, Some(&explanation));

    emit_gated_response(format, &input, &explanation, threshold, engine_level, opts.deny_unapproved, confined_unknown)
}

fn emit_gated_response(
    format: &dyn HookFormat,
    input: &targets::HookInput,
    explanation: &safe_chains::cst::Explanation,
    threshold: safe_chains::SafetyLevel,
    engine_level: Option<&'static safe_chains::engine::level::Level>,
    deny_unapproved: bool,
    confined_unknown: bool,
) -> ! {
    let response = gated_response(format, input, explanation, threshold, engine_level, deny_unapproved, confined_unknown);
    let _ = io::stdout().write_all(response.stdout.as_bytes());
    process::exit(response.exit_code);
}

fn gated_response(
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
    let overreach = safe_chains::workspace_overreach(&input.command).map(|(path, reason)| {
        let approved =
            |c: &str| matches!(safe_chains::explain_with_coverage_at_level(c, engine_level).overall, Verdict::Allowed(l) if l <= threshold);
        (path, reason.settled(&input.command, &approved))
    });
    let overreach_why = overreach.as_ref().map(|(path, reason)| reason.message(path));
    match gated_policy(format, &input.command, explanation, input.permission_mode.as_deref(), threshold, engine_level) {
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
                explanation,
                engine_level,
                confined_unknown,
            );
            return format.render_deny(&reason);
        }
        safe_chains::targets::GatedPolicy::Ask => {
            if deny_unapproved {
                return targets::HookResponse { stdout: String::new(), exit_code: 1 };
            }
            // Same refusal, different EMISSION: the harness will run its own approval flow, so
            // this must not claim the command was stopped.
            // No `HOW_IT_WORKS_URL` appended. The builder already closes with the issues link for an
            // unknown command, and two trailing URLs read as boilerplate — the reader skips both.
            // The reach cause carries its own remedy in `ReachReason::message`.
            let reason = refusal_message(
                safe_chains::refusal::Outcome::GoesToHuman,
                overreach_why.as_deref(),
                &input.command,
                explanation,
                engine_level,
                confined_unknown,
            );
            return format.render_ask(&reason);
        }
        safe_chains::targets::GatedPolicy::Defer => {
            if deny_unapproved {
                return targets::HookResponse { stdout: String::new(), exit_code: 1 };
            }
        }
    }

    finish_deferred(format, &input.command, explanation, engine_level, overreach)
}

/// A Defer harness does not veto. Several refused segments are named here, each with its own fix.
/// One refused segment keeps the checklist, then the overreach nudge, that already shipped.
fn finish_deferred(
    format: &dyn HookFormat,
    command: &str,
    explanation: &safe_chains::cst::Explanation,
    engine_level: Option<&'static safe_chains::engine::level::Level>,
    overreach: Option<(String, safe_chains::ReachReason)>,
) -> targets::HookResponse {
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

#[cfg(test)]
mod tests {
    use safe_chains::SafetyLevel;
    use safe_chains::targets::{GatedPolicy, HookFormat, HookInput, HookResponse, ParseError};

    use super::gated_response;

    struct FixedPolicyFormat(GatedPolicy);

    impl HookFormat for FixedPolicyFormat {
        fn parse_input(&self, _stdin: &str) -> Result<HookInput, ParseError> {
            Err(ParseError::unparseable("unused"))
        }

        fn render_response(&self, _verdict: safe_chains::Verdict) -> HookResponse {
            HookResponse { stdout: String::new(), exit_code: 0 }
        }

        fn decision_pointer(&self) -> &'static str {
            "/decision"
        }

        fn gated_policy(&self) -> GatedPolicy {
            self.0
        }

        fn render_ask(&self, reason: &str) -> HookResponse {
            HookResponse { stdout: format!("force_ask:{reason}"), exit_code: 0 }
        }

        fn render_deny(&self, reason: &str) -> HookResponse {
            HookResponse { stdout: format!("deny:{reason}"), exit_code: 0 }
        }
    }

    #[test]
    fn ask_and_defer_fail_closed_with_exit_1_when_deny_unapproved_is_set() {
        let input = HookInput::for_command("frobnicate --wizz".into());
        let explanation = safe_chains::explain_with_coverage_at_level(&input.command, None);

        let ask_denied =
            gated_response(&FixedPolicyFormat(GatedPolicy::Ask), &input, &explanation, SafetyLevel::SafeWrite, None, true, false);
        assert_eq!(ask_denied.exit_code, 1);
        assert!(ask_denied.stdout.is_empty());

        let ask_allowed =
            gated_response(&FixedPolicyFormat(GatedPolicy::Ask), &input, &explanation, SafetyLevel::SafeWrite, None, false, false);
        assert_eq!(ask_allowed.exit_code, 0);
        assert!(ask_allowed.stdout.starts_with("force_ask:"));

        let defer_denied =
            gated_response(&FixedPolicyFormat(GatedPolicy::Defer), &input, &explanation, SafetyLevel::SafeWrite, None, true, false);
        assert_eq!(defer_denied.exit_code, 1);
        assert!(defer_denied.stdout.is_empty());

        let deny_resp =
            gated_response(&FixedPolicyFormat(GatedPolicy::Deny), &input, &explanation, SafetyLevel::SafeWrite, None, true, false);
        assert_eq!(deny_resp.exit_code, 0);
        assert!(deny_resp.stdout.starts_with("deny:"));
    }

    /// A deny harness whose working directory could not be placed says so. The same command with a
    /// placed directory is an ordinary unknown command, and must not borrow that sentence.
    #[test]
    fn a_confined_unknown_directory_says_the_folder_is_missing() {
        let input = HookInput::for_command("frobnicate --wizz".into());
        let explanation = safe_chains::explain_with_coverage_at_level(&input.command, None);
        let confined =
            gated_response(&FixedPolicyFormat(GatedPolicy::Deny), &input, &explanation, SafetyLevel::SafeWrite, None, false, true);
        assert!(confined.stdout.contains("working directory is missing"), "{}", confined.stdout);
        assert!(!confined.stdout.contains("no entry for the command"), "{}", confined.stdout);

        let placed =
            gated_response(&FixedPolicyFormat(GatedPolicy::Deny), &input, &explanation, SafetyLevel::SafeWrite, None, false, false);
        assert!(placed.stdout.contains("no entry for the command `frobnicate`"), "{}", placed.stdout);
        assert!(!placed.stdout.contains("working directory is missing"), "{}", placed.stdout);
    }
}
