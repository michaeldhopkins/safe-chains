//! What each target does with a gated command, by its kind and the harness's permission mode.
//!
//! Only Grok splits: a not-yet-approved command goes to its permission prompt in a mode where one
//! is shown, and everything else is refused as before. Every other target must answer exactly what
//! its `gated_policy` answered before the split existed, whatever the kind and the mode.

#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/formats.rs"]
mod formats;
use formats::every_hook_format;
use proptest::prelude::*;
use safe_chains::explain_fix::gate::GateKind;

const SPLIT_TARGETS: &[&str] = &["grok"];

proptest! {
    #[test]
    fn every_other_target_is_unchanged_for_every_kind(
        mode in proptest::option::of(".{0,24}"),
        kind in prop::sample::select(&[GateKind::NotYet, GateKind::TooLarge, GateKind::Opaque, GateKind::Boundary][..]),
    ) {
        for (name, format) in every_hook_format() {
            if SPLIT_TARGETS.contains(&name) {
                continue;
            }
            prop_assert_eq!(format.gated_policy_for(kind, mode.as_deref()), format.gated_policy(), "{}", name);
        }
    }

}

#[test]
fn the_split_list_names_real_targets() {
    let names: Vec<&str> = every_hook_format().into_iter().map(|(n, _)| n).collect();
    for split in SPLIT_TARGETS {
        assert!(names.contains(split), "{split} is not a hook target");
    }
}

/// A target that does not split never has its kind worked out, so no new code runs ahead of its refusal.
#[test]
fn only_the_split_targets_work_out_the_kind() {
    for (name, format) in every_hook_format() {
        assert_eq!(format.splits_by_kind(), SPLIT_TARGETS.contains(&name), "{name}");
    }
}

/// The decision and the exit code each harness gave a gated command before `Opaque` existed.
///
/// Grok asked only for `NotYet` and `TooLarge` in `default`, `auto` or `plan`, and refused every
/// other kind, `Opaque` included, at exit 2. Every other harness ignored the kind.
#[test]
fn every_harness_keeps_the_decision_and_exit_it_had_for_every_kind() {
    use safe_chains::targets::GatedPolicy;
    let kinds = [GateKind::NotYet, GateKind::TooLarge, GateKind::Opaque, GateKind::Boundary];
    let modes = [None, Some("default"), Some("auto"), Some("plan"), Some("bypassPermissions"), Some("dontAsk"), Some("unknown")];
    assert!(!every_hook_format().iter().any(|(name, _)| *name == "opencode"));
    for (name, format) in every_hook_format() {
        for kind in kinds {
            for mode in modes {
                let policy = format.gated_policy_for(kind, mode);
                let response = match policy {
                    GatedPolicy::Deny => format.render_deny("reason"),
                    GatedPolicy::Ask => format.render_ask("reason"),
                    GatedPolicy::Defer => format.render_context("reason"),
                };
                let decision = match policy {
                    GatedPolicy::Defer => {
                        assert!(
                            !response.stdout.contains("\"permissionDecision\"") && !response.stdout.contains("\"force_ask\""),
                            "{name} {kind:?} {mode:?} defer body decides: {}",
                            response.stdout
                        );
                        "silent"
                    }
                    GatedPolicy::Ask => {
                        assert!(
                            response.stdout.contains("\"ask\"") || response.stdout.contains("\"force_ask\""),
                            "{name} {kind:?} {mode:?} ask body: {}",
                            response.stdout
                        );
                        "ask"
                    }
                    GatedPolicy::Deny => {
                        assert!(response.stdout.contains("\"deny\""), "{name} {kind:?} {mode:?} deny body: {}", response.stdout);
                        "refuse"
                    }
                };
                let expected = expected_before(name, format.gated_policy(), kind, mode);
                assert_eq!((decision, response.exit_code), expected, "{name} {} {kind:?} {mode:?}", format.decision_pointer());
            }
        }
    }
}

