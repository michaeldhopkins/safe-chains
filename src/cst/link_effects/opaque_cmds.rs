//! Classification of archive unpackers, VCS working-tree mutators, and shell invocations.

use super::classify::{LinkEffect, collect_operands, container_dests, has_dynamic_word, is_help_or_version, prefix_with_dir};
use crate::parse::Token;

const RSYNC_VALUED_LONG: &[&str] = &[
    "--address", "--bwlimit", "--checksum-choice", "--chmod", "--chown", "--compress-level", "--contimeout", "--copy-as", "--debug",
    "--exclude", "--exclude-from", "--files-from", "--filter", "--info", "--log-file", "--log-file-format", "--max-alloc", "--max-delete",
    "--max-size", "--min-size", "--modify-window", "--out-format", "--partial-dir", "--password-file", "--port", "--protocol",
    "--read-batch", "--remote-option", "--rsh", "--rsync-path", "--secret-file", "--skip-compress", "--sockopts", "--stop-after",
    "--stop-at", "--stop-fmt", "--suffix", "--temp-dir", "--timeout", "--write-batch",
];

const DITTO_VALUED_LONG: &[&str] =
    &["--arch", "--bom", "--keepBinariesList", "--keepBinariesPattern", "--lang", "--option", "--outBom", "--zlibCompressionLevel"];

const GIT_SAFE_SUBS: &[&str] = &[
    "status", "diff", "log", "show", "branch", "fetch", "add", "commit", "rev-parse", "ls-files", "ls-tree", "grep", "tag", "remote",
    "config", "describe", "merge-base", "reflog", "blame", "shortlog", "cat-file", "check-ignore", "count-objects", "diff-tree",
    "for-each-ref", "ls-remote", "merge-tree", "name-rev", "notes", "symbolic-ref", "verify-commit", "verify-tag", "help", "version",
    "cliff", "push",
];

const GIT_TREE_SUBS: &[&str] = &[
    "checkout", "switch", "pull", "merge", "rebase", "reset", "stash", "apply", "restore", "cherry-pick", "revert", "am", "submodule",
    "bisect",
];

const JJ_SAFE_SUBS: &[&str] = &[
    "status", "st", "log", "diff", "show", "root", "version", "help", "cat", "describe", "commit", "evolog", "interdiff", "bookmark",
    "config", "tag", "sign", "unsign",
];

const JJ_TREE_SUBS: &[&str] = &[
    "edit", "new", "restore", "rebase", "undo", "abandon", "backout", "revert", "squash", "split", "absorb", "resolve", "duplicate",
    "parallelize", "simplify-parents", "checkout", "op",
];

pub(super) fn classify_rsync(args: &[String]) -> LinkEffect {
    if is_help_or_version(args) {
        return LinkEffect::None;
    }
    let operands = collect_operands(args, b"MTef", RSYNC_VALUED_LONG);
    let [sources @ .., dest] = operands.as_slice() else {
        return LinkEffect::UnpinnedNamed;
    };
    if sources.is_empty() {
        return LinkEffect::UnpinnedNamed;
    }
    if sources.len() >= 2 || *dest == "." || dest.ends_with('/') {
        container_dests(dest, sources, false)
    } else {
        LinkEffect::Named(vec![(*dest).to_string()])
    }
}

pub(super) fn classify_ditto(args: &[String]) -> LinkEffect {
    if is_help_or_version(args) {
        return LinkEffect::None;
    }
    let (mut create, mut extract) = (false, false);
    for w in args.iter().take_while(|w| w.as_str() != "--") {
        if let Some(cluster) = w.strip_prefix('-').filter(|c| !c.is_empty() && !c.starts_with('-')) {
            create |= cluster.contains('c');
            extract |= cluster.contains('x');
        }
    }
    if extract {
        return LinkEffect::OpaqueAnywhere;
    }
    if create {
        return LinkEffect::None;
    }
    let operands = collect_operands(args, b"", DITTO_VALUED_LONG);
    match operands.last().filter(|_| operands.len() >= 2) {
        Some(&dest) => LinkEffect::Named(vec![dest.to_string()]),
        None => LinkEffect::UnpinnedNamed,
    }
}

