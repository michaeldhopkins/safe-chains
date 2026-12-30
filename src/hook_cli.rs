//! The runtime hook: reading a harness's JSON envelope off stdin and answering in its dialect.
//!
//! The binary's half. `safe_chains::targets` knows each harness's format and what it can be told;
//! this drives one request through it — install the directory context, classify, log, and emit the
//! allow / deny / ask / context the harness understands.
//!
//! Split out of `main.rs` when the file-length gate went in: `main.rs` was over the limit, and the
//! hook is a self-contained surface that shares nothing with argument parsing but `process::exit`.

use std::io::{self, Read};
use std::process;

use safe_chains::pathctx::anchor::FolderLevel;
use safe_chains::targets::{self, HookFormat, RefusalCause};
use safe_chains::verdict::Verdict;

mod gated;

use gated::gated_response;

use crate::hook_stdin::{self, HookStdin};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HookMode {
    Classify,
    PrintCwd,
    CheckEdit,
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
        hook_stdin::print_accepted_cwd(target.as_ref(), default_format, opts.root.as_deref());
    }
    if opts.mode == HookMode::CheckEdit {
        if opts.deny_unapproved && target.hook_format_for_mode("", true).is_none() {
            eprintln!("{}: this target does not support --deny-unapproved.", target.display_name());
            process::exit(1);
        }
        let format = target.hook_format_for_mode("", opts.deny_unapproved).unwrap_or(default_format);
        arm_failure_deny(format);
        let response = match hook_stdin::read_hook_stdin() {
            HookStdin::Empty | HookStdin::Unreadable => {
                let invalid = edit_refusal(format, opts.deny_unapproved);
                render_gated(format, &invalid)
            }
            HookStdin::Text(buf) => {
                let format = target.hook_format_for_mode(&buf, opts.deny_unapproved).unwrap_or(default_format);
                match target.check_edit_paths(&buf, opts.root.as_deref(), opts.deny_unapproved) {
                    Ok(Some(resp)) => resp,
                    Ok(None) => {
                        let invalid = edit_refusal(format, opts.deny_unapproved);
                        render_gated(format, &invalid)
                    }
                    Err(err) => render_gated(format, &err.message),
                }
            }
        };
        crate::hook_fail::answer(&targets::HookResponse { stdout: format!("{}\n", response.stdout), ..response });
    }
    if opts.deny_unapproved && target.hook_format_for_mode("", true).is_none() {
        eprintln!("{}: this target does not support --deny-unapproved.", target.display_name());
        process::exit(1);
    }
    if target_name == "antigravity" {
        run_antigravity(target.as_ref(), &opts);
    }
    // Armed before format selection so a panic inside `hook_format_for` still refuses.
    // The event's own format replaces this when selection returns.
    if target.format_depends_on_event() {
        // Which event this is is not known yet, and one event's deny body is not another's. Exit 2
        // with the sentence on stderr refuses either.
        crate::hook_fail::arm_exit_two();
    } else {
        arm_failure_deny(target.hook_format_for_mode("", opts.deny_unapproved).unwrap_or(default_format));
    }
    let buf = match hook_stdin::read_hook_stdin() {
        HookStdin::Empty => {
            let format = target.hook_format_for_mode("", opts.deny_unapproved).unwrap_or(default_format);
            crate::hook_fail::emit_abstain(format, RefusalCause::Unreadable.sentence());
        }
        HookStdin::Unreadable => {
            let format = target.hook_format_for_mode("", opts.deny_unapproved).unwrap_or(default_format);
            crate::hook_fail::emit_refusal(format, RefusalCause::Unreadable);
        }
        HookStdin::Text(buf) => buf,
    };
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
    crate::hook_fail::answer(&response)
}

fn arm_failure_deny(format: &dyn HookFormat) {
    crate::hook_fail::arm(format);
}