fn expected_before(name: &str, baseline: safe_chains::targets::GatedPolicy, kind: GateKind, mode: Option<&str>) -> (&'static str, i32) {
    if name == "grok" {
        let asks = matches!(kind, GateKind::NotYet | GateKind::TooLarge) && matches!(mode, Some("default" | "auto" | "plan"));
        return if asks { ("ask", 0) } else { ("refuse", 2) };
    }
    match baseline {
        safe_chains::targets::GatedPolicy::Deny => ("refuse", 0),
        safe_chains::targets::GatedPolicy::Ask => ("ask", 0),
        safe_chains::targets::GatedPolicy::Defer => ("silent", 0),
    }
}

#[path = "support/hooks.rs"]
mod hooks;

#[path = "support/plain_hook.rs"]
mod plain_hook;

/// A real session directory: grok always sends one, and the hook refuses an envelope whose `cwd`
/// does not open.
fn session_dir() -> &'static str {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    DIR.get_or_init(|| tempfile::tempdir().expect("tempdir")).path().to_str().expect("utf-8 path")
}

fn grok_envelope_in(command: &str, mode: Option<&str>, root: &str) -> String {
    let mut envelope = serde_json::json!({
        "hookEventName": "pre_tool_use",
        "toolName": "run_terminal_command",
        "toolInput": { "command": command },
        "cwd": root,
        "workspaceRoot": root,
    });
    if let Some(mode) = mode {
        envelope["permissionMode"] = serde_json::Value::String(mode.to_string());
    }
    envelope.to_string()
}

fn grok_envelope(command: &str, mode: Option<&str>) -> String {
    grok_envelope_in(command, mode, session_dir())
}

fn grok_hook(command: &str, mode: Option<&str>) -> (serde_json::Value, i32) {
    let (stdout, _stderr, code) = plain_hook::run_hook(&["hook", "grok"], &grok_envelope(command, mode));
    (serde_json::from_str(&stdout).unwrap_or_default(), code)
}

fn agy_reason_in(command: &str, root: &std::path::Path) -> String {
    let envelope =
        serde_json::json!({ "toolCall": { "name": "run_command", "args": { "CommandLine": command } }, "workspacePaths": [root] });
    let (stdout, _stderr, _code) = hooks::run_hook_in(&["hook", "antigravity"], &envelope.to_string(), Some(root), None);
    let v: serde_json::Value = serde_json::from_str(&stdout).unwrap_or_default();
    v.pointer("/reason").and_then(serde_json::Value::as_str).unwrap_or_default().to_string()
}

#[test]
fn grok_asks_about_a_not_yet_command_with_agys_text_in_a_prompting_mode() {
    let workspace = hooks::canonical_tempdir();
    let root_str = workspace.path().to_str().expect("utf8 workspace");
    for mode in ["default", "auto", "plan"] {
        let (stdout, _stderr, code) =
            hooks::run_hook_in(&["hook", "grok"], &grok_envelope_in("zzgatetool sync", Some(mode), root_str), Some(workspace.path()), None);
        let v: serde_json::Value = serde_json::from_str(&stdout).unwrap_or_default();
        assert_eq!(code, 0, "{mode}: {v}");
        assert_eq!(v.pointer("/decision").and_then(serde_json::Value::as_str), Some("deny"), "{mode}: {v}");
        assert_eq!(v.pointer("/hookSpecificOutput/permissionDecision").and_then(serde_json::Value::as_str), Some("ask"), "{mode}: {v}");
        let reason = v
            .pointer("/hookSpecificOutput/permissionDecisionReason")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        assert!(!reason.is_empty(), "{mode}: {v}");
        assert_eq!(v.pointer("/reason").and_then(serde_json::Value::as_str), Some(reason));
        assert_eq!(reason, agy_reason_in("zzgatetool sync", workspace.path()), "the ask reuses agy's text for the same case");
    }
}

