use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{HookFormat, HookInput, HookResponse, InstallOutcome, ParseError, Target, allow_reason};
use crate::verdict::Verdict;

pub struct ClaudeTarget;

impl Target for ClaudeTarget {
    fn name(&self) -> &'static str {
        "claude"
    }

    fn display_name(&self) -> &'static str {
        "Claude Code"
    }

    #[cfg(test)]
    fn sample_envelope(&self, tool: &str, command: &str) -> Option<String> {
        Some(format!(r#"{{"tool_name":"{tool}","tool_input":{{"command":"{command}"}}}}"#))
    }

    fn detect_paths(&self, home: &Path) -> Vec<PathBuf> {
        vec![home.join(".claude")]
    }

    fn install(&self, home: &Path) -> Result<InstallOutcome, String> {
        let dir = home.join(".claude");
        if !dir.exists() {
            return Ok(InstallOutcome::Skipped { reason: format!("~/.claude not found at {} (Claude Code not installed)", dir.display()) });
        }

        let path = dir.join("settings.json");
        let binary = "safe-chains";

        if path.exists() {
            let contents = std::fs::read_to_string(&path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
            let mut settings: Value = serde_json::from_str(&contents).map_err(|e| format!("Could not parse {}: {e}", path.display()))?;

            if has_safe_chains_hook(&settings) {
                if !migrate_legacy_entries(&mut settings) {
                    return Ok(InstallOutcome::AlreadyConfigured { path });
                }
                let output = serde_json::to_string_pretty(&settings).expect("serializing valid JSON");
                std::fs::write(&path, format!("{output}\n")).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
                return Ok(InstallOutcome::Installed { path });
            }

            add_hook(&mut settings, binary)?;
            let output = serde_json::to_string_pretty(&settings).expect("serializing valid JSON");
            std::fs::write(&path, format!("{output}\n")).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
            Ok(InstallOutcome::Installed { path })
        } else {
            let mut settings = Value::Object(Map::new());
            add_hook(&mut settings, binary)?;
            let output = serde_json::to_string_pretty(&settings).expect("serializing valid JSON");
            std::fs::write(&path, format!("{output}\n")).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
            Ok(InstallOutcome::Installed { path })
        }
    }

    fn hook_format(&self) -> Option<&dyn HookFormat> {
        Some(&ClaudeHookFormat)
    }
}

struct ClaudeHookFormat;

#[derive(Deserialize)]
struct ToolInput {
    command: String,
}

#[derive(Deserialize)]
struct ClaudeHookEnvelope {
    /// Present in every real envelope; optional so a harness that omits it still works. When it IS
    /// present and names a different tool, we abstain — see `parse_envelope`.
    #[serde(default)]
    tool_name: Option<String>,
    #[serde(default)]
    tool_input: Option<Value>,
    #[serde(default)]
    cwd: Option<String>,
    /// Claude Code's per-session UUID. Used only as the unforgeable anchor for recognizing this
    /// session's scratchpad (`pathctx::session_scratchpad`); absent → nothing is recognized.
    #[serde(default)]
    session_id: Option<String>,
}

impl HookFormat for ClaudeHookFormat {
    fn parse_input(&self, stdin: &str) -> Result<HookInput, ParseError> {
        let envelope: ClaudeHookEnvelope = serde_json::from_str(stdin).map_err(|e| ParseError::unparseable(e.to_string()))?;
        // Self-filter on the tool before requiring `tool_input.command`: a real Read/Write/Edit
        // envelope carries no `command` field, and must stay silent rather than trigger an ask.
        if let Some(name) = &envelope.tool_name
            && name != "Bash"
            && name != MONITOR_TOOL
        {
            return Err(ParseError::foreign_tool(format!("not a shell tool: {name}")));
        }
        let Some(raw_input) = envelope.tool_input else {
            return Err(ParseError::unparseable("missing field `tool_input`"));
        };
        if envelope.tool_name.as_deref() == Some(MONITOR_TOOL)
            && let Some(obj) = raw_input.as_object()
            && let Some(ws) = obj.get("ws")
        {
            if obj.contains_key("command") {
                return Err(ParseError::unparseable("monitor tool_input carries both `ws` and `command`"));
            }
            if ws.is_object() {
                return Err(ParseError::foreign_tool("not a shell monitor: websocket watch"));
            }
            return Err(ParseError::unparseable("monitor `ws` must be an object"));
        }
        let tool_input: ToolInput = serde_json::from_value(raw_input).map_err(|e| ParseError::unparseable(e.to_string()))?;
        Ok(HookInput::new(
            tool_input.command,
            super::envelope_dirs(super::env_root("CLAUDE_PROJECT_DIR"), envelope.cwd, super::CwdSource::Harness, None),
            envelope.session_id,
            None,
        ))
    }

    fn decision_pointer(&self) -> &'static str {
        "/hookSpecificOutput/permissionDecision" // nested under hookSpecificOutput
    }

    fn attach_warning(&self, response: HookResponse, warning: &str) -> HookResponse {
        super::attach_system_message(response, warning, true)
    }

    fn render_response(&self, verdict: Verdict) -> HookResponse {
        if verdict.is_allowed() {
            let reason = allow_reason(verdict);
            let body = json!({
                "hookSpecificOutput": {
                    "hookEventName": "PreToolUse",
                    "permissionDecision": "allow",
                    "permissionDecisionReason": reason,
                }
            });
            HookResponse { stdout: serde_json::to_string(&body).unwrap_or_default(), exit_code: 0 }
        } else {
            HookResponse { stdout: String::new(), exit_code: 0 }
        }
    }

    fn render_context(&self, context: &str) -> HookResponse {
        // additionalContext injects model-visible text without a
        // permissionDecision, so the normal approval flow (and the user's own
        // allowlist) is untouched.
        let body = json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "additionalContext": context,
            }
        });
        HookResponse { stdout: serde_json::to_string(&body).unwrap_or_default(), exit_code: 0 }
    }
    fn has_ask(&self) -> bool {
        true
    }

    fn render_ask(&self, reason: &str) -> HookResponse {
        super::claude_shaped_ask(reason)
    }

    #[cfg(any(test, feature = "test-home"))]
    fn cwd_envelope(&self, command: &str, cwd: Option<&Value>) -> String {
        super::with_cwd_field(json!({"tool_name": "Bash", "tool_input": {"command": command}}), cwd)
    }
}

