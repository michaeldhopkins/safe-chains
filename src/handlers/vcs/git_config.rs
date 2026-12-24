//! Read-only validation and secret-key filtering for `git config`.
//!
//! Configuration files read by `git config` hold credentials in both values (`http.extraheader`,
//! `http.<url>.extraheader`, `credential.*`, `sendemail.smtppass`) and subsection key names
//! (`url.<token@host>.insteadOf`), so even `--name-only` over `--list` can print embedded URL
//! tokens. Only non-credential metadata keys (explicit allowlist for `--get`/`--get-all`/`get` and
//! anchored non-alternating section prefixes for `--get-regexp`) plus `.gitmodules` listings via
//! `-f .gitmodules --list` or `--blob *:.gitmodules --list` are approved.

use std::path::Path;

use crate::parse::Token;
use crate::policy::consumes_next_value;
use crate::verdict::{SafetyLevel, Verdict};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    List,
    Get,
    GetRegexp,
}

const STANDALONE_FLAGS: &[&str] = &[
    "--local", "--global", "--system", "--worktree", "--no-local", "--no-global", "--no-system", "--no-worktree", "--name-only",
    "--no-name-only", "--show-origin", "--no-show-origin", "--show-scope", "--no-show-scope", "--show-names", "--no-show-names", "-z",
    "--null", "--no-null", "--no-includes", "--bool", "--int", "--bool-or-int", "--bool-or-str", "--path", "--expiry-date",
    "--fixed-value", "--no-fixed-value", "--all", "--regexp", "--help",
];

const NON_PATH_VALUED_FLAGS: &[&str] = &["-t", "--type", "--default"];

const SAFE_EXACT_SECTIONS: &[&str] = &[
    "advice", "branch", "checkout", "clone", "color", "commit", "diff", "extensions", "feature", "fetch", "format", "gc", "grep", "log",
    "maintenance", "merge", "notes", "pack", "protocol", "pull", "push", "rebase", "rerere", "safe", "sequence", "status", "submodule",
    "tag",
];

const SAFE_REGEXP_PREFIXES: &[&str] = &[
    "advice\\.", "branch\\.", "checkout\\.", "clone\\.", "color\\.", "commit\\.", "diff\\.", "extensions\\.", "feature\\.", "fetch\\.",
    "format\\.", "gc\\.", "grep\\.", "init\\.", "log\\.", "maintenance\\.", "merge\\.", "notes\\.", "pack\\.", "protocol\\.", "pull\\.",
    "push\\.", "rebase\\.", "remote\\.", "rerere\\.", "safe\\.", "sequence\\.", "status\\.", "submodule\\.", "tag\\.", "user\\.",
];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Source {
    #[default]
    None,
    GitmodulesOnly,
    Other,
}

impl Source {
    fn record(&mut self, gitmodules: bool) {
        *self = match (*self, gitmodules) {
            (Self::None | Self::GitmodulesOnly, true) => Self::GitmodulesOnly,
            _ => Self::Other,
        };
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum MatchMode {
    #[default]
    Plain,
    Regexp,
}

#[derive(Default)]
struct ParsedConfig<'a> {
    action: Option<Action>,
    saw_help: bool,
    match_mode: MatchMode,
    saw_scope_flag: bool,
    source: Source,
    positionals: Vec<&'a str>,
}

fn is_gitmodules_file(path: &str) -> bool {
    Path::new(path).file_name().and_then(|n| n.to_str()) == Some(".gitmodules")
}

fn is_gitmodules_blob(spec: &str) -> bool {
    spec == ".gitmodules" || spec.rsplit_once(':').is_some_and(|(_, p)| p == ".gitmodules")
}

fn is_scope_flag(flag: &str) -> bool {
    matches!(flag, "--local" | "--global" | "--system" | "--worktree" | "--no-local" | "--no-global" | "--no-system" | "--no-worktree")
}

fn set_action(slot: &mut Option<Action>, next: Action) -> bool {
    match *slot {
        None => {
            *slot = Some(next);
            true
        }
        Some(prev) => prev == next,
    }
}

fn handle_short_cluster<'a>(word: &'a str, next: Option<&'a Token>, parsed: &mut ParsedConfig<'a>, advance: &mut usize) -> bool {
    let rest = &word[1..];
    if rest.is_empty() {
        return false;
    }
    for (at, ch) in rest.char_indices() {
        match ch {
            'l' => {
                if !set_action(&mut parsed.action, Action::List) {
                    return false;
                }
            }
            'z' => {}
            'h' => parsed.saw_help = true,
            'f' => {
                let tail = &rest[at + 1..];
                let val = if !tail.is_empty() {
                    tail
                } else if consumes_next_value(next) {
                    *advance = 2;
                    next.map_or("", Token::as_str)
                } else {
                    return false;
                };
                parsed.source.record(is_gitmodules_file(val));
                return true;
            }
            't' => {
                let tail = &rest[at + 1..];
                if tail.is_empty() {
                    if !consumes_next_value(next) {
                        return false;
                    }
                    *advance = 2;
                }
                return true;
            }
            _ => return false,
        }
    }
    true
}