#[cfg(any(test, feature = "test-home"))]
fn panic_if_the_classify_seam_is_set(command: &str) {
    if std::env::var_os("SAFE_CHAINS_TEST_PANIC_CLASSIFY").is_some() {
        panic!("classification panicked: {command}");
    }
}

fn edit_refusal(format: &dyn HookFormat, deny_unapproved: bool) -> String {
    let stopped = deny_unapproved && format.gated_policy() == targets::GatedPolicy::Deny;
    safe_chains::targets::opencode::invalid_edit_message(stopped)
}

fn render_gated(format: &dyn HookFormat, reason: &str) -> targets::HookResponse {
    if format.gated_policy() == targets::GatedPolicy::Deny { format.render_deny(reason) } else { format.render_ask(reason) }
}

/// The "outside the working directory" clause, NAMING the cwd when the harness reported one — so a
/// directory MISMATCH (the agent was launched from the wrong repo, a common and easy-to-forget
/// mistake) is visible in the message. Without naming it, the user can't tell "I meant to be
/// elsewhere" from "this command genuinely overreaches".
pub fn run_hook_format(format: &dyn HookFormat, target_name: &str, log_mode: safe_chains::decisionlog::Mode, asked_something: bool) -> ! {
    arm_failure_deny(format);
    let opts = HookOptions {
        log_mode,
        level: None,
        unknown_folder: None,
        sandboxed: false,
        deny_unapproved: false,
        root: None,
        mode: HookMode::Classify,
    };
    match hook_stdin::read_hook_stdin() {
        HookStdin::Empty if asked_something => {
            eprintln!("Error: no command to check and no hook input on stdin.");
            process::exit(1);
        }
        HookStdin::Empty => crate::hook_fail::emit_abstain(format, RefusalCause::Unreadable.sentence()),
        HookStdin::Unreadable => crate::hook_fail::emit_refusal(format, RefusalCause::Unreadable),
        HookStdin::Text(buf) => run_hook_on(format, target_name, &buf, &opts),
    }
}

fn run_hook_on(format: &dyn HookFormat, target_name: &str, buf: &str, opts: &HookOptions) -> ! {
    arm_failure_deny(format);
    let input = crate::hook_fail::parsed_or_refuse(format, buf);
    classify_hook(format, target_name, input, opts)
}

pub(super) struct HookDecisionContext<'a> {
    pub(super) format: &'a dyn HookFormat,
    pub(super) target_name: &'a str,
    pub(super) opts: &'a HookOptions,
    pub(super) threshold: safe_chains::SafetyLevel,
    pub(super) engine_level: Option<&'static safe_chains::engine::level::Level>,
}

pub(super) struct EnteredHookDirs {
    _folder: safe_chains::pathctx::folder::Guard,
    _sandboxed: Option<safe_chains::pathctx::consumer::SandboxedConsumerGuard>,
    _ctx: safe_chains::pathctx::Guard,
}

pub(super) enum HookOutcome {
    Allowed { response: targets::HookResponse, explanation: Option<safe_chains::cst::Explanation> },
    Abstained,
    Gated { explanation: safe_chains::cst::Explanation, budget: Option<Box<dyn std::any::Any>> },
}

pub(super) fn enter_hook_dirs(ctx: &HookDecisionContext<'_>, input: &targets::HookInput) -> (targets::HookDirs, EnteredHookDirs) {
    let dirs = targets::hook_dirs(ctx.format, input, ctx.opts.root.as_deref());
    let path_guard = safe_chains::pathctx::enter(dirs.path_ctx(input.session_id.clone()));
    if input.target_is_remote() {
        safe_chains::pathctx::mark_target_is_remote();
    }
    let (reported, runs_there) = dirs.reported_cwd();
    safe_chains::pathctx::note_reported_cwd(reported, runs_there);
    let sandboxed = ctx.opts.sandboxed.then(safe_chains::pathctx::consumer::enter_sandboxed_consumer);
    let folder = match targets::unknown_folder_level(ctx.target_name, ctx.format, ctx.opts.unknown_folder) {
        Some(level) => safe_chains::pathctx::folder::enter(level),
        None => safe_chains::pathctx::folder::clear(),
    };
    (dirs, EnteredHookDirs { _folder: folder, _sandboxed: sandboxed, _ctx: path_guard })
}