pub(super) fn classify_tar(args: &[String]) -> LinkEffect {
    if is_help_or_version(args) {
        return LinkEffect::None;
    }
    let (mut mode_x, mut mode_safe, mut saw_mode_flag) = (false, false, false);
    let mut first_positional: Option<&str> = None;
    let mut i = 0;
    while let Some(w) = args.get(i) {
        if w == "--" {
            break;
        }
        if has_dynamic_word(w) && (w.starts_with('-') || first_positional.is_none()) {
            return LinkEffect::OpaqueAnywhere;
        }
        if let Some(long) = w.strip_prefix("--") {
            let name = long.split('=').next().unwrap_or(long);
            if matches!(name, "extract" | "get") {
                (mode_x, saw_mode_flag) = (true, true);
            } else if matches!(name, "create" | "list") {
                (mode_safe, saw_mode_flag) = (true, true);
            }
            i += if !long.contains('=') && matches!(name, "file" | "directory" | "exclude" | "files-from") { 2 } else { 1 };
            continue;
        }
        if let Some(cluster) = w.strip_prefix('-').filter(|c| !c.is_empty()) {
            let mut consume_next = false;
            for (at, b) in cluster.bytes().enumerate() {
                if b == b'x' {
                    (mode_x, saw_mode_flag) = (true, true);
                } else if matches!(b, b'c' | b't') {
                    (mode_safe, saw_mode_flag) = (true, true);
                }
                if matches!(b, b'f' | b'C' | b'T' | b'X' | b'b' | b's') {
                    consume_next = at + 1 == cluster.len();
                    break;
                }
            }
            i += if consume_next { 2 } else { 1 };
            continue;
        }
        first_positional.get_or_insert(w.as_str());
        i += 1;
    }
    if mode_x {
        return LinkEffect::OpaqueAnywhere;
    }
    if !saw_mode_flag && let Some(bundle) = first_positional {
        return if bundle.contains('x') {
            LinkEffect::OpaqueAnywhere
        } else if bundle.contains('c') || bundle.contains('t') {
            LinkEffect::None
        } else {
            LinkEffect::OpaqueAnywhere
        };
    }
    if mode_safe { LinkEffect::None } else { LinkEffect::OpaqueAnywhere }
}

pub(super) fn classify_unzip(args: &[String]) -> LinkEffect {
    let read_only = args.iter().take_while(|w| w.as_str() != "--").any(|w| {
        matches!(w.as_str(), "--help" | "--version" | "-h")
            || w.strip_prefix('-')
                .filter(|c| !c.is_empty() && !c.starts_with('-'))
                .is_some_and(|c| c.bytes().any(|b| matches!(b, b'l' | b't' | b'p' | b'c' | b'Z')))
    });
    if read_only { LinkEffect::None } else { LinkEffect::OpaqueAnywhere }
}

pub(super) fn classify_cpio(base: &str, args: &[String]) -> LinkEffect {
    if is_help_or_version(args) {
        return LinkEffect::None;
    }
    let tokens: Vec<Token> = std::iter::once(base)
        .chain(args.iter().map(String::as_str))
        .map(|s| Token::from_raw(s.to_string()))
        .collect();
    if crate::handlers::coreutils::archive_extract::extracts(&tokens) {
        return LinkEffect::OpaqueAnywhere;
    }
    let (mut pass_through, mut safe_mode) = (false, false);
    for w in args.iter().take_while(|w| w.as_str() != "--") {
        if w == "--pass-through" {
            pass_through = true;
        } else if matches!(w.as_str(), "--list" | "--create") {
            safe_mode = true;
        } else if let Some(cluster) = w.strip_prefix('-').filter(|c| !c.is_empty() && !c.starts_with('-')) {
            pass_through |= cluster.contains('p');
            safe_mode |= cluster.contains('t') || cluster.contains('o');
        }
    }
    if pass_through {
        let operands = collect_operands(args, b"CDEFHIMORWf", &["--file", "--format", "--owner", "--passphrase"]);
        return operands.last().map_or(LinkEffect::UnpinnedNamed, |&dest| LinkEffect::Named(vec![dest.to_string()]));
    }
    if safe_mode { LinkEffect::None } else { LinkEffect::OpaqueAnywhere }
}

pub(super) fn classify_other_archive(base: &str, args: &[String]) -> LinkEffect {
    if is_help_or_version(args) {
        return LinkEffect::None;
    }
    let tokens: Vec<Token> = std::iter::once(base)
        .chain(args.iter().map(String::as_str))
        .map(|s| Token::from_raw(s.to_string()))
        .collect();
    if crate::handlers::coreutils::archive_extract::extracts(&tokens) {
        return LinkEffect::OpaqueAnywhere;
    }
    if base == "pax" {
        let (mut has_r, mut has_w) = (false, false);
        for w in args.iter().take_while(|w| w.as_str() != "--") {
            if let Some(cluster) = w.strip_prefix('-').filter(|c| !c.is_empty() && !c.starts_with('-')) {
                has_r |= cluster.contains('r');
                has_w |= cluster.contains('w');
            }
        }
        if has_r && has_w {
            let operands = collect_operands(args, b"BEGTUbfopsx", &[]);
            return operands.last().map_or(LinkEffect::UnpinnedNamed, |&dest| LinkEffect::Named(vec![dest.to_string()]));
        }
    }
    LinkEffect::None
}

