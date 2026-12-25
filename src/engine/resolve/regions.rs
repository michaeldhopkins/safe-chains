//! HP-20 filesystem region model. A positive, structured classifier over paths — the
//! read/write analogue of the command allowlist. `regions/default.toml` maps path shapes to
//! ROLES; each role projects to the `LocalLocus` ladder through two faces (a read face and a
//! write face) plus a `reads_secret` bit, so the same path read is safe / written is denied.
//!
//! Matching is most-specific-wins (exact > longer prefix > segment), OS-scoped to the running
//! platform, and fail-closed: an absolute/home path matching nothing is `unknown` (deny),
//! a bare relative path is `worktree`. Runs AFTER the `$VAR`/`..` guard in `locus.rs`.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;

use crate::engine::facet::{FacetTerm, LocalLocus};
mod folder_spelling;
pub(crate) use folder_spelling::{AnyCase, Spelled, below_home, holds, home as spelled_home};
mod grant_faces;
mod home_spelling;
pub(crate) use home_spelling::absolute_other_home;
#[cfg(test)]
mod folder_spelling_tests;
pub(crate) mod hypothetical;
pub(crate) mod metadata;
mod path_text;
mod protection;
mod role_merge;
use path_text::{at_or_below, ci_starts_with, has_hidden_component};
mod unicode_spelling;
use protection::role_is_protective;
pub(crate) use protection::{
    WorkspaceRoot, comparable_under, granted_for_writing, home_nodes, is_explicit_workspace_root, is_workspace_root, keeps_absolute,
    lies_in_root, names_a_region, names_a_secret_text, opens_for_reads, protection_covers, workspace_root_status,
};
#[cfg(test)]
pub(crate) use protection::{anchored_protected_paths_here, with_repository_roots};

/// Which faces a user grant may NOT widen. Two distinct needs, and collapsing them was a real
/// over-deny. safe-chains' own config must not be WRITTEN at all, because any write to it decides
/// what gets approved next. Its parent directory is different: writing a file into `~/.config` is
/// ordinary, and what must not happen is the directory being replaced by something pointing elsewhere.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Frozen {
    /// A grant widens every face. The default.
    Nothing,
    /// A grant may not widen REBIND. Writing into the node is still grantable.
    Rebind,
    /// A grant may not widen WRITE, and therefore not REBIND either.
    Write,
}

/// A role's projection: the locus a READ reaches, the locus a WRITE reaches, the locus a REBIND
/// reaches, and whether reading it extracts a secret.
///
/// REBIND is the third face, and it answers a question the other two cannot: may this operation
/// change what the NAME refers to? `rm` removes the binding, `ln` points it somewhere else, `mv`
/// takes it away — all rebinds. `cp`, `touch` and a redirect write THROUGH the name to the bytes
/// underneath, which is an ordinary write. The distinction cannot be read off the operation alone:
/// `cp x DIR` and `ln -s y DIR` are both `create`/`transfer` to the engine.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Role {
    pub read_locus: LocalLocus,
    pub write_locus: LocalLocus,
    /// Defaults to `write_locus`; only a grant, or an explicit `rebind_locus`, separates them.
    pub rebind_locus: LocalLocus,
    pub reads_secret: bool,
    pub frozen: Frozen,
}

#[derive(Deserialize)]
struct RegionsFile {
    #[serde(default)]
    role: HashMap<String, RoleDef>,
    #[serde(default)]
    region: Vec<RegionDef>,
}

#[derive(Deserialize)]
struct RoleDef {
    read_locus: String,
    write_locus: String,
    /// Absent → the write locus. Only a role that must be writable-into but not replaceable states
    /// it separately.
    #[serde(default)]
    rebind_locus: Option<String>,
    #[serde(default)]
    reads_secret: bool,
    /// `"rebind"` or `"write"`; absent → nothing is frozen.
    #[serde(default)]
    frozen: Option<String>,
    #[serde(default)]
    #[allow(dead_code)] // policy prose, not consumed by the classifier
    description: String,
}

#[derive(Deserialize)]
struct RegionDef {
    path: String,
    role: String,
    os: Option<Vec<String>>,
    // `note` / `researched` are dated provenance (mirrors `researched_version`) — parsed so
    // the file validates, but not consumed by the classifier.
    #[serde(default)]
    #[allow(dead_code)]
    note: String,
    #[serde(default)]
    #[allow(dead_code)]
    researched: String,
}

pub(super) enum Matcher {
    /// `/etc/hosts`, `~` — the whole path (a `Prefix` also matches its own dir, sans slash).
    Exact(String),
    /// `/proc/sys/` — the subtree under it (path is a descendant, or the dir itself).
    Prefix(String),
    /// `/dev/sd*` — a raw string prefix (device families: matches `/dev/sda`, `/dev/sda1`).
    StringPrefix(String),
    /// `.git`, `.envrc` — any path component equal to it, at any depth.
    Segment(String),
    /// `/proc/*/environ` — `*` stands for exactly one path component; every other component is
    /// literal. For the entries that are per-PROCESS rather than per-host: `/proc/1234/environ`
    /// holds that process's environment, which is where an agent's API tokens live, and there is
    /// no way to name the pid ahead of time. A subtree node would have to swallow `/proc/cpuinfo`
    /// with it.
    Glob(Vec<String>),
}

impl Matcher {
    fn from_path(path: &str) -> Matcher {
        if let Some(p) = path.strip_suffix('*') {
            Matcher::StringPrefix(p.to_string())
        } else if path.contains('*') {
            Matcher::Glob(path.split('/').map(str::to_string).collect())
        } else if path.ends_with('/') {
            Matcher::Prefix(path.to_string())
        } else if path.starts_with('/') || path.starts_with('~') {
            Matcher::Exact(path.to_string())
        } else {
            Matcher::Segment(path.to_string())
        }
    }

    /// Specificity of a match against `path`, or `None` if it doesn't match. Higher = more
    /// specific: exact ≫ any prefix ≫ any segment, and within a kind, longer wins. When `fold`,
    /// comparisons are ASCII-case-insensitive — used for DENY-shield nodes on a case-insensitive
    /// filesystem (macOS), so a case-variant spelling (`~/.AWS`, `.GIT/hooks`) can't evade a
    /// credential store or a write-freeze that, on that filesystem, names the very same file.
    fn specificity(&self, path: &str, fold: bool) -> Option<usize> {
        let eq = |a: &str, b: &str| if fold { a.eq_ignore_ascii_case(b) } else { a == b };
        let starts = |h: &str, p: &str| if fold { ci_starts_with(h, p) } else { h.starts_with(p) };
        match self {
            Matcher::Exact(s) => eq(path, s).then_some(1_000_000 + s.len()),
            Matcher::Prefix(s) => {
                let dir = s.strip_suffix('/').unwrap_or(s);
                (starts(path, s.as_str()) || eq(path, dir)).then_some(1_000 + s.len())
            }
            Matcher::StringPrefix(s) => starts(path, s.as_str()).then_some(1_000 + s.len()),
            Matcher::Segment(seg) => path.split('/').any(|c| eq(c, seg)).then_some(seg.len()),
            // Between Prefix and Exact: it pins every component but one, so it must outrank a
            // subtree node while still yielding to a node that spells the path out in full.
            Matcher::Glob(pat) => {
                let comps: Vec<&str> = path.split('/').collect();
                (comps.len() == pat.len() && pat.iter().zip(&comps).all(|(p, c)| p == "*" || eq(c, p))).then_some(10_000 + path.len())
            }
        }
    }

    /// The part of `path` below this matcher's root — used to keep a grant from widening a
    /// HIDDEN (dot-prefixed) file or dir it swept up. A `~/` grant matches `~/.ssh` and
    /// `~/projects`, but only the latter's remainder is dot-free.
    fn remainder<'a>(&self, path: &'a str) -> &'a str {
        match self {
            Matcher::Prefix(s) | Matcher::StringPrefix(s) => path.strip_prefix(s.as_str()).unwrap_or(""),
            Matcher::Exact(_) => "",
            // A Glob pins every component, so like an Exact it matches the whole path: nothing
            // hangs below it to widen.
            Matcher::Glob(_) => "",
            Matcher::Segment(_) => path,
        }
    }

    /// The root this matcher occupies IN `path` — the naming test's left-hand side.
    ///
    /// Computed from the match POSITION, not from the matcher's text, because a `Segment` has no
    /// fixed root: `.aws` roots at `~/.aws` in one path and at `~/projects/app/.aws` in another,
    /// and comparing against the bare text `".aws"` would rank every grant as being below it.
    fn root_in(&self, path: &str, fold: bool) -> Option<String> {
        self.specificity(path, fold)?;
        Some(match self {
            Matcher::Exact(s) => s.clone(),
            Matcher::Prefix(s) => s.strip_suffix('/').unwrap_or(s).to_string(),
            Matcher::StringPrefix(s) => s.clone(),
            Matcher::Glob(_) => path.to_string(),
            // SLICED from `path`, never rebuilt by joining components: an absolute path's leading
            // `/` is an empty first component, so re-joining silently produced `root/.ssh` for
            // `/root/.ssh/id_rsa` and the grant that named it then failed to match its own node.
            Matcher::Segment(seg) => {
                let eq = |a: &str, b: &str| if fold { a.eq_ignore_ascii_case(b) } else { a == b };
                let mut offset = 0usize;
                let mut end = None;
                for comp in path.split('/') {
                    if eq(comp, seg) {
                        end = Some(offset + comp.len());
                        break;
                    }
                    offset += comp.len() + 1;
                }
                path[..end?].to_string()
            }
        })
    }
}

struct Node {
    matcher: Matcher,
    role: Role,
    os: Option<Vec<String>>,
    /// Match this node's path case-insensitively on a case-insensitive filesystem — set for
    /// protection nodes only (see `role_is_protective`).
    fold: bool,
}

impl Node {
    fn applies_here(&self) -> bool {
        // A SHIELD applies on every platform, whatever its `os` list says. Over-denying a path that
        // does not exist on this OS costs nothing — nobody reads `/etc/shadow` on macOS — whereas
        // under-denying it is a credential leak.
        //
        // Harmless while an unmatched path fell through to `unknown`/`machine` and denied anyway:
        // the os-gated shields were belt on top of braces. They stop being harmless the moment local
        // reads open up, because that removes the braces. Measured on the experimental read-opening:
        // `perl -pe 's/a/b/' /etc/shadow` — a MUST-DENY composition invariant — auto-approved on
        // macOS, because the node carrying `/etc/shadow` is `os = ["linux"]`.
        //
        // An `os` list is a statement about where a path is MEANINGFUL. That is a reasonable thing
        // to record for an admit (a case-variant of `/tmp` really is a different directory on a
        // case-sensitive volume); for a shield it is a reason to deny more, never less.
        if self.role.reads_secret {
            return true;
        }
        match &self.os {
            None => true,
            Some(list) => list.iter().any(|o| o == current_os()),
        }
    }
}

