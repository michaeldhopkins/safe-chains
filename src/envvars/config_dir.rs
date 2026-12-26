use crate::engine::facet::LocalLocus;
use crate::engine::resolve::locus::{is_unpinnable, read_locus, write_locus};
use crate::verdict::{SafetyLevel, Verdict};

pub(super) fn config_dir_verdict(value: &str) -> Verdict {
    if in_scratch(value) || !in_a_normal_folder(value) { Verdict::Denied } else { Verdict::Allowed(SafetyLevel::Inert) }
}

pub(crate) fn uv_config_file_verdict(value: &str) -> Verdict {
    if matches!(value.strip_prefix("./").unwrap_or(value), "uv.toml" | "pyproject.toml") {
        crate::engine::resolve::execute_file_verdict(value)
    } else {
        Verdict::Denied
    }
}

pub(super) fn config_file_verdict(value: &str) -> Verdict {
    if in_scratch(value) || !written_plainly(value) {
        return Verdict::Denied;
    }
    crate::engine::resolve::execute_file_verdict(value)
}

/// A settings file or folder that may also be named relative to where the command runs: the executor
/// rule, and each blank-separated word written from `/` or `~` must be written plainly too (after
/// dropping any leading `name=`, as the executor rule does).
pub(super) fn settings_path_verdict(value: &str) -> Verdict {
    if !value.split_whitespace().all(settings_word_plain) {
        return Verdict::Denied;
    }
    crate::engine::resolve::execute_file_verdict(value)
}

fn settings_word_plain(word: &str) -> bool {
    let mut file = word;
    while let Some((name, rest)) = file.split_once('=')
        && !name.contains('/')
    {
        file = rest;
    }
    !file.starts_with(['/', '~']) || written_plainly(file)
}

/// Whether a value names a place as written plainly below the home or the project. Another spelling
/// of either is not known to be the same place, so it gets no approval.
fn written_plainly(value: &str) -> bool {
    plainly_in_the_home(value) || plainly_in_the_project(value)
}

fn usable_home() -> Option<String> {
    crate::pathctx::home_dir().filter(|home| home.len() > 1)
}

fn plainly_in_the_home(value: &str) -> bool {
    value.strip_prefix('~').is_some_and(is_plain) || usable_home().is_some_and(|home| plainly_below(value, &home))
}

fn plainly_in_the_project(value: &str) -> bool {
    let crate::pathctx::Root::Known(root) = crate::pathctx::root() else {
        return false;
    };
    let root = root.trim_end_matches('/');
    if root.is_empty() {
        return false;
    }
    plainly_below(value, root)
        || usable_home()
            .and_then(|home| root.strip_prefix(home.trim_end_matches('/')).filter(|rest| rest.starts_with('/')))
            .is_some_and(|rest| plainly_below(value, &format!("~{rest}")))
}

fn in_a_normal_folder(value: &str) -> bool {
    if plainly_in_the_home(value) {
        return true;
    }
    let Some(abs) = crate::pathctx::join_cwd(None, value) else {
        return false;
    };
    plainly_in_the_project(value)
        && [abs.clone(), format!("{}/x", abs.trim_end_matches('/'))]
            .iter()
            .all(|p| matches!(read_locus(p), LocalLocus::Worktree | LocalLocus::WorktreeTrusted | LocalLocus::User))
}

fn plainly_below(value: &str, folder: &str) -> bool {
    value.strip_prefix(folder.trim_end_matches('/')).is_some_and(is_plain)
}

/// Whether what follows the home or the project is empty, or names below it written one way only:
/// no `.`, `..` or empty name, and nothing outside printable ASCII, where the disk folds names.
fn is_plain(rest: &str) -> bool {
    if rest.is_empty() {
        return true;
    }
    let Some(below) = rest.strip_prefix('/') else {
        return false;
    };
    let below = below.strip_suffix('/').unwrap_or(below);
    below.is_empty()
        || below
            .split('/')
            .all(|name| !matches!(name, "" | "." | "..") && name.chars().all(|c| c == ' ' || c.is_ascii_graphic()))
}

pub(super) fn in_scratch(value: &str) -> bool {
    if !value.starts_with('/') && value != "~" && !value.starts_with("~/") {
        return true;
    }
    let Some(abs) = crate::pathctx::join_cwd(None, value) else {
        return true;
    };
    let dir = format!("{}/", abs.trim_end_matches('/'));
    if is_unpinnable(&abs) || crate::pathctx::under_temp(&dir) {
        return true;
    }
    // The root is held as the disk has it, so a path that goes through a link is asked in that form too.
    let spellings = [crate::pathctx::physical_directory(&abs), abs];
    spellings
        .iter()
        .flat_map(|p| [p.clone(), format!("{}/x", p.trim_end_matches('/'))])
        .any(|p| match write_locus(&p) {
            LocalLocus::Temp | LocalLocus::SandboxScope | LocalLocus::Adjacent => true,
            // The peer question comes first: a frozen name inside a peer answers as the project's own
            // would, and another spelling hides the peer altogether. A grant is the person's own word.
            locus => {
                crate::engine::resolve::regions::may_be_a_peer(&p)
                    && !(matches!(locus, LocalLocus::Worktree | LocalLocus::WorktreeTrusted) && in_a_granted_folder(&p))
            }
        })
}

fn in_a_granted_folder(path: &str) -> bool {
    std::path::Path::new(path)
        .ancestors()
        .filter_map(std::path::Path::to_str)
        .any(crate::engine::resolve::regions::granted_for_writing)
}

#[cfg(test)]
#[path = "config_dir_tests.rs"]
mod tests;

#[cfg(all(test, target_os = "macos"))]
#[path = "config_dir_spelling_tests.rs"]
mod spelling_tests;

#[cfg(test)]
#[path = "config_dir_plain_tests.rs"]
mod plain_tests;
