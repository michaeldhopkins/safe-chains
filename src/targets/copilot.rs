use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Value, json};

use super::{HookEnvelopeDirs, HookFormat, HookInput, HookResponse, InstallOutcome, ParseError, Target, allow_reason};
use crate::verdict::Verdict;

pub struct CopilotTarget;

impl Target for CopilotTarget {
    fn name(&self) -> &'static str {
        "copilot"
    }

    fn display_name(&self) -> &'static str {
        "GitHub Copilot CLI"
    }

    fn shell_tool_name(&self) -> &'static str {
        "bash" // lowercase — Copilot's tool name, not Claude's `Bash`
    }

    #[cfg(test)]
    fn sample_envelope(&self, tool: &str, command: &str) -> Option<String> {
        // `toolArgs` is a nested JSON STRING, not an object.
        Some(format!(r#"{{"toolName":"{tool}","toolArgs":"{{\"command\":\"{command}\"}}"}}"#))
    }

    fn detect_paths(&self, home: &Path) -> Vec<PathBuf> {
        // Copilot reads hooks from per-repo `<repo>/.github/hooks/*.json` OR the user-global
        // `~/.copilot/hooks/` (or `$COPILOT_HOME/hooks/`); upstream's hooks-configuration docs say
        // both are loaded and all entries run. We install to the user-global dir; a per-repo install
        // would need a project path. The live drive (v1.0.71) fired the per-repo `.github/hooks/`
        // config and confirmed `~/.copilot/` is the real config root — the earlier `~/.github/hooks/`
        // guess was wrong and never fired.
        vec![home.join(".copilot").join("hooks")]
    }

    fn install(&self, home: &Path) -> Result<InstallOutcome, String> {
        let exe = std::env::current_exe().ok().and_then(|p| p.canonicalize().ok());
        self.install_with(home, exe.as_deref())
    }

    fn hook_format(&self) -> Option<&dyn HookFormat> {
        Some(&CopilotHookFormat)
    }
}

impl CopilotTarget {
    /// `install`'s body with the hook binary's path injected: the real install passes the
    /// canonicalized `current_exe` (falling back to the bare invocation when discovery fails),
    /// while the tests pass a fixed path — under `cargo test` the running binary is
    /// `safe_chains-<hash>`, which `has_safe_chains_hook` only recognizes when some directory in
    /// the checkout's path is literally named "safe-chains".
    fn install_with(&self, home: &Path, exe: Option<&Path>) -> Result<InstallOutcome, String> {
        let dir = home.join(".copilot").join("hooks");
        if let Err(e) = std::fs::create_dir_all(&dir) {
            return Err(format!("Could not create {}: {e}", dir.display()));
        }

        let path = dir.join("safe-chains.json");

        if path.exists() {
            let contents = std::fs::read_to_string(&path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
            let mut settings: Value = serde_json::from_str(&contents).map_err(|e| format!("Could not parse {}: {e}", path.display()))?;
            if has_safe_chains_hook(&settings) {
                return Ok(InstallOutcome::AlreadyConfigured { path });
            }
            add_hook(&mut settings, exe)?;
            let output = serde_json::to_string_pretty(&settings).expect("serializing valid JSON");
            std::fs::write(&path, format!("{output}\n")).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
            return Ok(InstallOutcome::Installed { path });
        }

        let mut settings = json!({ "version": 1 });
        add_hook(&mut settings, exe)?;
        let output = serde_json::to_string_pretty(&settings).expect("serializing valid JSON");
        std::fs::write(&path, format!("{output}\n")).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
        Ok(InstallOutcome::Installed { path })
    }
}

struct CopilotHookFormat;

#[derive(Deserialize)]
struct CopilotHookEnvelope {
    #[serde(default)]
    #[serde(rename = "toolName")]
    tool_name: Option<String>,
    #[serde(default)]
    #[serde(rename = "toolArgs")]
    tool_args: Option<Value>,
    #[serde(default)]
    cwd: Option<String>,
}

#[derive(Deserialize)]
struct CopilotToolArgs {
    command: String,
}

fn parse_tool_args(raw: Option<Value>) -> Result<CopilotToolArgs, ParseError> {
    match raw {
        Some(Value::String(text)) => {
            serde_json::from_str(&text).map_err(|e| ParseError::unparseable(format!("toolArgs not a parseable JSON string: {e}")))
        }
        Some(obj @ Value::Object(_)) => {
            serde_json::from_value(obj).map_err(|e| ParseError::unparseable(format!("toolArgs object invalid: {e}")))
        }
        _ => Err(ParseError::unparseable("toolArgs missing or unexpected JSON type")),
    }
}

impl HookFormat for CopilotHookFormat {
    fn parse_input(&self, stdin: &str) -> Result<HookInput, ParseError> {
        // Copilot 1.0.129 sends `toolArgs` as an object; older builds sent a JSON-encoded string.
        // Accept both so existing callers keep working alongside the current CLI.
        let envelope: CopilotHookEnvelope = serde_json::from_str(stdin).map_err(|e| ParseError::unparseable(e.to_string()))?;

        // No matcher: every tool arrives here. A named non-bash tool abstains. A missing name is
        // not a tool we recognized, so the envelope is unreadable.
        match envelope.tool_name.as_deref() {
            None => return Err(ParseError::unparseable("missing field `toolName`")),
            Some(name) if name != "bash" => {
                return Err(ParseError::foreign_tool(format!("not a bash tool: {name:?}")));
            }
            Some(_) => {}
        }

        let inner = parse_tool_args(envelope.tool_args)?;
        Ok(HookInput::new(
            inner.command,
            HookEnvelopeDirs { cwd: envelope.cwd, cwd_declared: false, root: super::env_root("COPILOT_PROJECT_DIR") },
            None,
            None,
        ))
    }

    fn decision_pointer(&self) -> &'static str {
        "/permissionDecision" // FLAT, not nested — same leaf name as Claude
    }

    fn render_response(&self, verdict: Verdict) -> HookResponse {
        // Copilot honors BOTH `allow` and `deny` — VERIFIED LIVE (v1.0.71): a hook `allow` auto-runs
        // the command and even suppresses copilot's own directory-access prompt; a hook `deny` blocks
        // it and surfaces our `permissionDecisionReason`. (The earlier "only deny is processed" note
        // is stale.) So a safe command gets `allow` (a real grant) and a gated one ABSTAINS (empty),
        // deferring to copilot's own per-command prompt — copilot has interactive review, so we don't
        // hard-deny. Copilot's response is a FLAT object (no `hookSpecificOutput` wrapper).
        if verdict.is_allowed() {
            let reason = allow_reason(verdict);
            let body = json!({
                "permissionDecision": "allow",
                "permissionDecisionReason": reason,
            });
            HookResponse { stdout: serde_json::to_string(&body).unwrap_or_default(), exit_code: 0 }
        } else {
            HookResponse { stdout: String::new(), exit_code: 0 }
        }
    }
    fn has_ask(&self) -> bool {
        true
    }

    fn render_ask(&self, reason: &str) -> HookResponse {
        let body = json!({
            "permissionDecision": "ask",
            "permissionDecisionReason": reason,
        });
        HookResponse { stdout: serde_json::to_string(&body).unwrap_or_default(), exit_code: 0 }
    }

    #[cfg(any(test, feature = "test-home"))]
    fn cwd_envelope(&self, command: &str, cwd: Option<&Value>) -> String {
        super::with_cwd_field(json!({"toolName": "bash", "toolArgs": json!({"command": command}).to_string()}), cwd)
    }
}

fn hook_entry(exe: Option<&Path>) -> Value {
    // Copilot's config: flat object with `version` and `hooks.preToolUse[]`.
    // No `matcher` in entries — script self-filters on `toolName`. Field
    // name is `bash` (the script path), NOT `command`. `None` means the
    // binary's path is unknown — the bare invocation Copilot resolves itself.
    let resolved = exe
        .map(|p| format!("{} hook copilot", p.display()))
        .unwrap_or_else(|| "safe-chains hook copilot".to_string());
    json!({
        "type": "command",
        "bash": resolved,
        "comment": "safe-chains: validate every Bash tool call before it runs.",
        "timeoutSec": 60,
    })
}

fn add_hook(settings: &mut Value, exe: Option<&Path>) -> Result<(), String> {
    if let Some(obj) = settings.as_object_mut() {
        obj.entry("version").or_insert_with(|| json!(1));
    }
    super::append_hook_entry(settings, "hooks", "preToolUse", hook_entry(exe))
}

fn has_safe_chains_hook(settings: &Value) -> bool {
    settings.pointer("/hooks/preToolUse").and_then(|arr| arr.as_array()).is_some_and(|entries| {
        entries
            .iter()
            .any(|entry| entry.get("bash").and_then(|c| c.as_str()).is_some_and(|cmd| cmd.contains("safe-chains")))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verdict::SafetyLevel;

    fn target() -> CopilotTarget {
        CopilotTarget
    }

    /// Fixed hook-binary path for the install tests, so they pass wherever the checkout lives:
    /// under `cargo test` the running binary is `safe_chains-<hash>`, which `has_safe_chains_hook`
    /// only recognizes when some directory in the checkout's path is literally named
    /// "safe-chains".
    const EXE: &str = "/opt/homebrew/bin/safe-chains";

    /// Verbatim shape from docs.github.com/en/copilot/reference/
    /// hooks-configuration. The `toolArgs` field is a JSON-encoded
    /// STRING, not a nested object — must be parsed twice.
    const COPILOT_DOCS_SAMPLE: &str = r#"{
        "timestamp": 1704614600000,
        "cwd": "/path/to/project",
        "toolName": "bash",
        "toolArgs": "{\"command\":\"ls -la\",\"description\":\"list files\"}"
    }"#;

    #[test]
    fn install_creates_hooks_file() {
        let dir = tempfile::tempdir().unwrap();
        let outcome = target().install_with(dir.path(), Some(Path::new(EXE))).unwrap();
        assert!(matches!(outcome, InstallOutcome::Installed { .. }));
        let path = dir.path().join(".copilot/hooks/safe-chains.json");
        assert!(path.exists());
        let contents = std::fs::read_to_string(&path).unwrap();
        let settings: Value = serde_json::from_str(&contents).unwrap();
        assert!(has_safe_chains_hook(&settings));
    }

    #[test]
    fn install_uses_bash_field_not_command() {
        // Copilot's script-path field is `bash`, not `command`. Wiring
        // this to `command` would silently mis-configure the hook.
        let dir = tempfile::tempdir().unwrap();
        target().install(dir.path()).unwrap();
        let contents = std::fs::read_to_string(dir.path().join(".copilot/hooks/safe-chains.json")).unwrap();
        let settings: Value = serde_json::from_str(&contents).unwrap();
        let entry = settings.pointer("/hooks/preToolUse/0").unwrap();
        assert!(entry.get("bash").is_some(), "must use `bash` key");
        assert!(entry.get("command").is_none(), "must NOT use `command` key");
    }

    #[test]
    fn install_uses_subcommand_invocation() {
        let dir = tempfile::tempdir().unwrap();
        target().install(dir.path()).unwrap();
        let contents = std::fs::read_to_string(dir.path().join(".copilot/hooks/safe-chains.json")).unwrap();
        assert!(contents.contains("hook copilot"));
    }

    #[test]
    fn install_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        target().install_with(dir.path(), Some(Path::new(EXE))).unwrap();
        let outcome = target().install_with(dir.path(), Some(Path::new(EXE))).unwrap();
        assert!(matches!(outcome, InstallOutcome::AlreadyConfigured { .. }));
    }

    #[test]
    fn install_idempotent_outside_a_safe_chains_directory() {
        // The regression this file's fix is for: detection must survive a binary path in which no
        // DIRECTORY is named "safe-chains" — the FILE name alone carries it. Under `cargo test`
        // the running binary is `safe_chains-<hash>` (underscore), so the real install only
        // round-tripped when the checkout itself sat inside a "safe-chains" directory.
        let dir = tempfile::tempdir().unwrap();
        let exe = Path::new("/usr/local/bin/safe-chains");
        let first = target().install_with(dir.path(), Some(exe)).unwrap();
        assert!(matches!(first, InstallOutcome::Installed { .. }));
        let second = target().install_with(dir.path(), Some(exe)).unwrap();
        assert!(matches!(second, InstallOutcome::AlreadyConfigured { .. }));
    }

    #[test]
    fn parse_input_double_decodes_tool_args() {
        // The headline quirk: outer JSON, then `toolArgs` is itself a
        // JSON-encoded string that must be parsed again to recover the
        // bash command. Tested with the verbatim docs payload.
        let parsed = CopilotHookFormat.parse_input(COPILOT_DOCS_SAMPLE).unwrap();
        assert_eq!(parsed.command, "ls -la");
        assert_eq!(parsed.raw_cwd(), Some("/path/to/project"));
    }

    #[test]
    fn parse_input_skips_non_bash_tools() {
        // No matcher in Copilot's config — every tool dispatches
        // through. Self-filter to "bash"; for others, return Err so
        // the runtime exits silently and Copilot's own perms apply.
        let stdin = r#"{
            "timestamp": 1,
            "cwd": "/p",
            "toolName": "edit",
            "toolArgs": "{\"path\":\"x\"}"
        }"#;
        let Err(err) = CopilotHookFormat.parse_input(stdin) else {
            panic!("a named foreign tool was classified");
        };
        assert!(!err.refuses(), "a named foreign tool abstains");
    }

    #[test]
    fn parse_input_refuses_a_missing_tool_name() {
        let Err(err) = CopilotHookFormat.parse_input("{}") else {
            panic!("an envelope with no toolName was classified");
        };
        assert!(err.refuses(), "a missing toolName is unreadable");
    }

    #[test]
    fn parse_input_rejects_garbage() {
        assert!(CopilotHookFormat.parse_input("not json").is_err());
    }

    #[test]
    fn parse_input_rejects_unparseable_tool_args() {
        let stdin = r#"{"toolName": "bash", "toolArgs": "not-json"}"#;
        let result = CopilotHookFormat.parse_input(stdin);
        assert!(result.is_err());
    }

    #[test]
    fn render_response_emits_flat_object_no_wrapper() {
        // Copilot uses a FLAT response object — no
        // hookSpecificOutput wrapper key, unlike Claude/Codex/Qwen/
        // Droid. Wrapping would be silently rejected.
        let r = CopilotHookFormat.render_response(Verdict::Allowed(SafetyLevel::Inert));
        let v: Value = serde_json::from_str(&r.stdout).unwrap();
        assert_eq!(v.get("permissionDecision").and_then(|s| s.as_str()), Some("allow"),);
        assert!(v.get("hookSpecificOutput").is_none(), "must NOT wrap in hookSpecificOutput",);
    }

    #[test]
    fn render_response_includes_reason() {
        let r = CopilotHookFormat.render_response(Verdict::Allowed(SafetyLevel::SafeWrite));
        let v: Value = serde_json::from_str(&r.stdout).unwrap();
        assert!(v.get("permissionDecisionReason").and_then(|s| s.as_str()).is_some());
    }

    #[test]
    fn render_response_deny_emits_empty_body() {
        let r = CopilotHookFormat.render_response(Verdict::Denied);
        assert_eq!(r.stdout, "");
    }

    #[test]
    fn parse_input_accepts_object_tool_args() {
        let stdin = r#"{
            "sessionId": "s1",
            "timestamp": 1797986339076,
            "cwd": "/path/to/project",
            "toolCallId": "call_1",
            "toolName": "bash",
            "toolArgs": {"command": "ls -la"}
        }"#;
        let parsed = CopilotHookFormat.parse_input(stdin).unwrap();
        assert_eq!(parsed.command, "ls -la");
        assert_eq!(parsed.raw_cwd(), Some("/path/to/project"));
    }

    #[test]
    fn install_preserves_existing_hooks_in_safe_chains_json() {
        let dir = tempfile::tempdir().unwrap();
        let hooks_dir = dir.path().join(".copilot/hooks");
        std::fs::create_dir_all(&hooks_dir).unwrap();
        let path = hooks_dir.join("safe-chains.json");
        let existing = r#"{
            "version": 1,
            "hooks": {
                "preToolUse": [{"type": "command", "bash": "/usr/local/bin/other-guard.sh"}],
                "postToolUse": [{"type": "command", "bash": "/usr/local/bin/audit.sh"}]
            }
        }"#;
        std::fs::write(&path, existing).unwrap();

        let outcome = target().install_with(dir.path(), Some(Path::new(EXE))).unwrap();
        assert!(matches!(outcome, InstallOutcome::Installed { .. }));

        let settings: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let pre = settings.pointer("/hooks/preToolUse").and_then(Value::as_array).unwrap();
        assert_eq!(pre.len(), 2, "must append beside existing preToolUse hook: {settings}");
        assert_eq!(pre[0]["bash"], "/usr/local/bin/other-guard.sh");
        assert!(pre[1]["bash"].as_str().unwrap().contains("safe-chains"));
        assert_eq!(settings.pointer("/hooks/postToolUse/0/bash").and_then(Value::as_str), Some("/usr/local/bin/audit.sh"));
    }
}
