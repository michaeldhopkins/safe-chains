//! What `safe-chains config` refuses to write, whoever asks.
//!
//! A grant or an entry may widen what safe-chains approves. It may not undo a built-in rule: the
//! credential shield, the freeze on safe-chains' own config and the system's login files, a built-in
//! command's grammar, or the refusal to approve an agent that can rewrite its own approvals. Those
//! are the rules a hand edit has broken before, so the commands that edit the file hold them.

use super::EditError;
use crate::engine::facet::LocalLocus;
use crate::engine::resolve::regions::hypothetical::ungranted_role;
use crate::engine::resolve::regions::{AnyCase, Frozen, Spelled};

/// Why a path cannot be granted from a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protected {
    Credential,
    TrustFile,
    SystemFile,
    Device,
    RunsLater,
}

impl Protected {
    pub(super) fn explain(self) -> &'static str {
        match self {
            Protected::Credential => {
                "holds credentials, and safe-chains will not grant a credential store from a command. If \
                 you want commands there approved, write that grant into ~/.config/safe-chains.toml \
                 yourself"
            }
            Protected::TrustFile => {
                "holds a file safe-chains or your agent reads its approvals from. A grant there would let \
                 an agent approve itself, so no grant can cover it"
            }
            Protected::SystemFile => "decides who may log in and what they may do, so no grant can cover it",
            Protected::Device => "is a raw device, not a folder, so safe-chains will not grant it from a command",
            Protected::RunsLater => {
                "is, or holds, settings or programs that run later without anyone asking: a coding agent's \
                 settings, a shell or login startup file, or a folder on PATH. A grant there would let an agent \
                 change what runs next, so safe-chains will not make it from a command"
            }
        }
    }
}

/// Commands that run an AI coding agent. Each can rewrite its own permission settings, so an entry
/// approving one would let an agent approve whatever it likes next. Best effort: a new agent is not
/// on it until someone adds it, which is why each harness `src/targets` supports must be (tested).
pub(crate) const AGENT_COMMANDS: &[&str] = &[
    "agy", "aider", "amazon-q", "amp", "antigravity", "claude", "cline", "codex", "continue", "copilot", "crush", "cursor", "cursor-agent",
    "devin", "droid", "gemini", "goose", "gptme", "grok", "kiro", "kiro-cli", "openhands", "opencode", "plandex", "q", "qwen", "roo",
];

pub(crate) const ELEVATION_COMMANDS: &[&str] = &[
    "authopen", "doas", "doasedit", "dzdo", "gksu", "gksudo", "gsudo", "kdesu", "kdesudo", "ksu", "machinectl", "newgrp", "opendoas",
    "osascript", "pbrun", "pfexec", "pkexec", "please", "pleaseedit", "pmrun", "run0", "runuser", "sesu", "sg", "su", "sudo", "sudo-rs",
    "sudoedit", "suexec", "vigr", "vipw", "visudo",
];

pub(super) fn basename_lower(name: &str) -> String {
    name.rsplit('/').next().unwrap_or(name).to_ascii_lowercase()
}

pub(crate) fn check_entry_name(name: &str) -> Result<(), EditError> {
    use crate::registry::custom::hard_limits::{RestrictedKind, restricted_command};
    match restricted_command(name) {
        Some(RestrictedKind::Agent) => Err(EditError::RunsAnAgent(name.to_string())),
        Some(RestrictedKind::Elevation) => Err(EditError::ElevatesPrivileges(name.to_string())),
        Some(RestrictedKind::ShellOrInterpreter) => Err(EditError::RunsCode(name.to_string())),
        Some(RestrictedKind::SafeChains) => Err(EditError::BuiltIn(vec![name.to_string()])),
        None => Ok(()),
    }
}