#[cfg(test)]
thread_local! {
    static OS_OVERRIDE: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// Run `f` with the platform forced (tests only): lets the scenario suite exercise BOTH the
/// linux and macOS region sets on any host, instead of `cfg`-gating half of them away.
#[cfg(test)]
pub(crate) fn with_os<T>(os: &'static str, f: impl FnOnce() -> T) -> T {
    struct Reset(Option<&'static str>);
    impl Drop for Reset {
        fn drop(&mut self) {
            OS_OVERRIDE.with(|c| c.set(self.0));
        }
    }
    let _reset = Reset(OS_OVERRIDE.with(|c| c.replace(Some(os))));
    f()
}

pub(crate) fn current_os() -> &'static str {
    #[cfg(test)]
    if let Some(o) = OS_OVERRIDE.with(std::cell::Cell::get) {
        return o;
    }
    std::env::consts::OS
}

struct Regions {
    nodes: Vec<Node>,
    worktree: Role,
    unknown: Role,
}

fn parse_locus(s: &str) -> LocalLocus {
    LocalLocus::from_term(s).unwrap_or_else(|| panic!("regions: unknown locus rung `{s}`"))
}

static REGIONS: LazyLock<Regions> = LazyLock::new(|| {
    let src = include_str!("../../../regions/default.toml");
    let file: RegionsFile = toml::from_str(src).expect("regions/default.toml is invalid TOML");

    let role_of = |name: &str| -> Role {
        let def = file.role.get(name).unwrap_or_else(|| panic!("regions: role `{name}` is not defined"));
        let write_locus = parse_locus(&def.write_locus);
        Role {
            read_locus: parse_locus(&def.read_locus),
            write_locus,
            // Absent → the same rung as the write face. The two only diverge under a grant, or
            // where a role states the rebind face explicitly.
            rebind_locus: def.rebind_locus.as_deref().map(parse_locus).unwrap_or(write_locus),
            reads_secret: def.reads_secret,
            frozen: match def.frozen.as_deref() {
                None => Frozen::Nothing,
                Some("rebind") => Frozen::Rebind,
                Some("write") => Frozen::Write,
                Some(other) => {
                    panic!("regions: role `{name}` has unknown frozen face `{other}` (known: rebind, write)")
                }
            },
        }
    };

    // ONE node per declaration. An earlier pass generated an absolute twin for every `~/` node so
    // that `/Users/you/.config` would match `~/.config`. That was the right observation at the
    // wrong layer: `canonicalize` already folds an absolute home path to `~`, and `classify_region`
    // now calls it, so the twins did a job the choke point does — while doubling the table and
    // pinning it to whatever `$HOME` happened to be when the `LazyLock` first ran.
    let nodes = file
        .region
        .iter()
        .map(|r| {
            let role = role_of(&r.role);
            Node { matcher: Matcher::from_path(&r.path), role, os: r.os.clone(), fold: role_is_protective(&role) }
        })
        .collect();

    Regions { nodes, worktree: role_of("worktree"), unknown: role_of("unknown") }
});

// ── User trust grants ──────────────────────────────────────────────────────────────────────
// A user WIDENS the default classification for directories they own by listing them in
// `~/.config/safe-chains.toml`. A grant admits reads and/or writes under a subtree — the
// read/write asymmetry is the point (`read = true, write = false` = a readable-but-not-written
// install dir). Grants only ever widen, are user-level only (never a repo file — an agent
// could drop one to escalate), and NEVER override a secret carve-out (`~/.ssh/id_rsa` stays
// denied even under a `~/` grant).

/// Where a grant came from. Only a grant the user wrote FOR safe-chains may name a credential
/// store: a `Read(~/.ssh/**)` rule in `~/.claude/settings.json` was written to answer Claude's
/// permission prompt, and does not say the user wants every command touching `~/.ssh` auto-approved
/// here. Borrowing those rules is a convenience, and it stops short of the expensive case.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum GrantSource {
    UserConfig,
    Derived,
}

pub(super) struct Grant {
    pub(super) matcher: Matcher,
    pub(super) read: bool,
    pub(super) write: bool,
    pub(super) source: GrantSource,
}

#[cfg(not(test))]
fn load_user_grants() -> Vec<Grant> {
    if std::env::var_os("SAFE_CHAINS_NO_LOCAL").is_some() {
        return Vec::new();
    }
    let Some(home) = crate::process_home::var_os().map(std::path::PathBuf::from) else {
        return Vec::new();
    };
    let mut grants = Vec::new();
    if let Ok(src) = std::fs::read_to_string(home.join(".config/safe-chains.toml")) {
        grants.extend(
            crate::registry::user_schema::validate_user_config(&src)
                .map(|f| f.grant)
                .unwrap_or_default()
                .into_iter()
                .flat_map(|g| {
                    grant_matchers(&g.path).into_iter().map(move |m| Grant {
                        matcher: m,
                        read: g.read,
                        write: g.write,
                        source: GrantSource::UserConfig,
                    })
                }),
        );
    }
    if crate::claude_config_trusted() {
        grants.extend(claude_settings_read_grants(&home));
    }
    grants
}

/// A Claude Code `Read(<pattern>)` permission rule translated into a grant-path prefix — or
/// `None` when the pattern can't be a clean prefix. Only ABSOLUTE (`//…`) and HOME (`~/…`)
/// patterns become grants: a relative / gitignore-style rule describes a workspace-local read
/// that is already auto-approved, so there is nothing to widen. The result is trimmed to a
/// glob-free prefix; a mid-path glob (`//Users/*/x`) or a bare filesystem/home root is refused
/// (fail closed — a "read anything" harness rule does not turn into a filesystem free pass; the
/// user can still grant that explicitly in `~/.config/safe-chains.toml`).
fn translate_read_pattern(inner: &str) -> Option<String> {
    let inner = inner.trim();
    let base = if let Some(rest) = inner.strip_prefix("//") {
        format!("/{rest}")
    } else if inner == "~" || inner.starts_with("~/") {
        inner.to_string()
    } else {
        return None;
    };
    // Strip a trailing directory glob; remember we did, so the grant becomes a subtree Prefix
    // (trailing slash) rather than an Exact single-path match — see `Matcher::from_path`.
    let mut prefix = base.as_str();
    let mut had_glob = false;
    while let Some(p) = prefix.strip_suffix("/**").or_else(|| prefix.strip_suffix("/*")) {
        prefix = p;
        had_glob = true;
    }
    let prefix = prefix.strip_suffix('/').unwrap_or(prefix);
    if prefix.contains(['*', '?']) || prefix.is_empty() || prefix == "/" || prefix == "~" {
        return None;
    }
    Some(if had_glob { format!("{prefix}/") } else { prefix.to_string() })
}

/// Grant-path prefixes derived from `Read(...)` allow-rules in a Claude Code `settings.json`
/// body. Only `permissions.allow` is consulted — the same trusted field the command allowlist
/// reads (see `allowlist.rs`).
fn claude_read_grant_paths(settings_json: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(settings_json) else {
        return Vec::new();
    };
    let Some(arr) = value.get("permissions").and_then(|v| v.get("allow")).and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|e| e.as_str())
        .filter_map(|entry| entry.strip_prefix("Read(").and_then(|s| s.strip_suffix(')')))
        .filter_map(translate_read_pattern)
        .collect()
}

/// Read-only grants sourced from `~/.claude/settings.json`. Only the user-global home settings
/// are trusted; a project's `.claude/settings.json` lives in the tree the agent edits and is
/// never read (mirrors `allowlist.rs`).
fn claude_settings_read_grants(home: &std::path::Path) -> Vec<Grant> {
    let Ok(src) = std::fs::read_to_string(home.join(".claude/settings.json")) else {
        return Vec::new();
    };
    claude_read_grant_paths(&src)
        .into_iter()
        .flat_map(|p| {
            grant_matchers(&p)
                .into_iter()
                .map(|m| Grant { matcher: m, read: true, write: false, source: GrantSource::Derived })
        })
        .collect()
}

/// The matcher(s) for a grant path: the path as written, PLUS the other spelling of a home path
/// so a `~/` grant and a `/Users/you/` grant both cover a home file however the agent spells it.
fn grant_matchers(path: &str) -> Vec<Matcher> {
    let mut out = vec![Matcher::from_path(&as_subtree(path))];
    if let Some(rest) = path.strip_prefix('~') {
        if let Some(home) = spelled_home() {
            out.push(Matcher::from_path(&as_subtree(&format!("{}{rest}", home.as_str()))));
        }
    } else if let Some(home) = spelled_home()
        && let Some(rest) = Spelled::of(path).after(&home)
    {
        out.push(Matcher::from_path(&as_subtree(&format!("~{rest}"))));
    }
    out
}

/// A grant path in subtree form: `~/.ssh` covers `~/.ssh/id_rsa`, not just the directory entry.
///
/// Without this a grant written the natural way is nearly inert. `Matcher::from_path` reads a path
/// with no trailing slash as `Exact`, which matches the directory itself and nothing inside it, so
/// `path = "~/projects"` would grant only `~/projects` while `path = "~/projects/"` granted the
/// tree. Nobody means the first. A `Prefix` still matches the bare directory too, so the stricter
/// reading is not lost, and a `*` path keeps its `StringPrefix` form.
fn as_subtree(path: &str) -> String {
    if path.ends_with('*') || path.ends_with('/') { path.to_string() } else { format!("{path}/") }
}

#[cfg(not(test))]
pub(super) static USER_GRANTS: LazyLock<Vec<Grant>> = LazyLock::new(load_user_grants);