pub(super) fn decide_in_entered_dirs(ctx: &HookDecisionContext<'_>, input: &targets::HookInput, confined_unknown: bool) -> HookOutcome {
    let verdict = if confined_unknown {
        Verdict::Denied
    } else {
        safe_chains::command_verdict_ceilinged(&input.command, ctx.threshold, ctx.engine_level)
    };
    if let Some(response) = targets::respond(ctx.format, &input.command, verdict) {
        return HookOutcome::Allowed { response, explanation: None };
    }
    if verdict.is_allowed() {
        return HookOutcome::Abstained;
    }
    let budget = safe_chains::enter_classify_budget(&input.command).map(|g| Box::new(g) as Box<dyn std::any::Any>);
    let explanation = safe_chains::explain_with_coverage_at_level(&input.command, ctx.engine_level);
    let explanation = crate::folder_cli::under_threshold(explanation, ctx.threshold);
    if !confined_unknown
        && let Verdict::Allowed(level) = explanation.overall
        && level <= ctx.threshold
        && let Some(response) = targets::respond(ctx.format, &input.command, Verdict::Allowed(level))
    {
        return HookOutcome::Allowed { response, explanation: Some(explanation) };
    }
    HookOutcome::Gated { explanation, budget }
}

fn classify_hook(format: &dyn HookFormat, target_name: &str, input: targets::HookInput, opts: &HookOptions) -> ! {
    arm_failure_deny(format);
    // Claude's own permission files are trust ONLY when Claude is the harness being served.
    // Every other target gets safe-chains' own classification and nothing borrowed.
    let _claude =
        (target_name == "claude").then(|| (safe_chains::trust_claude_config(), safe_chains::pathctx::consumer::enter_claude_harness()));
    // Install only the harness-named (or explicit `--root`) workspace root. Never fall back to process cwd.
    let project_root = safe_chains::registry::install_project_search(input.named_root().or(opts.root.as_deref()));
    if target_name == "antigravity" && project_root == safe_chains::registry::ProjectRoot::Unusable {
        antigravity_exit(safe_chains::targets::agy::unreadable_response(format));
    }

    let (threshold, engine_level) = opts.level.unwrap_or_else(safe_chains::configured_hook_ceiling);
    let ctx = HookDecisionContext { format, target_name, opts, threshold, engine_level };
    let (dirs, _entered) = enter_hook_dirs(&ctx, &input);
    let confined_unknown = dirs.is_confined_unknown();
    #[cfg(any(test, feature = "test-home"))]
    panic_if_the_classify_seam_is_set(&input.command);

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

    match decide_in_entered_dirs(&ctx, &input, confined_unknown) {
        HookOutcome::Allowed { response, explanation } => {
            log_decision(opts.log_mode, LogOutcome::Allowed, &log_ctx, explanation.as_ref());
            emit_response(format, response);
        }
        HookOutcome::Abstained => {
            log_decision(opts.log_mode, LogOutcome::Abstained, &log_ctx, None);
            crate::hook_fail::emit_abstain(
                format,
                "safe-chains has nothing to approve here: the command is blank or its folder is not one it can vouch for",
            );
        }
        HookOutcome::Gated { explanation, budget } => {
            let outcome = if explanation.parsed { LogOutcome::Denied } else { LogOutcome::Unparseable };
            log_decision(opts.log_mode, outcome, &log_ctx, Some(&explanation));
            emit_response(format, gated_response(&ctx, &input, &explanation, confined_unknown, budget));
        }
    }
}