pub(super) fn classify_git(args: &[String]) -> LinkEffect {
    let mut chdir: Option<String> = None;
    let mut i = 0;
    while let Some(w) = args.get(i) {
        if matches!(w.as_str(), "--version" | "--help" | "-v" | "-h") && i + 1 == args.len() {
            return LinkEffect::None;
        }
        if w == "-C" {
            chdir = args.get(i + 1).cloned();
            i += 2;
        } else if let Some(rest) = w.strip_prefix("-C").filter(|r| !r.is_empty()) {
            chdir = Some(rest.to_string());
            i += 1;
        } else if matches!(
            w.as_str(),
            "-c" | "--git-dir" | "--work-tree" | "--namespace" | "--config-env" | "--super-prefix" | "--exec-path"
        ) {
            i += 2;
        } else if w.starts_with('-') {
            i += 1;
        } else {
            break;
        }
    }
    let Some(sub) = args.get(i).map(String::as_str) else {
        return LinkEffect::None;
    };
    let rest = &args[i + 1..];
    if sub == "mv" {
        return prefix_with_dir(super::classify::classify_transfer(rest, b"", &[], false, false), chdir.as_deref());
    }
    if GIT_SAFE_SUBS.contains(&sub) {
        return LinkEffect::None;
    }
    if sub == "stash" && rest.first().is_some_and(|s| matches!(s.as_str(), "list" | "show" | "--help" | "-h")) {
        return LinkEffect::None;
    }
    if sub == "worktree" {
        return if rest.first().is_some_and(|s| matches!(s.as_str(), "list" | "--help" | "-h")) {
            LinkEffect::None
        } else {
            LinkEffect::OpaqueAnywhere
        };
    }
    if sub == "clone" {
        return LinkEffect::OpaqueAnywhere;
    }
    if GIT_TREE_SUBS.contains(&sub) { LinkEffect::OpaqueIn(chdir) } else { LinkEffect::OpaqueAnywhere }
}

pub(super) fn classify_jj(args: &[String]) -> LinkEffect {
    let mut repo: Option<String> = None;
    let mut i = 0;
    while let Some(w) = args.get(i) {
        if matches!(w.as_str(), "--version" | "--help" | "-V" | "-h") && i + 1 == args.len() {
            return LinkEffect::None;
        }
        if matches!(w.as_str(), "-R" | "--repository") {
            repo = args.get(i + 1).cloned();
            i += 2;
        } else if let Some(rest) = w.strip_prefix("--repository=").or_else(|| w.strip_prefix("-R").filter(|r| !r.is_empty())) {
            repo = Some(rest.to_string());
            i += 1;
        } else if matches!(
            w.as_str(),
            "--at-operation" | "--at-op" | "--config" | "--config-file" | "--config-toml" | "--color" | "--when" | "--tool" | "--limit"
        ) {
            i += 2;
        } else if w.starts_with('-') {
            i += 1;
        } else {
            break;
        }
    }
    let Some(sub) = args.get(i).map(String::as_str) else {
        return LinkEffect::None;
    };
    let rest = &args[i + 1..];
    if JJ_SAFE_SUBS.contains(&sub) {
        return LinkEffect::None;
    }
    if sub == "file"
        && rest
            .first()
            .is_some_and(|s| matches!(s.as_str(), "list" | "show" | "annotate" | "chmod" | "--help" | "-h"))
    {
        return LinkEffect::None;
    }
    if sub == "op" && rest.first().is_some_and(|s| matches!(s.as_str(), "log" | "show" | "--help" | "-h")) {
        return LinkEffect::None;
    }
    if sub == "git" {
        return match rest.first().map(String::as_str) {
            Some("fetch" | "import" | "export" | "remote" | "push" | "--help" | "-h") => LinkEffect::None,
            _ => LinkEffect::OpaqueAnywhere,
        };
    }
    if sub == "workspace" {
        return match rest.first().map(String::as_str) {
            Some("list" | "root" | "--help" | "-h") => LinkEffect::None,
            _ => LinkEffect::OpaqueAnywhere,
        };
    }
    if JJ_TREE_SUBS.contains(&sub) { LinkEffect::OpaqueIn(repo) } else { LinkEffect::OpaqueAnywhere }
}

pub(super) fn classify_shell(args: &[String]) -> LinkEffect {
    if is_help_or_version(args) {
        return LinkEffect::None;
    }
    let mut i = 0;
    while let Some(w) = args.get(i) {
        if w == "--" || w == "-" {
            break;
        }
        if w.starts_with("--") {
            i += 1;
            continue;
        }
        if w.len() > 1 && (w.starts_with('-') || w.starts_with('+')) {
            if w.starts_with('-') && (w[1..].contains('c') || w[1..].contains('n')) {
                return LinkEffect::None;
            }
            i += if w[1..].ends_with('o') { 2 } else { 1 };
            continue;
        }
        break;
    }
    LinkEffect::OpaqueAnywhere
}