/// The path as it will be written: absolute, `~/` for anything under the home directory, with no
/// `.`, `..` or trailing `/`. A relative path is taken from the current directory.
pub(super) fn normalize_path(raw: &str) -> Result<String, EditError> {
    let raw = raw.trim();
    let home = crate::process_home::var().map_err(|_| EditError::NoHome)?;
    let home = home.trim_end_matches('/');
    let absolute = if raw == "~" {
        home.to_string()
    } else if let Some(rest) = raw.strip_prefix("~/") {
        format!("{home}/{rest}")
    } else if raw.starts_with('/') {
        raw.to_string()
    } else if raw.is_empty() || raw.starts_with('~') || raw.starts_with('$') {
        return Err(EditError::NotAbsolute(raw.to_string()));
    } else {
        let cwd = std::env::current_dir().map_err(|e| EditError::Unreadable(e.to_string()))?;
        format!("{}/{raw}", cwd.to_string_lossy())
    };
    if crate::pathctx::names_data_volume_dotdot(&absolute) {
        return Err(EditError::NotAbsolute(raw.to_string()));
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in absolute.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    let joined = format!("/{}", parts.join("/"));
    Ok(match Spelled::of(&joined).after(&Spelled::of(home)) {
        Some(rest) => format!("~{rest}"),
        None => joined,
    })
}

/// Whether a grant on `path` is the root, the home, or a folder holding the home, with either of
/// them spelled any way the disk opens it.
pub(super) fn holds_the_home(path: &str, home: &str) -> bool {
    let path = path.trim_end_matches('/');
    path.is_empty() || path == "~" || AnyCase::of(home).after(&AnyCase::of(path)).is_some()
}

/// Refuse a grant that a built-in rule forbids, or that is too wide to mean anything.
pub(super) fn check_grant_path(path: &str) -> Result<(), EditError> {
    if crate::pathctx::names_data_volume_dotdot(path) {
        return Err(EditError::NotAbsolute(path.to_string()));
    }
    if path.contains(['*', '?', '[']) {
        return Err(EditError::Glob(path.to_string()));
    }
    if holds_the_home(path, &crate::process_home::var().unwrap_or_default()) {
        return Err(EditError::TooBroad(path.to_string()));
    }
    let role = ungranted_role(path);
    let protected = if role.reads_secret {
        Some(Protected::Credential)
    } else if role.frozen != Frozen::Nothing {
        Some(Protected::TrustFile)
    } else if role.write_locus >= LocalLocus::Device {
        Some(Protected::Device)
    } else if role.write_locus >= LocalLocus::SystemIntegrity {
        Some(Protected::SystemFile)
    } else if runs_later(path) {
        Some(Protected::RunsLater)
    } else {
        None
    };
    match protected {
        Some(why) => Err(EditError::Protected(path.to_string(), why)),
        None => Ok(()),
    }
}

/// Where coding agents keep their settings, relative to the home folder. An agent that can write
/// its own settings approves itself.
const AGENT_SETTINGS: &[&str] = &[
    ".claude", ".claude.json", ".codex", ".gemini", ".cursor", ".qwen", ".factory", ".copilot", ".grok", ".aider.conf.yml", ".continue",
    ".config/opencode", ".config/goose", ".kiro", ".aws/amazonq",
];

/// Whether `path` (canonical, `~/` for home) is a coding agent's settings or lies inside them.
pub(crate) fn in_agent_settings(path: &str) -> bool {
    let home = crate::process_home::var().unwrap_or_default();
    let home = home.trim_end_matches('/').to_ascii_lowercase();
    let path = path.to_ascii_lowercase();
    let under_home = path
        .strip_prefix('~')
        .or_else(|| path.strip_prefix(home.as_str()))
        .and_then(|rest| rest.strip_prefix('/'));
    under_home.is_some_and(|rest| {
        AGENT_SETTINGS
            .iter()
            .any(|dir| rest.strip_prefix(dir).is_some_and(|below| below.is_empty() || below.starts_with('/')))
    })
}

/// Places whose contents run later without anyone being asked: agents' settings, shell and login startup, git's config (it
/// can name programs git runs), launchd and autostart, and folders on PATH (a bare command name
/// is trusted wherever PATH finds it). Home entries are relative to the home folder.
const HOME_RUNS_LATER: &[&str] = &[
    ".zshrc", ".zshenv", ".zprofile", ".zlogin", ".bashrc", ".bash_profile", ".bash_login", ".profile", ".config/fish", ".gitconfig",
    ".config/git", ".npmrc", ".cargo", ".local/bin", "bin", ".config/systemd", ".config/autostart", "Library/LaunchAgents",
];
const SYSTEM_RUNS_LATER: &[&str] = &[
    "/Library/LaunchAgents", "/Library/LaunchDaemons", "/usr/local/bin", "/usr/local/sbin", "/opt/homebrew", "/usr/bin", "/bin",
    "/usr/sbin", "/sbin", "/etc/profile", "/etc/zshrc", "/etc/zprofile", "/etc/bashrc", "/etc/paths", "/etc/paths.d", "/etc/cron.d",
    "/etc/crontab", "/etc/systemd", "/etc/xdg/autostart", "/etc/launchd.conf",
];

/// Whether a grant on `path` (normalized, `~/` for home) would reach a place that runs later: it is
/// one, sits inside one, or is a folder above one that a grant would sweep in (a grant does not
/// reach through a dot directory, so `~/` does not sweep in `~/.zshrc`).
pub(crate) fn runs_later(path: &str) -> bool {
    let home = Spelled::of(&crate::process_home::var().unwrap_or_default()).as_str().to_string();
    let absolute = |p: &str| match p.strip_prefix('~') {
        Some(rest) => format!("{}{rest}", home.trim_end_matches('/')),
        None => p.to_string(),
    };
    let granted = AnyCase::of(&absolute(path));
    let on_path = std::env::var("PATH").unwrap_or_default();
    let places = AGENT_SETTINGS
        .iter()
        .chain(HOME_RUNS_LATER)
        .map(|p| format!("{}/{p}", home.trim_end_matches('/')))
        .chain(SYSTEM_RUNS_LATER.iter().map(|p| (*p).to_string()))
        .chain(on_path.split(':').filter(|p| p.starts_with('/')).map(String::from));
    places
        .map(|p| p.trim_end_matches('/').to_string())
        .filter(|p| !p.is_empty())
        .map(|p| AnyCase::of(&p))
        .any(|place| {
            let inside = granted.after(&place).is_some();
            let above = place
                .after(&granted)
                .and_then(|rest| rest.strip_prefix('/'))
                .is_some_and(|below| !below.split('/').any(|c| c.starts_with('.')));
            inside || above
        })
}

/// Refuse an entry whose name or shape would approve more than the command written.
///
/// Found in review: `config add 'Bash -c x'` slipped past the built-in check (names are matched
/// case-sensitively, and macOS finds `bash` as `Bash`); `config add '/tmp/evil build'` recorded
/// `evil`, approving every program of that name wherever it sits; and in `mytool -o out.txt run`
/// the flag hid the subcommand, so the entry approved `mytool` with any words at all.
pub(super) fn check_spelling(command: &str, entry: &crate::suggest::GeneratedEntry) -> Result<(), EditError> {
    let lower = entry.name.to_ascii_lowercase();
    let lowered = command.replacen(&entry.name, &lower, 1);
    let unknown_in_lower_case = match crate::suggest::analyze(&lowered) {
        crate::suggest::Outcome::Generated { entries, .. } => entries.iter().any(|e| e.name == lower),
        _ => false,
    };
    if lower != entry.name && !unknown_in_lower_case || crate::suggest::is_known(&lower) {
        return Err(EditError::BuiltIn(vec![entry.name.clone()]));
    }
    check_entry_name(&lower)?;
    let plain = entry.name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && entry.name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'));
    if !plain {
        // A path is drafted under its own spelling. The reader is told why that is no entry name,
        // and not to reach for the plain name without thinking what it approves.
        if entry.name.contains('/') {
            return Err(EditError::PathSpelled(entry.name.clone()));
        }
        return Err(EditError::OddName(entry.name.clone()));
    }
    let suffix = format!("/{}", entry.name);
    for words in crate::suggest::simple_command_words(command) {
        let Some((head, rest)) = words.split_first() else { continue };
        if head != &entry.name && !head.ends_with(&suffix) {
            continue;
        }
        if head.contains('/') {
            return Err(EditError::PathSpelled(head.clone()));
        }
        if entry.subs.is_empty()
            && let Some(sub) = hidden_sub_in_args(rest)
        {
            return Err(EditError::SubAfterFlags(entry.name.clone(), sub));
        }
    }
    Ok(())
}

pub(super) fn hidden_sub(command: &str, name: &str) -> Option<String> {
    let suffix = format!("/{name}");
    for words in crate::suggest::simple_command_words(command) {
        let Some((head, rest)) = words.split_first() else { continue };
        if head != name && !head.ends_with(&suffix) {
            continue;
        }
        if let Some(sub) = hidden_sub_in_args(rest) {
            return Some(sub);
        }
    }
    None
}

fn hidden_sub_in_args(rest: &[String]) -> Option<String> {
    if !rest.first().is_some_and(|w| w.starts_with('-')) {
        return None;
    }
    rest.iter().find(|w| crate::suggest::is_sub_word(w)).cloned()
}