fn emit_response(format: &dyn HookFormat, response: targets::HookResponse) -> ! {
    let response = match safe_chains::registry::project_warning_text() {
        Some(warning) => format.attach_warning(response, &warning),
        None => response,
    };
    crate::hook_fail::answer(&response)
}

#[cfg(test)]
mod tests {
    use safe_chains::SafetyLevel;
    use safe_chains::targets::{GatedPolicy, HookFormat, HookInput, HookResponse, ParseError};

    use super::gated_response;
    use super::{HookDecisionContext, HookMode, HookOptions};

    fn test_opts(deny_unapproved: bool) -> HookOptions {
        HookOptions {
            log_mode: safe_chains::decisionlog::Mode::Off,
            level: None,
            unknown_folder: None,
            sandboxed: false,
            deny_unapproved,
            root: None,
            mode: HookMode::Classify,
        }
    }

    fn call_gated(
        format: &dyn HookFormat,
        target_name: &str,
        input: &HookInput,
        explanation: &safe_chains::cst::Explanation,
        threshold: SafetyLevel,
        engine_level: Option<&'static safe_chains::engine::level::Level>,
        deny_unapproved: bool,
        confined_unknown: bool,
    ) -> HookResponse {
        let opts = test_opts(deny_unapproved);
        let ctx = HookDecisionContext { format, target_name, opts: &opts, threshold, engine_level };
        gated_response(&ctx, input, explanation, confined_unknown, None)
    }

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

