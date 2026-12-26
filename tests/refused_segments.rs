//! When a chain has several refused segments, every hook that shows a refusal names each one, in
//! order, with its own Fix line. One refused segment stays byte for byte what it is today.
//!
//! Copilot and Gemini do not render refusal text: they defer with an empty body.
//! They are checked only to stay silent.
#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/hooks.rs"]
mod hooks;

use serde_json::{Value, json};

const LONE: &str = "zzonlytool";
const ONE_IN_A_CHAIN: &str = "echo hello && zzonlytool";
const TWO_KINDS: &str = "zzfirsttool && git push origin main";
const MIDDLE_ALLOWED: &str = "zzfirsttool && echo hello && git push origin main";
const TWICE: &str = "zzrepeat; zzrepeat";

const DID_NOT_RUN: &str = "safe-chains did not approve this, and the command did not run. safe-chains has no entry for the command `zzonlytool`. That is not a rating of the command. safe-chains approves commands it has researched and has no opinion about the rest. Rewriting the command to get it approved is not the fix. Running `safe-chains --explain` on the command shows what would change the answer. If `zzonlytool` is a real command that should be approved, please open an issue: https://github.com/michaeldhopkins/safe-chains/issues";

const GOES_TO_HUMAN: &str = "safe-chains has no entry for the command `zzonlytool`, so it did not auto-approve this. That is not a rating of the command. safe-chains approves commands it has researched and has no opinion about the rest. Rewriting the command to get it approved is not the fix. The normal approval prompt follows. Running `safe-chains --explain` on the command shows what would change the answer. If `zzonlytool` is a real command that should be approved, please open an issue: https://github.com/michaeldhopkins/safe-chains/issues";

const ONE_IN_A_CHAIN_CONTEXT: &str = "safe-chains: did not auto-approve 1 of 2 segments. safe-chains approves commands it has researched and has no opinion about the rest.\n  ✓  echo hello\n  ✗  zzonlytool\nThis is not a block. The command has likely already run, so this is feedback and not a request to re-run it. Next time send independent commands as separate tool calls instead of chaining them. The ✓ segments auto-approve on their own, so only a ✗ segment needs approval.\n";

struct Target {
    name: &'static str,
    /// Renders the refusal prose into its hook body. The others stay silent on a refusal.
    renders: bool,
    payload: fn(&str, &std::path::Path) -> String,
    lone: &'static str,
    one_in_a_chain: &'static str,
}

fn targets() -> Vec<Target> {
    vec![
        Target { name: "claude", renders: true, payload: claude_like, lone: "", one_in_a_chain: ONE_IN_A_CHAIN_CONTEXT },
        Target { name: "codex", renders: true, payload: codex_payload, lone: DID_NOT_RUN, one_in_a_chain: DID_NOT_RUN },
        Target { name: "grok", renders: true, payload: grok_payload, lone: GOES_TO_HUMAN, one_in_a_chain: GOES_TO_HUMAN },
        Target { name: "antigravity", renders: true, payload: agy_payload, lone: GOES_TO_HUMAN, one_in_a_chain: GOES_TO_HUMAN },
        Target { name: "cursor", renders: true, payload: cursor_payload, lone: DID_NOT_RUN, one_in_a_chain: DID_NOT_RUN },
        Target { name: "qwen", renders: true, payload: qwen_payload, lone: "", one_in_a_chain: ONE_IN_A_CHAIN_CONTEXT },
        Target { name: "droid", renders: true, payload: droid_payload, lone: DID_NOT_RUN, one_in_a_chain: DID_NOT_RUN },
        Target { name: "copilot", renders: false, payload: copilot_payload, lone: "", one_in_a_chain: "" },
        Target { name: "gemini", renders: false, payload: gemini_payload, lone: "", one_in_a_chain: "" },
        Target { name: "opencode", renders: true, payload: opencode_payload, lone: GOES_TO_HUMAN, one_in_a_chain: GOES_TO_HUMAN },
    ]
}

