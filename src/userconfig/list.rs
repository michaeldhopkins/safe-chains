//! `safe-chains config list`: every rule safe-chains reads from a file, under the file it came from.

use std::fmt::Write as _;
use std::path::Path;

use super::SHOWN_PATH;

/// The listing, ready to print. Reads the files afresh every call.
/// Lists every rule safe-chains reads, returning `(formatted_output, project_refusal_errors)`.
pub fn list_with_errors() -> (String, Vec<String>) {
    let home = listed_home();
    let mut out = String::new();
    let mut errors = Vec::new();
    if std::env::var_os("SAFE_CHAINS_NO_LOCAL").is_some() {
        out.push_str("SAFE_CHAINS_NO_LOCAL is set, so safe-chains is ignoring every file below and using only its built-in rules.\n\n");
    }
    let user = std::fs::read_to_string(Path::new(&home).join(".config/safe-chains.toml")).unwrap_or_default();
    out.push_str(SHOWN_PATH);
    out.push('\n');
    out.push_str(&user_rules(&user));

    append_project_configs(&mut out, &mut errors, &home);

    let claude = std::fs::read_to_string(Path::new(&home).join(".claude/settings.json")).unwrap_or_default();
    let borrowed = claude_rules(&claude);
    if !borrowed.is_empty() {
        out.push_str("\n~/.claude/settings.json (used only when Claude Code runs safe-chains)\n");
        out.push_str(&borrowed);
    }

    let _ = writeln!(out, "\nBuilt in: {} commands. `safe-chains --list-commands` lists them.", crate::docs::all_command_docs().len());
    let _ = writeln!(
        out,
        "To remove a rule from {SHOWN_PATH}: {}, or {}.",
        super::step(super::Step::RemoveCommand("NAME")),
        super::step(super::Step::RemoveGrant("PATH"))
    );
    (out, errors)
}

pub fn list() -> String {
    list_with_errors().0
}

fn append_project_configs(out: &mut String, errors: &mut Vec<String>, home: &str) {
    use crate::registry::custom::project_scan::InspectedStatus;
    for entry in crate::registry::inspect_project_config() {
        let shown = crate::sanitize_display(&tilde(&entry.file.to_string_lossy(), home));
        let dir_shown =
            crate::registry::custom::project_scan::shell_folder(&crate::sanitize_display(&tilde(&entry.dir.to_string_lossy(), home)));
        match entry.status {
            InspectedStatus::Pinned { summaries, .. } => {
                let _ = writeln!(out, "\n{shown} (pinned, so its rules apply here)");
                for line in &summaries {
                    let _ = writeln!(out, "{line}");
                }
            }
            InspectedStatus::Skipped(kind) => {
                let status = format_skipped_status(&kind, &dir_shown);
                let _ = writeln!(out, "\n{shown} ({status})");
                if let Some(err) = refusal_error(&kind) {
                    errors.push(format!("{shown}: {err}"));
                }
            }
        }
    }
}

fn format_skipped_status(kind: &crate::registry::custom::project_scan::ProjectNoticeKind, dir_shown: &str) -> String {
    use crate::registry::custom::project_scan::ProjectNoticeKind;
    match kind {
        ProjectNoticeKind::Unpinned => {
            format!("unpinned, so safe-chains ignores it. Run `safe-chains trust {dir_shown}` to get its [[trusted]] pin")
        }
        ProjectNoticeKind::Edited => {
            format!("edited since pinned, so safe-chains ignores it. Run `safe-chains trust {dir_shown}` to refresh its pin")
        }
        ProjectNoticeKind::LinkOutside => "refused: symlink points outside the pinned folder; ignored".to_string(),
        ProjectNoticeKind::TooLarge => "refused: file exceeds the 1 MiB size limit; ignored".to_string(),
        ProjectNoticeKind::Unreadable => "refused: unreadable or non-regular file; ignored".to_string(),
        ProjectNoticeKind::Rejected { reason } => format!("refused: {reason}; ignored"),
    }
}

fn refusal_error(kind: &crate::registry::custom::project_scan::ProjectNoticeKind) -> Option<String> {
    use crate::registry::custom::project_scan::ProjectNoticeKind;
    match kind {
        ProjectNoticeKind::LinkOutside => Some("symlink points outside the pinned folder".to_string()),
        ProjectNoticeKind::TooLarge => Some("file exceeds the 1 MiB size limit".to_string()),
        ProjectNoticeKind::Unreadable => Some("unreadable or non-regular file".to_string()),
        ProjectNoticeKind::Rejected { reason } => Some(reason.clone()),
        ProjectNoticeKind::Unpinned | ProjectNoticeKind::Edited => None,
    }
}

fn listed_home() -> String {
    #[cfg(test)]
    {
        crate::registry::custom::config_home().to_string_lossy().into_owned()
    }
    #[cfg(not(test))]
    crate::process_home::var().unwrap_or_default()
}

fn tilde(path: &str, home: &str) -> String {
    match path.strip_prefix(home) {
        Some(rest) if !home.is_empty() && rest.starts_with('/') => format!("~{rest}"),
        _ => path.to_string(),
    }
}

