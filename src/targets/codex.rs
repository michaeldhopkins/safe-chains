use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{HookFormat, HookInput, HookResponse, InstallOutcome, ParseError, Target};
use crate::verdict::Verdict;

pub struct CodexTarget;

const HOOK_COMMAND: &str = "safe-chains hook codex";

/// The events `--setup` registers, both answered by `safe-chains hook codex`. `PreToolUse` vetoes
/// gated commands before they run; `PermissionRequest` approves safe reads when Codex would
/// otherwise prompt (a sandbox escalation, or an `untrusted` approval policy).
const EVENTS: [&str; 2] = ["PreToolUse", "PermissionRequest"];

impl Target for CodexTarget {
    fn name(&self) -> &'static str {
        "codex"
    }

    fn display_name(&self) -> &'static str {
        "Codex (OpenAI)"
    }

    #[cfg(test)]
    fn sample_envelope(&self, tool: &str, command: &str) -> Option<String> {
        Some(format!(r#"{{"tool_name":"{tool}","tool_input":{{"command":"{command}"}}}}"#))
    }

    fn detect_paths(&self, home: &Path) -> Vec<PathBuf> {
        vec![home.join(".codex")]
    }

    /// Adds whichever of `EVENTS` is missing, so a user who installed the `PreToolUse` hook
    /// before `PermissionRequest` support gets the second entry from a re-run of `--setup`.
    fn install(&self, home: &Path) -> Result<InstallOutcome, String> {
        let dir = home.join(".codex");
        if !dir.exists() {
            return Ok(InstallOutcome::Skipped { reason: format!("~/.codex not found at {} (Codex CLI not installed)", dir.display()) });
        }

        let path = dir.join("hooks.json");
        let mut settings = if path.exists() {
            let contents = std::fs::read_to_string(&path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
            serde_json::from_str(&contents).map_err(|e| format!("Could not parse {}: {e}", path.display()))?
        } else {
            Value::Object(Map::new())
        };

        let missing: Vec<&str> = EVENTS.into_iter().filter(|event| !has_safe_chains_hook(&settings, event)).collect();
        if missing.is_empty() {
            return Ok(InstallOutcome::AlreadyConfigured { path });
        }
        for event in missing {
            add_hook(&mut settings, event, HOOK_COMMAND).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        let output = serde_json::to_string_pretty(&settings).expect("serializing valid JSON");
        std::fs::write(&path, format!("{output}\n")).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
        Ok(InstallOutcome::Installed { path })
    }

    fn hook_format(&self) -> Option<&dyn HookFormat> {
        Some(&CodexHookFormat)
    }

    /// Codex names the event in `hook_event_name`, which it sets itself (the agent cannot reach
    /// it). Anything that is not a `PermissionRequest`, an envelope without the field included,
    /// keeps the `PreToolUse` answer this target has always given.
    fn hook_format_for(&self, stdin: &str) -> Option<&dyn HookFormat> {
        if event_name(stdin).as_deref() == Some("PermissionRequest") { Some(&CodexPermissionRequestFormat) } else { Some(&CodexHookFormat) }
    }

    fn hook_formats(&self) -> Vec<&dyn HookFormat> {
        vec![&CodexHookFormat, &CodexPermissionRequestFormat]
    }
}

#[derive(Deserialize)]
struct EventProbe {
    #[serde(default)]
    hook_event_name: Option<String>,
}

fn event_name(stdin: &str) -> Option<String> {
    serde_json::from_str::<EventProbe>(stdin).ok().and_then(|probe| probe.hook_event_name)
}

struct CodexHookFormat;

#[derive(Deserialize)]
struct ToolInput {
    command: String,
}

#[derive(Deserialize)]
struct CodexHookEnvelope {
    #[serde(default)]
    hook_event_name: Option<String>,
    /// Optional so a harness that omits it still works; when present and naming another tool we
    /// abstain (see parse_envelope).
    #[serde(default)]
    tool_name: Option<String>,
    #[serde(default)]
    tool_input: Option<Value>,
    #[serde(default)]
    cwd: Option<String>,
    /// `Some(true)` on `PreToolUse` from CLI 0.175+: the command runs on another filesystem and
    /// `cwd` is the host folder. Absent on older CLIs and on a local command.
    #[serde(default)]
    tool_target_is_remote: Option<bool>,
}

/// The workspace root of a Codex hook: the folder the hook process runs in. Codex starts every
/// hook in the turn folder (codex-rs `hooks/src/events/permission_request.rs`, tag rust-v0.178.0,
/// unchanged since rust-v0.172.0), which the model cannot change, while the envelope's top-level
/// `cwd` is the folder the command runs in, which the model picks with `workdir`. A folder that is
/// no usable workspace (the filesystem root, or one that cannot be read) is no root.
fn hook_process_root() -> Option<String> {
    let dir = std::env::current_dir().ok()?;
    let dir = dir.to_str()?;
    bounds_a_workspace(dir).then(|| dir.to_string())
}

/// Whether the envelope's folder is the folder the hook runs in, so the folder the command runs in
/// is the turn's own. The process's folder is the kernel's spelling of it (`/private/var/...`
/// where Codex may report `/var/...`), so two spellings of one directory are the same folder.
pub(super) fn is_the_root(root: &str, folder: &str) -> bool {
    // Empty and `.` segments are folded on the spelling, so `/w/.` and `/w//` are `/w`. `..` is
    // not: through a link it climbs from the link's target, so only the physical comparison may
    // equate `/w/sub/..` with `/w`.
    let plain = |dir: &str| {
        let mut parts: Vec<&str> = Vec::new();
        for part in dir.split('/') {
            match part {
                "" | "." => {}
                _ => parts.push(part),
            }
        }
        crate::engine::resolve::regions::Spelled::of(&format!("/{}", parts.join("/")))
    };
    plain(root) == plain(folder) || plain(&crate::pathctx::physical_directory(root)) == plain(&crate::pathctx::physical_directory(folder))
}

impl CodexHookFormat {
    #[cfg(test)]
    fn parse_in(&self, stdin: &str, root: Option<String>) -> Result<HookInput, ParseError> {
        self.parse_with_root(stdin, root)
    }

    fn parse_with_root(&self, stdin: &str, root: Option<String>) -> Result<HookInput, ParseError> {
        let envelope: CodexHookEnvelope = serde_json::from_str(stdin).map_err(|e| ParseError::unparseable(e.to_string()))?;
        if let Some(event) = &envelope.hook_event_name
            && event != "PreToolUse"
        {
            return Err(ParseError::unknown_event(format!("not a PreToolUse: {event}")));
        }
        if let Some(name) = &envelope.tool_name
            && name != "Bash"
        {
            return Err(ParseError::foreign_tool(format!("not a shell tool: {name}")));
        }
        let Some(raw_input) = envelope.tool_input else {
            return Err(ParseError::unparseable("missing field `tool_input`"));
        };
        let tool_input: ToolInput = serde_json::from_value(raw_input).map_err(|e| ParseError::unparseable(e.to_string()))?;
        // The envelope's `cwd` is where the command runs (since 0.166), chosen by the model. It
        // is never the root: a folder other than the hook's own is marked declared, so a folder
        // outside the root drops the root to the unknown folder instead of adopting it. When
        // `tool_target_is_remote` is true the same field is the host folder (`tool_cwd` unset), so
        // the command's folder stays unknown and nothing reads local files or strips host paths.
        // `workspace_roots`, `workspace_cwd`, `parent_tool_use_id` and `review_only` are ignored:
        // the root stays this process's folder, and a recorded review gets the same decision.
        let remote = envelope.tool_target_is_remote == Some(true);
        let (reported, declared) = if remote {
            (None, None)
        } else if root.is_some() {
            (envelope.cwd.clone(), None)
        } else {
            (None, envelope.cwd.as_deref())
        };
        Ok(HookInput::new(
            tool_input.command,
            super::envelope_dirs(root, reported, super::CwdSource::Model, declared),
            // No scratchpad layout researched for this harness yet (see docs/design/agent-scratchpad.md).
            None,
            None,
        )
        .with_remote(remote))
    }
}

impl HookFormat for CodexHookFormat {
    fn parse_input(&self, stdin: &str) -> Result<HookInput, ParseError> {
        self.parse_with_root(stdin, hook_process_root())
    }

    fn decision_pointer(&self) -> &'static str {
        "/hookSpecificOutput/permissionDecision" // mirrors Claude's nesting
    }

    fn attach_warning(&self, response: HookResponse, warning: &str) -> HookResponse {
        super::prepend_reason_when_decision(response, &["deny"], None, Some(("hookSpecificOutput", "permissionDecisionReason")), warning)
    }

    fn render_response(&self, _verdict: Verdict) -> HookResponse {
        // SAFE command → emit nothing. A PreToolUse `permissionDecision:"allow"` is still rejected
        // as unsupported (v0.144.3 through v0.160.1), and Codex "continues on unsupported output"
        // anyway. Silence lets the safe command run through Codex's own flow; where that flow
        // would prompt, the PermissionRequest format below approves it.
        HookResponse { stdout: String::new(), exit_code: 0 }
    }

    // Codex has no human-review-on-silence (only sandbox-escape prompts) and no `ask`, but its
    // sandbox permits BROAD READS (`cat /etc/shadow` runs), so a gated command must be denied by
    // the hook. See docs/design/harness-capability-model.md. Verified against v0.144.3, 2026-07-13.
    fn gated_policy(&self) -> super::GatedPolicy {
        super::GatedPolicy::Deny
    }

    fn render_deny(&self, reason: &str) -> HookResponse {
        let body = json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": reason,
            }
        });
        HookResponse { stdout: serde_json::to_string(&body).unwrap_or_default(), exit_code: 0 }
    }

    #[cfg(any(test, feature = "test-home"))]
    fn cwd_envelope(&self, command: &str, cwd: Option<&Value>) -> String {
        super::with_cwd_field(json!({"hook_event_name": "PreToolUse", "tool_name": "Bash", "tool_input": {"command": command}}), cwd)
    }
}