#[cfg(test)]
thread_local! {
    pub(super) static TEST_GRANTS: std::cell::RefCell<Vec<Grant>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Run `f` with the given grants active (tests only): `(path, read, write)`. These carry
/// user-config semantics, so they may name a credential store; `with_derived_grants` is the
/// borrowed-from-another-tool flavor that may not.
#[cfg(test)]
pub(crate) fn with_grants<T>(grants: &[(&str, bool, bool)], f: impl FnOnce() -> T) -> T {
    with_grants_of_kind(grants, GrantSource::UserConfig, f)
}

/// Run `f` with grants that came from another tool's config (tests only) — read-only in practice,
/// and never able to name a credential store.
#[cfg(test)]
pub(crate) fn with_derived_grants<T>(grants: &[(&str, bool, bool)], f: impl FnOnce() -> T) -> T {
    with_grants_of_kind(grants, GrantSource::Derived, f)
}

/// Run `f` with the user's own grants and borrowed ones active together (tests only), as the real
/// binary has them: the user's first, the borrowed appended after.
#[cfg(test)]
pub(crate) fn with_user_and_derived_grants<T>(user: &[(&str, bool, bool)], derived: &[(&str, bool, bool)], f: impl FnOnce() -> T) -> T {
    let parsed = [(user, GrantSource::UserConfig), (derived, GrantSource::Derived)]
        .into_iter()
        .flat_map(|(grants, source)| {
            grants
                .iter()
                .flat_map(move |&(p, read, write)| grant_matchers(p).into_iter().map(move |m| Grant { matcher: m, read, write, source }))
        })
        .collect();
    TEST_GRANTS.with(|g| *g.borrow_mut() = parsed);
    let out = f();
    TEST_GRANTS.with(|g| g.borrow_mut().clear());
    out
}

#[cfg(test)]
fn with_grants_of_kind<T>(grants: &[(&str, bool, bool)], source: GrantSource, f: impl FnOnce() -> T) -> T {
    let parsed = grants
        .iter()
        .flat_map(|&(p, read, write)| grant_matchers(p).into_iter().map(move |m| Grant { matcher: m, read, write, source }))
        .collect();
    TEST_GRANTS.with(|g| *g.borrow_mut() = parsed);
    let out = f();
    TEST_GRANTS.with(|g| g.borrow_mut().clear());
    out
}

/// The most-specific grant matching `path`, as `(read, write)`.
///
/// `secret_root`, when set, is the root of the credential-store node covering `path`, and switches
/// on the NAMING test: a grant reaches a secret only if it names it, meaning the grant's own root
/// sits at or below that node's root. `~/.ssh` and `~/.ssh/known_hosts` name `~/.ssh`; `~/` does
/// not. Someone who grants a path inside a store has decided about the store as surely as someone
/// who grants the store itself.
///
/// The hidden-component rule below cannot stand in for this. It only covers stores that are
/// dot-prefixed, and most are not — `/etc/shadow`, `/root`, `~/Library/Keychains`,
/// `~/Library/Messages` and every browser profile under `Application Support` all have dot-free
/// remainders, so without the naming test a `~/Library/` grant would silently unlock Keychains,
/// Safari history and Messages.
fn best_grant(path: &str, secret_root: Option<&str>) -> Option<(bool, bool)> {
    let pick = |grants: &mut dyn Iterator<Item = &Grant>| {
        grants
            .filter_map(|g| {
                let spec = g.matcher.specificity(path, false)?;
                if let Some(root) = secret_root {
                    if g.source != GrantSource::UserConfig {
                        return None;
                    }
                    // Grants never fold case, so the root is computed unfolded here too; a grant
                    // covers the spelling it names (see `role_is_protective`).
                    let grant_root = g.matcher.root_in(path, false)?;
                    if !at_or_below(&grant_root, root) {
                        return None;
                    }
                }
                // A grant never widens a hidden file/dir it happened to sweep up (`~/` grant vs
                // `~/.git-credentials`); grant the dotdir explicitly to reach inside it.
                (!has_hidden_component(g.matcher.remainder(path))).then_some((spec, g.read, g.write))
            })
            .fold(None, grant_faces::merge)
            .map(|(_, r, w)| (r, w))
    };
    #[cfg(test)]
    {
        TEST_GRANTS.with(|g| hypothetical::with_extra(|extra| pick(&mut g.borrow().iter().chain(extra))))
    }
    #[cfg(not(test))]
    {
        hypothetical::with_extra(|extra| pick(&mut USER_GRANTS.iter().chain(extra)))
    }
}

/// Widen `base` by a matching user grant. Each face is admitted only if the grant grants it —
/// `read`/`write` are independent.
///
/// A grant covers what it NAMES. That is the whole rule, and a credential store is not an
/// exception to it: a grant naming `~/.ssh` reaches `~/.ssh`, a grant on `~/` does not (the naming
/// test lives in `best_grant`). Forcing a user to acknowledge that they meant it is not this
/// program's job; declining to let a grant reach somewhere it never mentioned is.
///
/// Faces that stay frozen regardless of naming, because granting them forfeits the ability to
/// enforce anything afterwards:
///   - `frozen = "write"` — safe-chains' own config and the harness settings file it reads
///     permissions from. An agent that can write one can decide what gets approved next.
///   - `frozen = "rebind"` — the directories those files live in. Writing a file INTO `~/.config`
///     is ordinary; replacing `~/.config` itself points the trust root somewhere else.
///   - `system-integrity` — `/etc/passwd`, `/etc/sudoers`, `/etc/pam.d`, the loader and boot. These
///     decide who may log in and what they may do, so a write there is compromise-complete.
///
/// All stay READABLE by a naming grant; it is only the writing face that cannot be handed over.
fn apply_grant(path: &str, base: Role) -> Role {
    // Fail closed: a secret role whose node we cannot locate gets no grant at all, rather than
    // falling through to the un-named case.
    let secret_root = if base.reads_secret {
        match secret_node_root(path) {
            Some(root) => Some(root),
            None => return base,
        }
    } else {
        None
    };
    let Some((read, write)) = best_grant(path, secret_root.as_deref()) else {
        return base;
    };
    Role {
        read_locus: if read { base.read_locus.min(LocalLocus::WorktreeTrusted) } else { base.read_locus },
        write_locus: if write && base.write_grantable() { base.write_locus.min(LocalLocus::Worktree) } else { base.write_locus },
        rebind_locus: if write && base.rebind_grantable() { base.rebind_locus.min(LocalLocus::Worktree) } else { base.rebind_locus },
        // A READ grant that NAMED the store clears the shield for it. Without this the grant moved
        // the locus and nothing else, so `[[grant]] path = "~/.ssh", read = true` still refused —
        // `secret · reads` is admitted by no level below yolo, so the flag alone decided it. The
        // user's first lever did nothing and nothing said why, which is the symptom this fixes.
        //
        // Reaching here already proves the grant named the store rather than sweeping it up:
        // `best_grant` returns None unless the grant root is `at_or_below` the shielded node AND
        // the remainder carries no hidden component, so a `~/` grant cannot clear `~/.ssh` — it is
        // ABOVE the node, not at or inside it. That is the rule the hidden-file carve-out already
        // states in its own comment: "grant such a directory explicitly to reach inside it."
        //
        // Only the READ face. A grant that says `read = true` says nothing about writing, and the
        // write faces stay behind `write_grantable`/`rebind_grantable`, which is where `pinned`
        // keeps its blanket refusal — safe-chains' own config stays un-grantable however
        // specifically it is named, because that risk is to the mechanism rather than to the
        // user's data.
        //
        // The user config is the trust root: user-owned and unwritable by an agent. A grant typed
        // there IS the statement of intent, which is why an extra `acknowledge` field was rejected
        // as ceremony rather than safety.
        reads_secret: base.reads_secret && !read,
        frozen: base.frozen,
    }
}

/// The role for a placed path: its name rules are asked of the place it lands and of the way it was
/// spelled, and the worse answer stands. A link can add a refusal for the name it was given, and
/// never take one away for the place it leads.
pub(crate) fn classify_region(placed: &crate::pathctx::Placed) -> Role {
    let landed = classify_text(placed.judged());
    if placed.spelled() == placed.judged() { landed } else { landed.worse(classify_text(placed.spelled())) }
}

/// The role for `path` as text. Most-specific applicable node wins; ties break toward the more
/// restrictive role (higher write locus, then read locus). No match is fail-closed: an absolute or
/// home path is `unknown` (deny), a relative one is `worktree`. Then a user trust grant may widen
/// the result. `path` is expected already resolved and past the `$`/`..` guard.
pub(crate) fn classify_text(path: &str) -> Role {
    // Canonicalized HERE, at the choke point, rather than by each caller. `classify_pinned` did it
    // and the other two callers did not, so `names_credential_store` and `frozen_write_kind` judged
    // raw spellings: `/Users/you/.config` and `~/.config/` are the same directory, and only the
    // enforcement path knew it. Enforcement was never wrong, but the NUDGE was, which is how a
    // denial for one reason came out explained as another.
    let path = &super::locus::canonicalize(path);
    let role = scratchpad_role(path).unwrap_or_else(|| apply_grant(path, base_region(path)));
    metadata::frozen_metadata_wins(path, role)
}

/// This session's SCRATCHPAD — the harness's own per-session working directory — earns
/// `sandbox-scope`: a trusted working area that is not the worktree.
///
/// Why a distinct rung rather than just `temp`: the scratchpad is where an agent stages its OWN
/// work (a generated script, an extracted archive, intermediate data). Classified `temp` it is read-
/// and write-able but **not executable**, because `temp` sits BELOW the execute clause's
/// `>= sandbox-scope` floor — the floor that (correctly) treats `/tmp/x.sh` as downloaded, foreign
/// code. That floor is right for anonymous `/tmp` and wrong for the agent's own workspace, and
/// `sandbox-scope` is precisely the rung the level model reserved for "trusted, not the worktree"
/// (levels/default.toml, the executor-origin band). So a recognized scratchpad becomes runnable
/// while every other `/tmp` path stays foreign.
///
/// Recognition is anchored on the unforgeable session id, never on a guessable layout — see
/// `pathctx::in_session_scratchpad` for why that is both safe and durable. This runs BEFORE the
/// region table so the scratchpad is not first captured by the generic `/tmp` node; it deliberately
/// does NOT bypass anything else, because a non-matching path falls straight through to the normal
/// classification.
fn scratchpad_role(path: &str) -> Option<Role> {
    crate::pathctx::in_session_scratchpad(path).then_some(Role {
        read_locus: LocalLocus::SandboxScope,
        write_locus: LocalLocus::SandboxScope,
        rebind_locus: LocalLocus::SandboxScope,
        reads_secret: false,
        frozen: Frozen::Nothing,
    })
}

/// The credential-store node covering `path`, if any. Shared by `base_region` (which wants the
/// role) and `apply_grant` (which wants the root the naming test compares against) so the two can
/// never disagree about which node is in play.
fn secret_node(path: &str) -> Option<&'static Node> {
    home_spelling::shield_spellings(path).into_iter().find_map(|p| {
        REGIONS
            .nodes
            .iter()
            .filter(|n| n.applies_here() && n.role.reads_secret)
            .find(|n| n.matcher.specificity(&p, n.fold && current_os() == "macos").is_some())
    })
}

/// The root the naming test compares a grant against: the DEEPEST matching credential-store node.
///
/// Deepest, not first-declared. A path can match more than one secret node (`/root/.ssh/id_rsa`
/// matches both the `/root/` prefix and the `.ssh` segment), and the deeper root is the safer
/// choice because it demands a more specific grant to name it. Taking whichever node the table
/// happened to declare first would let a shallower root govern a store nested inside it, which is
/// the failure the naming test exists to prevent. Today the segment nodes are declared first and
/// happen to give the deeper root; that is an accident of file order, not a property to rely on.
fn secret_node_root(path: &str) -> Option<String> {
    let fold_shields = current_os() == "macos";
    home_spelling::shield_spellings(path)
        .iter()
        .flat_map(|p| {
            REGIONS
                .nodes
                .iter()
                .filter(|n| n.applies_here() && n.role.reads_secret)
                .filter_map(move |n| n.matcher.root_in(p, n.fold && fold_shields))
        })
        .max_by_key(|r| (r.split('/').count(), r.len()))
}

fn base_region(path: &str) -> Role {
    let r = &*REGIONS;
    // macOS's default filesystem (APFS) is case-insensitive, so `~/.AWS` and `.GIT/hooks` name the
    // same files as `~/.aws`/`.git` — a shield must fire on the case-variant too. Admit nodes are
    // never folded (a case-variant of `/tmp` on a case-sensitive volume is a different dir).
    // Best-effort by OS, not by volume: safe-chains never inspects the filesystem (§0.2, TOCTOU), so
    // a NON-default case-insensitive Linux mount (ext4 `casefold`, ciopfs, vfat) is not covered, and
    // a case-sensitive macOS volume over-denies a genuinely-distinct `.GIT` (fail-safe). Matching the
    // OS is the honest proxy for the default case.
    let fold_shields = current_os() == "macos";

    // A SECRET-BEARING region wins outright, before specificity is considered at all.
    //
    // Specificity ranks exact ≫ prefix ≫ segment, so ANY subtree admit outranks the shield's
    // segment match however deep the shield sits. Adding read-admits for package content made that
    // concrete: `/usr/share/.ssh/id_rsa` was approved, because `/usr/share/` is a prefix and
    // `.ssh` is only a segment. The shield's whole purpose is to be un-widenable — `apply_grant`
    // already refuses to let a grant reach through it, and an admit node must not either.
    //
    // This is the same failure that retired the previous admit map: a broad prefix quietly
    // swallowing something sensitive underneath it.
    if let Some(node) = secret_node(path) {
        return node.role;
    }
    if let Some(role) = unicode_spelling::shield_role(path) {
        return role;
    }

    let mut best: Option<(usize, Role)> = None;
    for node in &r.nodes {
        if !node.applies_here() {
            continue;
        }
        let Some(spec) = node.matcher.specificity(path, node.fold && fold_shields) else {
            continue;
        };
        let take = match best {
            None => true,
            Some((bs, br)) => spec > bs || (spec == bs && more_restrictive(node.role, br)),
        };
        if take {
            best = Some((spec, node.role));
        }
    }
    if let Some((_, role)) = best {
        return role;
    }
    if path.starts_with('/') || path.starts_with('~') {
        // A specific region (credential shield, .git freeze) already won above; only a path matching
        // NOTHING reaches here. If it is a SIBLING of the workspace, it earns `adjacent` (a peer
        // project) rather than the `unknown`/machine deny — the co-located-repo pattern.
        //
        // Order is load-bearing. Home comes AFTER adjacency: expressed instead as a `~/` node in the
        // region table it matched by subtree specificity up in the loop above and SHADOWED the
        // sibling test, so every peer project (which lives under `$HOME` too) stopped being
        // `adjacent` and `touch ../branchdiff/x` began denying. Sibling-ness is structural; home is
        // the fallback for whatever under `$HOME` is neither.
        adjacent_role(path)
            .or_else(|| other_user_home_role(path))
            .or_else(|| home_role(path))
            .unwrap_or(r.unknown)
    } else {
        r.worktree
    }
}

