//! Antigravity CLI (`agy`) — Google's successor to the retired Gemini CLI. Hooks are configured
//! via a `hooks.json` in the customization root (`~/.gemini/config/` globally, `.agents/` per
//! project). The `run_command` PreToolUse hook decision set is `allow` / `auto_approve` / `deny` /
//! `ask` / `force_ask` / `deny_unless_prior_grant`. Verified LIVE against v1.6.0 CLI on 2026-12-18
//! (see HARNESS-BEHAVIORS.md):
//!   - `auto_approve` → grants the command when default policy would prompt (including
//!     `BypassSandbox: true`), while honoring explicit user `deny`/`ask` rules, `strict`, admin
//!     policies, and subsequent hooks. WORKS.
//!   - `allow` → delegates to remaining hooks and default policy (still prompts under
//!     `request-review` and `BypassSandbox: true`).
//!   - `deny` → hard block, our reason shown to the model (even under `always-proceed`). WORKS.
//!   - `force_ask` → forces a one-time human prompt, ignoring Always-Allow, `auto` mode, and the
//!     sandbox (yields under `always-proceed`). WORKS.
//!
//! User and workspace `PreToolUse` hooks fail open on execution errors since v1.5.25 and default
//! an omitted `decision` to `allow` since v1.5.30. See docs/design/harness-capability-model.md.
//!
//! `conversationId` reaches the scratchpad rule only when it is a canonical UUID (8-4-4-4-12
//! hex). Anything else grants nothing.
//!
//! A `conversationId`, `cwd`, or `workspacePaths` of the wrong JSON type counts as absent. The
//! command is still judged. A wrong-typed `cwd` is the unknown folder, the same answer as a
//! missing one.
//!
//! The project `.safe-chains.toml` walk starts at `workspacePaths[0]`, not the hook process's
//! directory, top-level `cwd`, or `args.Cwd`. A missing, relative, or unreadable root finds no
//! project file. The `[[trusted]]` pin still decides whether a file that is found applies.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{GatedPolicy, HookEnvelopeDirs, HookFormat, HookInput, HookResponse, InstallOutcome, ParseError, Target};
use crate::verdict::Verdict;

pub struct AntigravityTarget;