fn handle_long_valued<'a>(word: &'a str, next: Option<&'a Token>, parsed: &mut ParsedConfig<'a>, advance: &mut usize) -> Option<bool> {
    let (flag, val) = match word.split_once('=') {
        Some((f, v)) => (f, Some(v)),
        None => (word, None),
    };
    if flag == "--file" {
        let resolved = match val {
            Some(v) => v,
            None if consumes_next_value(next) => {
                *advance = 2;
                next.map_or("", Token::as_str)
            }
            None => return Some(false),
        };
        parsed.source.record(is_gitmodules_file(resolved));
        return Some(true);
    }
    if flag == "--blob" {
        let resolved = match val {
            Some(v) => v,
            None if consumes_next_value(next) => {
                *advance = 2;
                next.map_or("", Token::as_str)
            }
            None => return Some(false),
        };
        parsed.source.record(is_gitmodules_blob(resolved));
        return Some(true);
    }
    if NON_PATH_VALUED_FLAGS.contains(&flag) {
        if val.is_none() {
            if !consumes_next_value(next) {
                return Some(false);
            }
            *advance = 2;
        }
        return Some(true);
    }
    None
}

fn parse_config_args<'a>(tokens: &'a [Token]) -> Option<ParsedConfig<'a>> {
    let mut parsed = ParsedConfig::default();
    let mut i = 1;
    let mut after_sep = false;
    while i < tokens.len() {
        let w = tokens[i].as_str();
        if !after_sep && w == "--" {
            after_sep = true;
            i += 1;
            continue;
        }
        if after_sep || !w.starts_with('-') || w == "-" {
            if !after_sep && parsed.action.is_none() && parsed.positionals.is_empty() && matches!(w, "list" | "get") {
                parsed.action = Some(if w == "list" { Action::List } else { Action::Get });
            } else {
                parsed.positionals.push(w);
            }
            i += 1;
            continue;
        }
        let next = tokens.get(i + 1);
        let mut advance = 1;
        if let Some(action) = match w {
            "--list" => Some(Action::List),
            "--get" | "--get-all" => Some(Action::Get),
            "--get-regexp" => Some(Action::GetRegexp),
            _ => None,
        } {
            if !set_action(&mut parsed.action, action) {
                return None;
            }
        } else if let Some(ok) = handle_long_valued(w, next, &mut parsed, &mut advance) {
            if !ok {
                return None;
            }
        } else if STANDALONE_FLAGS.contains(&w) {
            if w == "--help" {
                parsed.saw_help = true;
            } else if w == "--regexp" {
                parsed.match_mode = MatchMode::Regexp;
            } else if is_scope_flag(w) {
                parsed.saw_scope_flag = true;
            }
        } else if !w.starts_with("--") {
            if !handle_short_cluster(w, next, &mut parsed, &mut advance) {
                return None;
            }
        } else {
            return None;
        }
        i += advance;
    }
    Some(parsed)
}