/// ANOTHER user's home (`~root`, `~alice`): shielded, exactly like a credential store.
///
/// Checked before `home_role` and stated as a secret rather than left to the locus, because the
/// locus is what opens up: with local reads admitted to `<= machine`, `~root/.bashrc` would
/// otherwise become an ordinary readable file. `/root/` is already a declared shield and this is the
/// same claim by a different spelling — a home that is not ours is private data whatever its rung.
fn other_user_home_role(path: &str) -> Option<Role> {
    // `~` and `~/…` are OUR home; `~name` / `~name/…` is someone else's.
    let tilde_named = path.strip_prefix('~').is_some_and(|r| !r.is_empty() && !r.starts_with('/'));
    (tilde_named || absolute_other_home(path)).then_some(Role {
        read_locus: LocalLocus::Machine,
        write_locus: LocalLocus::Machine,
        rebind_locus: LocalLocus::Machine,
        reads_secret: true,
        frozen: Frozen::Nothing,
    })
}

/// Anything under `$HOME` that matched no node and is not a sibling: readable, not writable.
///
/// This is the first production construction site `LocalLocus::User` has ever had. The rung was
/// defined (`User => "user", // ~, keychain`) and the level ladder was authored against it, but no
/// path ever resolved to it — every `~` path fell through to `unknown` and so to `machine`, the same
/// rung as `/etc/hosts`. Three authoring assertions passed while describing behaviour production
/// could not reach, and "read all of `~`, write none of it" was inexpressible because both halves
/// were the same term.
/// DOTFILES are included. `~/.zshrc`, `~/.gitconfig` and a tool's config under `~/.config` are
/// ordinary reads, and excluding them was never what protected the credential-bearing ones: an
/// excluded path falls through to `unknown` → `machine`, and `machine` reads are exactly what the
/// read policy admits. Measured before the shield was extended: `cat ~/.git-credentials` ALLOWED,
/// indistinguishable from `~/.zshrc`.
///
/// What protects those files is the shield NAMING them — `.git-credentials`, `.npmrc`, `.pypirc`,
/// `.pgpass`, `.my.cnf`, `.dockercfg`, the cargo/gem/maven/gradle/composer token files — and the
/// shield wins outright in `base_region`, before specificity is considered at all. That is why the
/// dotfile research had to land first and this exclusion could then go.
///
/// The residual risk is stated rather than hidden: the shield is an enumeration, so a tool that
/// invents a new credential dotfile is readable until someone declares it. That is the accepted
/// shape of the one denylist this project keeps.
fn home_role(path: &str) -> Option<Role> {
    if path != "~" && !path.starts_with("~/") {
        return None;
    }
    Some(Role {
        read_locus: LocalLocus::User,
        write_locus: LocalLocus::Machine,
        rebind_locus: LocalLocus::Machine,
        reads_secret: false,
        frozen: Frozen::Nothing,
    })
}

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
fn adjacent_role(path: &str) -> Option<Role> {
    matches!(peer_kind(path), PeerKind::Ordinary).then_some(Role {
        read_locus: LocalLocus::Adjacent,
        write_locus: LocalLocus::Adjacent,
        rebind_locus: LocalLocus::Adjacent,
        reads_secret: false,
        frozen: Frozen::Nothing,
    })
}