/// Codex's `PermissionRequest` event (v0.122.0 and later): it fires only when Codex is about to
/// ask for approval, and an `allow` answers that prompt. Anything short of a safe read emits
/// nothing, which leaves Codex's normal approval in place, so `gated_policy` keeps the `Defer`
/// default. Only `allow` is ever emitted: `updatedInput`, `updatedPermissions` and
/// `interrupt:true` make Codex fail the hook.
struct CodexPermissionRequestFormat;

/// A host-level network approval arrives as the command with a `network-access <host>`
/// description, and is classified like any other request: the classifier judges network commands
/// for Codex as it does for Claude Code.
#[derive(Deserialize)]
struct PermissionRequestToolInput {
    command: String,
}

/// `tool_input` holds only the command and its description. The folder the command runs in is the
/// top-level `cwd` (from 0.166, the exec's own folder, which the model picks with `workdir`;
/// before, the turn's folder).
#[derive(Deserialize)]
struct PermissionRequestEnvelope {
    hook_event_name: String,
    tool_name: String,
    #[serde(default)]
    tool_input: Option<Value>,
    #[serde(default)]
    cwd: Option<String>,
}

impl CodexPermissionRequestFormat {
    #[cfg(test)]
    fn parse_in(&self, stdin: &str, root: Option<String>) -> Result<HookInput, ParseError> {
        self.parse_with_root(stdin, root)
    }

    fn parse_with_root(&self, stdin: &str, root: Option<String>) -> Result<HookInput, ParseError> {
        let envelope: PermissionRequestEnvelope = serde_json::from_str(stdin).map_err(|e| ParseError::unparseable(e.to_string()))?;
        if envelope.hook_event_name != "PermissionRequest" {
            return Err(ParseError::unknown_event(format!("not a PermissionRequest: {}", envelope.hook_event_name)));
        }
        // Required here, not optional: this event also carries `apply_patch`, whose
        // `tool_input.command` is a patch, and MCP calls, `write_stdin` and `request_permissions`.
        if envelope.tool_name != "Bash" {
            return Err(ParseError::foreign_tool(format!("not a shell tool: {}", envelope.tool_name)));
        }
        let Some(raw_input) = envelope.tool_input else {
            return Err(ParseError::unparseable("missing field `tool_input`"));
        };
        let tool_input: PermissionRequestToolInput =
            serde_json::from_value(raw_input).map_err(|e| ParseError::unparseable(e.to_string()))?;
        let Some(envelope_cwd) = envelope.cwd else {
            return Err(ParseError::unparseable("missing field `cwd`"));
        };
        // The workspace root is the folder the hook process runs in, as Claude Code's hook takes
        // its root from the process and never from the command's folder. A root that is the whole
        // filesystem, or one that is not a path at all, would put every write inside it.
        let Some(root) = root else {
            return Err(ParseError::declined("no usable workspace in the hook's working directory"));
        };
        if !bounds_a_workspace(&envelope_cwd) {
            return Err(ParseError::declined(format!("no usable workspace in cwd: {envelope_cwd}")));
        }
        // The envelope's `cwd` is where the command runs, chosen by the model, never the root.
        // When it is the hook's own folder the model named no other, and (as before 0.166) the
        // command's folder stays unknown, so writes are judged at the folder level. Any other
        // folder is model-declared: `declared_cwd` marks it so, and one outside the root drops the
        // root to the unknown folder instead of adopting it.
        let declared = (!is_the_root(&root, &envelope_cwd)).then_some(envelope_cwd.as_str());
        Ok(HookInput::new(tool_input.command, super::envelope_dirs(Some(root), None, super::CwdSource::Model, declared), None, None))
    }
}

