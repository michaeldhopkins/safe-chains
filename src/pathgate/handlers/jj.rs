//! `jj -R`/`--repository` names the repository a subcommand acts on. Every jj command snapshots
//! the working copy first, which writes into that repository's store, so the value is a write
//! target. `--ignore-working-copy` skips the snapshot, and a subcommand that only observes then
//! writes nothing, so for those the value is only read. Without -R jj acts on the repository the
//! working directory sits in, which after `cd DIR` is DIR, so the working directory is judged with
//! the same role, even when -R is given, which fails closed. The one exception is a session whose
//! root is itself a trust root directory: the session works there. A repository write
//! reaches every file beneath it, a trust file among them (`jj restore` rewrites one), so no grant
//! opens a write to a repository at a trust root such as `~/.claude`, or below one, where jj finds
//! the same repository by walking up.

use crate::parse::Token;
use crate::pathgate::flag_match::RegistryLookup;
use crate::pathgate::{Role, RoleSpec, Shape, walk_for};
use std::collections::HashMap;

const STANDALONE_GLOBALS: &[&str] = &["--debug", "--ignore-immutable", "--ignore-working-copy", "--no-pager", "--quiet", "--verbose"];

const VALUED_GLOBALS: &[&str] = &["--at-op", "--at-operation", "--color", "--config", "--repository", "-R"];

const OBSERVING_SUBS: &[&[&str]] = &[
    &["cat"],
    &["diff"],
    &["help"],
    &["log"],
    &["root"],
    &["show"],
    &["st"],
    &["status"],
    &["version"],
    &["bookmark", "list"],
    &["config", "get"],
    &["config", "list"],
    &["file", "list"],
    &["file", "show"],
    &["git", "remote", "list"],
    &["op", "log"],
    &["op", "show"],
    &["tag", "list"],
    &["workspace", "list"],
    &["workspace", "root"],
];

pub(super) fn jj_repository(tokens: &[Token]) -> bool {
    let role = if reads_without_snapshot(tokens) { Role::Read } else { Role::Write };
    let flags: HashMap<String, Role> = [("-R", role), ("--repository", role), ("--destination", Role::Ignore)]
        .into_iter()
        .map(|(f, r)| (f.to_string(), r))
        .collect();
    let spec = RoleSpec {
        positional: Role::Ignore,
        shape: Shape::Plain,
        flags,
        handler: None,
        write_when: Vec::new(),
        when: Vec::new(),
        download: None,
    };
    let moved = moved_from_root();
    let lookup = RegistryLookup::for_tokens("jj", tokens);
    walk_for(&spec, tokens, &lookup)
        || tokens.iter().skip(1).map(Token::as_str).take_while(|t| *t != "--").any(|t| t.starts_with("-R="))
        || (judges_here(moved) && crate::pathgate::judge(role, ".") == crate::verdict::Verdict::Denied)
        || (role == Role::Write && writes_a_trust_root(tokens, moved))
}

fn judges_here(moved: bool) -> bool {
    moved || !crate::pathctx::folder::in_sessions_trust_root()
}

pub(super) fn jj_destination(tokens: &[Token]) -> bool {
    let creates = match tokens.first().map(Token::as_str) {
        Some("git") => "init",
        Some("workspace") => "add",
        _ => return true,
    };
    let Some(scope) = crate::pathgate::GATES.roles.get(&format!("jj {}", tokens[0].as_str())) else {
        return true;
    };
    let spec = RoleSpec {
        positional: Role::Write,
        shape: Shape::Plain,
        flags: scope.flags.clone(),
        handler: None,
        write_when: Vec::new(),
        when: Vec::new(),
        download: None,
    };
    let lookup = RegistryLookup::command("jj");
    tokens
        .iter()
        .enumerate()
        .skip(1)
        .any(|(i, t)| t.as_str() == creates && walk_for(&spec, &tokens[i..], &lookup))
}

fn moved_from_root() -> bool {
    let cwd = crate::pathctx::cwd();
    let Some(cwd) = cwd else { return false };
    match crate::pathctx::root() {
        crate::pathctx::Root::Known(root) => !root.starts_with('/') || !crate::engine::resolve::regions::same_path(&cwd, &root),
        crate::pathctx::Root::Unknown => true,
    }
}

fn writes_a_trust_root(tokens: &[Token], moved: bool) -> bool {
    repositories(tokens, moved).iter().any(|path| at_or_below_a_trust_root(trim_slashes(path)))
}

fn at_or_below_a_trust_root(path: &str) -> bool {
    use crate::engine::resolve::{FrozenWrite, frozen_write_kind};
    if frozen_write_kind(path).is_some() {
        return true;
    }
    let cwd = crate::pathctx::cwd();
    let Some(absolute) = crate::pathctx::join_cwd(cwd.as_deref(), path).filter(|p| p.starts_with('/')) else {
        return false;
    };
    if absolute == crate::pathctx::UNRESOLVED_CWD {
        return true;
    }
    let mut current = absolute.as_str();
    while let Some((parent, _)) = current.rsplit_once('/') {
        let parent = if parent.is_empty() { "/" } else { parent };
        if frozen_write_kind(parent) == Some(FrozenWrite::TrustRootDir) {
            return true;
        }
        if parent == "/" {
            return false;
        }
        current = parent;
    }
    false
}