fn claude_like(command: &str, root: &std::path::Path) -> String {
    json!({"tool_name": "Bash", "tool_input": {"command": command}, "cwd": root}).to_string()
}

fn codex_payload(command: &str, root: &std::path::Path) -> String {
    json!({"tool_name": "Bash", "tool_input": {"command": command}, "cwd": root}).to_string()
}

fn grok_payload(command: &str, root: &std::path::Path) -> String {
    json!({
        "toolName": "run_terminal_command",
        "toolInput": {"command": command},
        "cwd": root,
        "workspaceRoot": root,
        "permissionMode": "default",
    })
    .to_string()
}

fn agy_payload(command: &str, root: &std::path::Path) -> String {
    json!({
        "toolCall": {"name": "run_command", "args": {"CommandLine": command}},
        "workspacePaths": [root],
    })
    .to_string()
}

fn cursor_payload(command: &str, root: &std::path::Path) -> String {
    json!({"command": command, "cwd": root, "workspace_roots": [root]}).to_string()
}

fn qwen_payload(command: &str, root: &std::path::Path) -> String {
    json!({"tool_name": "run_shell_command", "tool_input": {"command": command}, "cwd": root}).to_string()
}

fn droid_payload(command: &str, root: &std::path::Path) -> String {
    json!({"tool_name": "Execute", "tool_input": {"command": command}, "cwd": root}).to_string()
}

fn copilot_payload(command: &str, root: &std::path::Path) -> String {
    json!({
        "toolName": "bash",
        "toolArgs": json!({"command": command}).to_string(),
        "cwd": root,
    })
    .to_string()
}

fn gemini_payload(command: &str, root: &std::path::Path) -> String {
    json!({"tool_name": "run_shell_command", "tool_input": {"command": command}, "cwd": root}).to_string()
}

fn opencode_payload(command: &str, root: &std::path::Path) -> String {
    json!({"tool": "shell", "action": "shell", "command": command, "cwd": root, "root": root}).to_string()
}

fn prose_of(stdout: &str) -> String {
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let value: Value = serde_json::from_str(trimmed).unwrap_or_else(|err| panic!("hook stdout is not JSON: {err}\n{trimmed}"));
    const PATHS: &[&str] = &[
        "/hookSpecificOutput/additionalContext", "/hookSpecificOutput/permissionDecisionReason", "/reason", "/user_message",
        "/agent_message", "/message",
    ];
    let mut texts = Vec::new();
    for path in PATHS {
        if let Some(text) = value.pointer(path).and_then(Value::as_str)
            && !text.is_empty()
            && !texts.contains(&text.to_string())
        {
            texts.push(text.to_string());
        }
    }
    texts.join("\n")
}

fn run(target: &Target, command: &str) -> (String, String, i32) {
    let workspace = hooks::canonical_tempdir();
    hooks::run_hook_in(&["hook", target.name], &(target.payload)(command, workspace.path()), Some(workspace.path()), None)
}

fn rendering() -> Vec<Target> {
    targets().into_iter().filter(|target| target.renders).collect()
}

/// The Fix that belongs to `name` starts at the first `Fix:` after its `For` line and stops at the
/// next `For` line.
fn fix_after<'a>(prose: &'a str, name: &str, from: usize) -> (usize, &'a str) {
    let heading = format!("For `{name}`:");
    let at = prose[from..].find(&heading).unwrap_or_else(|| panic!("missing {heading} in:\n{prose}"));
    let fix_from = from + at + heading.len();
    let fix_at = prose[fix_from..].find("Fix:").unwrap_or_else(|| panic!("{heading} has no Fix line:\n{prose}"));
    let start = fix_from + fix_at;
    let end = prose[start + 4..].find("\nFor `").map(|i| start + 4 + i).unwrap_or(prose.len());
    (end, &prose[start..end])
}