impl Target for AntigravityTarget {
    fn name(&self) -> &'static str {
        "antigravity"
    }

    fn display_name(&self) -> &'static str {
        "Antigravity CLI (agy)"
    }

    fn shell_tool_name(&self) -> &'static str {
        "run_command" // the payload name; the UI labels it "Bash"
    }

    #[cfg(test)]
    fn sample_envelope(&self, tool: &str, command: &str) -> Option<String> {
        Some(format!(r#"{{"toolCall":{{"name":"{tool}","args":{{"CommandLine":"{command}"}}}},"workspacePaths":["/w"]}}"#))
    }

    fn detect_paths(&self, home: &Path) -> Vec<PathBuf> {
        vec![home.join(".gemini/antigravity-cli")]
    }

    fn install(&self, home: &Path) -> Result<InstallOutcome, String> {
        // Global customization root for the CLI (per agy-customizations/docs/json_configs.md).
        let dir = home.join(".gemini/config");
        if !dir.exists() {
            return Ok(InstallOutcome::Skipped { reason: format!("{} not found (Antigravity CLI not set up)", dir.display()) });
        }
        let path = dir.join("hooks.json");
        let binary = "safe-chains hook antigravity";

        let mut settings: Value = if path.exists() {
            let contents = std::fs::read_to_string(&path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
            serde_json::from_str(&contents).map_err(|e| format!("Could not parse {}: {e}", path.display()))?
        } else {
            Value::Object(Map::new())
        };

        if has_safe_chains_hook(&settings) {
            return Ok(InstallOutcome::AlreadyConfigured { path });
        }
        add_hook(&mut settings, binary)?;
        let output = serde_json::to_string_pretty(&settings).expect("serializing valid JSON");
        std::fs::write(&path, format!("{output}\n")).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
        Ok(InstallOutcome::Installed { path })
    }

    fn hook_format(&self) -> Option<&dyn HookFormat> {
        Some(&AGY_ASK)
    }

    fn hook_formats(&self) -> Vec<&dyn HookFormat> {
        vec![&AGY_ASK, &AGY_DENY]
    }

    fn hook_format_for_mode(&self, _stdin: &str, deny_unapproved: bool) -> Option<&dyn HookFormat> {
        Some(if deny_unapproved { &AGY_DENY } else { &AGY_ASK })
    }
}

static AGY_ASK: AntigravityHookFormat = AntigravityHookFormat { deny_unapproved: false };
static AGY_DENY: AntigravityHookFormat = AntigravityHookFormat { deny_unapproved: true };

struct AntigravityHookFormat {
    deny_unapproved: bool,
}

// Antigravity payloads are protojson (camelCase). A PreToolUse `run_command` step carries the shell
// command at `toolCall.args.CommandLine`, and the workspace at `workspacePaths`.
#[derive(Deserialize)]
struct ToolArgs {
    #[serde(rename = "CommandLine")]
    command_line: Option<String>,
    /// The directory `run_command` runs in. `workspacePaths` is only the root.
    #[serde(rename = "Cwd", default)]
    cwd: Option<String>,
}

#[derive(Deserialize)]
struct ToolCall {
    /// The tool being called. Documented and live-verified in HARNESS-BEHAVIORS.md: the UI labels
    /// the shell tool "Bash" but the payload says `run_command`, and agy's matcher keys on this.
    /// Optional, so an envelope without it still parses.
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    args: Option<ToolArgs>,
}

#[derive(Deserialize)]
struct AntigravityEnvelope {
    #[serde(rename = "toolCall")]
    tool_call: Option<ToolCall>,
    #[serde(default, rename = "workspacePaths", deserialize_with = "string_list_field")]
    workspace_paths: Vec<String>,
    #[serde(default, deserialize_with = "string_field")]
    cwd: Option<String>,
    #[serde(default, rename = "conversationId", deserialize_with = "string_field")]
    conversation_id: Option<String>,
}

fn string_field<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(match Option::<Value>::deserialize(deserializer)? {
        Some(Value::String(text)) => Some(text),
        _ => None,
    })
}

fn string_list_field<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let Some(Value::Array(items)) = Option::<Value>::deserialize(deserializer)? else {
        return Ok(Vec::new());
    };
    let mut paths = Vec::with_capacity(items.len());
    for item in items {
        let Value::String(text) = item else {
            return Ok(Vec::new());
        };
        paths.push(text);
    }
    Ok(paths)
}

fn canonical_session(id: Option<String>) -> Option<String> {
    id.filter(|text| canonical_uuid(text))
}

fn canonical_uuid(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.len() != 36 || bytes[8] != b'-' || bytes[13] != b'-' || bytes[18] != b'-' || bytes[23] != b'-' {
        return false;
    }
    bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| matches!(index, 8 | 13 | 18 | 23) || byte.is_ascii_hexdigit())
}

fn env_dirs(cwd: Option<String>, workspace_paths: Vec<String>, arg_cwd: Option<&str>) -> HookEnvelopeDirs {
    let root = workspace_paths.into_iter().next();
    let reported_cwd = cwd.filter(|c| !c.is_empty()).or_else(|| Some(super::UNKNOWN_WORKDIR.to_string()));
    let (cwd, cwd_declared) = super::declared_cwd(reported_cwd, arg_cwd);
    HookEnvelopeDirs { cwd, cwd_declared, root }
}

impl HookFormat for AntigravityHookFormat {
    fn parse_input(&self, stdin: &str) -> Result<HookInput, ParseError> {
        let env: AntigravityEnvelope = serde_json::from_str(stdin).map_err(|e| ParseError { message: e.to_string() })?;
        let conversation_id = canonical_session(env.conversation_id);
        let tool_call = env.tool_call;
        // Self-filter on the tool. agy is ASK-capable, so deciding on a foreign call escalates a
        // tool that was never analysed to a human prompt. Absent name still passes.
        if let Some(name) = tool_call.as_ref().and_then(|t| t.name.as_deref())
            && name != "run_command"
        {
            return Err(ParseError { message: format!("not a shell tool: {name}") });
        }
        let args = tool_call
            .and_then(|t| t.args)
            .ok_or_else(|| ParseError { message: "no toolCall.args.CommandLine".into() })?;
        let command = args.command_line.ok_or_else(|| ParseError { message: "no toolCall.args.CommandLine".into() })?;
        let dirs = env_dirs(env.cwd, env.workspace_paths, args.cwd.as_deref());
        Ok(HookInput::new(command, dirs, conversation_id, None))
    }

