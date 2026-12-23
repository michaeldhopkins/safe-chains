use std::ffi::OsStr;
use std::path::{Path, PathBuf};

pub(crate) enum ConfigDirDecision {
    Dir(PathBuf),
    Skipped(String),
}

pub(crate) fn resolve_config_dir(home: &Path, opencode_config_dir: Option<&OsStr>, xdg_config_home: Option<&OsStr>) -> ConfigDirDecision {
    if let Some(raw) = opencode_config_dir.filter(|v| !v.is_empty()) {
        let path = Path::new(raw);
        if path.is_absolute() {
            return ConfigDirDecision::Dir(path.to_path_buf());
        }
        return ConfigDirDecision::Skipped(format!(
            "OPENCODE_CONFIG_DIR ({}) is relative; OpenCode ignores relative config folders",
            raw.to_string_lossy()
        ));
    }
    if let Some(raw) = xdg_config_home.filter(|v| !v.is_empty()) {
        let path = Path::new(raw);
        if path.is_absolute() {
            return ConfigDirDecision::Dir(path.join("opencode"));
        }
        return ConfigDirDecision::Skipped(format!(
            "XDG_CONFIG_HOME ({}) is relative; OpenCode does not read ~/.config/opencode when it is set",
            raw.to_string_lossy()
        ));
    }
    ConfigDirDecision::Dir(home.join(".config").join("opencode"))
}

pub(crate) fn resolve_explicit_config_file(opencode_config: Option<&OsStr>, cwd: Option<&Path>) -> Option<PathBuf> {
    let raw = opencode_config.filter(|v| !v.is_empty())?;
    let path = Path::new(raw);
    if path.is_absolute() { Some(path.to_path_buf()) } else { cwd.map(|base| base.join(path)) }
}

pub(crate) fn find_disabling_config(dir: &Path, explicit_file: Option<&Path>) -> Option<PathBuf> {
    let candidates = [Some(dir.join("opencode.json")), Some(dir.join("opencode.jsonc")), explicit_file.map(Path::to_path_buf)];
    for path in candidates.into_iter().flatten() {
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        if jsonc_disables_safe_chains(&content) {
            return Some(path);
        }
    }
    None
}

pub(crate) fn jsonc_disables_safe_chains(source: &str) -> bool {
    let stripped = strip_jsonc(source);
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&stripped) else {
        return false;
    };
    let Some(items) = val.get("plugins").or_else(|| val.get("plugin")).and_then(|v| v.as_array()) else {
        return false;
    };
    let mut disabled = false;
    for item in items.iter().filter_map(|v| v.as_str()) {
        let entry = item.trim();
        if entry == "-safe-chains" || entry == "-*" {
            disabled = true;
        } else if entry == "safe-chains" || entry.ends_with("/safe-chains.js") {
            disabled = false;
        }
    }
    disabled
}

fn strip_comments(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let mut in_string = false;
    let mut escaped = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            out.push(b);
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_string = true;
            out.push(b);
            i += 1;
        } else if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
        } else {
            out.push(b);
            i += 1;
        }
    }
    out
}

pub(crate) fn strip_jsonc(source: &str) -> String {
    let bytes = strip_comments(source.as_bytes());
    let mut out = Vec::with_capacity(bytes.len());
    let mut in_string = false;
    let mut escaped = false;
    for (idx, &b) in bytes.iter().enumerate() {
        if in_string {
            out.push(b);
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        if b == b'"' {
            in_string = true;
            out.push(b);
            continue;
        }
        if b == b',' && bytes[idx + 1..].iter().find(|c| !c.is_ascii_whitespace()).is_some_and(|c| *c == b'}' || *c == b']') {
            continue;
        }
        out.push(b);
    }
    String::from_utf8(out).unwrap_or_else(|_| source.to_string())
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn opencode_config_dir_overrides_xdg_and_default_and_skips_relative() {
        let home = Path::new("/tmp/h");
        assert!(matches!(
            resolve_config_dir(home, Some(OsStr::new("/tmp/custom")), Some(OsStr::new("/tmp/xdg"))),
            ConfigDirDecision::Dir(p) if p == Path::new("/tmp/custom")
        ));
        assert!(matches!(
            resolve_config_dir(home, Some(OsStr::new("")), Some(OsStr::new("/tmp/xdg"))),
            ConfigDirDecision::Dir(p) if p == Path::new("/tmp/xdg/opencode")
        ));
        assert!(matches!(resolve_config_dir(home, Some(OsStr::new("rel")), Some(OsStr::new("/tmp/xdg"))), ConfigDirDecision::Skipped(_)));
        assert!(matches!(resolve_config_dir(home, None, Some(OsStr::new("rel-xdg"))), ConfigDirDecision::Skipped(_)));
        assert!(matches!(
            resolve_config_dir(home, None, Some(OsStr::new(""))),
            ConfigDirDecision::Dir(p) if p == Path::new("/tmp/h/.config/opencode")
        ));
    }

    #[test]
    fn detects_disabling_plugins_in_json_and_jsonc() {
        assert!(jsonc_disables_safe_chains(
            r#"// header
            {
              /* block */
              "plugins": ["-safe-chains",],
            }"#
        ));
        assert!(jsonc_disables_safe_chains(r#"{"plugin": ["-*"]}"#));
        assert!(!jsonc_disables_safe_chains(r#"{"plugins": ["// -safe-chains", "other-plugin",]}"#));
        assert!(!jsonc_disables_safe_chains(r#"{"plugins": ["-*", "safe-chains"]}"#));
    }

    proptest! {
        #[test]
        fn jsonc_stripping_preserves_string_literals_and_valid_json(
            s in "[a-zA-Z0-9 /,.*:_\"\\\\-]{0,40}"
        ) {
            let clean = serde_json::json!({ "plugins": [s, "safe-chains"] });
            let decorated = format!(
                "// line comment\n{{\n  \"plugins\": [\n    {}, /* inline */\n    \"safe-chains\",\n  ],\n}}",
                serde_json::to_string(&s).expect("serialize")
            );
            let parsed: serde_json::Value = serde_json::from_str(&strip_jsonc(&decorated)).expect("parse stripped");
            prop_assert_eq!(parsed, clean);
        }
    }
}