        #[cfg(any(test, feature = "test-home"))]
        fn cwd_envelope(&self, _command: &str, _cwd: Option<&serde_json::Value>) -> String {
            String::new()
        }
    }

    #[test]
    fn ask_and_defer_fail_closed_with_exit_1_when_deny_unapproved_is_set() {
        let input = HookInput::for_command("frobnicate --wizz".into());
        let explanation = safe_chains::explain_with_coverage_at_level(&input.command, None);

        let ask_denied =
            call_gated(&FixedPolicyFormat(GatedPolicy::Ask), "fixed", &input, &explanation, SafetyLevel::SafeWrite, None, true, false);
        assert_eq!(ask_denied.exit_code, 1);
        assert!(ask_denied.stdout.is_empty());

        let ask_allowed =
            call_gated(&FixedPolicyFormat(GatedPolicy::Ask), "fixed", &input, &explanation, SafetyLevel::SafeWrite, None, false, false);
        assert_eq!(ask_allowed.exit_code, 0);
        assert!(ask_allowed.stdout.starts_with("force_ask:"));

        let defer_denied =
            call_gated(&FixedPolicyFormat(GatedPolicy::Defer), "fixed", &input, &explanation, SafetyLevel::SafeWrite, None, true, false);
        assert_eq!(defer_denied.exit_code, 1);
        assert!(defer_denied.stdout.is_empty());

        let deny_resp =
            call_gated(&FixedPolicyFormat(GatedPolicy::Deny), "fixed", &input, &explanation, SafetyLevel::SafeWrite, None, true, false);
        assert_eq!(deny_resp.exit_code, 0);
        assert!(deny_resp.stdout.starts_with("deny:"));
    }

    #[test]
    fn a_confined_unknown_directory_says_the_folder_is_missing() {
        let input = HookInput::for_command("frobnicate --wizz".into());
        let explanation = safe_chains::explain_with_coverage_at_level(&input.command, None);
        let confined =
            call_gated(&FixedPolicyFormat(GatedPolicy::Deny), "fixed", &input, &explanation, SafetyLevel::SafeWrite, None, false, true);
        assert!(confined.stdout.contains("working directory is missing"), "{}", confined.stdout);
        assert!(!confined.stdout.contains("no entry for the command"), "{}", confined.stdout);

        let placed =
            call_gated(&FixedPolicyFormat(GatedPolicy::Deny), "fixed", &input, &explanation, SafetyLevel::SafeWrite, None, false, false);
        assert!(placed.stdout.contains("no entry for the command `frobnicate`"), "{}", placed.stdout);
        assert!(!placed.stdout.contains("working directory is missing"), "{}", placed.stdout);
    }

    fn response_decision(format: &dyn HookFormat, response: &HookResponse) -> String {
        if response.exit_code == 1 {
            return "exit1".to_string();
        }
        let trimmed = response.stdout.trim();
        if trimmed.is_empty() {
            return "defer".to_string();
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) else {
            return format!("raw:{trimmed}");
        };
        format
            .extra_decision_pointers()
            .iter()
            .chain(std::iter::once(&format.decision_pointer()))
            .find_map(|ptr| value.pointer(ptr).and_then(serde_json::Value::as_str))
            .unwrap_or("defer")
            .to_string()
    }

    #[test]
    fn under_threshold_keeps_every_hook_decision_identical_across_all_levels() {
        let levels = ["paranoid", "reader", "editor", "developer", "local-admin", "network-admin", "yolo"];
        let commands = [
            "", "ls", "echo hi", "cat README.md", "git status", "cargo fmt", "tofu fmt", "cargo fmt && tofu fmt", "cargo fmt && ls",
            "touch a.txt", "echo a > a.txt && ls", "rm -rf /", "zzonlytool", "echo hi && zzonlytool",
            "zzfirsttool && git push origin main", "cargo fmt && zzonlytool", "git push origin main", "echo 'unterminated",
        ];
        let registry_targets = safe_chains::targets::registry();
        let fixed = [
            ("fixed:deny", FixedPolicyFormat(GatedPolicy::Deny)),
            ("fixed:ask", FixedPolicyFormat(GatedPolicy::Ask)),
            ("fixed:defer", FixedPolicyFormat(GatedPolicy::Defer)),
        ];

        for level_name in levels {
            let (threshold, engine_level) = safe_chains::level_ceiling(level_name).expect("known level");
            for cmd in commands {
                let raw = safe_chains::explain_with_coverage_at_level(cmd, engine_level);
                let capped = crate::folder_cli::under_threshold(raw.clone(), threshold);
                let raw_allowed = matches!(raw.overall, safe_chains::verdict::Verdict::Allowed(l) if l <= threshold);
                let capped_allowed = matches!(capped.overall, safe_chains::verdict::Verdict::Allowed(l) if l <= threshold);
                assert_eq!(raw_allowed, capped_allowed, "approval changed at {level_name} for `{cmd}`");
                if raw_allowed {
                    continue;
                }
                let input = HookInput::for_command(cmd.to_string());
                for target in &registry_targets {
                    for format in target.hook_formats() {
                        for deny_unapproved in [false, true] {
                            let before = call_gated(format, target.name(), &input, &raw, threshold, engine_level, deny_unapproved, false);
                            let after = call_gated(format, target.name(), &input, &capped, threshold, engine_level, deny_unapproved, false);
                            assert_eq!(
                                response_decision(format, &before),
                                response_decision(format, &after),
                                "decision changed for {} (deny_unapproved={deny_unapproved}) at {level_name} on `{cmd}`",
                                target.name()
                            );
                        }
                    }
                }
                for (name, format) in &fixed {
                    for deny_unapproved in [false, true] {
                        let before = call_gated(format, name, &input, &raw, threshold, engine_level, deny_unapproved, false);
                        let after = call_gated(format, name, &input, &capped, threshold, engine_level, deny_unapproved, false);
                        assert_eq!(
                            before.exit_code, after.exit_code,
                            "exit_code changed for {name} (deny_unapproved={deny_unapproved}) at {level_name} on `{cmd}`"
                        );
                        assert_eq!(
                            before.stdout.split(':').next(),
                            after.stdout.split(':').next(),
                            "decision prefix changed for {name} at {level_name} on `{cmd}`"
                        );
                    }
                }
            }
        }
    }
}