    fn parse_dirs_input(&self, stdin: &str) -> Result<HookInput, ParseError> {
        let env: AntigravityEnvelope = serde_json::from_str(stdin).map_err(|e| ParseError { message: e.to_string() })?;
        let conversation_id = canonical_session(env.conversation_id);
        let is_run_command = env.tool_call.as_ref().and_then(|t| t.name.as_deref()).is_none_or(|n| n == "run_command");
        let arg_cwd =
            if is_run_command { env.tool_call.as_ref().and_then(|t| t.args.as_ref()).and_then(|a| a.cwd.as_deref()) } else { None };
        let dirs = env_dirs(env.cwd, env.workspace_paths, arg_cwd);
        Ok(HookInput::new(String::new(), dirs, conversation_id, None))
    }

    fn decision_pointer(&self) -> &'static str {
        "/decision" // flat object; agy reads a top-level decision
    }

    fn render_response(&self, verdict: Verdict) -> HookResponse {
        if verdict.is_allowed() {
            decision("auto_approve", "safe-chains: all commands in the chain are allowlisted")
        } else {
            HookResponse { stdout: String::new(), exit_code: 0 }
        }
    }

    fn gated_policy(&self) -> GatedPolicy {
        if self.deny_unapproved { GatedPolicy::Deny } else { GatedPolicy::Ask }
    }

    fn render_deny(&self, reason: &str) -> HookResponse {
        if self.deny_unapproved { decision("deny", reason) } else { HookResponse { stdout: String::new(), exit_code: 0 } }
    }

    fn render_ask(&self, reason: &str) -> HookResponse {
        if self.deny_unapproved { HookResponse { stdout: String::new(), exit_code: 0 } } else { decision("force_ask", reason) }
    }
}

fn decision(kind: &str, reason: &str) -> HookResponse {
    let body = json!({ "decision": kind, "reason": reason });
    HookResponse { stdout: serde_json::to_string(&body).unwrap_or_default(), exit_code: 0 }
}

fn hook_entry(binary: &str) -> Value {
    json!({
        "PreToolUse": [{
            "matcher": "run_command",
            "hooks": [{ "type": "command", "command": binary }],
        }]
    })
}

fn has_safe_chains_hook(settings: &Value) -> bool {
    // Top-level keys are hook NAMES; ours is "safe-chains".
    settings
        .get("safe-chains")
        .and_then(|h| h.get("PreToolUse"))
        .and_then(Value::as_array)
        .is_some_and(|groups| {
            groups.iter().any(|g| {
                g.get("hooks").and_then(Value::as_array).is_some_and(|hs| {
                    hs.iter()
                        .any(|h| h.get("command").and_then(Value::as_str).is_some_and(|c| c.contains("safe-chains")))
                })
            })
        })
}