fn trim_slashes(path: &str) -> &str {
    match path.trim_end_matches('/') {
        "" if path.starts_with('/') => "/",
        trimmed => trimmed,
    }
}

fn repositories(tokens: &[Token], moved: bool) -> Vec<String> {
    let words: Vec<&str> = tokens.iter().skip(1).map(Token::as_str).take_while(|t| *t != "--").collect();
    let mut found = if moved { vec![".".to_string()] } else { Vec::new() };
    let mut i = 0;
    while i < words.len() {
        let word = words[i];
        i += 1;
        if word == "-R" || word == "--repository" {
            found.extend(words.get(i).map(|v| (*v).to_string()));
            i += 1;
        } else if let Some(value) = word.strip_prefix("--repository=") {
            found.push(value.to_string());
        } else if let Some(value) = word.strip_prefix("-R").filter(|v| !v.is_empty()) {
            found.push(value.strip_prefix('=').unwrap_or(value).to_string());
        } else if VALUED_GLOBALS.contains(&word) {
            i += 1;
        }
    }
    found
}

pub(crate) fn repository_value(words: &[String]) -> Option<String> {
    let mut words = words.iter().skip(1).take_while(|w| *w != "--");
    while let Some(word) = words.next() {
        if word == "-R" || word == "--repository" {
            return words.next().cloned();
        }
        if let Some(value) = word.strip_prefix("--repository=").or_else(|| word.strip_prefix("-R")) {
            return Some(value.to_string());
        }
    }
    None
}

fn reads_without_snapshot(tokens: &[Token]) -> bool {
    let words: Vec<&str> = tokens.iter().skip(1).map(Token::as_str).take_while(|t| *t != "--").collect();
    words.contains(&"--ignore-working-copy") && names_an_observing_sub(&words)
}

fn names_an_observing_sub(words: &[&str]) -> bool {
    let mut path: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let word = words[i];
        i += 1;
        if word.starts_with('-') {
            if STANDALONE_GLOBALS.contains(&word) {
                continue;
            }
            if VALUED_GLOBALS.contains(&word) {
                i += 1;
                continue;
            }
            let glued_long = word.split_once('=').is_some_and(|(head, _)| VALUED_GLOBALS.contains(&head));
            if glued_long || (word.starts_with("-R") && word.len() > 2) {
                continue;
            }
            return false;
        }
        path.push(word);
        if OBSERVING_SUBS.contains(&path.as_slice()) {
            return true;
        }
        if !OBSERVING_SUBS.iter().any(|sub| sub.starts_with(&path)) {
            return false;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn toks(words: &[&str]) -> Vec<Token> {
        words.iter().map(|s| Token::from_test(s)).collect()
    }

    fn vocabulary() -> impl Strategy<Value = Vec<&'static str>> {
        let words = prop::sample::select(vec![
            "--ignore-working-copy", "--quiet", "--no-pager", "-R", "--repository", "--color", "always", "-r", "@", "--", "-Rrepo",
            "--repository=repo", "repo", "log", "diff", "status", "bookmark", "list", "set", "main", "config", "get", "op", "git",
            "remote", "workspace", "root", "new", "describe", "-m", "x", "file", "show", "--bogus",
        ]);
        prop::collection::vec(words, 0..8)
    }

    proptest! {
        #[test]
        fn the_repository_is_read_only_with_the_flag_and_an_observing_sub(rest in vocabulary()) {
            let mut words = vec!["jj"];
            words.extend(rest.iter().copied());
            let tokens = toks(&words);
            let before_end: Vec<&str> = rest.iter().copied().take_while(|w| *w != "--").collect();
            if reads_without_snapshot(&tokens) {
                prop_assert!(before_end.contains(&"--ignore-working-copy"));
                let observed = OBSERVING_SUBS.iter().any(|sub| sub.iter().all(|w| before_end.contains(w)));
                prop_assert!(observed, "{words:?} read as an observing sub");
                let without: Vec<&str> = words.iter().copied().filter(|w| *w != "--ignore-working-copy").collect();
                prop_assert!(!reads_without_snapshot(&toks(&without)));
            }
        }
    }

    #[test]
    fn a_mutating_sub_keeps_the_write_role_with_the_flag() {
        for words in [
            &["jj", "--ignore-working-copy", "-R", "r", "bookmark", "set", "main"][..],
            &["jj", "--ignore-working-copy", "-R", "r", "new"],
            &["jj", "-R", "r", "--color", "log", "new", "--ignore-working-copy"],
            &["jj", "--ignore-working-copy", "-R", "r", "workspace", "update-stale"],
            &["jj", "--ignore-working-copy", "--bogus", "log"],
            &["jj", "log", "--", "--ignore-working-copy"],
        ] {
            assert!(!reads_without_snapshot(&toks(words)), "{words:?}");
        }
        for words in [
            &["jj", "--ignore-working-copy", "-R", "r", "log"][..],
            &["jj", "-Rr", "bookmark", "--ignore-working-copy", "list"],
            &["jj", "--repository=r", "git", "remote", "list", "--ignore-working-copy"],
            &["jj", "--color", "never", "op", "log", "--ignore-working-copy"],
        ] {
            assert!(reads_without_snapshot(&toks(words)), "{words:?}");
        }
    }
}
