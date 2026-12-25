//! Which paths are peer projects of the workspace.

use super::folder_spelling::{AnyCase, Spelled};
use super::unicode_spelling::may_be_one_name;
use super::{Frozen, LocalLocus, Role, protection};

/// Classify `path` as a direct SIBLING of the workspace — a peer project under the same parent
/// (`../branchdiff/src/x`) — earning the `adjacent` role (reads at reader, create/mutate at
/// developer; DESTROY stays worktree-only via the levels). `None` (→ `unknown`, denied) unless every
/// guard holds:
///  - the workspace root sits at depth >= 2 below `$HOME`, so its parent is never `$HOME` itself
///    (else a workspace at `~/work` would make `~/.ssh` a "sibling"); outside `$HOME`, no adjacency.
///  - the path is strictly UNDER the parent and NOT under the workspace itself.
///  - no HIDDEN (dot) component in the remainder below the parent — mirrors the grant shield
///    (`has_hidden_component`): a peer project's `.env`/`.git`/`.aws` stays denied, never adjacent.
///
/// `path` is already canonicalized to `~`-form; the workspace root is normalized to match.
pub(super) fn adjacent_role(path: &str) -> Option<Role> {
    matches!(peer_kind(path), PeerKind::Ordinary).then_some(Role {
        read_locus: LocalLocus::Adjacent,
        write_locus: LocalLocus::Adjacent,
        rebind_locus: LocalLocus::Adjacent,
        reads_secret: false,
        frozen: Frozen::Nothing,
    })
}
enum PeerKind {
    /// A peer project's file — earns `adjacent`.
    ///
    /// Hidden components used to split off a `Hidden` variant here, shielding a peer's `.env`,
    /// `.github` and so on. Removed after a fortnight of real use: it fired constantly on ordinary
    /// committed content (`.github/workflows`, `.vscode`, `.cargo/config.toml`) while the things it
    /// was reaching for — `.ssh`, `.aws`, `.netrc`, `~/.config/gh` — are named by the credential
    /// shield, which is segment-matched and bites at any depth in any project. Hidden-ness was a
    /// second, structural vote on secrecy layered over a shield that already names what is secret,
    /// and it disagreed with the first vote far more often than it added to it.
    ///
    /// What this did give up: a peer's `.env`, `.npmrc` and `.git/config` are now readable — as the
    /// SAME files already were in the workspace the agent is rooted at.
    Ordinary,
    /// Not a co-located peer at all (fails a structural guard).
    NotPeer,
}

/// The single structural truth behind both `adjacent_role` and `is_hidden_peer`: is `path` a
/// co-located peer of the workspace, and if so is it shielded by a hidden component? Every guard is
/// shared so the two callers can never drift.
fn peer_kind(path: &str) -> PeerKind {
    let Some(home) = (!crate::pathctx::target_is_remote()).then(crate::pathctx::home_dir).flatten() else {
        return PeerKind::NotPeer;
    };
    let crate::pathctx::Root::Known(root_raw) = crate::pathctx::root() else {
        return PeerKind::NotPeer;
    };
    let home = Spelled::of(&home);
    let root = if let Some(rest) = Spelled::of(&root_raw).after(&home) {
        format!("~{rest}")
    } else if root_raw.starts_with('~') {
        root_raw
    } else {
        return PeerKind::NotPeer; // workspace outside $HOME (e.g. /opt/app) — conservative
    };
    let root = root.trim_end_matches('/');
    // depth >= 2 below home: root = "~/a/b…" with >= 2 components after "~".
    let Some(stripped) = root.strip_prefix("~/") else {
        return PeerKind::NotPeer;
    };
    let comps: Vec<&str> = stripped.split('/').filter(|s| !s.is_empty()).collect();
    let Some(last) = comps.last().filter(|_| comps.len() >= 2) else {
        return PeerKind::NotPeer;
    };
    let parent = &root[..root.len() - last.len() - 1]; // strip the trailing "/<last>"
    // strictly under the parent, outside the workspace, and not under a hidden state dir.
    let under_parent = path.strip_prefix(parent).is_some_and(|r| r.starts_with('/'));
    let in_ws = path == root || path.strip_prefix(root).is_some_and(|r| r.starts_with('/'));
    if !under_parent || in_ws || protection::dot_disqualified_rel(stripped, &home) {
        return PeerKind::NotPeer;
    }
    PeerKind::Ordinary
}

/// Whether `path` may be a peer of the workspace, or anything inside one, with the path, the
/// workspace and the home each spelled any way macOS opens them. [`peer_kind`] admits, so it reads
/// them as written; this is for refusing.
pub(crate) fn may_be_a_peer(path: &str) -> bool {
    let (Some(home), crate::pathctx::Root::Known(root)) = (crate::pathctx::home_dir(), crate::pathctx::root()) else {
        return false;
    };
    let any_home = AnyCase::of(&home);
    let root = match root.strip_prefix('~') {
        Some(rest) => format!("{}{rest}", home.trim_end_matches('/')),
        None => root,
    };
    let root = AnyCase::of(&root);
    let Some(workspace) = root.after(&any_home).and_then(|rest| rest.strip_prefix('/')) else {
        return false;
    };
    let Some((parent, _)) = workspace.rsplit_once('/') else {
        return false;
    };
    let path = AnyCase::of(path);
    let Some(below_home) = path.after(&any_home) else {
        return false;
    };
    let below_parent = AnyCase::of(below_home)
        .after(&AnyCase::of(&format!("/{parent}")))
        .is_some_and(|rest| !rest.is_empty());
    // Only the workspace spelled as the project is stays out: another case is another folder on a
    // case-sensitive disk.
    let in_workspace = below_home.strip_prefix('/').and_then(|rel| rel.strip_prefix(workspace));
    below_parent
        && !in_workspace.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        && !protection::dot_disqualified_rel(&dot_worktrees_as_written_here(workspace), &Spelled::of(&home))
}

/// `workspace` with a first name the disk may open as `.worktrees` written that way, which is the
/// one hidden folder whose projects have peers.
fn dot_worktrees_as_written_here(workspace: &str) -> String {
    match workspace.split_once('/') {
        Some((first, rest)) if may_be_one_name(first, ".worktrees") => format!(".worktrees/{rest}"),
        _ => workspace.to_string(),
    }
}