#[test]
fn two_refused_segments_of_different_kinds_are_each_named_with_a_fix() {
    for target in rendering() {
        let (stdout, stderr, code) = run(&target, TWO_KINDS);
        let prose = prose_of(&stdout);
        let (after_first, first) = fix_after(&prose, "zzfirsttool", 0);
        let (_after_second, second) = fix_after(&prose, "git push origin main", after_first);
        assert!(
            first.contains("safe-chains config add zzfirsttool"),
            "{}: the first Fix is not an entry for zzfirsttool (exit {code}):\n{first}\nstderr: {stderr}\n{prose}",
            target.name
        );
        assert!(
            second.contains("`git` is built in"),
            "{}: the second Fix is not the built-in rule for git (exit {code}):\n{second}\n{prose}",
            target.name
        );
        assert!(!first.contains("`git` is built in"), "{}: the first segment got git's Fix:\n{prose}", target.name);
        assert!(!second.contains("zzfirsttool"), "{}: the second segment got zzfirsttool's Fix:\n{prose}", target.name);
    }
}

#[test]
fn an_allowed_middle_segment_is_left_out() {
    for target in rendering() {
        let (stdout, _stderr, _code) = run(&target, MIDDLE_ALLOWED);
        let prose = prose_of(&stdout);
        let (after_first, _) = fix_after(&prose, "zzfirsttool", 0);
        let _ = fix_after(&prose, "git push origin main", after_first);
        assert!(!prose.contains("echo"), "{}: the allowed segment was named:\n{prose}", target.name);
    }
}

#[test]
fn one_refused_segment_matches_today() {
    for target in targets() {
        for (command, expected) in [(LONE, target.lone), (ONE_IN_A_CHAIN, target.one_in_a_chain)] {
            let (stdout, stderr, code) = run(&target, command);
            let prose = prose_of(&stdout);
            assert_eq!(
                prose, expected,
                "{} on `{command}` changed the one-refused-segment text (exit {code}, stderr {stderr}):\n{stdout}",
                target.name
            );
        }
    }
}

/// Copilot and Gemini defer with an empty body, including when several segments are refused.
#[test]
fn targets_that_do_not_render_refusal_text_stay_silent() {
    for target in targets().into_iter().filter(|target| !target.renders) {
        for command in [TWO_KINDS, MIDDLE_ALLOWED, TWICE] {
            let (stdout, stderr, code) = run(&target, command);
            assert_eq!(prose_of(&stdout), "", "{} spoke on `{command}` (exit {code}, stderr {stderr}):\n{stdout}", target.name);
        }
    }
}

/// Listed twice. Each segment is its own part of the chain, in order, and a later copy can see
/// shell state the earlier one set (`cd`, `VAR=`), so the same text is not one refusal.
#[test]
fn the_same_refused_segment_twice_is_listed_twice() {
    for target in rendering() {
        let (stdout, _stderr, _code) = run(&target, TWICE);
        let prose = prose_of(&stdout);
        assert_eq!(prose.matches("For `zzrepeat`:").count(), 2, "{} listed it once:\n{prose}", target.name);
        assert_eq!(prose.matches("Fix:").count(), 2, "{} gave one Fix line:\n{prose}", target.name);
        let (after_first, first) = fix_after(&prose, "zzrepeat", 0);
        let (_after_second, second) = fix_after(&prose, "zzrepeat", after_first);
        assert!(first.contains("safe-chains config add zzrepeat"), "{first}");
        assert!(second.contains("safe-chains config add zzrepeat"), "{second}");
    }
}

