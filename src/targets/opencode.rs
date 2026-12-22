use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::json;

use super::{GatedPolicy, HookEnvelopeDirs, HookFormat, HookInput, HookResponse, InstallOutcome, ParseError, Target};
use crate::verdict::Verdict;

pub struct OpenCodeTarget;

impl Target for OpenCodeTarget {
    fn name(&self) -> &'static str {
        "opencode"
    }

    fn display_name(&self) -> &'static str {
        "OpenCode"
    }

    fn shell_tool_name(&self) -> &'static str {
        "shell"
    }

    #[cfg(test)]
    fn sample_envelope(&self, tool: &str, command: &str) -> Option<String> {
        Some(format!(r#"{{"tool":"{tool}","command":"{command}","cwd":"/w","root":"/w"}}"#))
    }

    fn detect_paths(&self, home: &Path) -> Vec<PathBuf> {
        vec![home.join(".config").join("opencode")]
    }

    fn install(&self, home: &Path) -> Result<InstallOutcome, String> {
        let dir = home.join(".config").join("opencode");
        if !dir.exists() {
            return Ok(InstallOutcome::Skipped {
                reason: format!("~/.config/opencode not found at {} (OpenCode not installed)", dir.display()),
            });
        }

        let plugins_dir = dir.join("plugins");
        if let Ok(meta) = std::fs::symlink_metadata(&plugins_dir)
            && (meta.file_type().is_symlink() || !meta.is_dir())
        {
            return Err(format!("refusing to write through non-directory {}", plugins_dir.display()));
        }
        std::fs::create_dir_all(&plugins_dir).map_err(|e| format!("Could not create {}: {e}", plugins_dir.display()))?;

        let path = plugins_dir.join("safe-chains.js");
        if let Ok(meta) = std::fs::symlink_metadata(&path) {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err(format!("refusing to overwrite non-regular file {}", path.display()));
            }
            return Ok(InstallOutcome::AlreadyConfigured { path });
        }

        std::fs::write(&path, PLUGIN_SOURCE).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
        Ok(InstallOutcome::Installed { path })
    }

    fn hook_format(&self) -> Option<&dyn HookFormat> {
        Some(&OPENCODE_ASK)
    }

    fn hook_formats(&self) -> Vec<&dyn HookFormat> {
        vec![&OPENCODE_ASK, &OPENCODE_DENY]
    }

    fn hook_format_for_mode(&self, _stdin: &str, deny_unapproved: bool) -> Option<&dyn HookFormat> {
        Some(if deny_unapproved { &OPENCODE_DENY } else { &OPENCODE_ASK })
    }
}

const PLUGIN_SOURCE: &str = include_str!("../../opencode-plugin.js");

static OPENCODE_ASK: OpenCodeHookFormat = OpenCodeHookFormat { deny_unapproved: false };
static OPENCODE_DENY: OpenCodeHookFormat = OpenCodeHookFormat { deny_unapproved: true };

struct OpenCodeHookFormat {
    deny_unapproved: bool,
}

#[derive(Deserialize)]
struct OpenCodeEnvelope {
    command: String,
    #[serde(default)]
    tool: Option<String>,
    #[serde(default)]
    action: Option<String>,
    #[serde(default)]
    workdir: Option<String>,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    root: Option<String>,
    #[serde(default)]
    session_id: Option<String>,
}

#[derive(Deserialize)]
struct OpenCodeDirsEnvelope {
    #[serde(default)]
    tool: Option<String>,
    #[serde(default)]
    action: Option<String>,
    #[serde(default)]
    workdir: Option<String>,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    root: Option<String>,
    #[serde(default)]
    session_id: Option<String>,
}

fn env_dirs(cwd: Option<String>, root: Option<String>, workdir: Option<&str>) -> HookEnvelopeDirs {
    let reported_cwd = cwd.filter(|c| !c.is_empty()).or_else(|| Some(super::UNKNOWN_WORKDIR.to_string()));
    let (cwd, cwd_declared) = super::declared_cwd(reported_cwd, workdir);
    let root = root.filter(|r| !r.is_empty());
    HookEnvelopeDirs { cwd, cwd_declared, root }
}

impl HookFormat for OpenCodeHookFormat {
    fn parse_input(&self, stdin: &str) -> Result<HookInput, ParseError> {
        let env: OpenCodeEnvelope = serde_json::from_str(stdin).map_err(|e| ParseError { message: e.to_string() })?;
        if let Some(tool) = env.tool.as_deref()
            && tool != "shell"
        {
            return Err(ParseError { message: format!("not a shell tool: {tool}") });
        }
        if let Some(action) = env.action.as_deref()
            && action != "shell"
        {
            return Err(ParseError { message: format!("not a shell action: {action}") });
        }
        let dirs = env_dirs(env.cwd, env.root, env.workdir.as_deref());
        Ok(HookInput::new(env.command, dirs, env.session_id, None))
    }

    fn parse_dirs_input(&self, stdin: &str) -> Result<HookInput, ParseError> {
        let env: OpenCodeDirsEnvelope = serde_json::from_str(stdin).map_err(|e| ParseError { message: e.to_string() })?;
        let is_shell = env.tool.as_deref().is_none_or(|t| t == "shell") && env.action.as_deref().is_none_or(|a| a == "shell");
        let workdir = if is_shell { env.workdir.as_deref() } else { None };
        let dirs = env_dirs(env.cwd, env.root, workdir);
        Ok(HookInput::new(String::new(), dirs, env.session_id, None))
    }

