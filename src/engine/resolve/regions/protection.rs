//! Which region nodes protect something, whether a workspace root sits above one of them, and what
//! the table can say about a name with no folder to place it in.

use super::folder_spelling::{self as spelling, Spelled};
use super::{Frozen, Matcher, REGIONS, Role, absolute_other_home, current_os, secret_node};
use crate::engine::facet::LocalLocus;
use crate::pathctx::macos_links::{FoldKind, fold, fold_for_protection};

#[path = "glob_protection.rs"]
mod glob_protection;
#[path = "home_nodes.rs"]
mod home_nodes;
#[path = "workspace_roots.rs"]
mod workspace_roots;
pub(crate) use home_nodes::home_nodes;

pub(crate) use glob_protection::{glob_reaches_frozen, names_hooks_config};

/// Whether a role is a PROTECTION (a credential/secret shield, the pinned config, or a
/// write-freeze) rather than an admit — it makes some face stricter than an ordinary worktree.
/// Only protection nodes are matched case-insensitively on a case-insensitive filesystem: folding
/// an ADMIT (`/tmp`, worktree) could admit a case-variant that is a DIFFERENT path on a
/// case-sensitive volume (fail-open), whereas folding a protection only ever denies more.
pub(super) fn role_is_protective(role: &Role) -> bool {
    role.reads_secret
        || role.frozen != Frozen::Nothing
        || role.write_locus > LocalLocus::Worktree
        || role.read_locus > LocalLocus::WorktreeTrusted
}

#[cfg(test)]
thread_local! {
    static REGION_SCANS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn take_region_scans() -> u64 {
    REGION_SCANS.with(|c| c.replace(0))
}

type RootKey = (String, Option<String>, &'static str);
type Places = Option<Vec<(String, bool)>>;
struct RootProtections {
    plain: Places,
    folded: Places,
    root_folds: bool,
}
thread_local! {
    static ROOT_PROTECTION_CACHE: std::cell::RefCell<Option<(RootKey, Option<RootProtections>)>> = const { std::cell::RefCell::new(None) };
}

fn root_protections(root: &str, home: Option<&str>) -> Option<RootProtections> {
    let root_cmp = comparable(root);
    if holds_a_home(&root_cmp, home) || protection_or_ancestor_covers(Spelled::of(root).as_str()) {
        return None;
    }
    let root_folded = fold_for_protection(&root_cmp, FoldKind::SystemLinks);
    let home_folded = home.map(|h| fold_for_protection(h, FoldKind::SystemLinks).into_owned());
    let root_folds = root_folded.as_ref() != root_cmp;
    let plain = places_the_root_meets(&root_cmp, home);
    let folded = if root_folds || home_folded.as_deref() != home {
        places_the_root_meets(&root_folded, home_folded.as_deref())
    } else {
        plain.clone()
    };
    Some(RootProtections { plain, folded, root_folds })
}

fn places_the_root_meets(root_cmp: &str, home: Option<&str>) -> Places {
    let mut places = Vec::new();
    for node in REGIONS.nodes.iter().filter(|n| n.applies_here() && role_is_protective(&n.role)) {
        let Some((place, sub)) = fixed_place(&node.matcher) else { continue };
        #[cfg(test)]
        REGION_SCANS.with(|c| c.set(c.get().saturating_add(1)));
        let (place, subtree) = match (place.strip_prefix('~'), home) {
            (Some(rest), Some(h)) => (comparable(&format!("{h}{rest}")), sub || node.role.frozen == Frozen::Rebind),
            (Some(_), None) => return None,
            (None, _) => (comparable(&place), sub || node.role.frozen == Frozen::Rebind),
        };
        if under(&place, root_cmp) || (subtree && under(root_cmp, &place)) {
            places.push((place, subtree));
        }
    }
    Some(places)
}

fn covers_path(places: Option<&[(String, bool)]>, path: &str) -> bool {
    places.is_none_or(|places| places.iter().any(|(place, subtree)| (*subtree && under(path, place)) || under(place, path)))
}

/// Whether absolute `abs`, inside the workspace `root`, must keep its absolute spelling instead of
/// becoming a root-relative worktree path.
///
/// A root that contains a place protected at a fixed location (`/etc/shadow`,
/// `~/.config/safe-chains.toml`, `/boot/`) would otherwise turn that place, and every directory
/// above it, into ordinary worktree files. So a path at, inside or above such a place stays
/// absolute (a glob counts as its literal directory), and classifies as from any other workspace.
/// A root at or above a home directory (`/`, `/Users`, `$HOME`, and `/private`) keeps EVERY path absolute: the
/// whole home is the protection there, read but never written. A root that sits INSIDE a protected
/// place (`/root/app`) contains none and is unaffected.
///
/// The root comes from the harness as spelled, so paths are compared in a normal form: `.` and
/// `..` collapsed, macOS's `/private` firmlinks folded (a session started in `/etc` reports
/// `/private/etc`), a leading `/System/Volumes/Data` removed, and, on macOS, Unicode composed to
/// NFC and case folded. A folded comparison only ever finds more.
pub(crate) fn keeps_absolute(abs: &str, root: &str) -> bool {
    if crate::pathctx::target_is_remote()
        || crate::pathctx::folder::is_unknown(root)
        || crate::pathctx::names_data_volume_dotdot(abs)
        || crate::pathctx::names_data_volume_dotdot(root)
    {
        return true;
    }
    let (home, os) = (crate::pathctx::home_dir(), current_os());
    // The root and a followed path are spelled as the disk has them, and `$HOME` may be a link.
    let (abs, root) = (under_home_as_named(abs, home.as_deref()), under_home_as_named(root, home.as_deref()));
    let (abs, root) = (abs.as_str(), root.as_str());
    ROOT_PROTECTION_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if !cache.as_ref().is_some_and(|((r, h, o), _)| r == root && h == &home && *o == os) {
            *cache = Some(((root.to_string(), home.clone(), os), root_protections(root, home.as_deref())));
        }
        let Some(places) = cache.as_ref().and_then(|(_, places)| places.as_ref()) else { return true };
        let path = comparable(&literal_dir(abs));
        if covers_path(places.plain.as_deref(), &path) {
            return true;
        }
        let path_folded = fold_for_protection(&path, FoldKind::SystemLinks);
        if !places.root_folds && path_folded.as_ref() == path {
            return false;
        }
        covers_path(places.folded.as_deref(), &path_folded)
    })
}