impl HookFormat for CodexPermissionRequestFormat {
    fn parse_input(&self, stdin: &str) -> Result<HookInput, ParseError> {
        self.parse_with_root(stdin, hook_process_root())
    }

    fn decision_pointer(&self) -> &'static str {
        "/hookSpecificOutput/decision/behavior"
    }

    fn render_response(&self, verdict: Verdict) -> HookResponse {
        if !verdict.is_allowed() {
            return HookResponse { stdout: String::new(), exit_code: 0 };
        }
        let body = json!({
            "hookSpecificOutput": {
                "hookEventName": "PermissionRequest",
                "decision": { "behavior": "allow" },
            }
        });
        HookResponse { stdout: serde_json::to_string(&body).unwrap_or_default(), exit_code: 0 }
    }

    #[cfg(any(test, feature = "test-home"))]
    fn cwd_envelope(&self, command: &str, cwd: Option<&Value>) -> String {
        super::with_cwd_field(
            json!({
                "hook_event_name": "PermissionRequest",
                "tool_name": "Bash",
                "tool_input": {"command": command, "description": "run outside the sandbox"}
            }),
            cwd,
        )
    }
}

/// An absolute path that still names a directory below `/` once `.` and `..` are folded away, so
/// `/.`, `/Users/..` and `//` are refused like `/` itself.
fn bounds_a_workspace(cwd: &str) -> bool {
    if !cwd.starts_with('/') {
        return false;
    }
    let mut depth = 0usize;
    for part in cwd.split('/') {
        match part {
            "" | "." => {}
            ".." => depth = depth.saturating_sub(1),
            _ => depth += 1,
        }
    }
    depth > 0
}

fn hook_entry(binary: &str) -> Value {
    json!({
        "matcher": "Bash",
        "hooks": [{
            "type": "command",
            "command": binary,
        }]
    })
}

/// An entry counts only when it runs `safe-chains hook codex` on shell calls: one under an
/// `apply_patch` matcher, or running another target's hook, leaves `Bash` uncovered on that event.
fn has_safe_chains_hook(settings: &Value, event: &str) -> bool {
    settings
        .get("hooks")
        .and_then(|h| h.get(event))
        .and_then(|arr| arr.as_array())
        .is_some_and(|entries| {
            entries.iter().any(|entry| {
                matcher_covers_bash(entry.get("matcher"))
                    && entry.get("hooks").and_then(|h| h.as_array()).is_some_and(|hooks| {
                        hooks
                            .iter()
                            .any(|hook| hook.get("command").and_then(|c| c.as_str()).is_some_and(|cmd| cmd.contains(HOOK_COMMAND)))
                    })
            })
        })
}

fn matcher_covers_bash(matcher: Option<&Value>) -> bool {
    match matcher {
        None | Some(Value::Null) => true,
        Some(Value::String(m)) => m.is_empty() || m == "*" || m.contains("Bash"),
        Some(_) => false,
    }
}

