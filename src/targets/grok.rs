use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Value, json};

use super::{HookFormat, HookInput, HookResponse, InstallOutcome, ParseError, Target};
use crate::verdict::Verdict;

pub struct GrokTarget;

impl Target for GrokTarget {
    fn name(&self) -> &'static str {
        "grok"
    }

    fn display_name(&self) -> &'static str {
        "Grok CLI (xAI)"
    }

    fn shell_tool_name(&self) -> &'static str {
        GrokHookFormat::SHELL_TOOL
    }

    /// grok's envelope DOES name the tool, so it can be held to
    /// `no_target_decides_on_a_foreign_tool` rather than exempted from it.
    #[cfg(test)]
    fn sample_envelope(&self, tool: &str, command: &str) -> Option<String> {
        Some(format!(r#"{{"toolName":"{tool}","toolInput":{{"command":"{command}"}},"cwd":"/usr","workspaceRoot":"/usr"}}"#))
    }

    fn detect_paths(&self, home: &Path) -> Vec<PathBuf> {
        vec![home.join(".grok")]
    }

    /// Grok loads every `~/.grok/hooks/*.json`. Since 1.0.66 those global files run only after the
    /// folder is trusted (`/hooks-trust` or `--trust`); home and filesystem roots count as trusted,
    /// and a headless `grok -p` counts the folder as trusted for them. The file is ours, so a copy
    /// that still fails open is rewritten rather than left in place.
    fn install(&self, home: &Path) -> Result<InstallOutcome, String> {
        let dir = home.join(".grok");
        if !dir.exists() {
            return Ok(InstallOutcome::Skipped { reason: format!("~/.grok not found at {} (Grok CLI not installed)", dir.display()) });
        }

        let hooks_dir = dir.join("hooks");
        let path = hooks_dir.join("safe-chains.json");
        let binary = "safe-chains hook grok";

        if path.exists()
            && let Ok(contents) = std::fs::read_to_string(&path)
            && let Ok(value) = serde_json::from_str::<Value>(&contents)
            && has_safe_chains_hook(&value)
        {
            return Ok(InstallOutcome::AlreadyConfigured { path });
        }

        std::fs::create_dir_all(&hooks_dir).map_err(|e| format!("Could not create {}: {e}", hooks_dir.display()))?;
        let output = serde_json::to_string_pretty(&hook_file(binary)).expect("serializing valid JSON");
        std::fs::write(&path, format!("{output}\n")).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
        Ok(InstallOutcome::Installed { path })
    }

    fn hook_format(&self) -> Option<&dyn HookFormat> {
        Some(&GrokHookFormat)
    }
}

struct GrokHookFormat;

impl GrokHookFormat {
    /// grok's real shell tool. The hook is CONFIGURED with `matcher: "Bash"` for Claude
    /// compatibility, but the payload names the tool itself — see HARNESS-BEHAVIORS.md.
    const SHELL_TOOL: &'static str = "run_terminal_command";
    /// Under the Cursor preset (`agent_type = "cursor"`) the same matcher matches this tool
    /// (`10-hooks.md`, Tool Name Aliases).
    const CURSOR_PRESET_SHELL: &'static str = "Shell";
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GrokToolInput {
    command: String,
    /// The directory the call names. Grok's own shell runs in the session directory and omits this.
    /// An external runtime resolves a relative name into the event `cwd`, folding `..` as text
    /// (it drops the name before it, even a link). The hook refuses a name with a `.` or `..`
    /// component or a link in it, because the kernel would place it elsewhere. An absolute plain
    /// name that is not the event `cwd` is where the command runs: a path over 4,096 bytes does
    /// not resolve, and the event `cwd` is then the session directory (`10-hooks.md`, Input).
    #[serde(default)]
    cwd: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GrokHookEnvelope {
    #[serde(default)]
    tool_input: Option<Value>,
    /// `toolName` — grok's shell tool is `run_terminal_command`.
    #[serde(default)]
    tool_name: Option<String>,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    workspace_root: Option<String>,
    /// `permissionMode`: `default`, `auto`, `plan` or `bypassPermissions` (`10-hooks.md`, Input; the
    /// porting note says `acceptEdits` and `dontAsk` are not emitted). Read as any JSON value so an
    /// unexpected type cannot fail the whole parse. An envelope that cannot be read is a deny at
    /// exit 2, never an empty exit 0: on a hook in `~/.grok/hooks` that empty success allows the
    /// call, `failClosed` included.
    #[serde(default)]
    permission_mode: Option<Value>,
}

impl HookFormat for GrokHookFormat {
    /// Grok's PreToolUse envelope is camelCase (`toolInput.command`, `workspaceRoot`) and also sends
    /// snake_case aliases of some top-level keys. The docs example is camelCase only. Reading the
    /// snake_case names would miss that example, so the parser requires the camelCase keys. A
    /// snake_case envelope does not parse, and the hook denies it.
    fn parse_input(&self, stdin: &str) -> Result<HookInput, ParseError> {
        let envelope: GrokHookEnvelope = serde_json::from_str(stdin).map_err(|e| ParseError::unparseable(e.to_string()))?;
        // Self-filter on the tool. The hook is configured with a matcher, but a hook that fails
        // closed answers every envelope it reads, so one that names no shell tool is refused: an
        // envelope without the name cannot be told from a call to another tool. The error is
        // unparseable, not a foreign tool: an empty exit 0 would allow the call.
        match envelope.tool_name.as_deref() {
            Some(Self::SHELL_TOOL | Self::CURSOR_PRESET_SHELL) => {}
            Some(name) => return Err(ParseError::unparseable(format!("not a shell tool: {name}"))),
            None => return Err(ParseError::unparseable("the envelope names no tool")),
        }
        let Some(raw_input) = envelope.tool_input else {
            return Err(ParseError::unparseable("missing field `toolInput`"));
        };
        let tool_input: GrokToolInput = serde_json::from_value(raw_input).map_err(|e| ParseError::unparseable(e.to_string()))?;
        // Each directory is placed once, here. Grok's external runtime reads `toolInput.cwd` as
        // text (`..` drops the name before it, even a link) while the kernel follows links first,
        // so a name with a `.` or `..` component or a link anywhere in it would be judged in a
        // different folder from the one the command runs in, and a link can be re-pointed between
        // this check and the run. The directory the call names must therefore be plain: an
        // absolute directory that opens, with no dot component and no link. Anything else, and a
        // relative, `~`, `file:`, empty, missing or non-directory name, is refused, never replaced
        // by the event `cwd`. The event `cwd` is the session directory Grok itself computed, so a
        // link in it is followed, but one that does not resolve is refused too, as is a missing
        // one: the hook would otherwise judge a command from the project root alone.
        let reported = envelope
            .cwd
            .filter(|dir| !dir.is_empty())
            .ok_or_else(|| ParseError::unplaceable("the envelope names no working directory"))?;
        let reported = super::CanonPath::resolve_dir(&reported)
            .ok_or_else(|| ParseError::unplaceable("the event cwd is not an absolute directory that exists"))?
            .as_str()
            .to_string();
        let plain_tool_cwd = match tool_input.cwd.as_deref() {
            None => None,
            Some(named) => {
                let plain = super::CanonPath::resolve_plain_dir(named).ok_or_else(|| {
                    ParseError::unplaceable("toolInput.cwd is not a plain absolute directory that exists (no `.`, `..` or link in it)")
                })?;
                Some(plain.as_str().to_string())
            }
        };
        let root = envelope
            .workspace_root
            .or_else(|| super::env_root("GROK_WORKSPACE_ROOT"))
            .or_else(|| super::env_root("CLAUDE_PROJECT_DIR"))
            .map(|dir| {
                let climbs = std::path::Path::new(&dir).components().any(|part| part == std::path::Component::ParentDir);
                super::CanonPath::resolve_dir(&dir)
                    .filter(|_| !climbs)
                    .map_or(dir, |real| real.as_str().to_string())
            });
        Ok(HookInput::new(
            tool_input.command,
            super::envelope_dirs(root, Some(reported), super::CwdSource::Model, plain_tool_cwd.as_deref()),
            None,
            envelope.permission_mode.as_ref().and_then(Value::as_str).map(str::to_string),
        ))
    }

    fn decision_pointer(&self) -> &'static str {
        "/decision" // top level, camelCase envelope in
    }

    fn attach_warning(&self, response: HookResponse, warning: &str) -> HookResponse {
        super::prepend_reason_when_decision(
            response,
            &["deny"],
            Some("reason"),
            Some(("hookSpecificOutput", "permissionDecisionReason")),
            warning,
        )
    }

    fn render_response(&self, verdict: Verdict) -> HookResponse {
        // A safe command → `allow`. Grok treats a hook `allow` as "declines to deny", NOT a grant:
        // the command still runs grok's own permission gauntlet and may prompt (so safe-chains cannot
        // auto-approve on grok — same as Cursor/Codex). Emitting it is honest and harmless, and
        // becomes a real grant if grok ever promotes `allow`. `decision` is the top-level field grok
        // reads (NOT Claude's `hookSpecificOutput.permissionDecision`). render_response is only
        // called for ALLOWED verdicts; the Denied branch is defensive — it must stay empty (never
        // emit allow) so a stray call can't fail open.
        if verdict.is_allowed() {
            HookResponse { stdout: json!({ "decision": "allow" }).to_string(), exit_code: 0 }
        } else {
            HookResponse { stdout: String::new(), exit_code: 0 }
        }
    }

    /// Grok has no hook grant: its `allow` only "declines to deny". The baseline for a gated
    /// command is therefore a veto, which protects in every mode; see `gated_policy_for` for the one
    /// case that asks instead.
    fn gated_policy(&self) -> super::GatedPolicy {
        super::GatedPolicy::Deny
    }

    /// Grok does have a hook `ask` (1.0.62): it sends the call to the permission prompt, past
    /// always-approve, auto mode, saved grants and its safe-command list, and shows our reason. So a
    /// command safe-chains simply has not approved yet is put to the user, in the modes where a
    /// prompt is shown. A boundary is still refused. So is everything in `bypassPermissions`, a
    /// missing mode or one we do not know, since an `ask` there may be answered by nobody.
    /// `defer` is never used: it would let grok's own read-only list run `cat /etc/hosts` unasked.
    fn gated_policy_for(&self, kind: crate::explain_fix::gate::GateKind, permission_mode: Option<&str>) -> super::GatedPolicy {
        match (kind, permission_mode) {
            (
                crate::explain_fix::gate::GateKind::NotYet | crate::explain_fix::gate::GateKind::TooLarge,
                Some("default" | "auto" | "plan"),
            ) => super::GatedPolicy::Ask,
            _ => super::GatedPolicy::Deny,
        }
    }

    fn extra_decision_pointers(&self) -> &'static [&'static str] {
        &["/hookSpecificOutput/permissionDecision"]
    }

    fn splits_by_kind(&self) -> bool {
        true
    }

    fn render_deny(&self, reason: &str) -> HookResponse {
        // Both signals say deny: the top-level `decision` (honored regardless of exit code) and exit
        // 2 (grok's deny code; any OTHER non-zero fails OPEN, so it must be exactly 2).
        HookResponse { stdout: json!({ "decision": "deny", "reason": reason }).to_string(), exit_code: 2 }
    }

    /// The hook file sets `failClosed`, yet an empty exit 0 is still an allow to grok, so a blank
    /// command or one the hook will not grant is an explicit deny.
    fn render_abstain(&self, reason: &str) -> HookResponse {
        self.render_deny(reason)
    }

    /// An envelope the hook cannot read or place, and a classification that did not finish, are a
    /// deny at exit 2. Empty stdout would allow the call.
    fn render_failure(&self, cause: super::RefusalCause) -> HookResponse {
        self.render_deny(cause.sentence())
    }

    /// The nested `permissionDecision` decides when present, so a grok that reads it asks. A grok
    /// that reads only the top-level `decision` sees a deny, so an older one fails closed. Exit 0,
    /// because exit 2 is a deny whatever the body says.
    fn has_ask(&self) -> bool {
        true
    }

    fn render_ask(&self, reason: &str) -> HookResponse {
        let body = json!({
            "decision": "deny",
            "reason": reason,
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "ask",
                "permissionDecisionReason": reason,
            },
        });
        HookResponse { stdout: body.to_string(), exit_code: 0 }
    }

    #[cfg(any(test, feature = "test-home"))]
    fn cwd_envelope(&self, command: &str, cwd: Option<&Value>) -> String {
        super::with_cwd_field(
            json!({"hookEventName": "pre_tool_use", "toolName": "run_terminal_command", "toolInput": {"command": command}}),
            cwd,
        )
    }
}