const MATCHER: &str = "Bash|Monitor";
const LEGACY_MATCHER: &str = "Bash";
const MONITOR_TOOL: &str = "Monitor";

fn hook_entry(binary: &str) -> Value {
    json!({
        "matcher": MATCHER,
        "hooks": [{
            "type": "command",
            "command": binary,
        }]
    })
}

fn is_our_hook(hook: &Value) -> bool {
    hook.get("command").and_then(Value::as_str).is_some_and(|cmd| cmd.contains("safe-chains"))
}

fn has_safe_chains_hook(settings: &Value) -> bool {
    settings
        .get("hooks")
        .and_then(|h| h.get("PreToolUse"))
        .and_then(|arr| arr.as_array())
        .is_some_and(|entries| {
            entries
                .iter()
                .any(|entry| entry.get("hooks").and_then(Value::as_array).is_some_and(|hooks| hooks.iter().any(is_our_hook)))
        })
}

fn migrate_legacy_entries(settings: &mut Value) -> bool {
    let Some(entries) = settings.pointer_mut("/hooks/PreToolUse").and_then(Value::as_array_mut) else {
        return false;
    };
    let mut changed = false;
    let mut updated = Vec::with_capacity(entries.len());
    for mut entry in entries.drain(..) {
        let is_legacy = entry.get("matcher").and_then(Value::as_str) == Some(LEGACY_MATCHER);
        let has_ours = is_legacy && entry.get("hooks").and_then(Value::as_array).is_some_and(|hooks| hooks.iter().any(is_our_hook));
        if !has_ours {
            updated.push(entry);
            continue;
        }
        let hooks = entry.get("hooks").and_then(Value::as_array).cloned().unwrap_or_default();
        let (ours, neighbors): (Vec<Value>, Vec<Value>) = hooks.into_iter().partition(is_our_hook);
        if neighbors.is_empty() {
            entry["matcher"] = json!(MATCHER);
            updated.push(entry);
        } else {
            let mut split = entry.clone();
            entry["hooks"] = Value::Array(neighbors);
            split["matcher"] = json!(MATCHER);
            split["hooks"] = Value::Array(ours);
            updated.push(entry);
            updated.push(split);
        }
        changed = true;
    }
    *entries = updated;
    changed
}

