use serde::Deserialize;

use super::custom::entry_name::{EntryName, EntryNameError, EntrySource, ProjectScope};
use super::deny::{self, DenyRule};
use super::types::{CommandSpec, TomlCommand, TomlFile, TomlSub};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UserTomlFile {
    #[serde(default)]
    pub(super) command: Vec<TomlCommand>,
    #[serde(default)]
    pub trusted: Vec<TrustedEntry>,
    /// Accepted here so the key is not an unknown one; `salvage::parse_level` reads it.
    #[serde(default, rename = "level")]
    pub _level: Option<String>,
    #[serde(default)]
    pub unknown_folder: Option<UnknownFolderSection>,
    #[serde(default)]
    pub grant: Vec<GrantEntry>,
    #[serde(default)]
    pub workspace_roots: Vec<String>,
    #[serde(default)]
    pub repository_roots: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TrustedEntry {
    pub path: String,
    pub sha256: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UnknownFolderSection {
    #[serde(default)]
    pub writes: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GrantEntry {
    pub path: String,
    #[serde(default)]
    pub read: bool,
    #[serde(default)]
    pub write: bool,
}

pub(crate) struct CustomEntry {
    pub name: EntryName,
    pub aliases: Vec<EntryName>,
    pub spec: CommandSpec,
}

pub(crate) struct RefusedEntry {
    pub name: String,
    pub reason: EntryNameError,
}

pub(crate) struct LoadedCustomFile {
    pub entries: Vec<CustomEntry>,
    pub denies: Vec<DenyRule>,
    pub trusted: Vec<TrustedEntry>,
    pub refused_handlers: Vec<String>,
    pub refused_names: Vec<RefusedEntry>,
}

pub(crate) fn parse_user_toml(source: &str) -> Result<UserTomlFile, String> {
    toml::from_str::<UserTomlFile>(source).map_err(|e| {
        let preview: String = source.chars().take(80).collect();
        format!("invalid TOML config: {e}\n  source begins: {preview}")
    })
}

pub(crate) fn validate_user_config(source: &str) -> Result<UserTomlFile, String> {
    let file = parse_user_toml(source)?;
    if !file.command.is_empty() {
        super::build::load_toml(source, "custom-user")?;
    }
    Ok(file)
}

pub(super) fn parse_commands(source: &str, category: &str) -> Result<Vec<TomlCommand>, String> {
    if category == "custom-user" {
        return Ok(parse_user_toml(source)?.command);
    }
    let file: TomlFile = toml::from_str(source).map_err(|e| {
        let preview: String = source.chars().take(80).collect();
        format!("invalid TOML command definition: {e}\n  source begins: {preview}")
    })?;
    Ok(file.command)
}

pub(crate) fn load_custom_entries(
    source: &str,
    category: &str,
    entry_source: EntrySource,
    project: Option<ProjectScope<'_>>,
) -> Result<LoadedCustomFile, String> {
    let (commands, trusted) = if category == "custom-user" {
        let file = parse_user_toml(source)?;
        (file.command, file.trusted)
    } else {
        (parse_commands(source, category)?, Vec::new())
    };
    let mut entries = Vec::new();
    let mut denies = Vec::new();
    let mut refused_handlers = Vec::new();
    let mut refused_names = Vec::new();
    for cmd in commands.into_iter().filter(|c| !c.candidate.unwrap_or(false)) {
        let deny_only = deny::is_deny_only(&cmd);
        denies.extend(deny::extract_deny_rules(&cmd));
        if asks_for_a_handler(&cmd) {
            refused_handlers.push(cmd.name);
            continue;
        }
        if deny_only {
            let _ = super::build::build_command(cmd, category)?;
            continue;
        }
        let validated = EntryName::new(&cmd.name, entry_source, project, &[]).and_then(|name| {
            let aliases = cmd
                .aliases
                .iter()
                .map(|a| EntryName::new(a, entry_source, project, &[]))
                .collect::<Result<Vec<_>, _>>()?;
            Ok((name, aliases))
        });
        match validated {
            Ok((name, aliases)) => entries.push(CustomEntry { name, aliases, spec: super::build::build_command(cmd, category)? }),
            Err(reason) => refused_names.push(RefusedEntry { name: cmd.name, reason }),
        }
    }
    Ok(LoadedCustomFile { entries, denies, trusted, refused_handlers, refused_names })
}

pub(crate) const HANDLER_REFUSAL: &str = "`handler` and `handler_policy` are only for built-in definitions";

fn asks_for_a_handler(cmd: &TomlCommand) -> bool {
    fn sub_asks(sub: &TomlSub) -> bool {
        sub.handler.is_some() || sub.sub.iter().any(sub_asks)
    }
    cmd.handler.is_some() || !cmd.handler_policy.is_empty() || cmd.sub.iter().any(sub_asks)
}

pub fn compact_toml_error(raw: &str) -> String {
    let body = raw.split("\n  source begins:").next().unwrap_or(raw);
    let lines: Vec<&str> = body.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let header = lines
        .iter()
        .copied()
        .find(|l| l.contains("at line "))
        .or_else(|| lines.first().copied())
        .unwrap_or("unknown error");
    let header = header
        .strip_prefix("invalid TOML config: ")
        .or_else(|| header.strip_prefix("invalid TOML command definition: "))
        .unwrap_or(header);
    let detail = lines
        .iter()
        .rev()
        .copied()
        .find(|l| !l.contains('|') && !l.contains("at line ") && !l.starts_with('^'));
    match detail {
        Some(msg) if msg != header => format!("{header}: {msg}"),
        _ => header.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn unknown_top_level_key_is_rejected_with_key_and_line(
            key in "[a-z][a-z0-9_]{2,10}",
            prefix_lines in 0usize..5,
        ) {
            prop_assume!(!matches!(
                key.as_str(),
                "command" | "trusted" | "level" | "unknown_folder" | "grant" | "workspace_roots" | "repository_roots"
            ));
            let mut src = if prefix_lines > 0 {
                format!("level = \"developer\"\n{}", "# comment\n".repeat(prefix_lines - 1))
            } else {
                String::new()
            };
            src.push_str(&format!("{key} = true\n"));
            let err = parse_user_toml(&src).expect_err("unknown top-level key must be refused");
            let expected_line = prefix_lines + 1;
            prop_assert!(err.contains(&key), "missing key `{key}` in:\n{err}");
            prop_assert!(err.contains(&format!("line {expected_line}")), "missing line {expected_line} in:\n{err}");
            let compact = compact_toml_error(&err);
            prop_assert!(compact.contains(&key), "compact missing key `{key}`: {compact}");
            prop_assert!(compact.contains(&format!("line {expected_line}")), "compact missing line {expected_line}: {compact}");
        }

        #[test]
        fn grant_fields_round_trip_in_user_schema(path in "/[a-z]{1,8}", read in any::<bool>(), write in any::<bool>()) {
            let src = format!("[[grant]]\npath = \"{path}\"\nread = {read}\nwrite = {write}\n");
            let parsed = parse_user_toml(&src).expect("valid grant");
            prop_assert_eq!(parsed.grant.len(), 1);
            prop_assert_eq!(&parsed.grant[0].path, &path);
            prop_assert_eq!(parsed.grant[0].read, read);
            prop_assert_eq!(parsed.grant[0].write, write);
        }

        #[test]
        fn unknown_section_key_is_rejected_with_key_and_line(
            section in prop::sample::select(&["unknown_folder", "trusted", "grant"][..]),
            key in "[a-z][a-z0-9_]{2,10}",
        ) {
            prop_assume!(!matches!(key.as_str(), "writes" | "path" | "sha256" | "read" | "write"));
            let src = match section {
                "unknown_folder" => format!("[unknown_folder]\n{key} = \"reads\"\n"),
                "trusted" => format!("[[trusted]]\npath = \"/a\"\nsha256 = \"b\"\n{key} = true\n"),
                _ => format!("[[grant]]\npath = \"/a\"\n{key} = true\n"),
            };
            let err = parse_user_toml(&src).expect_err("unknown section key must be refused");
            prop_assert!(err.contains(&key), "missing key `{key}` in:\n{err}");
            prop_assert!(err.contains("line "), "missing line in:\n{err}");
        }
    }
}
