use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{HookFormat, HookInput, HookResponse, InstallOutcome, ParseError, Target, allow_reason};
use crate::verdict::Verdict;

pub struct QwenTarget;

impl Target for QwenTarget {
    fn name(&self) -> &'static str {
        "qwen"
    }

    fn display_name(&self) -> &'static str {
        "Qwen Code"
    }

    #[cfg(test)]
    fn sample_envelope(&self, tool: &str, command: &str) -> Option<String> {
        Some(format!(r#"{{"tool_name":"{tool}","tool_input":{{"command":"{command}"}}}}"#))
    }

    fn shell_tool_name(&self) -> &'static str {
        QwenHookFormat::SHELL_TOOL
    }

    fn detect_paths(&self, home: &Path) -> Vec<PathBuf> {
        vec![home.join(".qwen")]
    }

    fn install(&self, home: &Path) -> Result<InstallOutcome, String> {
        let dir = home.join(".qwen");
        if !dir.exists() {
            return Ok(InstallOutcome::Skipped { reason: format!("~/.qwen not found at {} (Qwen Code not installed)", dir.display()) });
        }

        let path = dir.join("settings.json");
        let binary = "safe-chains hook qwen";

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
        Some(&QwenHookFormat)
    }
}

struct QwenHookFormat;

impl QwenHookFormat {
    /// The runtime tool id Qwen puts in `tool_name`. `Bash` is accepted as a matcher alias only; the
    /// payload carries this id (hooks docs, "Tool hooks receive the runtime tool id in `tool_name`").
    const SHELL_TOOL: &'static str = "run_shell_command";
}

#[derive(Deserialize)]
struct ToolInput {
    command: String,
    /// Where the command runs (`ShellToolParams.directory` in qwen-code v0.25.3).
    #[serde(default)]
    directory: Option<String>,
}

#[derive(Deserialize)]
struct QwenHookEnvelope {
    /// Optional so a harness that omits it still works; when present and naming another tool we
    /// abstain (see parse_envelope).
    #[serde(default)]
    tool_name: Option<String>,
    #[serde(default)]
    tool_input: Option<Value>,
    #[serde(default)]
    cwd: Option<String>,
}

impl HookFormat for QwenHookFormat {
    fn parse_input(&self, stdin: &str) -> Result<HookInput, ParseError> {
        let envelope: QwenHookEnvelope = serde_json::from_str(stdin).map_err(|e| ParseError::unparseable(e.to_string()))?;
        if let Some(name) = &envelope.tool_name
            && name != QwenHookFormat::SHELL_TOOL
            && name != "Bash"
        {
            return Err(ParseError::foreign_tool(format!("not a shell tool: {name}")));
        }
        let Some(raw_input) = envelope.tool_input else {
            return Err(ParseError::unparseable("missing field `tool_input`"));
        };
        let tool_input: ToolInput = serde_json::from_value(raw_input).map_err(|e| ParseError::unparseable(e.to_string()))?;
        Ok(HookInput::new(
            tool_input.command,
            super::envelope_dirs(
                super::env_root("QWEN_PROJECT_DIR"),
                envelope.cwd,
                super::CwdSource::Harness,
                tool_input.directory.as_deref(),
            ),
            None,
            None,
        ))
    }

    fn decision_pointer(&self) -> &'static str {
        "/hookSpecificOutput/permissionDecision" // mirrors Claude's nesting
    }

    fn attach_warning(&self, response: HookResponse, warning: &str) -> HookResponse {
        super::attach_system_message(response, warning, true)
    }

    fn render_response(&self, verdict: Verdict) -> HookResponse {
        if verdict.is_allowed() {
            let reason = allow_reason(verdict);
            // Qwen mirrors Claude Code's hookSpecificOutput envelope.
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
        // Qwen mirrors Claude Code's hookSpecificOutput envelope, including
        // additionalContext (injects model-visible text, no permission decision).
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
        super::with_cwd_field(
            json!({"hook_event_name": "PreToolUse", "tool_name": "run_shell_command", "tool_input": {"command": command}}),
            cwd,
        )
    }
}

fn hook_entry(binary: &str) -> Value {
    json!({
        "matcher": "^run_shell_command$",
        "hooks": [{
            "type": "command",
            "command": binary,
            "timeout": 60,
        }]
    })
}

fn has_safe_chains_hook(settings: &Value) -> bool {
    settings
        .get("hooks")
        .and_then(|h| h.get("PreToolUse"))
        .and_then(|arr| arr.as_array())
        .is_some_and(|entries| {
            entries
                .iter()
                .any(|entry| entry.get("hooks").and_then(|h| h.as_array()).is_some_and(|hooks| hooks.iter().any(is_our_hook)))
        })
}

const LEGACY_MATCHER: &str = "^Bash$";
const LEGACY_TIMEOUT: u64 = 60_000;

fn is_our_hook(hook: &Value) -> bool {
    hook.get("command").and_then(Value::as_str).is_some_and(|cmd| cmd.contains("safe-chains"))
}

fn migrate_legacy_entries(settings: &mut Value) -> bool {
    let Some(entries) = settings.pointer_mut("/hooks/PreToolUse").and_then(Value::as_array_mut) else {
        return false;
    };
    let mut changed = false;
    for entry in entries.iter_mut() {
        let ours = entry.get("hooks").and_then(Value::as_array).is_some_and(|hooks| hooks.iter().any(is_our_hook));
        if !ours {
            continue;
        }
        if entry.get("matcher").and_then(Value::as_str) == Some(LEGACY_MATCHER) {
            entry["matcher"] = json!("^run_shell_command$");
            changed = true;
        }
        let Some(hooks) = entry.get_mut("hooks").and_then(Value::as_array_mut) else {
            continue;
        };
        for hook in hooks.iter_mut().filter(|h| is_our_hook(h)) {
            if hook.get("timeout").and_then(Value::as_u64) == Some(LEGACY_TIMEOUT) {
                hook["timeout"] = json!(60);
                changed = true;
            }
        }
    }
    changed
}