    fn decision_pointer(&self) -> &'static str {
        "/effect"
    }

    fn render_response(&self, verdict: Verdict) -> HookResponse {
        if verdict.is_allowed() {
            HookResponse { stdout: json!({ "effect": "allow" }).to_string(), exit_code: 0 }
        } else {
            HookResponse { stdout: String::new(), exit_code: 0 }
        }
    }

    fn gated_policy(&self) -> GatedPolicy {
        if self.deny_unapproved { GatedPolicy::Deny } else { GatedPolicy::Ask }
    }

    fn render_deny(&self, reason: &str) -> HookResponse {
        if self.deny_unapproved {
            HookResponse { stdout: json!({ "effect": "deny", "message": reason }).to_string(), exit_code: 0 }
        } else {
            HookResponse { stdout: String::new(), exit_code: 0 }
        }
    }

    fn render_ask(&self, reason: &str) -> HookResponse {
        if self.deny_unapproved {
            HookResponse { stdout: String::new(), exit_code: 0 }
        } else {
            HookResponse { stdout: json!({ "effect": "ask", "message": reason }).to_string(), exit_code: 0 }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verdict::SafetyLevel;

    fn target() -> OpenCodeTarget {
        OpenCodeTarget
    }

    #[test]
    fn install_without_config_dir_skips_and_does_not_create_it() {
        let dir = tempfile::tempdir().unwrap();
        let outcome = target().install(dir.path()).unwrap();
        assert!(matches!(outcome, InstallOutcome::Skipped { .. }));
        assert!(!dir.path().join(".config/opencode").exists());
    }

    #[test]
    fn install_writes_plugin_and_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".config/opencode")).unwrap();
        let outcome = target().install(dir.path()).unwrap();
        let InstallOutcome::Installed { path } = outcome else {
            panic!("expected Installed");
        };
        assert_eq!(path, dir.path().join(".config/opencode/plugins/safe-chains.js"));
        let body = std::fs::read_to_string(&path).unwrap();
        assert!(body.contains("safe-chains"), "plugin must identify safe-chains");
        assert!(body.contains("hook"), "plugin must invoke safe-chains hook opencode");

        let custom = "// user edited\n";
        std::fs::write(&path, custom).unwrap();
        let again = target().install(dir.path()).unwrap();
        assert!(matches!(again, InstallOutcome::AlreadyConfigured { .. }));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), custom);
    }

    #[cfg(unix)]
    #[test]
    fn install_refuses_symlink_targets() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = dir.path().join(".config/opencode");
        let plugins = cfg.join("plugins");
        std::fs::create_dir_all(&plugins).unwrap();
        let victim = dir.path().join("victim.js");
        std::fs::write(&victim, "keep").unwrap();
        std::os::unix::fs::symlink(&victim, plugins.join("safe-chains.js")).unwrap();
        assert!(target().install(dir.path()).is_err());
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep");
    }

    #[test]
    fn parse_input_filters_foreign_tool_and_action() {
        assert!(OPENCODE_ASK.parse_input(r#"{"tool":"read","command":"ls"}"#).is_err());
        assert!(
            OPENCODE_ASK
                .parse_input(r#"{"tool":"shell","action":"external_directory","command":"ls"}"#)
                .is_err()
        );
        let ok = OPENCODE_ASK
            .parse_input(r#"{"tool":"shell","action":"shell","command":"ls","cwd":"/w","root":"/w"}"#)
            .unwrap();
        assert_eq!(ok.command, "ls");
        assert_eq!(ok.raw_cwd(), Some("/w"));
        assert_eq!(ok.raw_root(), Some("/w"));
    }

    #[test]
    fn parse_input_handles_workdir_override_and_relative_unknown() {
        let abs_other = OPENCODE_ASK.parse_input(r#"{"tool":"shell","command":"ls","cwd":"/w","workdir":"/tmp"}"#).unwrap();
        assert_eq!(abs_other.raw_cwd(), Some("/tmp"));
        assert!(abs_other.raw_cwd_declared());

        let rel = OPENCODE_ASK.parse_input(r#"{"tool":"shell","command":"ls","cwd":"/w","workdir":"sub"}"#).unwrap();
        assert_eq!(rel.raw_cwd(), Some(super::super::UNKNOWN_WORKDIR));
        assert!(!rel.raw_cwd_declared());
    }

    #[test]
    fn render_responses_match_mode_and_contract() {
        let allow = OPENCODE_ASK.render_response(Verdict::Allowed(SafetyLevel::Inert));
        assert_eq!(allow.exit_code, 0);
        assert_eq!(allow.stdout, r#"{"effect":"allow"}"#);

        assert!(OPENCODE_ASK.render_response(Verdict::Denied).stdout.is_empty());
        assert_eq!(OPENCODE_ASK.gated_policy(), GatedPolicy::Ask);
        assert!(OPENCODE_ASK.render_deny("x").stdout.is_empty());
        let ask = OPENCODE_ASK.render_ask("confirm me");
        assert_eq!(ask.exit_code, 0);
        assert_eq!(ask.stdout, r#"{"effect":"ask","message":"confirm me"}"#);

        assert_eq!(OPENCODE_DENY.gated_policy(), GatedPolicy::Deny);
        assert!(OPENCODE_DENY.render_ask("x").stdout.is_empty());
        let deny = OPENCODE_DENY.render_deny("blocked");
        assert_eq!(deny.exit_code, 0);
        assert_eq!(deny.stdout, r#"{"effect":"deny","message":"blocked"}"#);
    }
}