/// `path` with the folder `$HOME` leads to written as `$HOME`, which is how the region table and
/// the home checks name it.
fn under_home_as_named(path: &str, home: Option<&str>) -> String {
    if let Some(home) = home {
        let real = crate::pathctx::physical_directory(home);
        let below = path
            .strip_prefix(real.trim_end_matches('/'))
            .filter(|rest| rest.is_empty() || rest.starts_with('/'));
        if let Some(below) = below.filter(|_| real != home) {
            return format!("{}{below}", home.trim_end_matches('/'));
        }
    }
    path.to_string()
}

fn region_node_covers(path: &str) -> bool {
    let path = super::super::locus::canonicalize(path);
    let fold_shields = current_os() == "macos";
    REGIONS
        .nodes
        .iter()
        .filter(|n| n.applies_here() && role_is_protective(&n.role))
        .any(|n| n.matcher.specificity(&path, n.fold && fold_shields).is_some())
}

fn protection_or_ancestor_covers(path: &str) -> bool {
    let Some(norm) = crate::pathctx::join_cwd(None, path).filter(|p| p.starts_with('/')) else {
        return region_node_covers(path);
    };
    if norm == crate::pathctx::UNRESOLVED_CWD {
        return true;
    }
    let mut cur = norm.as_str();
    loop {
        if region_node_covers(cur) {
            return true;
        }
        let Some((parent, _)) = cur.rsplit_once('/') else {
            return false;
        };
        if parent.is_empty() {
            return region_node_covers("/");
        }
        cur = parent;
    }
}

pub(super) fn dot_disqualified_rel(rel: &str, home: &Spelled) -> bool {
    has_disallowed_dot_component(&Spelled::of(&format!("{}/{rel}", home.as_str())), Some(home))
}