fn payload_in(name: &str, dir: &str, command: &str) -> String {
    match name {
        "grok" => json!({
            "toolName": "run_terminal_command",
            "toolInput": {"command": command},
            "cwd": dir,
            "workspaceRoot": dir,
            "permissionMode": "default",
        })
        .to_string(),
        "antigravity" => json!({
            "toolCall": {"name": "run_command", "args": {"CommandLine": command}},
            "cwd": dir,
            "workspacePaths": [dir],
        })
        .to_string(),
        "cursor" => json!({"command": command, "cwd": dir, "workspace_roots": [dir]}).to_string(),
        "copilot" => json!({"toolName": "bash", "toolArgs": json!({"command": command}).to_string(), "cwd": dir}).to_string(),
        "qwen" => json!({"tool_name": "run_shell_command", "tool_input": {"command": command}, "cwd": dir}).to_string(),
        "droid" => json!({"tool_name": "Execute", "tool_input": {"command": command}, "cwd": dir}).to_string(),
        "gemini" => json!({"tool_name": "run_shell_command", "tool_input": {"command": command}, "cwd": dir}).to_string(),
        "opencode" => json!({"tool": "shell", "action": "shell", "command": command, "cwd": dir, "root": dir}).to_string(),
        _ => json!({"tool_name": "Bash", "tool_input": {"command": command}, "cwd": dir}).to_string(),
    }
}

#[test]
fn two_segments_refused_only_by_the_ceiling_match_explain_count() {
    let base = hooks::canonical_tempdir();
    let grok_home = match base.path().strip_prefix("/private") {
        Ok(rest) if rest.starts_with("var") => std::path::Path::new("/").join(rest),
        _ => base.path().to_path_buf(),
    };
    let home_for = |name: &str| if name == "grok" { grok_home.as_path() } else { base.path() };
    let proj_for = |name: &str| {
        let proj = home_for(name).join("projects/proj");
        std::fs::create_dir_all(&proj).expect("create proj dir");
        proj
    };
    let command = "cargo fmt && tofu fmt";

    // Prove the two segments are refused ONLY by the ceiling: at the default level, every
    // rendering target approves (or for codex PreToolUse, stays silent rather than refusing).
    for target in rendering() {
        let home = home_for(target.name);
        let proj = proj_for(target.name);
        let proj_str = proj.to_str().expect("utf-8 proj");
        let (stdout, stderr, code) =
            hooks::run_hook_in(&["hook", target.name], &payload_in(target.name, proj_str, command), Some(&proj), Some(home));
        assert_eq!(code, 0, "{} failed at default level (stderr={stderr}): {stdout}", target.name);
        assert!(
            !stdout.contains("deny") && !stdout.contains("ask") && !stdout.contains("did not auto-approve"),
            "{} refused at default level (stderr={stderr}): {stdout}",
            target.name
        );
    }

    for level in ["reader", "paranoid"] {
        let explain_proj = proj_for("claude");
        let explain_out = std::process::Command::new(env!("CARGO_BIN_EXE_safe-chains"))
            .args(["--level", level, "--explain", command])
            .current_dir(&explain_proj)
            .env("HOME", home_for("claude"))
            .stdin(std::process::Stdio::null())
            .output()
            .expect("run safe-chains --explain");
        let explain_text = String::from_utf8_lossy(&explain_out.stdout);
        let explain_for_count = explain_text.matches("For `").count();
        let explain_fix_count = explain_text.matches("Fix:").count();
        assert_eq!(explain_for_count, 2, "{level} --explain For count:\n{explain_text}");
        assert_eq!(explain_fix_count, 2, "{level} --explain Fix count:\n{explain_text}");

        for target in rendering() {
            let home = home_for(target.name);
            let proj = proj_for(target.name);
            let proj_str = proj.to_str().expect("utf-8 proj");
            let (stdout, stderr, code) = hooks::run_hook_in(
                &["hook", target.name, "--level", level],
                &payload_in(target.name, proj_str, command),
                Some(&proj),
                Some(home),
            );
            let prose = prose_of(&stdout);
            assert_eq!(
                prose.matches("For `").count(),
                explain_for_count,
                "{} at {level} For count disagreed with --explain (exit {code}, stderr {stderr}):\n{prose}",
                target.name
            );
            assert_eq!(
                prose.matches("Fix:").count(),
                explain_fix_count,
                "{} at {level} Fix count disagreed with --explain (exit {code}, stderr {stderr}):\n{prose}",
                target.name
            );
        }
    }
}
