use std::ffi::OsStr;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};

#[path = "opencode_config.rs"]
mod config;
#[path = "opencode_edit.rs"]
mod edit;

use super::{GatedPolicy, HookFormat, HookInput, HookResponse, InstallOutcome, ParseError, RefusalCause, Target};
use crate::verdict::Verdict;
use config::{ConfigDirDecision, find_disabling_config, jsonc_disables_safe_chains, resolve_config_dir, resolve_explicit_config_file};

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
        let cfg_dir = std::env::var_os("OPENCODE_CONFIG_DIR");
        let xdg = std::env::var_os("XDG_CONFIG_HOME");
        match resolve_config_dir(home, cfg_dir.as_deref(), xdg.as_deref()) {
            ConfigDirDecision::Dir(dir) => vec![dir],
            ConfigDirDecision::Skipped(_) => Vec::new(),
        }
    }

    fn install(&self, home: &Path) -> Result<InstallOutcome, String> {
        let cfg_dir = std::env::var_os("OPENCODE_CONFIG_DIR");
        let xdg = std::env::var_os("XDG_CONFIG_HOME");
        let cfg_file = std::env::var_os("OPENCODE_CONFIG");
        let cfg_content = std::env::var_os("OPENCODE_CONFIG_CONTENT");
        let cwd = std::env::current_dir().ok();
        self.install_with(home, cfg_dir.as_deref(), xdg.as_deref(), (cfg_file.as_deref(), cfg_content.as_deref()), cwd.as_deref())
    }

    fn hook_format(&self) -> Option<&dyn HookFormat> {
        Some(&OPENCODE_ASK)
    }

    fn hook_formats(&self) -> Vec<&dyn HookFormat> {
        vec![&OPENCODE_ASK, &OPENCODE_DENY]
    }

    fn format_depends_on_event(&self) -> bool {
        false
    }

    fn hook_format_for_mode(&self, _stdin: &str, deny_unapproved: bool) -> Option<&dyn HookFormat> {
        Some(if deny_unapproved { &OPENCODE_DENY } else { &OPENCODE_ASK })
    }

    fn check_edit_paths(
        &self,
        stdin: &str,
        explicit_root: Option<&str>,
        deny_unapproved: bool,
    ) -> Result<Option<HookResponse>, ParseError> {
        let format: &dyn HookFormat = if deny_unapproved { &OPENCODE_DENY } else { &OPENCODE_ASK };
        edit::check_edit_paths(format, stdin, explicit_root, deny_unapproved)
    }
}

pub fn invalid_edit_message(deny: bool) -> String {
    edit::invalid_edit_sentence(deny)
}

const PLUGIN_SOURCE: &str = include_str!("../../opencode-plugin.js");

const LEGACY_PLUGIN_SHA256: &[&str] = &[
    "8c52bd5f3859dca6c9ba9ddf5e0c68f0e70492f8e1b6fde09ca59c9aedc48b1f",
    "11a3837b2316227cc25884cee99b4690da4d906d9350a1d8a86db8a67deb51f4",
    "5bf6476f3778aa232bccb627af17bb0bfffffe36729c03396eea968911b421c7",
    "c65b2f6b34d060de99c295d89c34808ba5308342dbe8cb2426a415bc617691d2",
    "7fa6f39055fb30a81376a42ac7f8da6fb223b491cf80503608b2045f77539411",
    "6543e524245f179a2d7105ee14bd0575bf1fa5cdf50221e20fdac98c46e3f181",
    "dda4019c540aa3ed5dcbc26af14ae87c91b05f0d74aca386b9ec7dc1276e5ed1",
];

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn is_known_previous_plugin(bytes: &[u8]) -> bool {
    let hash = sha256_hex(bytes);
    LEGACY_PLUGIN_SHA256.contains(&hash.as_str())
}

impl OpenCodeTarget {
    #[cfg(test)]
    fn install_with_xdg(&self, home: &Path, xdg_config_home: Option<&OsStr>) -> Result<InstallOutcome, String> {
        self.install_with(home, None, xdg_config_home, (None, None), None)
    }