fn add_hook(settings: &mut Value, binary: &str) -> Result<(), String> {
    super::append_hook_entry(settings, "hooks", "PreToolUse", hook_entry(binary))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verdict::SafetyLevel;

    fn target() -> QwenTarget {
        QwenTarget
    }

    /// Verbatim shape from the Qwen Code hooks docs.
    const QWEN_DOCS_SAMPLE: &str = r#"{
        "session_id": "abc123",
        "transcript_path": "/Users/me/.qwen/transcripts/abc.json",
        "cwd": "/Users/me/project",
        "hook_event_name": "PreToolUse",
        "timestamp": "2026-05-06T12:00:00Z",
        "permission_mode": "default",
        "tool_name": "run_shell_command",
        "tool_input": {"command": "ls -la"},
        "tool_use_id": "tu_123"
    }"#;

    #[test]
    fn install_no_qwen_dir_skips() {
        let dir = tempfile::tempdir().unwrap();
        let outcome = target().install(dir.path()).unwrap();
        assert!(matches!(outcome, InstallOutcome::Skipped { .. }));
    }

    #[test]
    fn install_creates_settings_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".qwen")).unwrap();
        let outcome = target().install(dir.path()).unwrap();
        assert!(matches!(outcome, InstallOutcome::Installed { .. }));
        let contents = std::fs::read_to_string(dir.path().join(".qwen/settings.json")).unwrap();
        let settings: Value = serde_json::from_str(&contents).unwrap();
        assert!(has_safe_chains_hook(&settings));
    }

    #[test]
    fn install_uses_runtime_id_matcher() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".qwen")).unwrap();
        target().install(dir.path()).unwrap();
        let contents = std::fs::read_to_string(dir.path().join(".qwen/settings.json")).unwrap();
        assert!(contents.contains("^run_shell_command$"));
        assert!(contents.contains("safe-chains hook qwen"));
    }

    #[test]
    fn install_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".qwen")).unwrap();
        target().install(dir.path()).unwrap();
        let outcome = target().install(dir.path()).unwrap();
        assert!(matches!(outcome, InstallOutcome::AlreadyConfigured { .. }));
    }

    #[test]
    fn install_migrates_the_old_bash_matcher_without_duplicating() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".qwen")).unwrap();
        let old = r#"{"hooks":{"PreToolUse":[
            {"matcher":"^Bash$","hooks":[{"type":"command","command":"safe-chains hook qwen","timeout":60000}]},
            {"matcher":"^Bash$","hooks":[{"type":"command","command":"my-own-hook","timeout":60000}]}
        ]}}"#;
        let path = dir.path().join(".qwen/settings.json");
        std::fs::write(&path, old).unwrap();

        let outcome = target().install(dir.path()).unwrap();
        assert!(matches!(outcome, InstallOutcome::Installed { .. }));
        let settings: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let entries = settings.pointer("/hooks/PreToolUse").and_then(Value::as_array).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0], hook_entry("safe-chains hook qwen"));
        assert_eq!(entries[1].get("matcher").and_then(Value::as_str), Some("^Bash$"));
        assert_eq!(entries[1].pointer("/hooks/0/timeout").and_then(Value::as_u64), Some(60000));

        let again = target().install(dir.path()).unwrap();
        assert!(matches!(again, InstallOutcome::AlreadyConfigured { .. }));
    }

    #[test]
    fn parse_input_extracts_command() {
        let parsed = QwenHookFormat.parse_input(QWEN_DOCS_SAMPLE).unwrap();
        assert_eq!(parsed.command, "ls -la");
        assert_eq!(parsed.raw_cwd(), Some("/Users/me/project"));
    }

    /// Qwen sends the runtime tool id in `tool_name`; `Bash` is only a matcher alias. Refusing the real
    /// name made the hook abstain on every command.
    #[test]
    fn parse_input_accepts_runtime_shell_id_and_the_alias() {
        for name in ["run_shell_command", "Bash"] {
            let json = format!(r#"{{"tool_name":"{name}","tool_input":{{"command":"ls"}}}}"#);
            assert_eq!(QwenHookFormat.parse_input(&json).unwrap().command, "ls");
        }
        let other = r#"{"tool_name":"write_file","tool_input":{"command":"ls"}}"#;
        assert!(QwenHookFormat.parse_input(other).is_err());
    }

    #[test]
    fn install_timeout_is_in_seconds() {
        let hook = hook_entry("safe-chains hook qwen");
        assert_eq!(hook.pointer("/hooks/0/timeout").and_then(Value::as_u64), Some(60));
    }

    #[test]
    fn parse_input_rejects_garbage() {
        assert!(QwenHookFormat.parse_input("not json").is_err());
        assert!(QwenHookFormat.parse_input("{}").is_err());
    }

    #[test]
    fn render_response_emits_claude_shaped_envelope() {
        let r = QwenHookFormat.render_response(Verdict::Allowed(SafetyLevel::Inert));
        let v: Value = serde_json::from_str(&r.stdout).unwrap();
        assert_eq!(v.pointer("/hookSpecificOutput/permissionDecision").and_then(|d| d.as_str()), Some("allow"),);
        assert_eq!(v.pointer("/hookSpecificOutput/hookEventName").and_then(|d| d.as_str()), Some("PreToolUse"),);
    }

    #[test]
    fn render_response_deny_emits_empty_body() {
        let r = QwenHookFormat.render_response(Verdict::Denied);
        assert_eq!(r.stdout, "");
    }
}