fn hook_file(binary: &str) -> Value {
    json!({
        "hooks": {
            "PreToolUse": [{
                "matcher": "Bash",
                "hooks": [{
                    "type": "command",
                    "command": binary,
                    "timeout": 10,
                    "failClosed": true,
                }]
            }]
        }
    })
}

fn has_safe_chains_hook(settings: &Value) -> bool {
    settings
        .get("hooks")
        .and_then(|h| h.get("PreToolUse"))
        .and_then(|arr| arr.as_array())
        .is_some_and(|entries| {
            entries.iter().any(|entry| {
                entry.get("hooks").and_then(|h| h.as_array()).is_some_and(|hooks| {
                    hooks.iter().any(|hook| {
                        hook.get("command").and_then(|c| c.as_str()).is_some_and(|cmd| cmd.contains("safe-chains"))
                            && hook.get("failClosed").and_then(|c| c.as_bool()) == Some(true)
                    })
                })
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verdict::SafetyLevel;

    fn target() -> GrokTarget {
        GrokTarget
    }

    #[test]
    fn install_no_grok_dir_skips() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(target().install(dir.path()).unwrap(), InstallOutcome::Skipped { .. }));
    }

    #[test]
    fn install_creates_dedicated_hook_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".grok")).unwrap();
        let outcome = target().install(dir.path()).unwrap();
        assert!(matches!(outcome, InstallOutcome::Installed { .. }));
        let path = dir.path().join(".grok/hooks/safe-chains.json");
        assert!(path.is_file(), "must write ~/.grok/hooks/safe-chains.json");
        let settings: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!(has_safe_chains_hook(&settings));
        // Nested under a top-level `hooks` object with a `PreToolUse` array (grok/Codex shape), never
        // a flat top-level `PreToolUse` key.
        assert!(settings.pointer("/hooks/PreToolUse").and_then(|a| a.as_array()).is_some());
        assert!(settings.get("PreToolUse").is_none());
        assert_eq!(settings.pointer("/hooks/PreToolUse/0/matcher").and_then(|m| m.as_str()), Some("Bash"));
        // 22-permissions-and-safety.md: a hook used as a security boundary sets failClosed.
        // 10-hooks.md: the default is false, and a failed or empty run then lets the call proceed.
        assert_eq!(settings.pointer("/hooks/PreToolUse/0/hooks/0/failClosed").and_then(|v| v.as_bool()), Some(true));
    }

    /// An install from before failClosed existed still names safe-chains. It must be rewritten, or
    /// the next `--setup` leaves the security hook fail-open.
    #[test]
    fn install_rewrites_a_hook_that_fails_open() {
        let dir = tempfile::tempdir().unwrap();
        let hooks = dir.path().join(".grok/hooks");
        std::fs::create_dir_all(&hooks).unwrap();
        let path = hooks.join("safe-chains.json");
        let stale =
            r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"safe-chains hook grok","timeout":10}]}]}}"#;
        std::fs::write(&path, stale).unwrap();
        assert!(matches!(target().install(dir.path()).unwrap(), InstallOutcome::Installed { .. }));
        let settings: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(settings.pointer("/hooks/PreToolUse/0/hooks/0/failClosed").and_then(|v| v.as_bool()), Some(true));
    }

    #[test]
    fn install_uses_subcommand_invocation() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".grok")).unwrap();
        target().install(dir.path()).unwrap();
        let contents = std::fs::read_to_string(dir.path().join(".grok/hooks/safe-chains.json")).unwrap();
        assert!(contents.contains("safe-chains hook grok"));
    }

    #[test]
    fn install_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".grok")).unwrap();
        target().install(dir.path()).unwrap();
        assert!(matches!(target().install(dir.path()).unwrap(), InstallOutcome::AlreadyConfigured { .. }));
    }

    // The PreToolUse example in ~/.grok/docs/user-guide/10-hooks.md (Input). The prose says the
    // payload also always includes `toolUseId` and `toolInputTruncated`; the example omits them.
    // `cwd` is the session directory. Grok's own shell sends that directory, which the example
    // spells as `workspaceRoot`. That path does not exist here and a session directory that does
    // not open is refused, so `cwd` is `/usr` and `workspaceRoot` stays as documented.
    const GROK_DOCS_SAMPLE: &str = r#"{
        "hookEventName": "pre_tool_use",
        "hook_event_name": "PreToolUse",
        "sessionId": "abc-123",
        "cwd": "/usr",
        "workspaceRoot": "/Users/you/project",
        "permissionMode": "default",
        "toolName": "run_terminal_command",
        "toolInput": {"command": "npm test"},
        "timestamp": "2026-04-14T12:00:00Z"
    }"#;

    #[test]
    fn parse_input_extracts_camelcase_command_and_root() {
        let parsed = GrokHookFormat.parse_input(GROK_DOCS_SAMPLE).unwrap();
        assert_eq!(parsed.command, "npm test");
        assert_eq!(parsed.raw_cwd(), Some("/usr"));
        assert!(parsed.raw_cwd_declared());
        assert_eq!(parsed.raw_root(), Some("/Users/you/project"));
        assert_eq!(parsed.permission_mode.as_deref(), Some("default"));
    }

    #[test]
    fn parse_input_reads_the_permission_mode_and_never_fails_on_its_type() {
        let bare = GROK_DOCS_SAMPLE.replace("\"permissionMode\": \"default\",\n        ", "");
        let with = |mode: &str| bare.replace(r#""toolName""#, &format!(r#""permissionMode": {mode}, "toolName""#));
        assert_eq!(GrokHookFormat.parse_input(&with(r#""auto""#)).unwrap().permission_mode.as_deref(), Some("auto"));
        assert_eq!(GrokHookFormat.parse_input(&bare).unwrap().permission_mode, None);
        for odd in ["7", "null", "{}", "[\"default\"]"] {
            let parsed = GrokHookFormat.parse_input(&with(odd)).expect("an odd mode must still parse");
            assert_eq!(parsed.permission_mode, None, "{odd}");
            assert_eq!(parsed.command, "npm test");
        }
    }

    /// 10-hooks.md: under the Cursor preset the shell tool is `Shell`, and matcher `Bash` matches it.
    #[test]
    fn parse_input_accepts_the_cursor_preset_shell_tool() {
        let raw = GROK_DOCS_SAMPLE.replace(r#""toolName": "run_terminal_command""#, r#""toolName": "Shell""#);
        let parsed = GrokHookFormat.parse_input(&raw).expect("Shell is the cursor-preset shell tool");
        assert_eq!(parsed.command, "npm test");
    }

    fn envelope_in(dir: &Path, tool_cwd: Option<&str>) -> String {
        let cwd = tool_cwd.map_or(String::new(), |c| format!(r#", "cwd": {}"#, serde_json::to_string(c).unwrap()));
        format!(
            r#"{{"toolName": "run_terminal_command", "toolInput": {{"command": "npm test"{cwd}}}, "cwd": {d}, "workspaceRoot": {d}}}"#,
            d = serde_json::to_string(dir.to_str().unwrap()).unwrap()
        )
    }

    /// 10-hooks.md: a shell call keeps its own directory in `toolInput.cwd`. When that directory is
    /// absolute and is not the event `cwd`, the command runs there, canonicalised once here.
    #[test]
    fn parse_input_uses_an_absolute_tool_input_cwd_the_event_cwd_does_not_name() {
        let base = tempfile::tempdir().unwrap();
        let project = base.path().canonicalize().unwrap();
        std::fs::create_dir(project.join("sub")).unwrap();
        let named = project.join("sub");
        let parsed = GrokHookFormat.parse_input(&envelope_in(&project, named.to_str())).unwrap();
        let want = super::super::CanonPath::resolve_dir(named.to_str().unwrap()).unwrap();
        assert_eq!(parsed.raw_cwd(), Some(want.as_str()));
        assert!(parsed.raw_cwd_declared(), "a directory the call names is not the session directory");
        let root = super::super::CanonPath::resolve_dir(project.to_str().unwrap()).unwrap();
        assert_eq!(parsed.raw_root(), Some(root.as_str()));
    }

    /// The same directory as the event `cwd` is the session directory, not a second folder.
    #[test]
    fn parse_input_does_not_declare_a_tool_input_cwd_that_matches_the_event_cwd() {
        let base = tempfile::tempdir().unwrap();
        let project = base.path().canonicalize().unwrap();
        let parsed = GrokHookFormat.parse_input(&envelope_in(&project, project.to_str())).unwrap();
        let canon = super::super::CanonPath::resolve_dir(project.to_str().unwrap()).unwrap();
        assert_eq!(parsed.raw_cwd(), Some(canon.as_str()));
        assert!(!parsed.raw_cwd_declared());
    }

    /// A directory the hook cannot place is refused, never replaced by the event `cwd`.
    #[test]
    fn parse_input_refuses_a_tool_input_cwd_it_cannot_place() {
        let base = tempfile::tempdir().unwrap();
        let project = base.path().canonicalize().unwrap();
        std::fs::write(project.join("file"), "x").unwrap();
        let missing = project.join("missing");
        let file = project.join("file");
        for named in ["sub", "../x", "~", "~/p", "file:///tmp", "", missing.to_str().unwrap(), file.to_str().unwrap()] {
            assert!(GrokHookFormat.parse_input(&envelope_in(&project, Some(named))).is_err(), "{named:?}");
        }
    }

    /// Grok's external runtime folds `..` as text and drops the name before it, even a link, while
    /// the kernel follows the link first. A name with a dot component or a link anywhere in it is
    /// refused, and the event `cwd` never replaces it.
    #[test]
    fn parse_input_refuses_a_tool_input_cwd_with_a_dot_component_or_a_link() {
        let base = tempfile::tempdir().unwrap();
        let project = base.path().canonicalize().unwrap();
        std::fs::create_dir_all(project.join("a/b")).unwrap();
        std::fs::create_dir(project.join("sub")).unwrap();
        std::os::unix::fs::symlink(project.join("a/b"), project.join("l")).unwrap();
        std::os::unix::fs::symlink(project.join("sub"), project.join("to_sub")).unwrap();
        let p = project.to_str().unwrap();
        for named in [
            format!("{p}/l/../.."),
            format!("{p}/l/.."),
            format!("{p}/sub/.."),
            format!("{p}/./sub"),
            format!("{p}/."),
            format!("{p}//sub"),
            format!("{p}/to_sub"),
            format!("{p}/l/x"),
        ] {
            assert!(GrokHookFormat.parse_input(&envelope_in(&project, Some(&named))).is_err(), "{named}");
        }
        for named in [format!("{p}/sub"), format!("{p}/sub/"), p.to_string()] {
            assert!(GrokHookFormat.parse_input(&envelope_in(&project, Some(&named))).is_ok(), "{named}");
        }
    }

    /// An event `cwd` that does not resolve is refused, as a bad `toolInput.cwd` is.
    #[test]
    fn parse_input_refuses_an_event_cwd_that_does_not_resolve() {
        let base = tempfile::tempdir().unwrap();
        let project = base.path().canonicalize().unwrap();
        let missing = project.join("missing");
        for cwd in [missing.to_str().unwrap(), "relative/dir", "~/x", "/nonexistent/dir", ""] {
            let raw = GROK_DOCS_SAMPLE.replace(r#""cwd": "/usr""#, &format!(r#""cwd": {}"#, serde_json::to_string(cwd).unwrap()));
            assert!(GrokHookFormat.parse_input(&raw).is_err(), "{cwd:?}");
        }
    }

    #[test]
    fn parse_input_refuses_an_envelope_that_names_no_tool() {
        let raw = GROK_DOCS_SAMPLE.replace("\"toolName\": \"run_terminal_command\",\n        ", "");
        assert!(!raw.contains("toolName"));
        assert!(GrokHookFormat.parse_input(&raw).is_err());
    }

    /// The hook is configured `failClosed`, where an empty exit 0 is an allow, so a refusal to
    /// decide must be an explicit deny.
    #[test]
    fn render_abstain_is_a_deny_never_an_empty_success() {
        let r = GrokHookFormat.render_abstain("unreadable");
        assert_eq!(r.exit_code, 2);
        let v: Value = serde_json::from_str(&r.stdout).unwrap();
        assert_eq!(v.pointer("/decision").and_then(Value::as_str), Some("deny"));
    }

    #[test]
    fn parse_input_rejects_snake_case_envelope() {
        // The Claude/Codex snake_case shape must NOT parse — if it did, grok's camelCase payload would
        // silently fail to parse and fail OPEN. This is the casing tripwire.
        let snake = r#"{"tool_input": {"command": "ls"}, "workspace_root": "/p"}"#;
        assert!(GrokHookFormat.parse_input(snake).is_err());
    }

    #[test]
    fn parse_input_rejects_garbage() {
        assert!(GrokHookFormat.parse_input("not json").is_err());
        assert!(GrokHookFormat.parse_input("{}").is_err());
    }

    /// An exhausted work budget means the filesystem checks did not run. That cannot be judged, so
    /// it is opaque, and grok refuses it in every mode, including the ones where a not-yet command
    /// would be asked.
    #[test]
    fn a_spent_classification_budget_is_refused_in_every_mode() {
        use super::super::GatedPolicy;
        let project = crate::process_home::var().unwrap_or_else(|_| "/home/tester".into()) + "/projects/budgetprobe";
        let _ctx = crate::pathctx::enter(crate::pathctx::PathCtx::new(Some(project.clone()), crate::pathctx::Root::Known(project), None));
        let cmd = "zzbudgettool sync";
        let explanation = crate::explain_with_coverage_at_level(cmd, None);
        let _outer = crate::enter_classify_budget(cmd);
        while crate::cst::check::charge_classify_work(1) {}
        let kind = crate::explain_fix::gate::gate_kind(cmd, &explanation, &|_| false, &|_| false);
        for mode in [None, Some("default"), Some("auto"), Some("plan"), Some("bypassPermissions"), Some("dontAsk")] {
            assert_eq!(GrokHookFormat.gated_policy_for(kind, mode), GatedPolicy::Deny, "{mode:?}");
        }
    }

    #[test]
    fn grok_denies_by_default_and_asks_only_for_a_not_yet_command_in_a_prompting_mode() {
        use super::super::GatedPolicy;
        use crate::explain_fix::gate::GateKind;
        assert_eq!(GrokHookFormat.gated_policy(), GatedPolicy::Deny);
        let modes =
            [None, Some("default"), Some("auto"), Some("plan"), Some("bypassPermissions"), Some("dontAsk"), Some(""), Some("Default")];
        for mode in modes {
            let asks = matches!(mode, Some("default" | "auto" | "plan"));
            let expected = if asks { GatedPolicy::Ask } else { GatedPolicy::Deny };
            assert_eq!(GrokHookFormat.gated_policy_for(GateKind::NotYet, mode), expected, "{mode:?}");
            assert_eq!(GrokHookFormat.gated_policy_for(GateKind::TooLarge, mode), expected, "{mode:?}");
            assert_eq!(GrokHookFormat.gated_policy_for(GateKind::Opaque, mode), GatedPolicy::Deny, "{mode:?}");
            assert_eq!(GrokHookFormat.gated_policy_for(GateKind::Boundary, mode), GatedPolicy::Deny, "{mode:?}");
        }
    }

    #[test]
    fn render_ask_asks_in_the_nested_field_and_denies_in_the_top_level_one() {
        let r = GrokHookFormat.render_ask("not approved yet");
        let v: Value = serde_json::from_str(&r.stdout).unwrap();
        assert_eq!(v.pointer("/decision").and_then(Value::as_str), Some("deny"));
        assert_eq!(v.pointer("/reason").and_then(Value::as_str), Some("not approved yet"));
        assert_eq!(v.pointer("/hookSpecificOutput/hookEventName").and_then(Value::as_str), Some("PreToolUse"));
        assert_eq!(v.pointer("/hookSpecificOutput/permissionDecision").and_then(Value::as_str), Some("ask"));
        assert_eq!(v.pointer("/hookSpecificOutput/permissionDecisionReason").and_then(Value::as_str), Some("not approved yet"));
        // Exit 2 is a deny whatever the body says, so an ask must exit 0.
        assert_eq!(r.exit_code, 0);
    }

    #[test]
    fn render_response_uses_top_level_decision_allow() {
        // Grok reads a TOP-LEVEL `decision`, not Claude's `hookSpecificOutput.permissionDecision` nor
        // Cursor's `permission`. Wiring this wrong fails open — pinned here.
        let r = GrokHookFormat.render_response(Verdict::Allowed(SafetyLevel::Inert));
        let v: Value = serde_json::from_str(&r.stdout).unwrap();
        assert_eq!(v.get("decision").and_then(|d| d.as_str()), Some("allow"));
        assert!(v.get("permissionDecision").is_none());
        assert!(v.get("permission").is_none());
        assert_eq!(r.exit_code, 0);
    }

    #[test]
    fn render_response_denied_is_empty_fail_safe() {
        // render_response is only called for ALLOWED verdicts; a defensive call with Denied must NOT
        // emit an allow (else a stray call fails open). Pinned by the cross-target contract test too.
        let r = GrokHookFormat.render_response(Verdict::Denied);
        assert_eq!(r.stdout, "");
    }

    #[test]
    fn render_deny_uses_decision_deny_and_exit_2() {
        let r = GrokHookFormat.render_deny("blocked: not on the allowlist");
        let v: Value = serde_json::from_str(&r.stdout).unwrap();
        assert_eq!(v.get("decision").and_then(|d| d.as_str()), Some("deny"));
        assert_eq!(v.get("reason").and_then(|d| d.as_str()), Some("blocked: not on the allowlist"));
        assert!(v.get("permissionDecision").is_none());
        // Exit 2 is grok's deny code; any OTHER non-zero fails OPEN, so this must be exactly 2.
        assert_eq!(r.exit_code, 2);
    }

    #[test]
    fn render_context_defaults_to_abstain() {
        // Grok's PreToolUse output has no additionalContext channel, so context injection keeps the
        // safe default: emit nothing.
        let r = GrokHookFormat.render_context("anything");
        assert_eq!(r.stdout, "");
        assert_eq!(r.exit_code, 0);
    }
}
