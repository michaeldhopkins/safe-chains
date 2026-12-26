//! The project root a command is judged against.

use super::{CURRENT, UNRESOLVED_CWD, folder};

/// The project root a command is judged against.
///
/// An unknown root is a value, not an absence, so no consumer can read it as "no boundary": each
/// has to match on [`Root::Unknown`] and say what it does then, and every place that grants
/// something on the strength of the root fails closed there. The ratchet test
/// `root_consumers_tests` lists every consumer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Root {
    Known(String),
    Unknown,
}

/// The workspace ROOT (project dir), or [`Root::Unknown`] when the context names a folder that is
/// not a usable one: an unknown root, the unknown-folder sentinel, or a `cd` that could not be
/// resolved.
///
/// An evaluation that was handed no context at all (a library caller, not a harness) has no
/// workspace boundary to be wrong about, so its root is the empty `Known("")`: not an absolute
/// path, so nothing is placed in it, and not unknown, so relative paths keep classifying as they
/// always did without one. A harness always enters a context.
pub fn root() -> Root {
    CURRENT.with(|c| {
        let b = c.borrow();
        if b.cwd.is_none() && b.root.is_none() {
            return Root::Known(String::new());
        }
        match b.root.as_ref().filter(|r| !folder::is_unknown(r) && *r != UNRESOLVED_CWD) {
            Some(root) => Root::Known(root.clone()),
            None => Root::Unknown,
        }
    })
}

/// The folder the command runs in on disk: the working directory, or, in the unknown folder, the
/// one the harness reported with any `cd` below it applied. `None` when neither names a real place.
pub(crate) fn folder_on_disk() -> Option<String> {
    let cwd = super::cwd()?;
    let Some(below) = cwd.strip_prefix(crate::targets::UNKNOWN_WORKDIR) else {
        return (cwd != UNRESOLVED_CWD).then_some(cwd);
    };
    if !(below.is_empty() || below.starts_with('/')) {
        return None;
    }
    super::place::folder_below(&cwd)
}
thread_local! {
    static TARGET_IS_REMOTE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn mark_target_is_remote() {
    TARGET_IS_REMOTE.with(|r| r.set(true));
}

pub(crate) fn target_is_remote() -> bool {
    TARGET_IS_REMOTE.with(std::cell::Cell::get)
}

pub(super) fn swap_remote(remote: bool) -> bool {
    TARGET_IS_REMOTE.with(|r| r.replace(remote))
}

#[must_use]
pub(crate) fn enter_unresolved_cwd(virtual_root: Option<&str>) -> super::Guard {
    let next_root = match root() {
        Root::Known(r) if !r.is_empty() => Some(r),
        Root::Known(_) => virtual_root.map(str::to_string),
        Root::Unknown => None,
    };
    let saved_ext = super::place::swap_extended_glob_cwd(false);
    super::place::swap_extended_glob_cwd(saved_ext);
    super::Guard(
        CURRENT.with(|c| {
            let mut b = c.borrow_mut();
            let prev = b.clone();
            *b = super::PathCtx {
                cwd: Some(UNRESOLVED_CWD.to_string()),
                root: next_root,
                session_id: b.session_id.clone(),
                cwd_from_data_volume: false,
            };
            prev
        }),
        saved_ext,
        None,
    )
}