fn user_rules(source: &str) -> String {
    if source.trim().is_empty() {
        return "  (no file, so no rules)\n".to_string();
    }
    if let Err(why) = crate::registry::user_schema::validate_user_config(source) {
        let summary = crate::registry::user_schema::compact_toml_error(&why);
        return format!("  (does not load: {summary}, so safe-chains ignores every rule in it)\n");
    }
    let Ok(doc) = toml::from_str::<toml::Value>(source) else {
        return "  (does not load as TOML, so safe-chains ignores every rule in it)\n".to_string();
    };
    let mut out = String::new();
    if let Some(level) = doc.get("level").and_then(toml::Value::as_str) {
        let _ = writeln!(out, "  level {}", crate::sanitize_display(level));
    }
    out.push_str(&command_rules(source));
    for grant in tables(&doc, "grant") {
        let path = grant.get("path").and_then(toml::Value::as_str).unwrap_or("(no path)");
        let flag = |k: &str| grant.get(k).and_then(toml::Value::as_bool).unwrap_or(false);
        let faces = match (flag("read"), flag("write")) {
            (true, true) => "read and write",
            (true, false) => "read",
            (false, true) => "write",
            (false, false) => "nothing (neither read nor write is set)",
        };
        let _ = writeln!(out, "  grant {}: {faces}", crate::sanitize_display(path));
    }
    for trusted in tables(&doc, "trusted") {
        let path = trusted.get("path").and_then(toml::Value::as_str).unwrap_or("(no path)");
        let _ = writeln!(out, "  trusted {} (its .safe-chains.toml, at the pinned hash)", crate::sanitize_display(path));
    }
    if out.is_empty() {
        out.push_str("  (no rules)\n");
    }
    out
}

fn tables<'a>(doc: &'a toml::Value, key: &str) -> impl Iterator<Item = &'a toml::Value> {
    doc.get(key).and_then(toml::Value::as_array).into_iter().flatten()
}

fn command_rules(source: &str) -> String {
    let Ok(doc) = toml::from_str::<toml::Value>(source) else {
        return String::new();
    };
    let mut out = String::new();
    for command in tables(&doc, "command") {
        let raw_name = command.get("name").and_then(toml::Value::as_str).unwrap_or("");
        let name = crate::sanitize_display(if raw_name.is_empty() { "(no name)" } else { raw_name });
        let blocked_person = |word: &str| {
            crate::registry::custom::hard_limits::blocks_override(crate::registry::custom::hard_limits::EntrySource::Person, word)
        };
        let blocked = (!raw_name.is_empty() && blocked_person(raw_name))
            || command
                .get("aliases")
                .and_then(toml::Value::as_array)
                .is_some_and(|arr| arr.iter().filter_map(toml::Value::as_str).any(blocked_person));
        if blocked {
            let _ = writeln!(out, "  command {name}: ignored (protected command)");
            continue;
        }
        let replaces = (!raw_name.is_empty() && crate::registry::custom::is_builtin_command(raw_name))
            || command
                .get("aliases")
                .and_then(toml::Value::as_array)
                .is_some_and(|arr| arr.iter().filter_map(toml::Value::as_str).any(crate::registry::custom::is_builtin_command));
        let marker = if replaces { " (replaces built-in)" } else { "" };
        if command.get("deny").and_then(toml::Value::as_bool) == Some(true) {
            let _ = writeln!(out, "  command {name}{marker}: never approved (deny = true)");
            continue;
        }
        let level = command.get("level").and_then(toml::Value::as_str).unwrap_or("SafeRead");
        let subs: Vec<String> = tables(command, "sub")
            .filter_map(|s| {
                let sub_name = crate::sanitize_display(s.get("name").and_then(toml::Value::as_str)?);
                if s.get("deny").and_then(toml::Value::as_bool) == Some(true) {
                    Some(format!("{sub_name} (deny = true)"))
                } else {
                    Some(sub_name)
                }
            })
            .collect();
        match subs.as_slice() {
            [] => {
                let _ = writeln!(out, "  command {name}{marker}: {}", crate::sanitize_display(level));
            }
            subs => {
                let _ = writeln!(out, "  command {name}{marker}: subcommands {}", subs.join(", "));
            }
        }
    }
    out
}

fn claude_rules(settings: &str) -> String {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(settings) else {
        return String::new();
    };
    let mut out = String::new();
    let lists = [value.get("approved_commands"), value.get("permissions").and_then(|p| p.get("allow"))];
    for entry in lists
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_array)
        .flatten()
        .filter_map(serde_json::Value::as_str)
    {
        if entry.starts_with("Bash(") {
            let _ = writeln!(out, "  allow {}", crate::sanitize_display(entry));
        }
    }
    for path in crate::engine::resolve::regions::hypothetical::claude_read_grants(settings) {
        let _ = writeln!(out, "  grant {}: read (from a Read rule)", crate::sanitize_display(&path));
    }
    out
}