    fn install_with(
        &self,
        home: &Path,
        opencode_config_dir: Option<&OsStr>,
        xdg_config_home: Option<&OsStr>,
        (opencode_config, opencode_config_content): (Option<&OsStr>, Option<&OsStr>),
        cwd: Option<&Path>,
    ) -> Result<InstallOutcome, String> {
        let default_dir = home.join(".config").join("opencode");
        let dir = match resolve_config_dir(home, opencode_config_dir, xdg_config_home) {
            ConfigDirDecision::Dir(dir) => dir,
            ConfigDirDecision::Skipped(reason) => return Ok(InstallOutcome::Skipped { reason }),
        };
        if !dir.exists() {
            let reason = if dir == default_dir {
                format!("~/.config/opencode not found at {} (OpenCode not installed)", dir.display())
            } else {
                format!("{} not found (OpenCode not installed)", dir.display())
            };
            return Ok(InstallOutcome::Skipped { reason });
        }

        let explicit_file = resolve_explicit_config_file(opencode_config, cwd);
        if let Some(cfg_path) = find_disabling_config(&dir, explicit_file.as_deref()) {
            return Ok(InstallOutcome::Skipped { reason: format!("{} disables safe-chains in plugins", cfg_path.display()) });
        }
        if opencode_config_content.is_some_and(|content| jsonc_disables_safe_chains(&content.to_string_lossy())) {
            return Ok(InstallOutcome::Skipped { reason: "OPENCODE_CONFIG_CONTENT disables safe-chains in plugins".to_string() });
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
            let existing = std::fs::read(&path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
            if existing == PLUGIN_SOURCE.as_bytes() {
                return Ok(InstallOutcome::AlreadyConfigured { path });
            }
            if is_known_previous_plugin(&existing) {
                std::fs::write(&path, PLUGIN_SOURCE).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
                return Ok(InstallOutcome::Updated { path });
            }
            return Ok(InstallOutcome::OutOfDate { path });
        }

        std::fs::write(&path, PLUGIN_SOURCE).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
        Ok(InstallOutcome::Installed { path })
    }
}

static OPENCODE_ASK: OpenCodeHookFormat = OpenCodeHookFormat { deny_unapproved: false };
static OPENCODE_DENY: OpenCodeHookFormat = OpenCodeHookFormat { deny_unapproved: true };

struct OpenCodeHookFormat {
    deny_unapproved: bool,
}

#[derive(Deserialize)]
struct OpenCodeEnvelope {
    #[serde(default)]
    command: Option<String>,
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

fn parse_dirs_fields(cwd: Option<String>, root: Option<String>) -> (Option<String>, bool, bool) {
    let cwd_unplaced = cwd.as_deref().is_none_or(|c| !c.starts_with('/'));
    let root_unplaced = root.as_deref().is_none_or(|dir| !dir.starts_with('/'));
    let reported = if cwd_unplaced { Some(String::new()) } else { cwd };
    (reported, cwd_unplaced, root_unplaced)
}

impl HookFormat for OpenCodeHookFormat {
    fn parse_input(&self, stdin: &str) -> Result<HookInput, ParseError> {
        let env: OpenCodeEnvelope = super::envelope(stdin)?;
        if let Some(tool) = env.tool.as_deref()
            && tool != "shell"
        {
            return Err(ParseError::foreign_tool(format!("not a shell tool: {tool}")));
        }
        if let Some(action) = env.action.as_deref()
            && action != "shell"
        {
            return Err(ParseError::foreign_tool(format!("not a shell action: {action}")));
        }
        let Some(command) = env.command else {
            return Err(ParseError::unparseable("missing field `command`"));
        };
        let (reported, cwd_unplaced, root_unplaced) = parse_dirs_fields(env.cwd, env.root.clone());
        let mut dirs = super::envelope_dirs(env.root, reported, super::CwdSource::Model, env.workdir.as_deref());
        dirs.cwd_declared |= cwd_unplaced || root_unplaced;
        Ok(HookInput::new(command, dirs, env.session_id, None))
    }

    fn parse_dirs_input(&self, stdin: &str) -> Result<HookInput, ParseError> {
        let env: OpenCodeDirsEnvelope = super::envelope(stdin)?;
        let is_shell = env.tool.as_deref().is_none_or(|t| t == "shell") && env.action.as_deref().is_none_or(|a| a == "shell");
        let workdir = if is_shell { env.workdir.as_deref() } else { None };
        let (reported, cwd_unplaced, root_unplaced) = parse_dirs_fields(env.cwd, env.root.clone());
        let mut dirs = super::envelope_dirs(env.root, reported, super::CwdSource::Model, workdir);
        dirs.cwd_declared |= cwd_unplaced || root_unplaced;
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

    fn render_failure(&self, cause: RefusalCause) -> HookResponse {
        if cause == RefusalCause::TooSlow && !self.deny_unapproved {
            return self.render_ask(cause.ask_sentence());
        }
        HookResponse { stdout: json!({ "effect": "deny", "message": cause.sentence() }).to_string(), exit_code: 0 }
    }

    #[cfg(any(test, feature = "test-home"))]
    fn cwd_envelope(&self, command: &str, cwd: Option<&serde_json::Value>) -> String {
        let mut base = json!({"tool": "shell", "action": "shell", "command": command});
        if let Some(val) = cwd
            && val.as_str().is_some_and(|s| s.starts_with('/'))
            && let Some(obj) = base.as_object_mut()
        {
            obj.insert("root".to_string(), val.clone());
        }
        super::with_cwd_field(base, cwd)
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
    fn the_plugin_asks_with_the_edit_sentences_and_names_an_execute_bypass() {
        assert!(PLUGIN_SOURCE.contains("safe-chains did not approve this edit: it had invalid or missing paths."));
        assert!(PLUGIN_SOURCE.contains(
            "safe-chains did not approve this edit: it changes OpenCode's settings or plugins, which could turn safe-chains off."
        ));
        assert!(PLUGIN_SOURCE.contains("safe-chains: execute runs JavaScript that can bypass safe-chains; confirm before running."));
        assert!(!PLUGIN_SOURCE.contains("move this session"));
        assert!(!PLUGIN_SOURCE.contains("file edit had invalid or missing paths; confirm before running."));
    }

    #[test]
    fn install_writes_plugin_updates_unmodified_old_versions_and_preserves_custom_edits() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".config/opencode")).unwrap();
        let outcome = target().install_with_xdg(dir.path(), None).unwrap();
        let InstallOutcome::Installed { path } = outcome else {
            panic!("expected Installed");
        };
        assert_eq!(path, dir.path().join(".config/opencode/plugins/safe-chains.js"));
        let body = std::fs::read_to_string(&path).unwrap();
        assert!(body.contains("safe-chains"), "plugin must identify safe-chains");
        assert!(body.contains("hook"), "plugin must invoke safe-chains hook opencode");