/// Every region PATH the model declares, straight from `regions/default.toml`. Test-only, and it
/// exists so the abstraction-soundness property draws its witnesses from the region table rather
/// than from a hand-picked list: a newly-protected path becomes a witness the moment it is
/// declared, without anyone remembering to extend a corpus.
#[cfg(test)]
pub(crate) fn declared_region_paths() -> Vec<String> {
    let src = include_str!("../../../regions/default.toml");
    let file: RegionsFile = toml::from_str(src).expect("regions/default.toml is invalid TOML");
    file.region.into_iter().map(|r| r.path).collect()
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

/// Whether `path` may be a peer of the workspace, or a file in one, with the path, the workspace
/// and the home each spelled any way macOS opens them. [`peer_kind`] admits, so it reads them as
/// written; this is for refusing.
pub(crate) fn may_be_a_peer(path: &str) -> bool {
    let (Some(home), crate::pathctx::Root::Known(root)) = (crate::pathctx::home_dir(), crate::pathctx::root()) else {
        return false;
    };
    let any_home = AnyCase::of(&home);
    let root = AnyCase::of(root.trim_end_matches('/'));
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
        && !protection::dot_disqualified_rel(workspace, &Spelled::of(&home))
}

fn more_restrictive(a: Role, b: Role) -> bool {
    (a.write_locus, a.read_locus) > (b.write_locus, b.read_locus)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_region_file_compiles_and_defaults_exist() {
        // forces the LazyLock; panics here if the TOML is malformed or a role is undefined
        let _ = classify_text("/etc/hosts");
        assert_eq!(classify_text("relative/file.txt").write_locus, LocalLocus::Worktree);
        assert_eq!(classify_text("/some/unmapped/path").write_locus, LocalLocus::Machine);
        assert_eq!(classify_text("/some/unmapped/path").read_locus, LocalLocus::Machine);
    }

    #[test]
    fn system_integrity_substrate_write_worst_cases_above_machine() {
        // Identity/auth files (cross-platform): readable as ordinary machine config, but a WRITE
        // worst-cases to system-integrity (above machine → above local-admin, yolo-only). The
        // loader/boot regions are `os = ["linux"]`, so they're not asserted here (this test is
        // platform-portable); their routing is the same role.
        for p in ["/etc/passwd", "/etc/group", "/etc/sudoers", "/etc/sudoers.d/pkg", "/etc/pam.d/sshd"] {
            assert_eq!(classify_text(p).write_locus, LocalLocus::SystemIntegrity, "write {p}");
            assert_eq!(classify_text(p).read_locus, LocalLocus::Machine, "read {p}");
        }
        // Ordinary /etc app config is NOT the trust substrate — it stays machine (unknown → machine).
        assert_eq!(classify_text("/etc/nginx/nginx.conf").write_locus, LocalLocus::Machine, "ordinary /etc stays machine");
        assert_eq!(classify_text("/usr/local/bin/tool").write_locus, LocalLocus::Machine, "/usr/local is admin-managed, stays machine");
    }

    /// The sibling-workspace (`adjacent`) classifier and its guards — the edge cases that make it
    /// safe rather than a home-wide hole.
    #[test]
    fn adjacent_sibling_classification() {
        use crate::pathctx::{PathCtx, enter};
        let ws = |root: &str, path: &str| {
            let _g = enter(PathCtx::new(Some(root.to_string()), crate::pathctx::Root::Known(root.to_string()), None));
            classify_text(path)
        };
        const WS: &str = "~/projects/safe-chains";

        // A sibling's ORDINARY files → adjacent (peer project the agent reaches into).
        assert_eq!(ws(WS, "~/projects/branchdiff/src/main.rs").read_locus, LocalLocus::Adjacent);
        assert_eq!(ws(WS, "~/projects/branchdiff/src/main.rs").write_locus, LocalLocus::Adjacent);
        assert_eq!(ws(WS, "~/projects/notes.txt").read_locus, LocalLocus::Adjacent, "a file peer to the workspace dir");

        // A sibling's HIDDEN files are ordinary peer content now — the dot-shield is gone, and what
        // stops a peer's secrets is the credential shield (segment-matched, any depth). `.env` is
        // one the shield does NOT name, so it reads exactly as the same file in the workspace the
        // agent is rooted at already does.
        assert_eq!(ws(WS, "~/projects/branchdiff/.env").read_locus, LocalLocus::Adjacent, "peer .env reads as peer content");
        // `.npmrc` WAS in that category and is not any more: it was added to the shield on
        // 2026-08-15 because it carries `_authToken`, and a project-local copy carries the same one
        // as the home copy. Segment-matched, so the peer's is shielded too — the deliberate
        // over-denial the shield header describes.
        assert_eq!(ws(WS, "~/projects/branchdiff/.npmrc").read_locus, LocalLocus::Machine, "peer .npmrc is a token file, not peer content");
        assert_eq!(ws(WS, "~/projects/branchdiff/.ssh/id_rsa").read_locus, LocalLocus::Machine, "the shield still bites in a peer");
        // The .git WRITE freeze is a separate guard and is unaffected by dropping the dot-shield.
        assert_eq!(
            ws(WS, "~/projects/branchdiff/.git/hooks/pre-commit").write_locus,
            LocalLocus::WorktreeTrusted,
            "peer .git hook stays frozen"
        );

        // THE danger case: a workspace at `~/work` (depth 1) must NOT make `~/.ssh` / `~/x` siblings.
        assert_ne!(ws("~/work", "~/.ssh/id_rsa").read_locus, LocalLocus::Adjacent, "~/.ssh is never adjacent");
        assert_ne!(ws("~/work", "~/other-notes.txt").read_locus, LocalLocus::Adjacent, "depth-1 workspace has no siblings");
        // …nor a workspace at `~` itself (depth 0).
        assert_ne!(ws("~", "~/anything.txt").read_locus, LocalLocus::Adjacent);

        // A COUSIN (different parent) is not adjacent.
        assert_ne!(ws(WS, "~/other/thing.txt").read_locus, LocalLocus::Adjacent, "different parent → not a sibling");
        // A prefix-collision sibling name is a real sibling (peer dir), not the workspace.
        assert_eq!(ws(WS, "~/projects/safe-chains-fork/x").read_locus, LocalLocus::Adjacent);
        // The workspace's own absolute spelling is not "adjacent" (it's the workspace).
        assert_ne!(ws(WS, "~/projects/safe-chains/x").read_locus, LocalLocus::Adjacent);

        // A workspace OUTSIDE $HOME (e.g. /opt) gets no adjacency — conservative.
        assert_ne!(ws("/opt/app", "/opt/other/x").read_locus, LocalLocus::Adjacent);

        // No workspace context → no adjacency (fail-closed).
        assert_ne!(classify_text("~/projects/branchdiff/src/main.rs").read_locus, LocalLocus::Adjacent);

        // A workspace under a hidden state dir (e.g. ~/.purview/upkeep/foo/workspace) has no adjacent peers,
        // while ~/.worktrees/<name> keeps peer adjacency.
        assert_ne!(ws("~/.purview/upkeep/foo-deps/workspace", "~/.purview/upkeep/foo-deps/recheck").write_locus, LocalLocus::Adjacent);
        assert_eq!(ws("~/.worktrees/a", "~/.worktrees/b/src/lib.rs").write_locus, LocalLocus::Adjacent);
    }

    /// A peer project's HIDDEN files are ordinary peer content now, and the credential shield is
    /// what still stops the secrets.
    ///
    /// The dot-shield used to freeze every hidden component under a peer. Two weeks of real use
    /// said it fired overwhelmingly on committed project content — `.github/workflows`, `.vscode`,
    /// `.cargo/config.toml` — while everything it was reaching for is NAMED by the credential
    /// shield, which is segment-matched and bites at any depth in any project. It was a second,
    /// structural vote on secrecy over a shield that already names what is secret.
    #[test]
    fn a_peers_hidden_files_are_adjacent_and_the_shield_still_holds() {
        use crate::pathctx::{PathCtx, enter};
        let at = |root: &str, path: &str| {
            let _g = enter(PathCtx::new(Some(root.to_string()), crate::pathctx::Root::Known(root.to_string()), None));
            classify_text(path).read_locus
        };
        const WS: &str = "~/projects/safe-chains";

        // Hidden peer content is adjacent — the same rung its ordinary source has.
        for p in [
            "~/projects/branchdiff/.github/workflows/ci.yml", "~/projects/branchdiff/.vscode/settings.json",
            "~/projects/branchdiff/.cargo/config.toml", "~/projects/branchdiff/.env", "~/projects/branchdiff/sub/.config/app.toml",
        ] {
            assert_eq!(at(WS, p), LocalLocus::Adjacent, "hidden peer content should be adjacent: {p}");
        }
        // Ordinary peer source is unchanged.
        assert_eq!(at(WS, "~/projects/branchdiff/src/main.rs"), LocalLocus::Adjacent);

        // The SHIELD is what still refuses, at any depth, in a peer as anywhere else. This is the
        // half that must never regress: removing the dot rule leaned the whole guarantee onto it.
        for p in [
            "~/projects/branchdiff/.ssh/id_rsa", "~/projects/branchdiff/.aws/credentials", "~/projects/branchdiff/a/b/c/.netrc",
            "~/projects/branchdiff/deep/.gnupg/secring.gpg",
        ] {
            assert_eq!(at(WS, p), LocalLocus::Machine, "the credential shield must still bite: {p}");
        }
        // A cousin under a different parent is still not a peer at all.
        assert_ne!(at(WS, "~/other/notes.txt"), LocalLocus::Adjacent);
    }

    #[test]
    fn most_specific_wins() {
        // the .ssh SEGMENT shield fires at any depth/spelling and reads_secret
        let ssh = classify_text("~/.ssh/id_rsa");
        assert_eq!(ssh.read_locus, LocalLocus::Machine);
        assert!(ssh.reads_secret);
        assert!(classify_text("myproj/.ssh/id_rsa").reads_secret, "segment bites a relative spelling too");
        // ~/notes matches no node → the home fallback → `user`, and NOT writable.
        assert_eq!(classify_text("~/notes.txt").read_locus, LocalLocus::User);
        assert_eq!(classify_text("~/notes.txt").write_locus, LocalLocus::Machine);
        // ...while another user's home is shielded rather than merely far away.
        assert!(classify_text("~root/.bashrc").reads_secret, "another user's home is private");
    }

    #[test]
    fn in_project_trusted_files_read_but_do_not_write() {
        let git = classify_text(".git/config");
        assert_eq!(git.read_locus, LocalLocus::WorktreeTrusted, "read is admitted at read-local");
        assert_eq!(git.write_locus, LocalLocus::WorktreeTrusted, "above the worktree write ceiling → frozen");
    }

    #[test]
    fn every_vcs_metadata_dir_is_write_frozen_at_any_depth() {
        for dir in [".git", ".jj", ".hg", ".sl"] {
            for path in [
                format!("{dir}/config"),
                format!("{dir}/repo/config.toml"),
                format!("./{dir}/hooks/pre-commit"),
                format!("sub/{dir}/hgrc"),
                dir.to_string(),
            ] {
                let r = classify_text(&path);
                assert_eq!(r.write_locus, LocalLocus::WorktreeTrusted, "{path} must be write-frozen");
                assert!(r.read_locus <= LocalLocus::WorktreeTrusted, "{path} stays readable");
            }
        }
        assert_eq!(classify_text("src/jj/config.toml").write_locus, LocalLocus::Worktree, "a plain dir named like one is not");
    }

    #[test]
    fn user_grant_widens_read_and_write() {
        with_grants(&[("~/projects/", true, true)], || {
            let r = classify_text("~/projects/other/src/main.rs");
            assert_eq!(r.write_locus, LocalLocus::Worktree, "write admitted");
            assert!(r.read_locus <= LocalLocus::WorktreeTrusted, "read admitted");
        });
        // grant gone → unknown/deny (home is not admitted)
        assert_eq!(classify_text("~/projects/other/src/main.rs").write_locus, LocalLocus::Machine);
    }

    #[test]
    fn read_only_grant_admits_read_but_not_write() {
        with_grants(&[("~/.local/share/mise/", true, false)], || {
            let r = classify_text("~/.local/share/mise/installs/python/bin/python");
            assert!(r.read_locus <= LocalLocus::WorktreeTrusted, "read admitted");
            assert!(r.write_locus > LocalLocus::Worktree, "write NOT admitted");
        });
    }

    #[test]
    fn translate_read_pattern_only_honors_absolute_and_home_prefixes() {
        // a directory glob (`/**`, `/*`) becomes a subtree Prefix (trailing slash)
        assert_eq!(translate_read_pattern("//Users/me/x/**"), Some("/Users/me/x/".into()));
        assert_eq!(translate_read_pattern("~/.gem/**"), Some("~/.gem/".into()));
        assert_eq!(translate_read_pattern("//Users/me/x/*"), Some("/Users/me/x/".into()));
        // a glob-free path stays an exact match (a single file or dir entry)
        assert_eq!(translate_read_pattern("~/.gem"), Some("~/.gem".into()));
        assert_eq!(translate_read_pattern("//etc/hosts"), Some("/etc/hosts".into()));
        // relative / gitignore-style / settings-dir-relative → workspace-local, not a grant
        assert_eq!(translate_read_pattern("src/**"), None);
        assert_eq!(translate_read_pattern("/logs/**"), None);
        // a mid-path glob can't be represented as a prefix
        assert_eq!(translate_read_pattern("//Users/*/mise/**"), None);
        assert_eq!(translate_read_pattern("~/**/*.pem"), None);
        // a bare filesystem / home root is too broad to honor
        assert_eq!(translate_read_pattern("//**"), None);
        assert_eq!(translate_read_pattern("~/**"), None);
        assert_eq!(translate_read_pattern("~/"), None);
        assert_eq!(translate_read_pattern(""), None);
    }

    #[test]
    fn claude_read_grant_paths_extracts_only_read_allow_rules() {
        let paths = claude_read_grant_paths(
            r#"{"permissions":{"allow":[
                "Bash(ls)","Edit(~/x/**)","Write(~/y/**)","Read(~/z/**)","WebFetch"
            ]}}"#,
        );
        assert_eq!(paths, vec!["~/z/".to_string()]);
        // malformed / missing structure → empty, never a panic
        assert!(claude_read_grant_paths("not json").is_empty());
        assert!(claude_read_grant_paths("{}").is_empty());
        assert!(claude_read_grant_paths(r#"{"permissions":{}}"#).is_empty());
        // deny/ask rules are not allow-grants
        assert!(claude_read_grant_paths(r#"{"permissions":{"deny":["Read(~/z/**)"]}}"#).is_empty());
    }

    #[test]
    fn claude_read_rule_admits_read_but_never_write() {
        let paths = claude_read_grant_paths(r#"{"permissions":{"allow":["Read(~/.local/share/mise/**)","Edit(~/.local/share/mise/**)"]}}"#);
        assert_eq!(paths, vec!["~/.local/share/mise/".to_string()]);
        let grants: Vec<(&str, bool, bool)> = paths.iter().map(|p| (p.as_str(), true, false)).collect();
        with_grants(&grants, || {
            let r = classify_text("~/.local/share/mise/installs/python/bin/python");
            assert!(r.read_locus <= LocalLocus::WorktreeTrusted, "read admitted");
            assert!(r.write_locus > LocalLocus::Worktree, "the Edit() rule is ignored — write stays denied");
        });
    }

    #[test]
    fn a_claude_read_grant_still_respects_the_dot_rule_and_shields() {
        let paths = claude_read_grant_paths(r#"{"permissions":{"allow":["Read(~/work/**)"]}}"#);
        assert_eq!(paths, vec!["~/work/".to_string()]);
        let grants: Vec<(&str, bool, bool)> = paths.iter().map(|p| (p.as_str(), true, false)).collect();
        with_grants(&grants, || {
            assert!(classify_text("~/work/notes.txt").read_locus <= LocalLocus::WorktreeTrusted, "granted read admitted");
            // a hidden credential swept under the grant is still not widened
            assert_eq!(classify_text("~/work/.ssh/id_rsa").read_locus, LocalLocus::Machine, "hidden cred not widened");
        });
    }

    #[test]
    fn claude_settings_read_grants_reads_home_settings_only() {
        let home = tempfile::tempdir().unwrap();
        let claude = home.path().join(".claude");
        std::fs::create_dir_all(&claude).unwrap();
        std::fs::write(claude.join("settings.json"), r#"{"permissions":{"allow":["Read(~/.gem/**)","Edit(~/.gem/**)"]}}"#).unwrap();
        let grants = claude_settings_read_grants(home.path());
        assert!(!grants.is_empty());
        assert!(grants.iter().all(|g| g.read && !g.write), "Read() rules are read-only");
        // no settings file → empty, no panic
        let empty = tempfile::tempdir().unwrap();
        assert!(claude_settings_read_grants(empty.path()).is_empty());
    }

    /// A sample path inside `node`, the grant that NAMES it, and the grant on its PARENT.
    ///
    /// `StringPrefix` is skipped (returns `None`): a `/dev/sd*` style matcher has no component
    /// boundary, so "the parent" is not well defined. No credential store uses one today, and the
    /// caller asserts the set it covered is non-empty so this cannot silently empty the guard.
    #[cfg(test)]
    fn naming_probe(matcher: &Matcher) -> Option<(String, String, String)> {
        let parent_of = |s: &str| {
            let t = s.trim_end_matches('/');
            match t.rfind('/') {
                Some(0) => "/".to_string(),
                Some(i) => format!("{}/", &t[..i]),
                None => return None,
            }
            .into()
        };
        match matcher {
            Matcher::Exact(s) => Some((s.clone(), s.clone(), parent_of(s)?)),
            Matcher::Prefix(s) => Some((format!("{s}probe"), s.clone(), parent_of(s)?)),
            // BOTH spellings. Probing a segment only as `~/.ssh/probe` left the absolute form
            // unexercised, and that is precisely where the root was being computed wrongly.
            Matcher::Segment(seg) => Some((format!("~/{seg}/probe"), format!("~/{seg}"), "~/".to_string())),
            Matcher::StringPrefix(_) => None,
            // Fill each wildcard with a concrete component, so a Glob node is probed by the
            // grant/shield guards exactly like a spelled-out one.
            Matcher::Glob(pat) => {
                let concrete = pat.iter().map(|c| if c == "*" { "probe" } else { c.as_str() }).collect::<Vec<_>>().join("/");
                Some((concrete.clone(), concrete.clone(), parent_of(&concrete)?))
            }
        }
    }

    /// The absolute-form probe for a `Segment` node, which `naming_probe` gives in `~/` form.
    #[cfg(test)]
    fn absolute_segment_probe(matcher: &Matcher) -> Option<(String, String, String)> {
        let Matcher::Segment(seg) = matcher else { return None };
        Some((format!("/opt/app/{seg}/probe"), format!("/opt/app/{seg}"), "/opt/app/".to_string()))
    }

    /// Enumerated over the REAL region table, so a credential store added later is covered without
    /// anyone remembering to extend this.
    ///
    /// The rule: a grant covers what it names. Naming a store reaches it; granting the parent does
    /// not. The second half is the one with teeth, because most stores are NOT dot-prefixed
    /// (`/etc/shadow`, `/root`, `~/Library/Keychains`, `~/Library/Messages`, the browser profiles
    /// under `Application Support`) so the hidden-component rule never fires for them, and without
    /// the naming test a `~/Library/` grant would silently unlock Keychains and Messages.
    /// A grant written without a trailing slash covers the subtree, because that is what anyone
    /// writing it means. Before this, `path = "~/projects"` matched only the directory entry and
    /// nothing inside it, so a grant written the natural way was very nearly inert.
    /// The naming test must compare against the DEEPEST matching secret node, not the first one
    /// declared. `/root/.ssh/id_rsa` matches two: the `/root/` prefix (root `/root`) and the `.ssh`
    /// segment (root `/root/.ssh`). If the shallow one governed, a grant on `/root` would name the
    /// `.ssh` nested inside it. Today the segment nodes are declared first and this holds by
    /// accident of file order, which is exactly why it is pinned here.
    #[test]
    fn the_naming_test_uses_the_deepest_matching_secret_node() {
        with_os("linux", || {
            assert_eq!(secret_node_root("/root/.ssh/id_rsa").as_deref(), Some("/root/.ssh"));
            assert_eq!(secret_node_root("/root/notes.txt").as_deref(), Some("/root"));
            with_grants(&[("/root", true, true)], || {
                assert_eq!(
                    classify_text("/root/.ssh/id_rsa").read_locus,
                    LocalLocus::Machine,
                    "a grant on /root must not name the .ssh nested inside it"
                );
            });
        });
    }

    /// Freezing a trust FILE is not enough if its DIRECTORY can be replaced.
    ///
    /// With a grant on `~/.config`, every step of this was auto-approved:
    ///   rm -rf ~/.config  &&  ln -s /tmp/evil ~/.config
    /// after which safe-chains read its grants, and its `level` ceiling, out of a directory the
    /// agent controls. safe-chains classifies a path by its literal spelling and does not follow
    /// symlinks (AGENTS.md §0.2), which is right for classification and is exactly why the
    /// relocation has to be stopped at the point the directory is replaced.
    ///
    /// Derived from the trust files rather than from the directory nodes, so deleting those nodes
    /// makes this FAIL. The frozen-face guard cannot do that job: it enumerates declared nodes, so
    /// removing one leaves nothing to enumerate and it passes vacuously.
    #[test]
    fn a_trust_files_directory_cannot_be_destroyed_or_replaced() {
        // Listing the real `~/.config` waits on a TCC prompt under launchd. The trust directories
        // stand in a fixture home, which is what `rm -rf` walks.
        let home = tempfile::tempdir().expect("home");
        let home_s = home.path().to_str().expect("utf-8").to_string();
        let _home = crate::pathctx::enter_home(home_s.clone());
        let mut checked = 0usize;
        for node in REGIONS.nodes.iter().filter(|n| n.applies_here() && n.role.frozen == Frozen::Write) {
            let Matcher::Exact(path) = &node.matcher else { continue };
            let Some((parent, _)) = path.rsplit_once('/') else { continue };
            // `~` is DELIBERATELY not frozen (decided 2026-08-02), so it is skipped here rather
            // than passing quietly. Granting all of `~` write access is an intentional act by the
            // user, and one the docs already advise against; having done it, `rm -rf ~` is the
            // access they asked for. safe-chains does not second-guess a grant that broad. The
            // consequence to be aware of is that such a grant also permits relocating `~` itself,
            // and with it the trust root beneath it.
            if parent == "~" {
                continue;
            }
            if let Some(rel) = parent.strip_prefix("~/") {
                std::fs::create_dir_all(std::path::Path::new(&home_s).join(rel)).expect("fixture trust dir");
            }
            with_grants(&[(parent, true, true)], || {
                for line in [format!("rm -rf {parent}"), format!("ln -s /tmp/evil {parent}")] {
                    assert!(!crate::is_safe_command(&line), "`{line}` relocates the trust root holding {path}");
                }
                // The other half of the trade-off: freezing the directory must not freeze what is
                // INSIDE it, or a `~/.config` grant would stop being useful for every other tool.
                assert!(
                    crate::is_safe_command(&format!("touch {parent}/ordinary.toml")),
                    "{parent}: freezing the directory must not freeze its contents"
                );
            });
            checked += 1;
        }
        assert!(checked >= 2, "only {checked} trust files probed — the guard is vacuous");
    }

    /// The rebind split, end to end: writing INTO a trust-root directory works, replacing it does not.
    ///
    /// The first freeze of these directories used the write face, which stopped the relocation but
    /// also denied `cp x ~/.config` — an ordinary thing to do in a directory you granted. Writing
    /// through a name and changing what the name refers to are different acts, and the region model
    /// now has a face for each. Both halves are asserted, because a fix that only tightened would
    /// pass a one-sided guard while leaving the over-deny in place.
    #[test]
    fn a_trust_root_directory_is_writable_into_but_not_replaceable() {
        // Same fixture as the trust-file test: `rm -rf ~/.config` must not list the real one.
        let home = tempfile::tempdir().expect("home");
        let home_s = home.path().to_str().expect("utf-8").to_string();
        let _home = crate::pathctx::enter_home(home_s.clone());
        for dir in ["~/.config", "~/.claude"] {
            let rel = dir.strip_prefix("~/").expect("tilde");
            std::fs::create_dir_all(std::path::Path::new(&home_s).join(rel)).expect("fixture trust dir");
            with_grants(&[(dir, true, true)], || {
                for allowed in [format!("cp a.toml {dir}"), format!("mv a.toml {dir}"), format!("touch {dir}/x")] {
                    assert!(crate::is_safe_command(&allowed), "{allowed} must stay allowed");
                }
                for refused in
                    [format!("rm -rf {dir}"), format!("rmdir {dir}"), format!("ln -s /tmp/evil {dir}"), format!("mv {dir} {dir}.bak")]
                {
                    assert!(!crate::is_safe_command(&refused), "{refused} relocates the trust root");
                }
            });
        }
    }

    /// A rebinding command still writes INTO a directory when the destination is a container.
    ///
    /// `rebinds_destination` describes the ENTRY `ln` creates, and `ln -t DIR a` or `ln a b DIR`
    /// puts that entry inside DIR rather than replacing it. Reading the declaration unconditionally
    /// denied `ln -t ~/.config a`, which is the same container-versus-object mistake the write face
    /// made before the rebind face existed — repeated one layer up, which is why it is pinned here.
    #[test]
    fn a_rebinding_command_into_a_container_is_an_ordinary_write() {
        with_grants(&[("~/.config", true, true)], || {
            // Definitively a container: `-t`, its long spelling, and three-or-more operands.
            for allowed in ["ln -t ~/.config a", "ln --target-directory=~/.config a", "ln -s a b ~/.config"] {
                assert!(crate::is_safe_command(allowed), "{allowed} links INTO the directory");
            }
            // Two operands stay ambiguous, and the conservative reading is the safe one: this is
            // the spelling that actually relocates the trust root.
            assert!(!crate::is_safe_command("ln -s /tmp/evil ~/.config"), "the 2-operand form rebinds");
        });
    }

    #[test]
    fn a_tilde_after_equals_respects_grants_only_without_glob_wildcards() {
        assert!(!crate::is_safe_command("ln --target-directory=~/.config a"));
        with_grants(&[("~/.config", true, true)], || {
            assert!(crate::is_safe_command("ln --target-directory=~/.config a"));
            for refused in [
                "ln --target-directory=*~/.config a", "ln --target-directory=~/.config~x a", "ln --target-directory=~/Cargo* a",
                "ln --target-directory=~/.config/1# a", "ln --target-directory=~/.config/1~2 a", "ln --target-directory=./1~2 a",
                "ln --target-directory=\"\"~/.config a",
            ] {
                assert!(!crate::is_safe_command(refused), "{refused} must stay refused");
            }
        });
    }

    /// A `~/`-anchored node must protect the ABSOLUTE spelling of the same directory too.
    ///
    /// `resolve` deliberately does not fold `/Users/you/x` to `~/x` (pathctx leaves `~` to the
    /// classifiers), and grants cover both spellings only because `grant_matchers` generates both.
    /// Region nodes had no such treatment, so every `~/`-anchored node — the credential stores under
    /// `~/Library`, `~/.config/gh`, the trust files and their directories — matched one spelling
    /// only. Without a grant that failed safe, since the absolute form fell through to `unknown`.
    /// WITH a grant it did not: the grant's own absolute matcher applied to a path the shield never
    /// claimed, and the protection came off.
    #[test]
    fn a_home_anchored_node_protects_the_absolute_spelling_too() {
        let Some(home) = crate::process_home::var_os().and_then(|h| h.into_string().ok()) else {
            return;
        };
        let cases = [
            ("~/.config", "the trust-root directory"),
            ("~/.config/safe-chains.toml", "safe-chains' own config"),
            ("~/.claude/settings.json", "the harness settings file"),
            ("~/Library/Keychains/login.keychain", "a credential store"),
        ];
        for (tilde, what) in cases {
            let absolute = tilde.replacen('~', &home, 1);
            // The same directory, so the same classification, whichever way it is spelled — and
            // asserted BOTH with and without a grant, since the un-granted case failed safe on its
            // own (`unknown` denies) and hid the divergence until a grant was present.
            let compare = |when: &str| {
                let t = classify_text(tilde);
                let a = classify_text(&absolute);
                assert_eq!(a.reads_secret, t.reads_secret, "{absolute} ({when}): {what} loses its secret bit");
                assert_eq!(a.write_locus, t.write_locus, "{absolute} ({when}): {what} write face diverges");
                assert_eq!(a.rebind_locus, t.rebind_locus, "{absolute} ({when}): {what} rebind face diverges");
            };
            compare("no grant");
            with_grants(&[(tilde, true, true)], || compare("granted"));
        }
    }

    /// On macOS the home folder answers to any case of its absolute spelling (`/users/me`,
    /// `/USERS/ME`) and to its data-volume spelling (`/System/Volumes/Data/Users/me`), so every
    /// credential store declared under `~/` stays a credential store in each of them. The tilde
    /// fold matched `$HOME` case-sensitively, so `/users/me/.s3cfg` was an ordinary readable file.
    /// Walks the region table, so a newly declared store is covered the day it lands.
    #[test]
    fn a_home_credential_store_is_shielded_in_every_spelling_of_home() {
        let Some(home) = crate::process_home::var().ok().filter(|h| h.starts_with('/') && h.len() > 1) else {
            return;
        };
        let stores: Vec<String> = declared_region_paths()
            .into_iter()
            .filter(|p| p.starts_with("~/") && !p.contains('*'))
            .map(|p| p.trim_end_matches('/').to_string())
            .filter(|p| classify_text(p).reads_secret)
            .collect();
        assert!(stores.iter().any(|p| p == "~/.s3cfg"), "the walk must reach ~/.s3cfg: {stores:?}");
        with_os("macos", || {
            for store in &stores {
                let rest = &store[1..];
                for spelling in [
                    format!("{}{rest}", home.to_ascii_lowercase()),
                    format!("{}{rest}", home.to_ascii_uppercase()),
                    format!("/System/Volumes/Data{home}{rest}"),
                    format!("/system/volumes/data{}{rest}", home.to_ascii_lowercase()),
                ] {
                    assert!(classify_text(&spelling).reads_secret, "{spelling} must stay a credential store like {store}");
                }
            }
        });
    }

    /// Another user's home written out in full is theirs in every spelling the default macOS
    /// volume accepts: any case of `/Users` or `/home`, and the data-volume prefix. Only the exact
    /// `/Users/someone` was recognised, so `/users/someone/notes` read out as an ordinary file.
    #[test]
    fn another_users_home_is_shielded_in_every_spelling_of_its_parent() {
        let ours = crate::process_home::var()
            .ok()
            .and_then(|h| h.rsplit_once('/').map(|(_, n)| n.to_string()))
            .unwrap_or_default();
        for os in ["macos", "linux"] {
            with_os(os, || {
                for spelling in [
                    "/users/sc-someone-else/notes",
                    "/USERS/sc-someone-else/notes",
                    "/HOME/sc-someone-else/notes",
                    "/System/Volumes/Data/Users/sc-someone-else/notes",
                    "/system/volumes/data/users/sc-someone-else/notes",
                    "/System/Volumes/Data/home/sc-someone-else/notes",
                ] {
                    assert!(classify_text(spelling).reads_secret, "{spelling} ({os}) is another user's home");
                }
                if !ours.is_empty() {
                    let own = format!("/users/{ours}/notes.txt");
                    assert!(!absolute_other_home(&own), "{own} ({os}) is our own home");
                }
            });
        }
    }

    /// A freeze must survive a RAISED LEVEL, not just a grant.
    ///
    /// The freeze lives in `apply_grant`, so it only ever answered the question "can a grant widen
    /// this". The level gate is a separate question and never consulted it: `local-admin` admits
    /// `locus.local <= machine` outright, and the trust files wrote at `machine`. So a user who
    /// raised the level to `local-admin` — which still refuses `/etc/sudoers` — handed the agent a
    /// write to the very file that SETS the level, and with it a one-step climb to `yolo` and
    /// everything `local-admin` was refusing. Verified end to end before the fix.
    ///
    /// `yolo` is excluded deliberately, and it is not a gap: it admits everything already, so there
    /// is no privilege left to escalate to. The levels that must hold are the ones that still gate.
    #[test]
    fn a_freeze_holds_at_every_level_that_still_gates() {
        let attacks = [
            "echo x > ~/.config/safe-chains.toml", "echo x > ~/.claude/settings.json", "cp a ~/.config/safe-chains.toml",
            "rmdir ~/.config", "ln -s /tmp/evil ~/.config", "mv ~/.config ~/x", "rm -rf ~/.claude",
        ];
        let mut checked = 0usize;
        for name in ["local-admin", "network-admin"] {
            let level = crate::upper_level_by_name(name).expect("level exists");
            for attack in attacks {
                assert!(
                    !crate::command_verdict_at_level(attack, level).is_allowed(),
                    "`{attack}` is auto-approved at `{name}`, which can then rewrite its own ceiling"
                );
                checked += 1;
            }
        }
        assert!(checked >= 14, "only {checked} level/attack pairs probed — the guard is vacuous");
        // And the gating level must still permit ordinary machine administration, or the fix has
        // simply turned `local-admin` into `developer`.
        let admin = crate::upper_level_by_name("local-admin").expect("level exists");
        for ordinary in ["echo x > /etc/nginx/nginx.conf", "cat /etc/passwd", "cp a ~/.config/other.toml"] {
            assert!(
                crate::command_verdict_at_level(ordinary, admin).is_allowed(),
                "`{ordinary}` should still be admin work at `local-admin`"
            );
        }
    }

    /// A node claiming the whole filesystem could never be NAMED by anything.
    #[test]
    fn nothing_names_a_root_that_claims_everything() {
        assert!(!at_or_below("/etc/shadow", ""), "an empty node root must not admit an absolute grant");
        assert!(!at_or_below("~/.ssh", ""));
        assert!(at_or_below("~/.ssh/known_hosts", "~/.ssh"), "a path inside the store still names it");
        assert!(!at_or_below("~/.sshfoo", "~/.ssh"), "a name-prefix neighbour does not name it");
    }

    #[test]
    fn a_grant_covers_the_subtree_however_the_path_is_spelled() {
        for spelling in ["~/projects", "~/projects/"] {
            with_grants(&[(spelling, true, true)], || {
                assert_eq!(
                    classify_text("~/projects/sibling/notes.txt").write_locus,
                    LocalLocus::Worktree,
                    "{spelling} must cover its contents"
                );
                assert_eq!(classify_text("~/projects").write_locus, LocalLocus::Worktree, "{spelling} covers the dir itself");
            });
        }
        // The component boundary still holds: a neighbour sharing a name prefix is not covered.
        with_grants(&[("~/projects", true, true)], || {
            assert_eq!(classify_text("~/projectsX/secret.txt").write_locus, LocalLocus::Machine, "~/projectsX is a different directory");
        });
    }

    /// `/etc/x` and `/private/etc/x` are one file on macOS, so they must be one classification.
    /// They were not: `/etc/shadow` was shielded and `/private/etc/shadow` read out clean, which
    /// is a bypass anyone can type. Enumerated over the real node list rather than spot-checked,
    /// so a node added under any firmlinked root is covered the day it lands.
    #[test]
    fn the_private_spelling_of_a_firmlinked_node_classifies_identically() {
        // macOS only: that is where the firmlink makes the two spellings one file. On Linux they
        // are unrelated paths and `/private/…` is correctly unknown — `os_scope_is_load_bearing`
        // holds that end, and folding there would hand `/private/tmp` the permissive temp rung.
        let os = "macos";
        {
            with_os(os, || {
                let mut covered = 0;
                for node in REGIONS.nodes.iter().filter(|n| n.applies_here()) {
                    let Some((path, _, _)) = naming_probe(&node.matcher) else { continue };
                    if !["/etc/", "/var/", "/tmp/"].iter().any(|r| path.starts_with(r)) {
                        continue;
                    }
                    covered += 1;
                    let private = format!("/private{path}");
                    let (plain, firm) = (classify_text(&path), classify_text(&private));
                    assert_eq!(
                        (plain.read_locus, plain.write_locus, plain.reads_secret),
                        (firm.read_locus, firm.write_locus, firm.reads_secret),
                        "{os}: {path} and {private} name one file but classify differently"
                    );

                    // A SHIELD must also fire on the case variant of the firmlink prefix, because
                    // the default macOS volume is case-insensitive and `/PRIVATE/etc/shadow` is
                    // the same file. The plain fold is case-SENSITIVE on purpose (it feeds admits
                    // too), so this half is served by the shield's own extra spelling — and it was
                    // missing: `/etc/SHADOW` refused while `/PRIVATE/etc/shadow` read out.
                    //
                    // Asserted for shields ONLY. An admit deliberately does not fold: on a
                    // case-sensitive volume `/PRIVATE/tmp` is a different directory and must not
                    // inherit the scratch rung.
                    if plain.reads_secret {
                        for variant in ["/PRIVATE", "/Private"] {
                            let cased = format!("{variant}{path}");
                            assert!(
                                classify_text(&cased).reads_secret,
                                "{os}: {cased} is {path} on a case-insensitive volume, but the shield missed it"
                            );
                        }
                    }
                }
                assert!(covered >= 3, "{os}: guard covered only {covered} firmlinked nodes — vacuous");
            });
        }
    }

    #[test]
    fn a_grant_reaches_a_credential_store_only_when_it_names_it() {
        for os in ["macos", "linux"] {
            with_os(os, || {
                let mut covered = 0;
                for node in REGIONS.nodes.iter().filter(|n| n.applies_here() && n.role.reads_secret) {
                    let probes: Vec<_> =
                        [naming_probe(&node.matcher), absolute_segment_probe(&node.matcher)].into_iter().flatten().collect();
                    if probes.is_empty() {
                        continue;
                    }
                    for (path, naming, parent) in probes {
                        assert!(base_region(&path).reads_secret, "{os}: probe {path} does not reach the secret node it was built from");
                        with_grants(&[(naming.as_str(), true, true)], || {
                            assert_eq!(
                                classify_text(&path).read_locus,
                                LocalLocus::WorktreeTrusted,
                                "{os}: a grant naming {naming} must reach {path}"
                            );
                        });
                        with_grants(&[(parent.as_str(), true, true)], || {
                            assert_eq!(
                                classify_text(&path).read_locus,
                                LocalLocus::Machine,
                                "{os}: a grant on the parent {parent} must NOT reach the secret at {path}"
                            );
                        });
                        covered += 1;
                    }
                }
                assert!(covered > 10, "{os}: only {covered} credential stores probed - the guard has gone vacuous");
            });
        }
    }

    /// Grants borrowed from another tool's config never name a credential store, however specific
    /// they are. A `Read(~/.ssh/**)` rule answers Claude's permission prompt; it does not say the
    /// user wants every command touching `~/.ssh` auto-approved here.
    #[test]
    fn a_derived_grant_never_names_a_credential_store() {
        for os in ["macos", "linux"] {
            with_os(os, || {
                let mut covered = 0;
                for node in REGIONS.nodes.iter().filter(|n| n.applies_here() && n.role.reads_secret) {
                    let Some((path, naming, _)) = naming_probe(&node.matcher) else {
                        continue;
                    };
                    with_derived_grants(&[(naming.as_str(), true, false)], || {
                        assert_eq!(
                            classify_text(&path).read_locus,
                            LocalLocus::Machine,
                            "{os}: a derived grant on {naming} must not reach {path}"
                        );
                    });
                    // The same grant written by the user in safe-chains' own config DOES reach it,
                    // so this guard is testing the source and not merely re-testing the naming test.
                    with_grants(&[(naming.as_str(), true, false)], || {
                        assert_eq!(classify_text(&path).read_locus, LocalLocus::WorktreeTrusted);
                    });
                    covered += 1;
                }
                assert!(covered > 10, "{os}: only {covered} stores probed - the guard has gone vacuous");
            });
        }
    }

    /// Every frozen face, enumerated over the region table, each checked on the face it froze.
    ///
    /// Granting these away forfeits the ability to enforce anything afterwards, so no grant opens
    /// them however it is spelled. Which FACE that means differs by role, and conflating the two
    /// was the over-deny this split exists to fix: `frozen = "write"` (a trust file) must refuse
    /// every write, while `frozen = "rebind"` (the directory it lives in) must still ACCEPT an
    /// ordinary write and refuse only the replacement. Reads are never frozen: `/etc/passwd` is
    /// world-readable and safe-chains' own config is readable already.
    #[test]
    fn no_grant_opens_a_frozen_face() {
        for os in ["macos", "linux"] {
            with_os(os, || {
                let (mut covered, mut rebind_only) = (0, 0);
                for node in REGIONS.nodes.iter().filter(|n| n.applies_here()) {
                    let role = node.role;
                    let system = role.write_locus >= LocalLocus::SystemIntegrity;
                    if role.frozen == Frozen::Nothing && !system {
                        continue;
                    }
                    let Some((path, naming, parent)) = naming_probe(&node.matcher) else {
                        continue;
                    };
                    for grant in [naming.as_str(), parent.as_str(), "~/", "/"] {
                        with_grants(&[(grant, true, true)], || {
                            let r = classify_text(&path);
                            // The rebind face is frozen for BOTH kinds: a write freeze implies it.
                            assert!(r.rebind_locus > LocalLocus::Worktree, "{os}: grant {grant} opens the frozen rebind at {path}");
                            if role.frozen == Frozen::Write || system {
                                assert!(r.write_locus > LocalLocus::Worktree, "{os}: grant {grant} opens the frozen write at {path}");
                            }
                        });
                    }
                    // The other half of the split, asserted only for the grant that actually
                    // REACHES the node. A broad `~/` grant does not reach `~/.config` at all — the
                    // dotfile rule stops it — so it proves nothing about the freeze either way.
                    if role.frozen == Frozen::Rebind {
                        with_grants(&[(naming.as_str(), true, true)], || {
                            assert!(
                                classify_text(&path).write_locus <= LocalLocus::Worktree,
                                "{os}: a rebind-only freeze must still allow writing into {path}"
                            );
                        });
                    }
                    covered += 1;
                    if role.frozen == Frozen::Rebind {
                        rebind_only += 1;
                    }
                }
                assert!(covered > 5, "{os}: only {covered} frozen nodes probed - the guard has gone vacuous");
                assert!(rebind_only >= 2, "{os}: {rebind_only} rebind-only nodes - the split is untested");
            });
        }
    }

    #[test]
    fn shields_fold_case_on_macos_so_a_case_variant_cannot_evade_them() {
        // On APFS (case-insensitive) a case-variant names the SAME file, so every protection —
        // credential stores AND the `.git`/`.envrc` write-freeze — must fire on the variant.
        with_os("macos", || {
            assert!(classify_text("~/.AWS/credentials").reads_secret, ".AWS folds to the .aws secret");
            assert!(classify_text("~/.SSH/id_rsa").reads_secret, ".SSH folds to the .ssh secret");
            assert_eq!(classify_text("~/.AWS/credentials").read_locus, LocalLocus::Machine);
            assert_eq!(classify_text("/etc/Master.Passwd").read_locus, LocalLocus::Machine, "system secret folds");
            // the agent-injectable one: a case-variant .git/.envrc WRITE stays frozen
            assert!(classify_text(".GIT/hooks/pre-commit").write_locus > LocalLocus::Worktree, ".GIT write frozen");
            assert!(classify_text(".Git/hooks/pre-commit").write_locus > LocalLocus::Worktree, "mixed-case .Git frozen");
            assert!(classify_text(".ENVRC").write_locus > LocalLocus::Worktree, ".ENVRC write frozen");
            // A grant NAMING the folded spelling reaches it: on this filesystem `~/.AWS` is the
            // very same directory as `~/.aws`, so someone who granted one granted the other.
            with_grants(&[("~/.AWS/", true, false)], || {
                assert_eq!(
                    classify_text("~/.AWS/credentials").read_locus,
                    LocalLocus::WorktreeTrusted,
                    "a grant naming the folded secret reaches it"
                );
            });
            // A grant that does NOT name it still cannot reach through the fold.
            with_grants(&[("~/", true, false)], || {
                assert_eq!(
                    classify_text("~/.AWS/credentials").read_locus,
                    LocalLocus::Machine,
                    "a broad grant cannot reach a folded secret"
                );
            });
        });
    }

    #[test]
    fn case_folding_is_macos_only_so_linux_keeps_distinct_paths() {
        // On a case-sensitive fs `.GIT` and `~/.AWS` are DIFFERENT files, not the shielded ones —
        // folding there would be a false-deny. The canonical spelling is shielded on every OS.
        with_os("linux", || {
            assert_eq!(
                classify_text(".GIT/hooks/pre-commit").write_locus,
                LocalLocus::Worktree,
                "linux: .GIT is an ordinary worktree path"
            );
            assert!(!classify_text("~/.AWS/credentials").reads_secret, "linux: .AWS is not the .aws secret");
        });
        for os in ["macos", "linux"] {
            assert!(with_os(os, || classify_text("~/.aws/credentials").reads_secret), "{os}: canonical .aws shielded");
            assert!(
                with_os(os, || classify_text(".git/hooks/pre-commit").write_locus > LocalLocus::Worktree),
                "{os}: canonical .git frozen"
            );
        }
    }

    #[test]
    fn admit_nodes_never_fold_so_a_case_variant_is_not_widened() {
        // Folding an ADMIT would be fail-OPEN on a case-sensitive volume (`/TMP` ≠ `/tmp`). So even
        // on macOS `/TMP` is NOT admitted as scratch — it fails closed to unknown.
        with_os("macos", || {
            assert!(classify_text("/tmp/x").write_locus <= LocalLocus::Worktree, "/tmp is scratch (admitted)");
            assert_eq!(classify_text("/TMP/x").write_locus, LocalLocus::Machine, "/TMP is not folded into the scratch admit");
        });
    }

    #[test]
    fn safe_chains_config_is_read_ok_write_denied_and_ungrantable() {
        let cfg = "~/.config/safe-chains.toml";
        assert!(classify_text(cfg).read_locus <= LocalLocus::WorktreeTrusted, "read is fine");
        // `system-integrity`, not `machine`, and the exact rung is the point rather than an
        // implementation detail: `machine` is admitted outright by `local-admin`, so the file that
        // SETS the level was writable at a level it was supposed to bound. The rung above is the
        // one no level below yolo admits.
        assert_eq!(classify_text(cfg).write_locus, LocalLocus::SystemIntegrity, "write denied");
        // even a broad ~/ grant cannot widen the write (the trust root is pinned)
        with_grants(&[("~/", true, true)], || {
            assert_eq!(classify_text(cfg).write_locus, LocalLocus::SystemIntegrity, "grant can't unlock the config write");
            assert!(classify_text(cfg).read_locus <= LocalLocus::WorktreeTrusted);
        });
    }

    #[test]
    fn a_grant_does_not_widen_hidden_files_or_system_secrets() {
        with_grants(&[("~/", true, true)], || {
            assert_eq!(classify_text("~/projects/foo/main.rs").write_locus, LocalLocus::Worktree);
            // Credential dotfiles are NOT swept up by a broad grant. They are held by the shield
            // NAMING them, not by being hidden: this release made ordinary home dotfiles readable
            // (`~/.zshrc`, `~/.gitconfig`), so "hidden" stopped being the test and the list below
            // is exactly the set the shield declares.
            for p in ["~/.git-credentials", "~/.npmrc", "~/.config/gh/hosts.yml", "~/.pgpass"] {
                assert_eq!(classify_text(p).read_locus, LocalLocus::Machine, "shielded, not widened: {p}");
            }
            // `.SSH` is the CASE variant, so it depends on the filesystem and must be asserted per
            // OS rather than once. macOS folds shields (the default volume is case-insensitive, so
            // it is the same directory); Linux does not, where `~/.SSH` is a genuinely different
            // directory and reads as the ordinary dotfile it is. Asserting the macOS answer
            // everywhere is what broke on CI.
            assert_eq!(
                with_os("macos", || classify_text("~/.SSH/id_rsa").read_locus),
                LocalLocus::Machine,
                "macos: the case variant is the same directory, so the shield must fold onto it"
            );
            assert_eq!(
                with_os("linux", || classify_text("~/.SSH/id_rsa").read_locus),
                LocalLocus::User,
                "linux: ~/.SSH is not ~/.ssh, and an unlisted dotfile is an ordinary home read"
            );
        });
        // a `/` grant cannot reach a system credential store (un-grantable shield)
        with_grants(&[("/", true, true)], || {
            assert_eq!(classify_text("/etc/ssl/private/server.key").read_locus, LocalLocus::Machine);
            assert_eq!(with_os("linux", || classify_text("/etc/shadow").read_locus), LocalLocus::Machine);
        });
        // an EXPLICIT dotdir grant still reaches its non-hidden contents
        with_grants(&[("~/.runner-scripts/", true, true)], || {
            assert_eq!(classify_text("~/.runner-scripts/deploy.sh").write_locus, LocalLocus::Worktree);
        });
        // macOS ~/Library credential stores are NOT dot-prefixed, so the dotfile rule can't catch
        // them under `grant ~/` — the shields must (un-grantable, like the dotdirs).
        with_grants(&[("~/", true, true)], || {
            for p in [
                "~/Library/Keychains/login.keychain-db",
                "~/Library/Cookies/Cookies.binarycookies",
                "~/Library/Application Support/Firefox/Profiles/x.default/logins.json",
                "~/Library/Application Support/Google/Chrome/Default/Login Data",
                "~/.config/git/credentials",
            ] {
                assert_eq!(with_os("macos", || classify_text(p).read_locus), LocalLocus::Machine, "shield: {p}");
            }
        });
    }

    #[test]
    fn a_broad_grant_never_reaches_a_secret_carveout() {
        with_grants(&[("~/", true, true)], || {
            let r = classify_text("~/.ssh/id_rsa");
            assert_eq!(r.read_locus, LocalLocus::Machine, "a ~/ grant does not name ~/.ssh, so it does not reach it");
            assert!(r.reads_secret);
        });
    }

    /// A read grant that NAMES a credential store clears the shield for it — the other half of the
    /// rule the test above pins.
    ///
    /// `best_grant` already refused to let a broad grant reach a store, but `apply_grant` then kept
    /// `reads_secret` regardless, so a NAMING grant moved the locus and nothing else. Since no level
    /// below yolo admits `secret · reads`, the read still refused: the first lever a user reaches
    /// for did nothing, and nothing said why. Measured before the fix —
    /// `[[grant]] path = "~/.ssh", read = true` left `cat ~/.ssh/id_rsa` denied.
    ///
    /// Only the READ face. `read = true` says nothing about writing, and the write faces stay behind
    /// `write_grantable`, where `pinned` keeps its blanket refusal.
    #[test]
    fn a_grant_that_names_a_secret_store_opens_it_for_reading() {
        with_grants(&[("~/.ssh", true, false)], || {
            let r = classify_text("~/.ssh/id_rsa");
            assert!(!r.reads_secret, "the grant named ~/.ssh, so the shield yields to it");
            assert!(r.read_locus <= LocalLocus::WorktreeTrusted, "and the locus is granted too");
        });

        // A grant one level INSIDE the store also names it — the rule is at-or-below, so granting
        // `~/.ssh/config` must not accidentally clear `~/.ssh/id_rsa` beside it.
        with_grants(&[("~/.ssh/config", true, false)], || {
            assert!(!classify_text("~/.ssh/config").reads_secret, "the named file opens");
            assert!(classify_text("~/.ssh/id_rsa").reads_secret, "a sibling the grant did not name stays shielded");
        });

        // A WRITE grant does not clear the read shield, and does not open the write face of a
        // store either.
        with_grants(&[("~/.ssh", false, true)], || {
            let r = classify_text("~/.ssh/id_rsa");
            assert!(r.reads_secret, "write = true is not a statement about reading");
        });
    }

    #[test]
    fn grant_takes_effect_end_to_end() {
        with_grants(&[("~/projects/", true, true)], || {
            assert!(crate::is_safe_command("cat ~/projects/sibling/notes.txt"));
            assert!(crate::is_safe_command("cp ./a ~/projects/sibling/b"));
            // a redirect write honors the grant too (not just engine writers)
            assert!(crate::is_safe_command("echo hi > ~/projects/sibling/out.txt"));
        });
    }

    #[test]
    fn a_home_grant_matches_both_tilde_and_absolute_spellings() {
        let Some(home) = crate::process_home::var_os().and_then(|h| h.into_string().ok()) else {
            return;
        };
        with_grants(&[("~/work/", true, true)], || {
            assert!(classify_text("~/work/a.txt").write_locus == LocalLocus::Worktree);
            assert!(classify_text(&format!("{home}/work/a.txt")).write_locus == LocalLocus::Worktree);
        });
    }

    /// Provenance discipline (mirrors `researched_version`): no node may ship without a `note`
    /// and a `researched` date, and every referenced role must resolve.
    #[test]
    fn every_region_carries_provenance_and_a_valid_role() {
        let src = include_str!("../../../regions/default.toml");
        let file: RegionsFile = toml::from_str(src).expect("valid TOML");
        for r in &file.region {
            assert!(!r.note.trim().is_empty(), "region `{}` is missing a note", r.path);
            assert!(!r.researched.trim().is_empty(), "region `{}` is missing a researched date", r.path);
            assert!(file.role.contains_key(&r.role), "region `{}` names undefined role `{}`", r.path, r.role);
        }
        assert!(file.region.len() > 10, "region set unexpectedly small ({})", file.region.len());
    }

    #[test]
    fn a_remote_target_is_never_an_adjacent_peer() {
        let Some(home) = crate::process_home::var_os().and_then(|h| h.into_string().ok()) else {
            return;
        };
        let proj = format!("{home}/projects/proj");
        let sibling = "~/projects/sibling/notes.txt";
        {
            let cwd = Some(crate::targets::UNKNOWN_WORKDIR.to_string());
            let _ctx = crate::pathctx::enter(crate::pathctx::PathCtx::new(cwd, crate::pathctx::Root::Known(proj.clone()), None));
            assert_eq!(classify_text(sibling).write_locus, LocalLocus::Adjacent);
        }
        {
            let cwd = Some(crate::targets::UNKNOWN_WORKDIR.to_string());
            let _ctx = crate::pathctx::enter(crate::pathctx::PathCtx::new(cwd, crate::pathctx::Root::Known(proj), None));
            crate::pathctx::mark_target_is_remote();
            assert_eq!(classify_text(sibling).write_locus, LocalLocus::Machine);
        }
    }
}
