use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::super::user_schema::TrustedEntry;
use super::{REPO_FILENAME, parse_trusted};

/// The project root for a run starting at `start`: the nearest directory at or above `start`
/// that holds `.git` or `.jj`. Nothing above that root belongs to the project. With no such
/// directory there is no project.
pub(crate) fn project_root_from(start: &Path) -> Option<PathBuf> {
    let mut dir = start.to_path_buf();
    loop {
        if dir.join(".git").exists() || dir.join(".jj").exists() {
            return Some(dir);
        }
        if !dir.pop() {
            return None;
        }
    }
}

/// The project `.safe-chains.toml` for a run starting at `start`: the nearest one at or above
/// `start` but never above the project root, else the path where one would be created at that
/// root.
///
/// The confinement is the point. This used to walk to the filesystem root and write to the first
/// `.safe-chains.toml` it met, so a `~/.safe-chains.toml` captured every `--suggest` run anywhere
/// beneath `$HOME` — the same command writing a different file depending on where an ancestor config
/// happened to sit, with nothing on the command line to say which. The output asks for a trust
/// decision, so the file it names has to be one the reader can predict: the project whose commands
/// were just analysed. With no project root there is no boundary to search within, so it does not
/// search at all.
pub(crate) fn project_file_from(start: &Path) -> PathBuf {
    let Some(root) = project_root_from(start) else {
        return start.join(REPO_FILENAME);
    };
    let mut dir = start.to_path_buf();
    loop {
        let candidate = dir.join(REPO_FILENAME);
        if candidate.is_file() {
            return candidate;
        }
        if dir == root || !dir.pop() {
            break;
        }
    }
    root.join(REPO_FILENAME)
}

pub(super) fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// A repo `.safe-chains.toml` is honored only when the user has pinned its
/// directory in the user config and the file's hash matches the pin. The
/// directory the agent works in is otherwise untrusted — it can write the file
/// freely, so reading it on sight would let an agent approve any command by
/// editing the file first. See `docs/design/trusted-customization.md`.
fn repo_directory(repo_file: &Path) -> Option<PathBuf> {
    fs::canonicalize(repo_file.parent()?).ok()
}

/// Whether any pin names `dir`, and whether one of those pins is `hash`.
fn pin_hits(dir: &Path, hash: &str, trusted: &[TrustedEntry]) -> (bool, bool) {
    let mut seen = false;
    let mut current = false;
    for entry in trusted {
        let Ok(path) = fs::canonicalize(&entry.path) else {
            continue;
        };
        if path != dir {
            continue;
        }
        seen = true;
        if entry.sha256.trim().eq_ignore_ascii_case(hash) {
            current = true;
        }
    }
    (seen, current)
}

pub(super) fn repo_is_trusted(repo_file: &Path, bytes: &[u8], trusted: &[TrustedEntry]) -> bool {
    let Some(dir) = repo_directory(repo_file) else {
        return false;
    };
    pin_hits(&dir, &sha256_hex(bytes), trusted).1
}

/// How the user config's pins relate to this project file as it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PinMatch {
    Absent,
    Current,
    Stale,
}

pub(crate) fn pin_match(repo_file: &Path, bytes: &[u8], user_source: &str) -> PinMatch {
    let Some(dir) = repo_directory(repo_file) else {
        return PinMatch::Absent;
    };
    let (seen, current) = pin_hits(&dir, &sha256_hex(bytes), &parse_trusted(user_source));
    if current {
        PinMatch::Current
    } else if seen {
        PinMatch::Stale
    } else {
        PinMatch::Absent
    }
}