        let same = target().install_with_xdg(dir.path(), None).unwrap();
        assert!(matches!(same, InstallOutcome::AlreadyConfigured { .. }));

        let custom = "// user edited\n";
        std::fs::write(&path, custom).unwrap();
        let out_of_date = target().install_with_xdg(dir.path(), None).unwrap();
        assert!(matches!(out_of_date, InstallOutcome::OutOfDate { .. }));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), custom);

        let previous = b"import { execFileSync } from \"node:child_process\";\n\nexport const SafeChains = async () => ({\n  \"tool.execute.before\": async (input, output) => {\n    if (input.tool === \"bash\") {\n      try {\n        execFileSync(\"safe-chains\", [output.args.command]);\n      } catch {\n        throw new Error(\"Command not in safe-chains allowlist\");\n      }\n    }\n  }\n})\n";
        assert!(is_known_previous_plugin(previous));
        std::fs::write(&path, previous).unwrap();
        let updated = target().install_with_xdg(dir.path(), None).unwrap();
        assert!(matches!(updated, InstallOutcome::Updated { .. }));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), PLUGIN_SOURCE);
    }

    #[test]
    fn install_honors_xdg_config_home_empty_fallback_and_skips_relative() {
        let dir = tempfile::tempdir().unwrap();
        let xdg = dir.path().join("custom-xdg");
        std::fs::create_dir_all(xdg.join("opencode")).unwrap();
        let outcome = target().install_with_xdg(dir.path(), Some(xdg.as_os_str())).unwrap();
        let InstallOutcome::Installed { path } = outcome else {
            panic!("expected Installed under XDG_CONFIG_HOME");
        };
        assert_eq!(path, xdg.join("opencode/plugins/safe-chains.js"));

        std::fs::create_dir_all(dir.path().join(".config/opencode")).unwrap();
        let empty = std::ffi::OsString::from("");
        let fallback = target().install_with_xdg(dir.path(), Some(empty.as_os_str())).unwrap();
        let InstallOutcome::Installed { path: default_path } = fallback else {
            panic!("expected fallback Installed when XDG_CONFIG_HOME is empty");
        };
        assert_eq!(default_path, dir.path().join(".config/opencode/plugins/safe-chains.js"));

        let _ = std::fs::remove_file(&default_path);
        let rel = std::ffi::OsString::from("relative-xdg");
        let skipped = target().install_with_xdg(dir.path(), Some(rel.as_os_str())).unwrap();
        assert!(matches!(skipped, InstallOutcome::Skipped { .. }));
        assert!(!default_path.exists());
        assert!(LEGACY_PLUGIN_SHA256.contains(&"dda4019c540aa3ed5dcbc26af14ae87c91b05f0d74aca386b9ec7dc1276e5ed1"));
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
        assert!(target().install_with_xdg(dir.path(), None).is_err());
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
        assert!(rel.raw_cwd_declared());
    }

    fn test_env_dirs(cwd: Option<String>, root: Option<String>, workdir: Option<&str>) -> crate::targets::declared::HookEnvelopeDirs {
        let (reported, cwd_unplaced, root_unplaced) = parse_dirs_fields(cwd, root.clone());
        let mut dirs = super::super::envelope_dirs(root, reported, super::super::CwdSource::Model, workdir);
        dirs.cwd_declared |= cwd_unplaced || root_unplaced;
        dirs
    }

    proptest::proptest! {
        #[test]
        fn missing_empty_or_relative_folders_stay_unknown_never_the_project(
            bad in "([^/].{0,16}|)",
            use_workdir in proptest::prelude::any::<bool>(),
        ) {
            let root = Some("/tmp/proj".to_string());
            let dirs = if use_workdir {
                test_env_dirs(Some("/tmp/proj".to_string()), root, Some(&bad))
            } else {
                test_env_dirs(Some(bad.clone()), root, None)
            };
            proptest::prop_assert_eq!(dirs.cwd.as_deref(), Some(super::super::UNKNOWN_WORKDIR));
            proptest::prop_assert!(dirs.cwd_declared);
            let no_root = test_env_dirs(Some("/tmp/proj".to_string()), None, None);
            proptest::prop_assert!(no_root.cwd_declared);
            let bad_root = test_env_dirs(Some("/tmp/proj".to_string()), Some(bad), None);
            proptest::prop_assert!(bad_root.cwd_declared);
        }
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