/// Antigravity nests differently from the others — its hook entry is a TOP-LEVEL key, with no outer
/// `hooks` object — so it cannot use `append_hook_entry`, which exists to protect an outer key.
/// What it CAN share is the refusal: a settings file that parses to something other than an object
/// used to be replaced with `{}`, silently discarding whatever the user had.
///
/// Only reachable for a file that exists and parses to a non-object (`[1,2,3]`, `"a string"`); the
/// caller turns a missing file into an empty object first, so refusing cannot break a fresh setup.
fn add_hook(settings: &mut Value, binary: &str) -> Result<(), String> {
    let Some(obj) = settings.as_object_mut() else {
        return Err(format!("the settings file is {}, expected an object. Leaving the file unchanged.", super::json_kind(settings)));
    };
    obj.insert("safe-chains".to_string(), hook_entry(binary));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verdict::SafetyLevel;

    #[test]
    fn install_skips_when_no_config_dir() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(AntigravityTarget.install(dir.path()).unwrap(), InstallOutcome::Skipped { .. }));
    }

    /// A settings file whose root is not an object survives `--setup` untouched.
    ///
    /// Antigravity inserts a TOP-LEVEL key, so it cannot use `append_hook_entry` and had its own
    /// `if !settings.is_object() { *settings = json!({}) }` — a silent destructive edit to a file
    /// we did not write. It is now refused, like the wrong-typed inner keys the other targets
    /// already refuse.
    #[test]
    fn install_refuses_a_non_object_settings_root() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".gemini/config")).unwrap();
        let path = dir.path().join(".gemini/config/hooks.json");
        const ORIGINAL: &str = "[1, 2, 3]\n";
        std::fs::write(&path, ORIGINAL).unwrap();

        match AntigravityTarget.install(dir.path()) {
            Err(err) => assert!(err.contains("expected an object"), "unhelpful error: {err}"),
            Ok(_) => panic!("a non-object settings root must be refused"),
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), ORIGINAL, "--setup rewrote a settings file it could not read");
    }

    #[test]
    fn install_writes_named_hook_with_run_command_matcher() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".gemini/config")).unwrap();
        assert!(matches!(AntigravityTarget.install(dir.path()).unwrap(), InstallOutcome::Installed { .. }));
        let s: Value = serde_json::from_str(&std::fs::read_to_string(dir.path().join(".gemini/config/hooks.json")).unwrap()).unwrap();
        assert!(has_safe_chains_hook(&s));
        assert_eq!(s.pointer("/safe-chains/PreToolUse/0/matcher").and_then(Value::as_str), Some("run_command"),);
    }

    #[test]
    fn install_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".gemini/config")).unwrap();
        AntigravityTarget.install(dir.path()).unwrap();
        assert!(matches!(AntigravityTarget.install(dir.path()).unwrap(), InstallOutcome::AlreadyConfigured { .. }));
    }

    #[test]
    fn install_preserves_other_named_hooks() {
        // hooks.json merges multiple named hooks; installing must not clobber a user's own.
        let dir = tempfile::tempdir().unwrap();
        let cfg = dir.path().join(".gemini/config");
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::write(
            cfg.join("hooks.json"),
            r#"{"lint-checker":{"PostToolUse":[{"matcher":"run_command","hooks":[{"type":"command","command":"./lint.sh"}]}]}}"#,
        )
        .unwrap();
        AntigravityTarget.install(dir.path()).unwrap();
        let s: Value = serde_json::from_str(&std::fs::read_to_string(cfg.join("hooks.json")).unwrap()).unwrap();
        assert!(has_safe_chains_hook(&s));
        assert!(
            s.pointer("/lint-checker/PostToolUse/0/hooks/0/command").and_then(Value::as_str) == Some("./lint.sh"),
            "the user's own named hook must survive install",
        );
    }

    #[test]
    fn parses_command_and_workspace() {
        let input = r#"{"toolCall":{"name":"run_command","args":{"CommandLine":"cat /etc/hosts"}},"workspacePaths":["/w"]}"#;
        let parsed = AGY_ASK.parse_input(input).unwrap();
        assert_eq!(parsed.command, "cat /etc/hosts");
        assert_eq!(parsed.raw_root(), Some("/w"));
        assert_eq!(parsed.raw_cwd(), Some(super::super::UNKNOWN_WORKDIR), "no Cwd argument: the folder is unknown");
        let with_cwd = r#"{"toolCall":{"name":"run_command","args":{"CommandLine":"ls","Cwd":"/w/sub"}},"workspacePaths":["/w"]}"#;
        assert_eq!(AGY_ASK.parse_input(with_cwd).unwrap().raw_cwd(), Some("/w/sub"));
    }

    #[test]
    fn parses_top_level_cwd_from_real_agy_envelope() {
        let input = r#"{
            "conversationId": "ec33ebf9-0cba-4100-8142-c61503f6c587",
            "workspacePaths": ["/w"],
            "transcriptPath": "/w/.gemini/antigravity-cli/transcript.jsonl",
            "artifactDirectoryPath": "/w/.gemini/antigravity-cli/artifacts",
            "modelName": "auto",
            "lastUserInput": "Check status",
            "hookEventName": "PreToolUse",
            "cwd": "/w",
            "toolCall": {
                "id": "toolu_01",
                "name": "run_command",
                "args": { "CommandLine": "jj status" }
            },
            "stepIdx": 1
        }"#;
        let parsed = AGY_ASK.parse_input(input).unwrap();
        assert_eq!(parsed.command, "jj status");
        assert_eq!(parsed.raw_root(), Some("/w"));
        assert_eq!(parsed.raw_cwd(), Some("/w"));
        assert!(!parsed.raw_cwd_declared());
        assert_eq!(parsed.session_id.as_deref(), Some("ec33ebf9-0cba-4100-8142-c61503f6c587"));
        assert_eq!(AGY_ASK.parse_dirs_input(input).unwrap().session_id.as_deref(), Some("ec33ebf9-0cba-4100-8142-c61503f6c587"),);

        let with_arg_cwd =
            r#"{"cwd":"/w","workspacePaths":["/w"],"toolCall":{"name":"run_command","args":{"CommandLine":"ls","Cwd":"/w/sub"}}}"#;
        let overridden = AGY_ASK.parse_input(with_arg_cwd).unwrap();
        assert_eq!(overridden.raw_cwd(), Some("/w/sub"));
        assert!(overridden.raw_cwd_declared());

        let empty_cwd = r#"{"cwd":"","workspacePaths":["/w"],"toolCall":{"name":"run_command","args":{"CommandLine":"ls"}}}"#;
        let fallback = AGY_ASK.parse_input(empty_cwd).unwrap();
        assert_eq!(fallback.raw_cwd(), Some(super::super::UNKNOWN_WORKDIR));
    }

    #[test]
    fn a_wrong_typed_optional_field_is_absent_and_the_command_still_parses() {
        let uuid = "ec33ebf9-0cba-4100-8142-c61503f6c587";
        let wrong = [json!(1), json!({"value": uuid}), json!([1, {"value": uuid}, true]), json!(true)];
        for value in wrong {
            for field in ["conversationId", "cwd", "workspacePaths"] {
                let mut env = json!({
                    "conversationId": uuid,
                    "cwd": "/w",
                    "workspacePaths": ["/w"],
                    "toolCall": { "name": "run_command", "args": { "CommandLine": "ls" } }
                });
                env[field] = value.clone();
                let raw = env.to_string();
                let parsed = AGY_ASK.parse_input(&raw).unwrap_or_else(|err| panic!("{field} {value} failed to parse: {err}"));
                let dirs = AGY_ASK.parse_dirs_input(&raw).unwrap_or_else(|err| panic!("{field} {value} dirs failed: {err}"));
                assert_eq!(parsed.command, "ls", "{field} {value}");
                if field == "conversationId" {
                    assert_eq!(parsed.session_id, None, "{field} {value}");
                    assert_eq!(dirs.session_id, None, "{field} {value}");
                } else {
                    assert_eq!(parsed.session_id.as_deref(), Some(uuid), "{field} {value}");
                }
                if field == "cwd" {
                    assert_eq!(parsed.raw_cwd(), Some(super::super::UNKNOWN_WORKDIR), "{field} {value}");
                    assert_eq!(dirs.raw_cwd(), Some(super::super::UNKNOWN_WORKDIR), "{field} {value}");
                } else {
                    assert_eq!(parsed.raw_cwd(), Some("/w"), "{field} {value}");
                }
                if field == "workspacePaths" {
                    assert_eq!(parsed.raw_root(), None, "{field} {value}");
                    assert_eq!(dirs.raw_root(), None, "{field} {value}");
                } else {
                    assert_eq!(parsed.raw_root(), Some("/w"), "{field} {value}");
                }
            }
        }
    }

    #[test]
    fn only_a_canonical_uuid_is_kept_as_the_session_id() {
        let uuid = "ec33ebf9-0cba-4100-8142-c61503f6c587";
        let upper = "EC33EBF9-0CBA-4100-8142-C61503F6C587";
        for id in [uuid, upper] {
            assert!(canonical_uuid(id), "{id}");
        }
        for id in ["", "abc", "scratchpad", "foo/bar", "notes.txt", "ec33ebf9-0cba-4100-8142-c61503f6c58", &format!("{uuid} ")] {
            assert!(!canonical_uuid(id), "{id}");
            let env = json!({
                "conversationId": id,
                "cwd": "/w",
                "workspacePaths": ["/w"],
                "toolCall": { "name": "run_command", "args": { "CommandLine": "ls" } }
            });
            let parsed = AGY_ASK.parse_input(&env.to_string()).unwrap();
            assert_eq!(parsed.session_id, None, "{id}");
        }
    }

    #[test]
    fn safe_emits_auto_approve_gated_asks_never_silent() {
        let safe = AGY_ASK.render_response(Verdict::Allowed(SafetyLevel::Inert));
        let v: Value = serde_json::from_str(&safe.stdout).unwrap();
        assert_eq!(v.get("decision").and_then(Value::as_str), Some("auto_approve"));

        assert_eq!(AGY_ASK.gated_policy(), GatedPolicy::Ask);
        let ask = AGY_ASK.render_ask("please confirm");
        let v: Value = serde_json::from_str(&ask.stdout).unwrap();
        assert_eq!(v.get("decision").and_then(Value::as_str), Some("force_ask"));
        assert_eq!(v.get("reason").and_then(Value::as_str), Some("please confirm"));
        assert!(AGY_ASK.render_deny("blocked").stdout.is_empty());

        assert_eq!(AGY_DENY.gated_policy(), GatedPolicy::Deny);
        let deny = AGY_DENY.render_deny("blocked");
        let v: Value = serde_json::from_str(&deny.stdout).unwrap();
        assert_eq!(v.get("decision").and_then(Value::as_str), Some("deny"));
        assert_eq!(v.get("reason").and_then(Value::as_str), Some("blocked"));
        assert!(AGY_DENY.render_ask("confirm").stdout.is_empty());
    }

    /// Ask escalates to a person; deny vetoes. Both have to be installed, or one of the two
    /// decisions the hook can be asked for has no body.
    #[test]
    fn both_antigravity_decisions_are_offered() {
        let formats = AntigravityTarget.hook_formats();
        assert_eq!(formats.len(), 2, "antigravity installs an ask format and a deny format");
        let mut saw_ask = false;
        let mut saw_deny = false;
        for fmt in formats {
            match fmt.gated_policy() {
                GatedPolicy::Ask => {
                    let ask = fmt.render_ask("please confirm");
                    assert!(ask.stdout.contains("force_ask"), "{}", ask.stdout);
                    assert!(fmt.render_deny("blocked").stdout.is_empty());
                    saw_ask = true;
                }
                GatedPolicy::Deny => {
                    let deny = fmt.render_deny("blocked");
                    assert!(deny.stdout.contains("deny"), "{}", deny.stdout);
                    assert!(fmt.render_ask("confirm").stdout.is_empty());
                    saw_deny = true;
                }
                GatedPolicy::Defer => panic!("antigravity does not defer a gated command"),
            }
        }
        assert!(saw_ask, "the ask decision was missing");
        assert!(saw_deny, "the deny decision was missing");
    }

    proptest::proptest! {
        #[test]
        fn top_level_cwd_feeds_declared_cwd_and_empty_falls_back(
            top in proptest::option::of(".{0,20}"),
            arg in proptest::option::of(".{0,20}"),
        ) {
            let mut env = json!({
                "toolCall": { "name": "run_command", "args": { "CommandLine": "ls" } },
                "workspacePaths": ["/w"],
            });
            if let Some(ref c) = top {
                env["cwd"] = json!(c);
            }
            if let Some(ref a) = arg {
                env["toolCall"]["args"]["Cwd"] = json!(a);
            }
            let parsed = AGY_ASK.parse_input(&env.to_string()).unwrap();
            let reported = top.filter(|c| !c.is_empty()).unwrap_or_else(|| super::super::UNKNOWN_WORKDIR.to_string());
            let (expected_cwd, expected_declared) = super::super::declared_cwd(Some(reported), arg.as_deref());
            proptest::prop_assert_eq!(parsed.raw_cwd(), expected_cwd.as_deref());
            proptest::prop_assert_eq!(parsed.raw_cwd_declared(), expected_declared);
        }

        /// `conversationId` reaches the scratchpad rule only as a canonical UUID (8-4-4-4-12 hex).
        /// Any other text is not a session id and grants nothing.
        #[test]
        fn conversation_id_is_the_session_id_and_an_unusable_one_grants_no_scratchpad(
            id in proptest::option::of(".{0,48}"),
        ) {
            let mut env = json!({
                "conversationId": serde_json::Value::Null,
                "workspacePaths": ["/w"],
                "transcriptPath": "/w/.gemini/antigravity-cli/transcript.jsonl",
                "artifactDirectoryPath": "/w/.gemini/antigravity-cli/artifacts",
                "modelName": "auto",
                "lastUserInput": "Check status",
                "hookEventName": "PreToolUse",
                "cwd": "/w",
                "toolCall": {
                    "id": "toolu_01",
                    "name": "run_command",
                    "args": { "CommandLine": "jj status" }
                },
                "stepIdx": 1
            });
            if let Some(ref text) = id {
                env["conversationId"] = json!(text);
            } else {
                env.as_object_mut().unwrap().remove("conversationId");
            }
            let raw = env.to_string();
            let parsed = AGY_ASK.parse_input(&raw).unwrap();
            let dirs = AGY_ASK.parse_dirs_input(&raw).unwrap();
            let expected = id.as_deref().filter(|text| canonical_uuid(text));
            proptest::prop_assert_eq!(parsed.session_id.as_deref(), expected);
            proptest::prop_assert_eq!(dirs.session_id.as_deref(), expected);
            let _g = crate::pathctx::enter(crate::pathctx::PathCtx {
                cwd: Some("/w".into()),
                root: Some("/w".into()),
                session_id: parsed.session_id.clone(),
            });
            match expected {
                Some(text) => {
                    let scratch = format!("/tmp/{text}/x.sh");
                    proptest::prop_assert!(crate::pathctx::in_session_scratchpad(&scratch));
                    proptest::prop_assert!(!crate::pathctx::in_session_scratchpad("/tmp/other-session/x.sh"));
                    proptest::prop_assert!(!crate::pathctx::in_session_scratchpad("/etc/passwd"));
                }
                None => {
                    if let Some(text) = id.as_deref() {
                        let scratch = format!("/tmp/{text}/x.sh");
                        proptest::prop_assert!(!crate::pathctx::in_session_scratchpad(&scratch));
                        proptest::prop_assert!(!crate::pathctx::in_session_scratchpad(text));
                    }
                    proptest::prop_assert!(!crate::pathctx::in_session_scratchpad(
                        "/tmp/ec33ebf9-0cba-4100-8142-c61503f6c587/x.sh"
                    ));
                    proptest::prop_assert!(!crate::pathctx::in_session_scratchpad("/etc/passwd"));
                }
            }
        }

        #[test]
        fn a_canonical_uuid_conversation_id_is_the_session_scratchpad(
            id in "[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}",
        ) {
            let env = json!({
                "conversationId": id,
                "cwd": "/w",
                "workspacePaths": ["/w"],
                "toolCall": { "name": "run_command", "args": { "CommandLine": "ls" } }
            });
            let raw = env.to_string();
            let parsed = AGY_ASK.parse_input(&raw).unwrap();
            let dirs = AGY_ASK.parse_dirs_input(&raw).unwrap();
            proptest::prop_assert_eq!(parsed.session_id.as_deref(), Some(id.as_str()));
            proptest::prop_assert_eq!(dirs.session_id.as_deref(), Some(id.as_str()));
            let _g = crate::pathctx::enter(crate::pathctx::PathCtx {
                cwd: Some("/w".into()),
                root: Some("/w".into()),
                session_id: parsed.session_id.clone(),
            });
            let scratch = format!("/tmp/{id}/x.sh");
            proptest::prop_assert!(crate::pathctx::in_session_scratchpad(&scratch));
            proptest::prop_assert!(!crate::pathctx::in_session_scratchpad("/tmp/other-session/x.sh"));
            proptest::prop_assert!(!crate::pathctx::in_session_scratchpad("/etc/passwd"));
        }
    }
}