#[test]
fn grok_denies_as_before_outside_a_prompting_mode_and_at_a_boundary() {
    let deny_only = |v: &serde_json::Value, code: i32, what: &str| {
        assert_eq!(code, 2, "{what}: {v}");
        assert_eq!(v.pointer("/decision").and_then(serde_json::Value::as_str), Some("deny"), "{what}: {v}");
        assert!(v.pointer("/hookSpecificOutput").is_none(), "{what}: {v}");
    };
    for mode in [None, Some("bypassPermissions"), Some("dontAsk"), Some("zz")] {
        let (v, code) = grok_hook("zzgatetool sync", mode);
        deny_only(&v, code, &format!("not-yet in {mode:?}"));
    }
    for command in ["echo x >> ~/.zshrc", "cat ~/.ssh/id_rsa", "safe-chains config add zzgatetool", "claude -p hi"] {
        for mode in [Some("default"), Some("auto"), Some("plan")] {
            let (v, code) = grok_hook(command, mode);
            deny_only(&v, code, &format!("{command} in {mode:?}"));
        }
    }
}

/// The hook's HOME is a folder under the temporary directory, which no word is held to leave, so
/// `~/notes` is only read that way once the `~` is expanded to it.
#[test]
fn grok_asks_about_a_not_yet_command_naming_a_path_under_a_home_in_a_temporary_folder() {
    let (v, code) = grok_hook("zzgatetool ~/notes", Some("default"));
    assert_eq!(code, 0, "{v}");
    assert_eq!(v.pointer("/hookSpecificOutput/permissionDecision").and_then(serde_json::Value::as_str), Some("ask"), "{v}");
}

/// A recursive `chmod` into a directory that holds `.git` is a boundary the text does not name.
/// Spending the classification budget must not turn that into an ask: a check that cannot read the
/// tree has not shown the command to be safe.
#[test]
fn a_recursive_chmod_into_git_is_refused_when_the_classification_budget_is_spent() {
    use std::io::Write;
    let home = tempfile::tempdir().expect("home");
    let project = home.path().join("projects/probe");
    std::fs::create_dir_all(project.join("sub/.git")).expect("git dir");
    std::fs::create_dir_all(home.path().join(".config")).expect("config dir");
    std::fs::write(home.path().join(".config/safe-chains.toml"), "").expect("config");
    let run = |command: &str| {
        let envelope = serde_json::json!({
            "hookEventName": "pre_tool_use",
            "toolName": "run_terminal_command",
            "toolInput": { "command": command },
            "cwd": &project,
            "workspaceRoot": &project,
            "permissionMode": "default",
        });
        let mut child = std::process::Command::new(hooks::binary())
            .args(["hook", "grok"])
            .env_clear()
            .env("HOME", home.path())
            .env("PATH", "/usr/bin:/bin")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("spawn safe-chains");
        child.stdin.take().expect("stdin").write_all(envelope.to_string().as_bytes()).expect("write");
        let out = child.wait_with_output().expect("wait");
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        let v: serde_json::Value = serde_json::from_str(&stdout).unwrap_or_default();
        (v, out.status.code().unwrap_or(-1), stderr)
    };
    let mut padded = String::from("chmod -R 777 sub; for i in");
    for n in 0..600 {
        padded.push(' ');
        padded.push_str(&n.to_string());
    }
    padded.push_str("; do :; done");
    let (v, code, err) = run(&padded);
    assert_eq!(code, 2, "{v} {err}");
    assert_eq!(v.pointer("/decision").and_then(serde_json::Value::as_str), Some("deny"), "{v}");
    assert!(v.pointer("/hookSpecificOutput/permissionDecision").is_none(), "a filesystem boundary was asked: {v}");
}

/// Under a configured level, a refused segment the default would not approve keeps its own kind:
/// running an agent stays a boundary, refused without a prompt.
#[test]
fn grok_refuses_an_agent_under_a_configured_level_without_asking() {
    use std::io::Write;
    let home = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir_all(home.path().join(".config")).expect("config dir");
    std::fs::write(home.path().join(".config/safe-chains.toml"), "level = \"developer\"\n").expect("config");
    let mut child = std::process::Command::new(hooks::binary())
        .args(["hook", "grok"])
        .env("HOME", home.path())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("spawn safe-chains");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(grok_envelope("claude -p hi", Some("default")).as_bytes())
        .expect("write");
    let out = child.wait_with_output().expect("wait");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    assert_eq!(v.pointer("/decision").and_then(serde_json::Value::as_str), Some("deny"), "{v}");
    assert_eq!(v.pointer("/hookSpecificOutput/permissionDecision"), None, "{v}");
}