fn add_hook(settings: &mut Value, binary: &str) -> Result<(), String> {
    super::append_hook_entry(settings, "hooks", "PreToolUse", hook_entry(binary))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verdict::SafetyLevel;

    fn target() -> ClaudeTarget {
        ClaudeTarget
    }

    #[test]
    fn install_no_claude_dir_skips() {
        let dir = tempfile::tempdir().unwrap();
        let outcome = target().install(dir.path()).unwrap();
        assert!(matches!(outcome, InstallOutcome::Skipped { .. }));
    }

    #[test]
    fn install_creates_settings_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".claude")).unwrap();
        let outcome = target().install(dir.path()).unwrap();
        assert!(matches!(outcome, InstallOutcome::Installed { .. }));
        let contents = std::fs::read_to_string(dir.path().join(".claude/settings.json")).unwrap();
        let settings: Value = serde_json::from_str(&contents).unwrap();
        assert!(has_safe_chains_hook(&settings));
    }

    #[test]
    fn install_preserves_existing_settings() {
        let dir = tempfile::tempdir().unwrap();
        let claude_dir = dir.path().join(".claude");
        std::fs::create_dir(&claude_dir).unwrap();
        std::fs::write(claude_dir.join("settings.json"), r#"{"permissions": {"allow": ["Bash(cargo test *)"]}}"#).unwrap();
        target().install(dir.path()).unwrap();
        let contents = std::fs::read_to_string(claude_dir.join("settings.json")).unwrap();
        let settings: Value = serde_json::from_str(&contents).unwrap();
        assert!(has_safe_chains_hook(&settings));
        assert!(settings.get("permissions").and_then(|p| p.get("allow")).is_some(), "existing permissions must be preserved");
    }

    #[test]
    fn install_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".claude")).unwrap();
        target().install(dir.path()).unwrap();
        let outcome = target().install(dir.path()).unwrap();
        assert!(matches!(outcome, InstallOutcome::AlreadyConfigured { .. }));
    }

    #[test]
    fn install_sets_bash_and_monitor_matcher_and_migrates_legacy() {
        let dir = tempfile::tempdir().expect("tempdir");
        let claude_dir = dir.path().join(".claude");
        std::fs::create_dir(&claude_dir).expect("mkdir");
        let path = claude_dir.join("settings.json");
        let old = r#"{"hooks":{"PreToolUse":[
            {"matcher":"Bash","hooks":[{"type":"command","command":"safe-chains"}]},
            {"matcher":"Bash","hooks":[{"type":"command","command":"other-hook"}]}
        ]}}"#;
        std::fs::write(&path, old).expect("write");

        let outcome = target().install(dir.path()).expect("install");
        assert!(matches!(outcome, InstallOutcome::Installed { .. }));
        let settings: Value = serde_json::from_str(&std::fs::read_to_string(&path).expect("read")).expect("json");
        let entries = settings.pointer("/hooks/PreToolUse").and_then(Value::as_array).expect("PreToolUse");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].get("matcher").and_then(Value::as_str), Some("Bash|Monitor"));
        assert_eq!(entries[1].get("matcher").and_then(Value::as_str), Some("Bash"));
        assert!(matches!(target().install(dir.path()).expect("re-install"), InstallOutcome::AlreadyConfigured { .. }));
    }

    #[test]
    fn parse_input_accepts_monitor_shell_and_abstains_on_websocket() {
        let shell = r#"{"tool_name":"Monitor","tool_input":{"command":"git status","description":"watch"},"cwd":"/tmp"}"#;
        let parsed = ClaudeHookFormat.parse_input(shell).expect("shell monitor");
        assert_eq!(parsed.command, "git status");
        assert_eq!(parsed.raw_cwd(), Some("/tmp"));

        let ws = r#"{"tool_name":"Monitor","tool_input":{"ws":{"url":"wss://example.com"}}}"#;
        let err = ClaudeHookFormat.parse_input(ws).err().expect("ws must abstain");
        assert_eq!(err.fault, super::super::ParseFault::ForeignTool);
        assert!(!err.refuses());

        let both = r#"{"tool_name":"Monitor","tool_input":{"ws":{"url":"wss://example.com"},"command":"ls"}}"#;
        let err = ClaudeHookFormat.parse_input(both).err().expect("ws+command must fail closed");
        assert_eq!(err.fault, super::super::ParseFault::Unparseable);
        assert!(err.refuses());
    }

    #[test]
    fn detect_paths_returns_claude_dir() {
        let dir = tempfile::tempdir().unwrap();
        let paths = target().detect_paths(dir.path());
        assert_eq!(paths, vec![dir.path().join(".claude")]);
    }

    #[test]
    fn parse_input_extracts_command() {
        let stdin = r#"{"tool_input": {"command": "ls -la"}, "cwd": "/tmp"}"#;
        let parsed = ClaudeHookFormat.parse_input(stdin).unwrap();
        assert_eq!(parsed.command, "ls -la");
        assert_eq!(parsed.raw_cwd(), Some("/tmp"));
    }

    #[test]
    fn parse_input_rejects_garbage() {
        assert!(ClaudeHookFormat.parse_input("not json").is_err());
        assert!(ClaudeHookFormat.parse_input("{}").is_err());
    }

    #[test]
    fn render_response_allow_emits_allow_envelope() {
        let r = ClaudeHookFormat.render_response(Verdict::Allowed(SafetyLevel::Inert));
        assert_eq!(r.exit_code, 0);
        let v: Value = serde_json::from_str(&r.stdout).unwrap();
        assert_eq!(v.pointer("/hookSpecificOutput/permissionDecision").and_then(|d| d.as_str()), Some("allow"),);
    }

    #[test]
    fn render_response_deny_emits_empty_body() {
        let r = ClaudeHookFormat.render_response(Verdict::Denied);
        assert_eq!(r.exit_code, 0);
        assert_eq!(r.stdout, "");
    }

    #[test]
    fn render_context_injects_additional_context_without_decision() {
        let r = ClaudeHookFormat.render_context("hello model");
        assert_eq!(r.exit_code, 0);
        let v: Value = serde_json::from_str(&r.stdout).unwrap();
        assert_eq!(v.pointer("/hookSpecificOutput/additionalContext").and_then(|c| c.as_str()), Some("hello model"),);
        // Crucial: no permissionDecision, so the user's allowlist/flow is untouched.
        assert!(v.pointer("/hookSpecificOutput/permissionDecision").is_none());
    }

    #[test]
    fn render_response_safewrite_carries_appropriate_reason() {
        let r = ClaudeHookFormat.render_response(Verdict::Allowed(SafetyLevel::SafeWrite));
        let v: Value = serde_json::from_str(&r.stdout).unwrap();
        assert_eq!(
            v.pointer("/hookSpecificOutput/permissionDecisionReason").and_then(|s| s.as_str()),
            Some(allow_reason(Verdict::Allowed(SafetyLevel::SafeWrite))),
        );
    }
}