fn has_disallowed_dot_component(folder: &Spelled, home: Option<&Spelled>) -> bool {
    let Some(norm) = crate::pathctx::join_cwd(None, folder.as_str()).filter(|p| p.starts_with('/')) else {
        return true;
    };
    if let Some(disqualified) = workspace_roots::dot_disqualifies(&norm, home.map(Spelled::as_str)) {
        return disqualified;
    }
    let norm = Spelled::of(&norm);
    if let Some(rel) = home.and_then(|h| norm.below(h)) {
        if let Some(wt_rel) = rel.strip_prefix(".worktrees/") {
            return wt_rel.is_empty() || wt_rel.split('/').any(|c| c.starts_with('.'));
        }
        return rel.split('/').any(|c| c.starts_with('.'));
    }
    norm.as_str().rsplit('/').next().unwrap_or("").starts_with('.')
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WorkspaceRoot {
    Accepted,
    LinkClimbed,
    Rejected,
}

pub(crate) fn workspace_root_status(dir: &str) -> WorkspaceRoot {
    check_workspace_root_dir(dir, false)
}

pub(crate) fn is_workspace_root(dir: &str) -> bool {
    check_workspace_root_dir(dir, false) == WorkspaceRoot::Accepted
}

pub(crate) fn is_explicit_workspace_root(dir: &str) -> bool {
    check_workspace_root_dir(dir, true) == WorkspaceRoot::Accepted
}

fn check_workspace_root_dir(dir: &str, explicit: bool) -> WorkspaceRoot {
    if !dir.starts_with('/')
        || dir == crate::targets::UNKNOWN_WORKDIR
        || dir == crate::pathctx::UNRESOLVED_CWD
        || dir.contains('$')
        || dir.contains("__SAFE_CHAINS_")
    {
        return WorkspaceRoot::Rejected;
    }
    let Some(lex) = crate::pathctx::join_cwd(None, dir).filter(|p| p.starts_with('/')) else {
        return WorkspaceRoot::Rejected;
    };
    // The folder the system opens: `..` after a link climbs from where the link leads.
    let phys = crate::pathctx::physical_directory(dir);
    if phys == crate::pathctx::UNRESOLVED_CWD {
        return WorkspaceRoot::LinkClimbed;
    }
    let lex_phys = crate::pathctx::physical_directory(&lex);
    if lex_phys == crate::pathctx::UNRESOLVED_CWD || comparable(&lex_phys) != comparable(&phys) {
        return WorkspaceRoot::LinkClimbed;
    }
    // Every check below takes these, so none of them can see a spelling another one does not.
    let home = spelling::home();
    let phys_home = home.as_ref().map(|h| Spelled::of(&crate::pathctx::physical_directory(h.as_str())));
    let clean = |folder: &Spelled, h: Option<&Spelled>| {
        !holds_a_home(&comparable(folder.as_str()), h.map(Spelled::as_str))
            && !protection_or_ancestor_covers(folder.as_str())
            && (explicit || (!has_disallowed_dot_component(folder, h) && in_known_workspace(folder, h)))
    };
    if clean(&Spelled::of(&lex), home.as_ref()) && clean(&Spelled::of(&phys), phys_home.as_ref().or(home.as_ref())) {
        WorkspaceRoot::Accepted
    } else {
        WorkspaceRoot::Rejected
    }
}

fn in_known_workspace(folder: &Spelled, home: Option<&Spelled>) -> bool {
    if let Some(rel) = home.and_then(|h| folder.below(h))
        && (rel == "projects" || rel.starts_with("projects/") || (rel.starts_with(".worktrees/") && !rel[".worktrees/".len()..].is_empty()))
    {
        return true;
    }
    let path = folder.as_str();
    workspace_roots::listed(path, home.map(Spelled::as_str)) || (granted_in_user_config(path) && granted_for_writing(path))
}

fn granted_in_user_config(path: &str) -> bool {
    let canon = super::super::locus::canonicalize(path);
    let matches = |grants: &mut dyn Iterator<Item = &super::Grant>| {
        for g in grants {
            if g.source == super::GrantSource::UserConfig
                && g.write
                && g.matcher.specificity(&canon, false).is_some()
                && !super::has_hidden_component(g.matcher.remainder(&canon))
            {
                return true;
            }
        }
        false
    };
    #[cfg(test)]
    {
        super::TEST_GRANTS.with(|g| super::hypothetical::with_extra(|extra| matches(&mut g.borrow().iter().chain(extra))))
    }
    #[cfg(not(test))]
    {
        super::hypothetical::with_extra(|extra| matches(&mut super::USER_GRANTS.iter().chain(extra)))
    }
}

fn under(inner: &str, outer: &str) -> bool {
    outer == "/" || inner == outer || inner.strip_prefix(outer).is_some_and(|r| r.starts_with('/'))
}

pub(crate) fn comparable_under(inner: &str, outer: &str) -> bool {
    under(&comparable(inner), &comparable(outer))
}

pub(super) fn holds_a_home(root: &str, home: Option<&str>) -> bool {
    let homes: Vec<String> = ["/Users", "/home", "/private"].into_iter().chain(home).map(comparable).collect();
    if homes.iter().any(|h| under(h, root)) {
        return true;
    }
    let folded_root = fold_for_protection(root, FoldKind::SystemLinks);
    homes.iter().any(|h| under(&fold_for_protection(h, FoldKind::SystemLinks), &folded_root))
}

/// Whether a grant hands `path` over for writing: the user named the folder as one they work in,
/// so a repository there is theirs as the project's is.
pub(crate) fn granted_for_writing(path: &str) -> bool {
    super::best_grant(&super::super::locus::canonicalize(path), None).is_some_and(|(_, write)| write)
}

/// Whether the absolute `abs` lies at or below the project root, which `keeps_absolute` does not
/// say for a project that is itself a protected place (a session working in `~/.claude`). A root
/// at or above a home directory contains nothing, as there.
pub(crate) fn lies_in_root(placed: &crate::pathctx::Placed, root: &str) -> bool {
    if placed.judged() == crate::pathctx::UNRESOLVED_CWD
        || crate::pathctx::names_data_volume_dotdot(placed.judged())
        || crate::pathctx::names_data_volume_dotdot(root)
    {
        return false;
    }
    let root = comparable(root);
    let home = crate::pathctx::home_dir();
    root != "/" && !holds_a_home(&root, home.as_deref()) && under(&comparable(placed.judged()), &root)
}

/// Whether two paths name the same directory after collapsing `.` and `..`, folding macOS
/// `/private` firmlinks and `/System/Volumes/Data`, and normalizing case/Unicode on macOS.
pub(crate) fn same_path(a: &str, b: &str) -> bool {
    comparable(a) == comparable(b)
}

/// `path` up to its first component holding a glob character: the directory a glob can reach into.
fn literal_dir(path: &str) -> String {
    path.split('/').take_while(|c| !c.contains(['*', '?', '['])).collect::<Vec<_>>().join("/")
}

/// An absolute path in the form `keeps_absolute` compares: lexically collapsed, the
/// `/private/{etc,var,tmp}` firmlinks folded, a leading `/System/Volumes/Data` removed (any ASCII
/// case on macOS), and on macOS Unicode in NFC and lowercased. No trailing slash but `/`.
pub(super) fn comparable(path: &str) -> String {
    if crate::pathctx::names_data_volume_dotdot(path) {
        return crate::pathctx::UNRESOLVED_CWD.to_string();
    }
    // Composition is a property of the default macOS volume. Off macOS the two forms are different
    // directories, and folding them would treat a path outside the project as inside it.
    let path = if current_os() == "macos" { super::unicode_spelling::nfc(path) } else { path.to_string() };
    let mut parts: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    let mut out = format!("/{}", parts.join("/"));
    if current_os() == "macos" {
        out = out.to_ascii_lowercase();
    }
    fold(&out, FoldKind::SystemLinksIgnoreCase).into_owned()
}

/// The literal directory or file a node is anchored at, and whether it covers what is below it
/// (an exact node names one path only), or `None` for an anchorless segment node.
fn fixed_place(matcher: &Matcher) -> Option<(String, bool)> {
    match matcher {
        Matcher::Exact(s) => Some((s.clone(), false)),
        Matcher::Prefix(s) => Some((s.clone(), true)),
        Matcher::StringPrefix(s) => Some((s.rsplit_once('/').map_or_else(String::new, |(dir, _)| dir.to_string()), true)),
        Matcher::Glob(parts) => Some((parts.iter().take_while(|p| !p.contains('*')).cloned().collect::<Vec<_>>().join("/"), true)),
        Matcher::Segment(_) => None,
    }
}

/// Whether any protection, anchored or not, covers absolute `path`: a workspace rooted inside one
/// (`~/.ssh`) is where the user chose to work, but a `~/` spelling is not resolved into it.
pub(crate) fn protection_covers(path: &str) -> bool {
    let path = super::super::locus::canonicalize(path);
    let fold_shields = current_os() == "macos";
    absolute_other_home(&path)
        || REGIONS
            .nodes
            .iter()
            .filter(|n| n.applies_here() && role_is_protective(&n.role))
            .any(|n| n.matcher.specificity(&path, n.fold && fold_shields).is_some())
}

/// Every declared region path at a fixed place that a protection node applying on this platform
/// covers: the witnesses for the root-above-a-protection property.
#[cfg(test)]
pub(crate) fn anchored_protected_paths_here() -> Vec<String> {
    super::declared_region_paths()
        .into_iter()
        .filter(|p| p.starts_with('/') || p.starts_with('~'))
        .filter(|p| {
            REGIONS
                .nodes
                .iter()
                .any(|n| n.applies_here() && role_is_protective(&n.role) && n.matcher.specificity(p, false).is_some())
        })
        .collect()
}

/// Whether `path` falls under any node of the region table, whatever its role, ignoring grants.
///
/// The unknown-folder classifier asks this of a relative path twice, once as written (a segment
/// node such as `.git` or `.ssh` bites at any depth) and once placed under `~`, so a node added to
/// the table later is a sensitive name without anyone extending a list.
pub(crate) fn names_a_region(path: &str) -> bool {
    let path = &super::super::locus::canonicalize(path);
    let fold = current_os() == "macos";
    secret_node(path).is_some()
        || REGIONS
            .nodes
            .iter()
            .any(|n| n.applies_here() && n.matcher.specificity(path, n.fold && fold).is_some())
}

/// Whether `path` falls under a node that shields a secret (`.ssh`, `~/.aws/`).
/// Whether a bare name or spelling falls under a node that shields a secret: for a name no path
/// stands behind (a reported folder, an anchor's relative name). A path that was placed goes to
/// `classify_region`, which asks the same of both its readings.
pub(crate) fn names_a_secret_text(path: &str) -> bool {
    secret_node(&super::super::locus::canonicalize(path)).is_some()
}

/// Whether the owner's `repository_roots` let a read-only repository tool open the placed folder
/// `path`. A protected place or a secret never qualifies, whatever the list says.
pub(crate) fn opens_for_reads(path: &str) -> bool {
    let folder = Spelled::of(path);
    let path = folder.as_str();
    path.starts_with('/')
        && !path.contains("__SAFE_CHAINS_")
        && workspace_roots::opens_for_reads(path, spelling::home().as_ref().map(Spelled::as_str))
        && !protection_or_ancestor_covers(path)
        && !names_a_secret_text(path)
}

#[cfg(test)]
mod names_tests {
    use super::*;

    #[test]
    fn segment_nodes_name_a_relative_path_and_home_nodes_a_home_one() {
        for named in
            [".git/hooks/pre-commit", "a/.ssh/id_rsa", ".envrc", "~/.ssh/config", "~/.config", "~/Library/LaunchAgents/x.plist", "~/bin/ls"]
        {
            assert!(names_a_region(named), "{named}");
        }
        for unnamed in ["src/main.rs", "notes.md", "~/notes.md", "~/projects/app/src/x.rs", "bin/ls"] {
            assert!(!names_a_region(unnamed), "{unnamed}");
        }
    }

    #[test]
    fn home_nodes_carry_their_segments_and_whether_they_shield_a_secret() {
        let find = |p: &[&str]| home_nodes().iter().find(|n| n.segments.iter().map(String::as_str).eq(p.iter().copied()));
        let creds = find(&[".cargo", "credentials"]).expect("~/.cargo/credentials");
        assert!(creds.exact && creds.secret);
        let agents = find(&["Library", "LaunchAgents"]).expect("~/Library/LaunchAgents/");
        assert!(!agents.exact && !agents.secret);
        assert!(home_nodes().iter().all(|n| !n.segments.is_empty() && n.segments.iter().all(|s| !s.is_empty())));
    }
}

#[cfg(test)]
mod tests {
    use super::super::with_os;
    use super::*;

    fn role(read: LocalLocus, write: LocalLocus, reads_secret: bool, frozen: Frozen) -> Role {
        Role { read_locus: read, write_locus: write, rebind_locus: write, reads_secret, frozen }
    }

    #[test]
    fn each_stricter_face_alone_makes_a_role_protective() {
        let w = LocalLocus::Worktree;
        assert!(!role_is_protective(&role(w, w, false, Frozen::Nothing)), "the worktree itself");
        assert!(!role_is_protective(&role(LocalLocus::WorktreeTrusted, w, false, Frozen::Nothing)), "a trusted read at the bound");
        assert!(role_is_protective(&role(w, w, true, Frozen::Nothing)), "a secret alone");
        assert!(role_is_protective(&role(w, w, false, Frozen::Rebind)), "a freeze alone");
        assert!(role_is_protective(&role(w, LocalLocus::WorktreeTrusted, false, Frozen::Nothing)), "a write past the worktree alone");
        assert!(role_is_protective(&role(LocalLocus::Machine, w, false, Frozen::Nothing)), "a read past the trusted rung alone");
    }

    #[test]
    fn a_root_holding_only_admitted_places_still_resolves_relative() {
        assert!(!keeps_absolute("/tmp/x", "/tmp"), "the scratch node admits, it does not protect");
    }

    #[test]
    fn a_glob_node_is_anchored_at_its_literal_directory() {
        assert!(keeps_absolute("/proc/1/environ", "/proc"));
        assert!(keeps_absolute("/proc", "/proc"), "the root itself is above the protected place");
    }

    #[test]
    fn protection_covers_only_protections_and_folds_case_only_on_macos() {
        assert!(!protection_covers("/tmp/x"), "an admit node is not a protection");
        assert!(!protection_covers("/srv/app/src"));
        assert!(protection_covers("/srv/app/.ssh/id_rsa"));
        assert!(with_os("macos", || protection_covers("/srv/app/.SSH/id_rsa")), "one file on a case-insensitive volume");
        assert!(!with_os("linux", || protection_covers("/srv/app/.SSH/id_rsa")), "a different directory on Linux");
    }

    fn plain_tempdir() -> tempfile::TempDir {
        tempfile::tempdir_in("/Library/Caches").or_else(|_| tempfile::tempdir()).expect("tempdir")
    }

    #[test]
    fn a_root_whose_opened_folder_differs_from_its_spelled_one_is_not_a_workspace_root() {
        let base = plain_tempdir();
        let root_dir = base.path().join("work");
        let app = root_dir.join("app");
        let other = root_dir.join("other/sub");
        let deep = app.join("sub/deep");
        let outside = base.path().join("elsewhere/sub");
        for dir in [&app, &other, &deep, &outside] {
            std::fs::create_dir_all(dir).expect("mkdir");
        }
        std::os::unix::fs::symlink(&app, root_dir.join("link-to-app")).expect("ordinary link");
        std::os::unix::fs::symlink(&other, app.join("to-other")).expect("link to other");
        std::os::unix::fs::symlink(&deep, app.join("to-deep")).expect("link to deep");
        std::os::unix::fs::symlink(app.join("sub"), app.join("to-sub")).expect("link to child");
        std::os::unix::fs::symlink(&outside, app.join("to-outside")).expect("link outside");

        let grant_root = root_dir.to_str().expect("utf8");
        let app_s = app.to_str().expect("utf8");
        let link_s = root_dir.join("link-to-app").to_str().expect("utf8").to_string();
        let climbed_cases = [
            format!("{app_s}/to-other/.."),
            format!("{app_s}/to-other/../"),
            format!("{app_s}/to-other/../."),
            format!("{app_s}/to-deep/.."),
            format!("{app_s}/to-outside/.."),
        ];
        let kept_granted = [
            app_s.to_string(),
            format!("{app_s}/"),
            link_s.clone(),
            format!("{link_s}/"),
            format!("{link_s}/."),
            format!("{link_s}/sub/.."),
        ];
        let kept_explicit = [
            app_s.to_string(),
            format!("{app_s}/"),
            format!("{app_s}/."),
            format!("{app_s}/sub/.."),
            format!("{app_s}/to-sub/.."),
            link_s.clone(),
            format!("{link_s}/"),
            format!("{link_s}/."),
            format!("{link_s}/sub/.."),
        ];

        super::super::with_grants(&[(grant_root, true, true)], || {
            for os in ["linux", "macos"] {
                with_os(os, || {
                    for bad in &climbed_cases {
                        assert!(!is_workspace_root(bad), "{os}: climbing root accepted: {bad}");
                        assert!(!is_explicit_workspace_root(bad), "{os}: explicit climbing root accepted: {bad}");
                    }
                    for good in &kept_granted {
                        assert!(is_workspace_root(good), "{os}: valid root refused: {good}");
                    }
                    for good in &kept_explicit {
                        assert!(is_explicit_workspace_root(good), "{os}: explicit valid root refused: {good}");
                    }
                });
            }
        });
    }

    #[test]
    fn macos_tmp_and_var_roots_keep_their_answers() {
        let tmp_sub = tempfile::tempdir_in("/tmp").expect("tmp sub");
        let tmp_s = tmp_sub.path().to_str().expect("utf8");
        let tmp_link = tmp_sub.path().join("link-in");
        let tmp_target = tmp_sub.path().join("real");
        std::fs::create_dir_all(tmp_target.join("sub")).expect("mkdir");
        std::os::unix::fs::symlink(&tmp_target, &tmp_link).expect("symlink");
        std::os::unix::fs::symlink(tmp_target.join("sub"), tmp_target.join("to-sub")).expect("symlink sub");
        let link_s = tmp_link.to_str().expect("utf8");
        let target_s = tmp_target.to_str().expect("utf8");

        with_os("macos", || {
            for path in ["/tmp", "/tmp/", "/tmp/.", "/var", "/var/", "/var/."] {
                assert!(is_explicit_workspace_root(path), "explicit macos path refused: {path}");
            }
            let to_sub = format!("{target_s}/to-sub/..");
            for path in [tmp_s, &format!("{tmp_s}/"), &format!("{tmp_s}/."), link_s, &format!("{link_s}/"), &format!("{link_s}/."), &to_sub]
            {
                assert!(is_explicit_workspace_root(path), "explicit tmp path refused: {path}");
            }
            super::super::with_grants(&[(tmp_s, true, true)], || {
                for path in [link_s, &format!("{link_s}/"), &format!("{link_s}/."), &format!("{link_s}/sub/..")] {
                    assert!(is_workspace_root(path), "granted tmp path refused: {path}");
                }
            });
            if std::path::Path::new("/private/tmp").is_dir() {
                let priv_target = format!("/private{target_s}");
                assert!(is_explicit_workspace_root(&format!("{priv_target}/to-sub/..")));
                super::super::with_grants(&[(tmp_s, true, true)], || {
                    assert!(is_workspace_root(&format!("{priv_target}/to-sub/..")));
                });
            }
        });
    }

    proptest::proptest! {
        #![proptest_config(proptest::test_runner::Config::with_cases(24))]
        #[test]
        fn a_climbing_link_root_is_always_refused_while_an_ordinary_link_keeps_access(
            a in "[a-z]{2,7}",
            b in "[a-z]{2,7}",
            c in "[a-z]{2,7}",
        ) {
            proptest::prop_assume!(a != b && b != c && a != c);
            let base = plain_tempdir();
            let scope = base.path().join(&a);
            let proj = scope.join(&b);
            let other = scope.join(&c).join("sub");
            let deep = proj.join("inner/deep");
            for dir in [&proj, &other, &deep] {
                std::fs::create_dir_all(dir).expect("mkdir");
            }
            let ordinary = scope.join("ordinary-link");
            std::os::unix::fs::symlink(&proj, &ordinary).expect("ordinary");
            std::os::unix::fs::symlink(&other, proj.join("climb-other")).expect("climb other");
            std::os::unix::fs::symlink(&deep, proj.join("climb-deep")).expect("climb deep");

            let grant_root = scope.to_str().expect("utf8");
            let ordinary_s = ordinary.to_str().expect("utf8");
            let proj_s = proj.to_str().expect("utf8");
            super::super::with_grants(&[(grant_root, true, true)], || {
                for os in ["linux", "macos"] {
                    with_os(os, || {
                        for good in [
                            proj_s.to_string(),
                            format!("{proj_s}/"),
                            format!("{proj_s}/."),
                            ordinary_s.to_string(),
                            format!("{ordinary_s}/"),
                            format!("{ordinary_s}/."),
                        ] {
                            assert!(is_workspace_root(&good), "{os}: {good}");
                            assert!(is_explicit_workspace_root(&good), "{os}: {good}");
                        }
                        for bad in [format!("{proj_s}/climb-other/.."), format!("{proj_s}/climb-deep/..")] {
                            assert!(!is_workspace_root(&bad), "{os}: {bad}");
                            assert!(!is_explicit_workspace_root(&bad), "{os}: {bad}");
                        }
                    });
                }
            });
        }
    }

    #[test]
    fn f1_a_pattern_named_folder_climbing_through_a_link_is_not_a_workspace_root() {
        let base = plain_tempdir();
        let root_dir = base.path().join("projects");
        let app = root_dir.join("app");
        let bracket = app.join("[ab]");
        let unlinked_bracket = app.join("[cd]");
        let z = app.join("z");
        let other = root_dir.join("other/sub");
        for dir in [&bracket, &unlinked_bracket, &z, &other] {
            std::fs::create_dir_all(dir).expect("mkdir");
        }
        std::os::unix::fs::symlink(&z, app.join("a")).expect("link matching [ab]");
        std::os::unix::fs::symlink(&other, bracket.join("up")).expect("link climbing to other");

        let grant_root = root_dir.to_str().expect("utf8");
        let app_s = app.to_str().expect("utf8");
        let climbed = format!("{app_s}/[ab]/up/..");
        let matched_by_link = format!("{app_s}/[ab]");
        let without_matching_link = format!("{app_s}/[cd]");

        super::super::with_grants(&[(grant_root, true, true)], || {
            for os in ["linux", "macos"] {
                with_os(os, || {
                    assert!(!is_workspace_root(&climbed), "{os}: climbing pattern root accepted: {climbed}");
                    assert!(!is_explicit_workspace_root(&climbed), "{os}: explicit climbing pattern root accepted: {climbed}");
                    assert!(
                        !is_workspace_root(&matched_by_link),
                        "{os}: ambiguous pattern root beside matching link accepted: {matched_by_link}"
                    );
                    assert!(
                        !is_explicit_workspace_root(&matched_by_link),
                        "{os}: explicit ambiguous pattern root beside matching link accepted: {matched_by_link}"
                    );
                    assert!(
                        is_workspace_root(&without_matching_link),
                        "{os}: valid literal pattern root without matching link refused: {without_matching_link}"
                    );
                    assert!(
                        is_explicit_workspace_root(&without_matching_link),
                        "{os}: explicit valid literal pattern root without matching link refused: {without_matching_link}"
                    );
                });
            }
        });
    }

    #[test]
    fn macos_system_links_do_not_equate_folders_on_linux_and_never_loosen() {
        let home = "/home/u";
        let _home = crate::pathctx::enter_home(home.to_string());
        let plain_proj = "/home/u/projects/app";
        let data_proj = "/System/Volumes/Data/home/u/projects/app";
        let plain_tmp = "/tmp/app";
        let priv_tmp = "/private/tmp/app";
        let placed_data = crate::pathctx::place(&format!("{data_proj}/x"), None);
        let placed_priv = crate::pathctx::place(&format!("{priv_tmp}/x"), None);
        let srv_proj = "/srv/projects/app";
        let data_srv_proj = "/System/Volumes/Data/srv/projects/app";

        with_os("macos", || {
            assert_eq!(comparable(plain_proj), comparable(data_proj));
            assert_eq!(comparable(plain_tmp), comparable(priv_tmp));
            assert!(same_path(plain_proj, data_proj));
            assert!(same_path(plain_tmp, priv_tmp));
            assert!(in_known_workspace(&Spelled::of(data_proj), Some(&Spelled::of(home))));
            assert!(lies_in_root(&placed_data, plain_proj));
            assert!(lies_in_root(&placed_priv, plain_tmp));
            let ctx_proj = crate::pathctx::PathCtx::new(Some(plain_proj.into()), crate::pathctx::Root::Known(plain_proj.into()), None);
            assert!(crate::command_verdict_in(&format!("git -C {data_proj} status"), ctx_proj).is_allowed());
            let ctx_tmp = crate::pathctx::PathCtx::new(Some(plain_tmp.into()), crate::pathctx::Root::Known(plain_tmp.into()), None);
            assert!(crate::command_verdict_in(&format!("git -C {priv_tmp} status"), ctx_tmp).is_allowed());
        });

        with_os("linux", || {
            assert_ne!(comparable(plain_proj), comparable(data_proj));
            assert_ne!(comparable(plain_tmp), comparable(priv_tmp));
            assert!(!same_path(plain_proj, data_proj));
            assert!(!same_path(plain_tmp, priv_tmp));
            assert!(!in_known_workspace(&Spelled::of(data_proj), Some(&Spelled::of(home))));
            assert!(!lies_in_root(&placed_data, plain_proj));
            assert!(!lies_in_root(&placed_priv, plain_tmp));
            let ctx_srv = crate::pathctx::PathCtx::new(Some(srv_proj.into()), crate::pathctx::Root::Known(srv_proj.into()), None);
            assert!(!crate::command_verdict_in(&format!("git -C {data_srv_proj} status"), ctx_srv).is_allowed());
        });

        super::super::with_grants(&[(plain_tmp, true, true)], || {
            with_os("macos", || {
                assert!(in_known_workspace(&Spelled::of("/tmp/app/sub"), Some(&Spelled::of(home))));
                assert!(in_known_workspace(&Spelled::of("/private/tmp/app/sub"), Some(&Spelled::of(home))));
            });
            with_os("linux", || {
                assert!(in_known_workspace(&Spelled::of("/tmp/app/sub"), Some(&Spelled::of(home))));
                assert!(!in_known_workspace(&Spelled::of("/private/tmp/app/sub"), Some(&Spelled::of(home))));
            });
        });

        for os in ["macos", "linux"] {
            with_os(os, || {
                for broad in [
                    "/System/Volumes/Data", "/System/Volumes/Data/Users", "/System/Volumes/Data/home", "/System/Volumes/Data/private",
                    "/private",
                ] {
                    assert!(holds_a_home(&comparable(broad), Some(home)), "{os}: {broad}");
                    assert!(!is_explicit_workspace_root(broad), "{os}: {broad}");
                    assert!(!is_workspace_root(broad), "{os}: {broad}");
                }
                assert!(holds_a_home(&comparable("/System/Volumes/Data/home/u"), Some(home)), "{os}: /System/Volumes/Data/home/u");
                assert!(!is_explicit_workspace_root("/System/Volumes/Data/home/u"), "{os}: /System/Volumes/Data/home/u");
                assert!(!is_workspace_root("/System/Volumes/Data/home/u"), "{os}: /System/Volumes/Data/home/u");
                assert!(!holds_a_home(&comparable(data_proj), Some(home)), "{os}: {data_proj}");
                assert!(keeps_absolute("/private/etc/shadow", "/private/etc"), "{os}: /private/etc/shadow");
                assert!(keeps_absolute("/System/Volumes/Data/etc/shadow", "/System/Volumes/Data/etc"), "{os}: data /etc/shadow");
                assert!(!keeps_absolute("/tmp/app/x", plain_tmp), "{os}: /tmp/app/x");
                assert!(!keeps_absolute("/private/tmp/app/x", priv_tmp), "{os}: /private/tmp/app/x");
                assert!(!keeps_absolute(&format!("{data_proj}/x"), data_proj), "{os}: {data_proj}/x");
            });
        }
        drop(_home);
        if let Ok(proc_home) = crate::process_home::var() {
            let data_proc_home = format!("/System/Volumes/Data{proc_home}");
            for os in ["macos", "linux"] {
                with_os(os, || {
                    assert!(!is_explicit_workspace_root(&data_proc_home), "{os}: {data_proc_home}");
                    assert!(!is_workspace_root(&data_proc_home), "{os}: {data_proc_home}");
                });
            }
        }
    }
}

#[cfg(test)]
pub(crate) fn with_repository_roots<T>(roots: &[&str], f: impl FnOnce() -> T) -> T {
    workspace_roots::with_repository_roots(roots, f)
}