/// Whether `key` belongs strictly to non-credential metadata sections.
pub(crate) fn is_safe_config_key(key: &str) -> bool {
    let Some((sec_raw, rest)) = key.split_once('.') else {
        return false;
    };
    let var_raw = rest.rsplit_once('.').map_or(rest, |(_, v)| v);
    if var_raw.is_empty() {
        return false;
    }
    let sec = sec_raw.to_ascii_lowercase();
    let var = var_raw.to_ascii_lowercase();
    match sec.as_str() {
        "user" => matches!(var.as_str(), "name" | "email" | "username" | "signingkey" | "useconfigonly"),
        "init" => matches!(var.as_str(), "defaultbranch" | "templatedir"),
        "core" => matches!(
            var.as_str(),
            "attributesfile"
                | "autocrlf"
                | "bare"
                | "bigfilethreshold"
                | "checkstat"
                | "commentchar"
                | "compression"
                | "editor"
                | "eol"
                | "excludesfile"
                | "filemode"
                | "fsmonitor"
                | "hookspath"
                | "ignorecase"
                | "logallrefupdates"
                | "longpaths"
                | "pager"
                | "precomposeunicode"
                | "protectntfs"
                | "quotepath"
                | "repositoryformatversion"
                | "safecrlf"
                | "sparsecheckout"
                | "sshcommand"
                | "symlinks"
                | "untrackedcache"
                | "worktree"
        ),
        "remote" => matches!(
            var.as_str(),
            "fetch"
                | "mirror"
                | "partialclonefilter"
                | "promisor"
                | "prune"
                | "prunetags"
                | "push"
                | "pushurl"
                | "skipdefaultupdate"
                | "tagopt"
                | "url"
        ),
        other => SAFE_EXACT_SECTIONS.contains(&other),
    }
}

fn has_top_level_alternation(rest: &str) -> bool {
    let mut depth: usize = 0;
    let mut escaped = false;
    let mut in_class = false;
    for ch in rest.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if in_class {
            if ch == ']' {
                in_class = false;
            }
            continue;
        }
        match ch {
            '[' => in_class = true,
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            '|' if depth == 0 => return true,
            _ => {}
        }
    }
    false
}

/// Whether `pattern` is anchored at start to an allowlisted section prefix and contains no top-level alternation.
pub(crate) fn is_safe_config_regexp(pattern: &str) -> bool {
    if pattern.contains(['\n', '\r']) {
        return false;
    }
    let Some(after_caret) = pattern.strip_prefix('^') else {
        return false;
    };
    let lower = after_caret.to_ascii_lowercase();
    let Some(prefix) = SAFE_REGEXP_PREFIXES.iter().find(|p| lower.starts_with(**p)) else {
        return false;
    };
    let rest = &after_caret[prefix.len()..];
    if rest.starts_with(['?', '*', '{']) {
        return false;
    }
    !has_top_level_alternation(rest)
}

/// Dispatcher for `[[command.sub]] name = "config"`. `tokens[0]` is `"config"`.
pub fn check_git_config(tokens: &[Token]) -> Verdict {
    let Some(parsed) = parse_config_args(tokens) else {
        return Verdict::Denied;
    };
    if parsed.saw_help {
        if parsed.action.is_none() && parsed.positionals.is_empty() && parsed.source == Source::None {
            return Verdict::Allowed(SafetyLevel::Inert);
        }
        return Verdict::Denied;
    }
    match parsed.action {
        None => Verdict::Denied,
        Some(Action::List) => {
            if parsed.positionals.is_empty() && parsed.source == Source::GitmodulesOnly && !parsed.saw_scope_flag {
                Verdict::Allowed(SafetyLevel::SafeRead)
            } else {
                Verdict::Denied
            }
        }
        Some(Action::Get) if parsed.match_mode == MatchMode::Plain => {
            if matches!(parsed.positionals.len(), 1 | 2) && is_safe_config_key(parsed.positionals[0]) {
                Verdict::Allowed(SafetyLevel::SafeRead)
            } else {
                Verdict::Denied
            }
        }
        Some(Action::Get | Action::GetRegexp) => {
            if matches!(parsed.positionals.len(), 1 | 2) && is_safe_config_regexp(parsed.positionals[0]) {
                Verdict::Allowed(SafetyLevel::SafeRead)
            } else {
                Verdict::Denied
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{is_safe_config_key, is_safe_config_regexp};
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn arbitrary_token_sections_and_unanchored_regexes_are_refused(
            section in prop::sample::select(vec!["url", "http", "https", "credential", "sendemail", "imap", "smtp", "alias"]),
            sub in "[a-zA-Z0-9.:/@_-]{0,16}",
            var in "[a-zA-Z]{1,12}",
        ) {
            let key = if sub.is_empty() { format!("{section}.{var}") } else { format!("{section}.{sub}.{var}") };
            prop_assert!(!is_safe_config_key(&key), "must refuse key {key}");
            prop_assert!(!is_safe_config_regexp(&key), "unanchored regexp must be refused: {key}");
            let alt = format!("^user\\.|{key}");
            prop_assert!(!is_safe_config_regexp(&alt), "top-level alternation must be refused: {alt}");
        }
    }
}