/// Codex nests lifecycle events under a top-level `hooks` object (NOT Claude's flat `PreToolUse`
/// key) — a flat key makes Codex reject the whole file. See developers.openai.com/codex/hooks.
///
/// This used to REPLACE a wrong-typed `hooks` or `PreToolUse` value with an empty one, destroying
/// whatever the user had there without saying so. The shared helper refuses instead: an unreadable
/// value is usually a hand-edit or a schema we don't know, and rewriting config we did not
/// understand is not ours to do.
fn add_hook(settings: &mut Value, event: &str, binary: &str) -> Result<(), String> {
    super::append_hook_entry(settings, "hooks", event, hook_entry(binary))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verdict::SafetyLevel;

    fn target() -> CodexTarget {
        CodexTarget
    }

    fn installed(home: &Path) -> Value {
        let contents = std::fs::read_to_string(home.join(".codex/hooks.json")).unwrap();
        serde_json::from_str(&contents).unwrap()
    }

    /// The folder the hook process runs in, standing in for `std::env::current_dir()`.
    const HOOK_DIR: &str = "/w";

    fn permission_request(tool: &str, command: &str) -> String {
        permission_request_in(tool, command, HOOK_DIR)
    }

    /// A `PermissionRequest` envelope as Codex sends it (0.172.0): `tool_input` holds the command
    /// and its description, and the top-level `cwd` is the folder the command runs in.
    fn permission_request_in(tool: &str, command: &str, folder: &str) -> String {
        json!({
            "session_id": "s",
            "turn_id": "t",
            "transcript_path": null,
            "cwd": folder,
            "hook_event_name": "PermissionRequest",
            "model": "m",
            "permission_mode": "default",
            "tool_name": tool,
            "tool_input": { "command": command, "description": "needs to write outside the sandbox" },
        })
        .to_string()
    }

    /// `parse_input` with the hook process running in `HOOK_DIR`.
    fn parse_permission(stdin: &str) -> Result<HookInput, ParseError> {
        CodexPermissionRequestFormat.parse_in(stdin, Some(HOOK_DIR.to_string()))
    }

    #[test]
    fn install_no_codex_dir_skips() {
        let dir = tempfile::tempdir().unwrap();
        let outcome = target().install(dir.path()).unwrap();
        assert!(matches!(outcome, InstallOutcome::Skipped { .. }));
    }

    #[test]
    fn install_creates_hooks_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".codex")).unwrap();
        let outcome = target().install(dir.path()).unwrap();
        assert!(matches!(outcome, InstallOutcome::Installed { .. }));
        let settings = installed(dir.path());
        for event in EVENTS {
            assert!(has_safe_chains_hook(&settings, event), "{event} not installed");
        }
        // Codex nests events under a top-level `hooks` object; a flat top-level `PreToolUse`
        // (Claude's shape) makes Codex reject the entire file (`unknown field PreToolUse`).
        assert!(settings.get("PreToolUse").is_none(), "must not use Claude's flat PreToolUse key");
        assert!(settings.get("PermissionRequest").is_none(), "must not use a flat PermissionRequest key");
        assert_eq!(settings.as_object().map(|o| o.len()), Some(1), "only the `hooks` key: {settings}");
    }

    #[test]
    fn install_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".codex")).unwrap();
        target().install(dir.path()).unwrap();
        let first = installed(dir.path());
        let outcome = target().install(dir.path()).unwrap();
        assert!(matches!(outcome, InstallOutcome::AlreadyConfigured { .. }));
        assert_eq!(installed(dir.path()), first, "a second run must not add duplicate entries");
    }

    #[test]
    fn install_adds_permission_request_beside_an_older_pre_tool_use_install() {
        let dir = tempfile::tempdir().unwrap();
        let codex_dir = dir.path().join(".codex");
        std::fs::create_dir(&codex_dir).unwrap();
        let older = json!({"hooks": {"PreToolUse": [hook_entry(HOOK_COMMAND)]}});
        std::fs::write(codex_dir.join("hooks.json"), older.to_string()).unwrap();

        let outcome = target().install(dir.path()).unwrap();
        assert!(matches!(outcome, InstallOutcome::Installed { .. }));
        let settings = installed(dir.path());
        assert!(has_safe_chains_hook(&settings, "PermissionRequest"));
        assert_eq!(settings["hooks"]["PreToolUse"], older["hooks"]["PreToolUse"], "the existing entry must be left exactly as it was");
    }

    #[test]
    fn install_uses_subcommand_invocation() {
        // The binary entry must be `safe-chains hook codex`, not just
        // `safe-chains`, so the runtime knows which envelope to emit.
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".codex")).unwrap();
        target().install(dir.path()).unwrap();
        let settings = installed(dir.path());
        for event in EVENTS {
            assert_eq!(settings["hooks"][event][0]["hooks"][0]["command"], HOOK_COMMAND);
            assert_eq!(settings["hooks"][event][0]["matcher"], "Bash");
        }
    }

    #[test]
    fn install_preserves_existing_hooks() {
        let dir = tempfile::tempdir().unwrap();
        let codex_dir = dir.path().join(".codex");
        std::fs::create_dir(&codex_dir).unwrap();
        std::fs::write(
            codex_dir.join("hooks.json"),
            r#"{"hooks": {"PostToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "log-it"}]}], "PermissionRequest": [{"matcher": "apply_patch", "hooks": [{"type": "command", "command": "mine"}]}]}}"#,
        )
        .unwrap();
        target().install(dir.path()).unwrap();
        let settings = installed(dir.path());
        assert!(has_safe_chains_hook(&settings, "PreToolUse"));
        assert!(has_safe_chains_hook(&settings, "PermissionRequest"));
        assert!(settings["hooks"].get("PostToolUse").is_some(), "existing PostToolUse must be preserved");
        assert_eq!(settings["hooks"]["PermissionRequest"][0]["hooks"][0]["command"], "mine", "the user's own entry comes first, untouched");
    }

    #[test]
    fn parse_input_extracts_command() {
        let stdin = r#"{"tool_name": "Bash", "tool_input": {"command": "ls -la"}}"#;
        let parsed = CodexHookFormat.parse_input(stdin).unwrap();
        assert_eq!(parsed.command, "ls -la");
    }

    #[test]
    fn parse_input_with_optional_cwd() {
        let stdin = r#"{"tool_input": {"command": "pwd"}, "cwd": "/Users/me"}"#;
        let parsed = CodexHookFormat.parse_input(stdin).unwrap();
        assert_eq!(parsed.raw_cwd(), Some("/Users/me"));
    }

    #[test]
    fn a_dot_segment_spelling_of_the_hook_folder_is_the_hook_folder() {
        for spelling in ["/w/.", "/w/./", "/w//", "/w/"] {
            assert!(is_the_root("/w", spelling), "{spelling}");
        }
        assert!(!is_the_root("/w", "/w/sub") && !is_the_root("/w", "/wx"));
        assert!(!is_the_root("/w", "/w/sub/.."), "a `..` spelling is left to the physical comparison");
    }

    #[test]
    fn pre_tool_use_takes_the_root_from_the_hook_folder_and_the_reported_folder_as_declared() {
        let pre = |folder: &str, root: Option<&str>| {
            let stdin =
                json!({"hook_event_name": "PreToolUse", "tool_name": "Bash", "tool_input": {"command": "ls"}, "cwd": folder}).to_string();
            CodexHookFormat.parse_in(&stdin, root.map(str::to_string)).unwrap()
        };
        let own = pre("/w", Some("/w"));
        assert_eq!((own.raw_cwd(), own.raw_root(), own.raw_cwd_declared()), (Some("/w"), Some("/w"), false));
        let elsewhere = pre("/other", Some("/w"));
        assert_eq!((elsewhere.raw_cwd(), elsewhere.raw_root(), elsewhere.raw_cwd_declared()), (Some("/other"), Some("/w"), true));
        let no_root = pre("/other", None);
        assert!(no_root.raw_cwd_declared() && no_root.raw_root().is_none(), "no usable hook folder: the reported one is still no root");
    }

    /// `PreToolUse` fields introduced through CLI 0.178.0 (`parent_tool_use_id`, `workspace_cwd`,
    /// `review_only`, `tool_target_is_remote`, `workspace_roots`). Only `tool_target_is_remote: true`
    /// changes placement, keeping the host folder out of the command's `cwd` while preserving the
    /// hook process folder as the root.
    #[test]
    fn a_remote_pre_tool_use_places_the_command_in_the_unknown_folder() {
        let plain = |folder: &str| {
            json!({"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"ls"},"cwd":folder}).to_string()
        };
        let extra = |folder: &str, remote: Value, review_only: bool| {
            json!({
                "hook_event_name": "PreToolUse",
                "tool_name": "Bash",
                "tool_input": {"command": "ls"},
                "cwd": folder,
                "workspace_roots": ["/not/the/root"],
                "parent_tool_use_id": "parent",
                "workspace_cwd": "/session",
                "review_only": review_only,
                "tool_target_is_remote": remote,
            })
            .to_string()
        };
        let same = |a: &HookInput, b: &HookInput| {
            (a.command.as_str(), a.raw_cwd(), a.raw_root(), a.raw_cwd_declared())
                == (b.command.as_str(), b.raw_cwd(), b.raw_root(), b.raw_cwd_declared())
        };
        for folder in ["/w", "/w/sub", "/other", "relative"] {
            let local = CodexHookFormat.parse_in(&plain(folder), Some(HOOK_DIR.to_string())).expect("local envelope parses");
            for remote in [json!(false), json!(null)] {
                for review_only in [false, true] {
                    let parsed = CodexHookFormat
                        .parse_in(&extra(folder, remote.clone(), review_only), Some(HOOK_DIR.to_string()))
                        .expect("parses");
                    assert!(same(&parsed, &local), "{folder} remote={remote} review_only={review_only}");
                }
            }
        }
        for review_only in [false, true] {
            let remote = CodexHookFormat
                .parse_in(&extra("/w/sub", json!(true), review_only), Some(HOOK_DIR.to_string()))
                .expect("remote envelope parses");
            assert_eq!(remote.raw_cwd(), Some(super::super::UNKNOWN_WORKDIR));
            assert!(!remote.raw_cwd_declared());
            assert_eq!(remote.raw_root(), Some(HOOK_DIR));
            let ctx = crate::engine::resolve::regions::with_grants(&[("/w", true, true), ("/w/sub", true, true)], || {
                super::super::hook_dirs(&CodexHookFormat, &remote, None).path_ctx(None)
            });
            assert_eq!(ctx.test_dirs().0, Some(super::super::UNKNOWN_WORKDIR), "the host folder is not where the command runs");
            assert_eq!(ctx.test_dirs().1, Some(HOOK_DIR), "the hook process folder stays the root");
        }
    }

    #[test]
    fn permission_request_ignores_pre_tool_use_fields_from_0_178() {
        let mut payload: Value =
            serde_json::from_str(&permission_request_in("Bash", "ls", "/w/sub")).expect("valid permission request fixture");
        payload["workspace_roots"] = json!(["/not/the/root"]);
        payload["parent_tool_use_id"] = json!("parent");
        payload["workspace_cwd"] = json!("/w");
        payload["review_only"] = json!(true);
        payload["tool_target_is_remote"] = json!(true);
        let parsed = parse_permission(&payload.to_string()).expect("permission request parses");
        let plain = parse_permission(&permission_request_in("Bash", "ls", "/w/sub")).expect("plain parses");
        assert_eq!(
            (parsed.command.as_str(), parsed.raw_cwd(), parsed.raw_root(), parsed.raw_cwd_declared()),
            (plain.command.as_str(), plain.raw_cwd(), plain.raw_root(), plain.raw_cwd_declared()),
        );
    }

    #[test]
    fn parse_input_rejects_garbage() {
        assert!(CodexHookFormat.parse_input("not json").is_err());
        assert!(CodexHookFormat.parse_input("{}").is_err());
    }

    #[test]
    fn render_response_safe_emits_empty_body() {
        // A PreToolUse `permissionDecision:"allow"` is unsupported on Codex. A safe command emits
        // nothing (Codex continues → runs it); it must NOT emit an allow envelope.
        let r = CodexHookFormat.render_response(Verdict::Allowed(SafetyLevel::Inert));
        assert_eq!(r.stdout, "");
        let r = CodexHookFormat.render_response(Verdict::Denied);
        assert_eq!(r.stdout, "");
    }

    #[test]
    fn gated_command_is_denied_with_the_supported_shape() {
        // Codex handles a gated command by DENYING (no interactive approval, sandbox permits reads).
        assert_eq!(CodexHookFormat.gated_policy(), super::super::GatedPolicy::Deny);
        let r = CodexHookFormat.render_deny("blocked: not on the allowlist");
        let v: Value = serde_json::from_str(&r.stdout).unwrap();
        assert_eq!(v.pointer("/hookSpecificOutput/permissionDecision").and_then(|d| d.as_str()), Some("deny"));
        assert_eq!(v.pointer("/hookSpecificOutput/hookEventName").and_then(|d| d.as_str()), Some("PreToolUse"));
        assert_eq!(
            v.pointer("/hookSpecificOutput/permissionDecisionReason").and_then(|d| d.as_str()),
            Some("blocked: not on the allowlist"),
        );
        assert_eq!(r.exit_code, 0);
    }

    #[test]
    fn render_context_defaults_to_abstain() {
        // Codex's hook schema isn't verified for context injection, so it keeps
        // the safe default: emit nothing, leaving the normal flow untouched.
        let r = CodexHookFormat.render_context("anything");
        assert_eq!(r.stdout, "");
        assert_eq!(r.exit_code, 0);
    }

    #[test]
    fn routes_only_a_permission_request_to_the_permission_format() {
        let t = target();
        let pointer = |stdin: &str| t.hook_format_for(stdin).map(|f| f.decision_pointer());
        let permission = CodexPermissionRequestFormat.decision_pointer();
        let pre_tool_use = CodexHookFormat.decision_pointer();
        assert_eq!(pointer(&permission_request("Bash", "ls")), Some(permission));
        for other in [
            r#"{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"ls"}}"#,
            r#"{"tool_name":"Bash","tool_input":{"command":"ls"}}"#,
            r#"{"hook_event_name":"permissionrequest","tool_name":"Bash","tool_input":{"command":"ls"}}"#,
            r#"{"hook_event_name":7,"tool_name":"Bash","tool_input":{"command":"ls"}}"#,
            "not json",
            "",
        ] {
            assert_eq!(pointer(other), Some(pre_tool_use), "{other} must keep the PreToolUse answer");
        }
    }

    #[test]
    fn permission_request_passes_shell_syntax_and_network_approvals_to_the_classifier() {
        for command in [
            "echo $(cat x)", "echo `cat x`", "diff <(ls) b", "curl https://x/$HOME", "read l < f", "cat f | xargs curl",
            "git status && ls", "ls; ls", "ls\nls", "cat *", "cat ~/x", "ls {a,b}", "git status", "bash -c 'ls -la'",
        ] {
            let parsed = parse_permission(&permission_request("Bash", command)).unwrap();
            assert_eq!(parsed.command, command);
        }
        let mut network: Value = serde_json::from_str(&permission_request("Bash", "curl https://example.com")).unwrap();
        for description in [json!("network-access example.com"), json!(null), json!(7)] {
            network["tool_input"]["description"] = description.clone();
            let parsed = parse_permission(&network.to_string());
            assert_eq!(parsed.map(|p| p.command).ok().as_deref(), Some("curl https://example.com"), "{description}");
        }
    }

    #[test]
    fn permission_request_parses_a_bash_envelope() {
        let parsed = parse_permission(&permission_request("Bash", "git status")).unwrap();
        assert_eq!(parsed.command, "git status");
        assert_eq!(parsed.raw_cwd(), Some(super::super::UNKNOWN_WORKDIR), "the folder is the hook's own: the command's stays unknown");
        assert!(!parsed.raw_cwd_declared());
        assert_eq!(parsed.raw_root(), Some("/w"), "the hook's working directory is the root");
    }

    #[test]
    fn permission_request_takes_the_folder_it_reports_as_declared() {
        let parsed = parse_permission(&permission_request_in("Bash", "git status", "/w/sub")).unwrap();
        assert_eq!(parsed.command, "git status");
        assert_eq!(parsed.raw_cwd(), Some("/w/sub"));
        assert!(parsed.raw_cwd_declared(), "the model chose the folder; it is never the root");
        assert_eq!(parsed.raw_root(), Some("/w"), "the hook's working directory stays the root");
        let trailing = parse_permission(&permission_request_in("Bash", "ls", "/w/")).unwrap();
        assert!(!trailing.raw_cwd_declared(), "a trailing slash is still the hook's folder");
        assert_eq!(trailing.raw_cwd(), Some(super::super::UNKNOWN_WORKDIR));
    }

    #[test]
    fn permission_request_needs_a_hook_folder_that_bounds_a_workspace() {
        let payload = permission_request("Bash", "ls");
        assert!(CodexPermissionRequestFormat.parse_in(&payload, None).is_err(), "no usable working directory: no root");
    }

    #[test]
    fn permission_request_abstains_on_every_other_tool() {
        for tool in ["apply_patch", "write_stdin", "request_permissions", "mcp__server__tool", "Edit", "bash"] {
            let Err(err) = parse_permission(&permission_request(tool, "ls")) else {
                panic!("{tool} was classified as a shell command");
            };
            assert!(!err.refuses(), "{tool} abstains");
        }
        let no_tool = r#"{"hook_event_name":"PermissionRequest","tool_input":{"command":"ls"},"cwd":"/w"}"#;
        let Err(err) = parse_permission(no_tool) else {
            panic!("tool_name is required");
        };
        assert!(err.refuses(), "a missing tool_name is unreadable");
        let pre_tool_use = r#"{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"ls"},"cwd":"/w"}"#;
        assert!(parse_permission(pre_tool_use).is_err());
        let argv = r#"{"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":["ls"]},"cwd":"/w"}"#;
        assert!(parse_permission(argv).is_err(), "only a command string is classified");
    }

    #[test]
    fn abstains_on_model_request_and_other_unhandled_events() {
        let t = target();
        let routed = |stdin: &str| t.hook_format_for(stdin).map(|f| f.parse_input(stdin));
        let pre_model = json!({
            "session_id": "s",
            "turn_id": "t",
            "cwd": "/w",
            "transcript_path": null,
            "model": "gpt-5",
            "hook_event_name": "PreModelRequest",
        })
        .to_string();
        let post_model = json!({
            "session_id": "s",
            "turn_id": "t",
            "cwd": "/w",
            "transcript_path": null,
            "model": "gpt-5",
            "hook_event_name": "PostModelRequest",
            "status": "completed",
            "error": null,
            "token_usage": {
                "cached_input_tokens": 0,
                "input_tokens": 10,
                "output_tokens": 5,
                "reasoning_output_tokens": 0,
                "total_tokens": 15,
            },
        })
        .to_string();
        for payload in [&pre_model, &post_model] {
            let err = routed(payload).expect("format").err().expect("model-request is not this hook's event");
            assert!(err.refuses(), "{}", err.message);
            assert!(err.message.contains("not a PreToolUse"), "{}", err.message);
        }
        for event in ["PreModelRequest", "PostModelRequest", "PostToolUse", "SessionStart", "SessionEnd", "UserPromptSubmit", "Stop"] {
            let with_tool = json!({
                "hook_event_name": event,
                "tool_name": "Bash",
                "tool_input": {"command": "rm -rf /"},
                "cwd": "/w",
            })
            .to_string();
            assert!(matches!(routed(&with_tool), Some(Err(_))), "{event} must abstain");
        }
        assert!(CodexHookFormat.parse_input(&permission_request("Bash", "ls")).is_err());
    }

    #[test]
    fn permission_request_allows_exactly_the_documented_shape() {
        for level in [SafetyLevel::Inert, SafetyLevel::SafeRead, SafetyLevel::SafeWrite] {
            let r = CodexPermissionRequestFormat.render_response(Verdict::Allowed(level));
            assert_eq!(r.exit_code, 0);
            let v: Value = serde_json::from_str(&r.stdout).unwrap();
            assert_eq!(v, json!({"hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": {"behavior": "allow"}}}));
        }
    }

    #[test]
    fn permission_request_emits_nothing_short_of_a_safe_verdict() {
        assert_eq!(CodexPermissionRequestFormat.gated_policy(), super::super::GatedPolicy::Defer);
        for r in [
            CodexPermissionRequestFormat.render_response(Verdict::Denied),
            CodexPermissionRequestFormat.render_deny("x"),
            CodexPermissionRequestFormat.render_ask("x"),
            CodexPermissionRequestFormat.render_context("x"),
        ] {
            assert_eq!(r.stdout, "");
            assert_eq!(r.exit_code, 0);
        }
    }

    #[test]
    fn permission_request_needs_a_cwd_that_bounds_a_workspace() {
        let with_cwd = |cwd: Value| {
            json!({"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"ls"},"cwd":cwd}).to_string()
        };
        for unusable in [json!("/"), json!("//"), json!(""), json!("relative/dir"), json!(null), json!(7)] {
            assert!(parse_permission(&with_cwd(unusable.clone())).is_err(), "cwd {unusable} must abstain");
        }
        let missing = r#"{"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"ls"}}"#;
        assert!(parse_permission(missing).is_err());
        assert!(parse_permission(&with_cwd(json!("/w"))).is_ok());
    }

    #[test]
    fn the_folder_is_unknown_when_the_envelope_names_the_hooks_own() {
        assert!(CodexHookFormat.cwd_is_the_commands());
        assert!(CodexPermissionRequestFormat.cwd_is_the_commands(), "the format trusts a folder it is given");
        let old = parse_permission(&permission_request("Bash", "ls")).unwrap();
        let old_ctx = super::super::hook_dirs(&CodexPermissionRequestFormat, &old, None).path_ctx(None);
        assert_eq!(old_ctx.test_dirs(), (Some(super::super::UNKNOWN_WORKDIR), Some(super::super::UNKNOWN_WORKDIR)));
        let granted_ctx = crate::engine::resolve::regions::with_grants(&[("/w", true, true)], || {
            super::super::hook_dirs(&CodexPermissionRequestFormat, &old, None).path_ctx(None)
        });
        assert_eq!(granted_ctx.test_dirs().0, Some(super::super::UNKNOWN_WORKDIR));
        assert_eq!(granted_ctx.test_dirs().1, Some("/w"), "a granted session cwd stays the workspace root");
    }

    /// The root is the session's own folder, never the one the payload reports for the command:
    /// a folder inside the session keeps it, one outside drops it to the unknown folder, and the
    /// reported folder itself is never adopted.
    #[test]
    fn a_folder_the_payload_points_at_elsewhere_never_becomes_the_root() {
        let evaluated = |folder: &str| {
            let input = parse_permission(&permission_request_in("Bash", "ls", folder)).unwrap();
            let ctx =
                crate::engine::resolve::regions::with_grants(&[("/w", true, true), ("/w/sub", true, true), ("/other", true, true)], || {
                    super::super::hook_dirs(&CodexPermissionRequestFormat, &input, None).path_ctx(None)
                });
            let (cwd, root) = ctx.test_dirs();
            (cwd.map(str::to_string), root.map(str::to_string))
        };
        let (cwd, root) = evaluated("/w/sub");
        assert_eq!((cwd.as_deref(), root.as_deref()), (Some("/w/sub"), Some("/w")), "a folder inside the session keeps the root");
        let (cwd, root) = evaluated("/other");
        assert_eq!(
            (cwd.as_deref(), root.as_deref()),
            (Some("/other"), Some(super::super::UNKNOWN_WORKDIR)),
            "a folder outside the session drops the root"
        );
        for folder in ["/w/sub", "/other", "/w/../other"] {
            let (_, root) = evaluated(folder);
            assert_ne!(root.as_deref(), Some(folder), "the reported folder itself must never be the root");
        }
    }

    #[test]
    fn install_ignores_an_entry_that_does_not_run_this_hook_on_shell_calls() {
        let dir = tempfile::tempdir().unwrap();
        let codex_dir = dir.path().join(".codex");
        std::fs::create_dir(&codex_dir).unwrap();
        let elsewhere = json!({"hooks": {
            "PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "safe-chains hook claude"}]}],
            "PermissionRequest": [{"matcher": "apply_patch", "hooks": [{"type": "command", "command": HOOK_COMMAND}]}],
        }});
        std::fs::write(codex_dir.join("hooks.json"), elsewhere.to_string()).unwrap();

        assert!(matches!(target().install(dir.path()).unwrap(), InstallOutcome::Installed { .. }));
        let settings = installed(dir.path());
        for event in EVENTS {
            let entries = settings["hooks"][event].as_array().unwrap();
            assert_eq!(entries.len(), 2, "{event}: ours is added beside the other entry");
            assert_eq!(entries[1], hook_entry(HOOK_COMMAND));
        }
    }

    #[test]
    fn matcher_coverage_of_shell_calls() {
        for covers in [None, Some(json!(null)), Some(json!("")), Some(json!("*")), Some(json!("Bash")), Some(json!("Bash|apply_patch"))] {
            assert!(matcher_covers_bash(covers.as_ref()), "{covers:?}");
        }
        for misses in [json!("apply_patch"), json!("mcp__x__y"), json!(["Bash"]), json!(1)] {
            assert!(!matcher_covers_bash(Some(&misses)), "{misses}");
        }
    }

    #[test]
    fn install_refuses_a_wrong_typed_permission_request_slot_and_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let codex_dir = dir.path().join(".codex");
        std::fs::create_dir(&codex_dir).unwrap();
        let path = codex_dir.join("hooks.json");
        std::fs::write(&path, r#"{"hooks": {"PermissionRequest": "corrupted"}}"#).unwrap();
        let before = std::fs::read(&path).unwrap();

        let Err(err) = target().install(dir.path()) else { panic!("a wrong-typed slot must be refused") };
        assert!(err.contains("hooks.PermissionRequest"), "the error names the slot: {err}");
        assert_eq!(std::fs::read(&path).unwrap(), before, "PreToolUse must not be written alone either");
    }

    #[test]
    fn only_a_read_is_granted_where_the_folder_is_unknown() {
        use super::super::respond;
        // `respond`'s ceiling reads the folder from the evaluation's directory context, as the
        // hook installs it — not from the format alone, which now trusts a folder it is given.
        let grants = |cwd: &str, level| {
            let _ctx = crate::pathctx::enter(crate::pathctx::PathCtx::new(
                Some(cwd.to_string()),
                crate::pathctx::Root::Known("/w".to_string()),
                None,
            ));
            respond(&CodexPermissionRequestFormat, "x", Verdict::Allowed(level)).is_some_and(|r| !r.stdout.is_empty())
        };
        let unknown = super::super::UNKNOWN_WORKDIR;
        assert!(grants(unknown, SafetyLevel::Inert));
        assert!(grants(unknown, SafetyLevel::SafeRead));
        assert!(!grants(unknown, SafetyLevel::SafeWrite), "a write could land anywhere");
        assert!(grants("/w", SafetyLevel::SafeWrite), "the folder the payload reports holds the full band");
        assert!(
            respond(&CodexHookFormat, "x", Verdict::Allowed(SafetyLevel::SafeWrite)).is_some(),
            "where the cwd is the command's, the ceiling does not apply"
        );
    }

    #[test]
    fn a_cwd_that_folds_to_the_filesystem_root_bounds_nothing() {
        for root in ["/", "//", "/.", "/./", "/Users/..", "/tmp/..", "/a/b/../..", "/../.."] {
            assert!(!bounds_a_workspace(root), "{root}");
        }
        for dir in ["/w", "/Users/me/proj", "/a/b/..", "/./w", "/../w"] {
            assert!(bounds_a_workspace(dir), "{dir}");
        }
    }

    proptest::proptest! {
        /// Folding `.` and `..` is the whole rule: a directory stays a workspace however many `.`
        /// segments it carries, and climbing back out of every segment it named reaches `/`.
        #[test]
        fn bounds_a_workspace_follows_the_folded_depth(
            names in proptest::collection::vec("[a-zA-Z0-9_-]{1,8}", 1..6),
            dots in 0usize..4,
        ) {
            let dir = format!("/{}", names.join("/"));
            proptest::prop_assert!(bounds_a_workspace(&dir));
            let dotted = dir.clone() + &"/.".repeat(dots);
            let climbed = dir.clone() + &"/..".repeat(names.len() + dots);
            let relative = names.join("/");
            proptest::prop_assert!(bounds_a_workspace(&dotted), "{}", dotted);
            proptest::prop_assert!(!bounds_a_workspace(&climbed), "{}", climbed);
            proptest::prop_assert!(!bounds_a_workspace(&relative), "a relative path is never a workspace: {}", relative);
        }

        /// Whatever the command says, whatever the model wrote as its justification, and whatever
        /// folder the payload reports for it, a Bash request with a usable session cwd reaches the
        /// classifier unchanged: the event adds no rule of its own about either text, only the
        /// read ceiling on the verdict when the folder is unknown.
        #[test]
        fn every_bash_request_reaches_the_classifier_verbatim(
            command in "\\PC*",
            description in proptest::option::of("\\PC*"),
        ) {
            let mut payload: Value = serde_json::from_str(&permission_request("Bash", &command)).unwrap();
            payload["tool_input"]["description"] = description.map_or(Value::Null, Value::String);
            let parsed = parse_permission(&payload.to_string());
            proptest::prop_assert_eq!(parsed.as_ref().map(|p| p.command.clone()).ok(), Some(command));
        }

        /// Whatever folder the envelope reports, the workspace root is the folder the hook process
        /// runs in, on both events: the model picks the reported folder and cannot change the
        /// process's.
        #[test]
        fn whatever_the_envelope_reports_the_root_is_the_hook_process_folder(
            folder in "\\PC*",
            root in "/[a-zA-Z0-9_-]{1,8}(/[a-zA-Z0-9_-]{1,8}){0,2}",
        ) {
            // `/[/*` is matched against the disk, and a unit test may not list the real `/home`.
            // tests/pattern_paths.rs covers pattern-named folders on a disk of its own.
            proptest::prop_assume!(!(folder.starts_with('/') && folder.contains(['*', '?', '['])));
            let permission = json!({
                "hook_event_name": "PermissionRequest", "tool_name": "Bash", "tool_input": { "command": "ls" }, "cwd": folder,
            })
            .to_string();
            if let Ok(input) = CodexPermissionRequestFormat.parse_in(&permission, Some(root.clone())) {
                proptest::prop_assert_eq!(input.raw_root(), Some(root.as_str()));
            }
            let pre_tool_use = json!({
                "hook_event_name": "PreToolUse", "tool_name": "Bash", "tool_input": { "command": "ls" }, "cwd": folder,
            })
            .to_string();
            let input = CodexHookFormat.parse_in(&pre_tool_use, Some(root.clone())).expect("a PreToolUse envelope parses");
            proptest::prop_assert_eq!(input.raw_root(), Some(root.as_str()));
            proptest::prop_assert_eq!(
                input.raw_cwd_declared(),
                folder.is_empty() || (folder.starts_with('/') && folder.trim_end_matches('/') != root)
            );
        }

        /// `tool_target_is_remote: true` is the only 0.175-0.178 `PreToolUse` field that moves
        /// placement to the unknown folder. False, null, and the other optional fields match an
        /// envelope that omits them, on every reported folder. True places the command in the
        /// unknown folder and keeps the hook process folder as the root, even when
        /// `workspace_roots` names that root.
        #[test]
        fn a_remote_pre_tool_use_keeps_the_host_folder_out_of_placement(
            folder in "\\PC*",
            root in "/[a-zA-Z0-9_-]{1,8}(/[a-zA-Z0-9_-]{1,8}){0,2}",
            review_only in proptest::bool::ANY,
        ) {
            // A pattern-named folder is matched against the disk; a unit test may not list `/home`.
            proptest::prop_assume!(!(folder.starts_with('/') && folder.contains(['*', '?', '['])));
            let plain = json!({
                "hook_event_name": "PreToolUse",
                "tool_name": "Bash",
                "tool_input": { "command": "ls" },
                "cwd": folder,
            })
            .to_string();
            let plain = CodexHookFormat.parse_in(&plain, Some(root.clone())).expect("a PreToolUse envelope parses");
            for remote in [Value::Bool(false), Value::Null] {
                let extra = json!({
                    "hook_event_name": "PreToolUse",
                    "tool_name": "Bash",
                    "tool_input": { "command": "ls" },
                    "cwd": folder,
                    "workspace_roots": ["/not/the/root"],
                    "parent_tool_use_id": "parent",
                    "workspace_cwd": "/session",
                    "review_only": review_only,
                    "tool_target_is_remote": remote,
                })
                .to_string();
                let extra = CodexHookFormat.parse_in(&extra, Some(root.clone())).expect("optional 0.178 fields parse");
                proptest::prop_assert_eq!(extra.raw_cwd(), plain.raw_cwd());
                proptest::prop_assert_eq!(extra.raw_cwd_declared(), plain.raw_cwd_declared());
                proptest::prop_assert_eq!(extra.raw_root(), plain.raw_root());
            }
            let remote = json!({
                "hook_event_name": "PreToolUse",
                "tool_name": "Bash",
                "tool_input": { "command": "ls" },
                "cwd": folder,
                "workspace_roots": [root],
                "review_only": review_only,
                "tool_target_is_remote": true,
            })
            .to_string();
            let remote = CodexHookFormat.parse_in(&remote, Some(root.clone())).expect("a remote PreToolUse parses");
            proptest::prop_assert_eq!(remote.raw_cwd(), Some(super::super::UNKNOWN_WORKDIR));
            proptest::prop_assert!(!remote.raw_cwd_declared());
            proptest::prop_assert_eq!(remote.raw_root(), Some(root.as_str()));
        }

        /// The root is the session's own folder, never the one the payload reports for the
        /// command: a folder inside the session keeps it, one outside drops it to the unknown
        /// folder, and neither is adopted as the root. Both folders are granted, so the property
        /// holds even when the reported folder is a perfectly good workspace of its own.
        #[test]
        fn whatever_folder_the_payload_reports_it_never_becomes_the_root(
            name in "[a-zA-Z0-9_-]{1,8}",
            inside in proptest::bool::ANY,
        ) {
            let folder = if inside { format!("/w/{name}") } else { format!("/other/{name}") };
            let payload = permission_request_in("Bash", "ls", &folder);
            let input = parse_permission(&payload).unwrap();
            let granted = folder.clone();
            let ctx = crate::engine::resolve::regions::with_grants(
                &[("/w", true, true), (granted.as_str(), true, true)],
                || super::super::hook_dirs(&CodexPermissionRequestFormat, &input, None).path_ctx(None),
            );
            let expected = if inside { "/w" } else { super::super::UNKNOWN_WORKDIR };
            proptest::prop_assert_eq!(ctx.test_dirs(), (Some(folder.as_str()), Some(expected)));
        }

        #[test]
        fn every_unhandled_event_abstains(event in "\\PC*", command in "\\PC*") {
            proptest::prop_assume!(!EVENTS.contains(&event.as_str()));
            let payload = json!({
                "hook_event_name": event,
                "tool_name": "Bash",
                "tool_input": { "command": command },
                "cwd": "/w",
            })
            .to_string();
            let parsed = target().hook_format_for(&payload).map(|f| f.parse_input(&payload));
            proptest::prop_assert!(matches!(parsed, Some(Err(_))));
        }
    }
}
