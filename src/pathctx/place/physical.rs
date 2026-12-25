//! Following symbolic links on disk, so a path is placed where the operating system will take it.
//!
//! A link committed in the project (`rc -> ~/.zshrc`) makes `cat rc` read a file outside it, and
//! `link/../x` climbs from the link's target, not from the link. So before a path is judged against
//! the project root, every component that exists is looked up with `lstat`, each link is replaced by
//! its target (relative to the link's own directory), and `..` steps back from the physical place,
//! as the kernel does. Components that do not exist yet are kept as written: nothing below them can
//! be a link.
//!
//! The final component is followed for a read or a write, which open through it, and kept for a
//! rebind (`rm`, `mv`, `ln`), which acts on the link itself, unless the path ends in `/` or `/.`,
//! which the kernel resolves through the link.
//!
//! The lookup happens when the hook decides, not when the shell runs the command. Names an
//! earlier part of the same line may have created, copied, moved, or unpacked as links are
//! recorded in `pathctx::line_links` and checked during this walk, so later paths on that line
//! cannot trust them. Another process racing the decision can still change the disk in between,
//! and no check made before execution can close that window. Recorded in
//! `docs/design/hard-problems.md`, HP-5.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};

pub(crate) use crate::pathctx::macos_links::DATA_VOLUME;
use crate::pathctx::macos_links::FIRMLINKS as SYSTEM_LINKS;

const MAX_LINKS: usize = 40;
const MAX_ENTRIES: usize = 4096;
const MAX_MATCHES: usize = 256;
const MAX_STEPS: usize = 8192;

/// What one `lstat` found. A link whose target cannot be read as text carries `None`.
#[derive(Clone)]
enum Lookup {
    Missing,
    Unreadable,
    Other,
    Link(Option<String>),
}

thread_local! {
    static MEMO: RefCell<HashMap<String, Lookup>> = RefCell::new(HashMap::new());
    static EVALUATIONS: Cell<usize> = const { Cell::new(0) };
    #[cfg(test)]
    static CHDIR_RESOLUTIONS: Cell<usize> = const { Cell::new(0) };
}

#[cfg(test)]
pub(in crate::pathctx) fn count_chdir_resolutions<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = CHDIR_RESOLUTIONS.get();
    let out = f();
    (out, CHDIR_RESOLUTIONS.get().saturating_sub(before))
}

/// Every lookup made while an evaluation is in force is remembered until it ends, so all the checks
/// of one decision read the same disk and a folder is looked up once, however many paths pass it.
pub(in crate::pathctx) fn evaluation_begins() {
    EVALUATIONS.set(EVALUATIONS.get() + 1);
    MEMO.with(|m| m.borrow_mut().clear());
}

pub(in crate::pathctx) fn evaluation_ends() {
    EVALUATIONS.set(EVALUATIONS.get().saturating_sub(1));
    MEMO.with(|m| m.borrow_mut().clear());
}

#[cfg(test)]
fn pretend_system_entry(path: &str) -> Option<Lookup> {
    if !cfg!(target_os = "macos") || crate::engine::resolve::regions::current_os() == "macos" {
        return None;
    }
    const MACOS_ROOT_LINKS: [&str; 4] = ["/etc", "/home", "/tmp", "/var"];
    if MACOS_ROOT_LINKS.contains(&path) {
        return Some(Lookup::Other);
    }
    MACOS_ROOT_LINKS.iter().any(|link| link.eq_ignore_ascii_case(path)).then_some(Lookup::Missing)
}

fn lookup(path: &str) -> Lookup {
    #[cfg(test)]
    if let Some(pretend) = pretend_system_entry(path) {
        return pretend;
    }
    let remember = EVALUATIONS.get() > 0;
    if remember && let Some(known) = MEMO.with(|m| m.borrow().get(path).cloned()) {
        return known;
    }
    let found = match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            Lookup::Link(std::fs::read_link(path).ok().and_then(|t| t.to_str().map(str::to_string)))
        }
        Ok(_) => Lookup::Other,
        Err(err) if matches!(err.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => Lookup::Missing,
        Err(_) => Lookup::Unreadable,
    };
    if remember {
        MEMO.with(|m| m.borrow_mut().insert(path.to_string(), found.clone()));
    }
    found
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Reading {
    path: String,
    links: Vec<String>,
    unmatched: bool,
    respelled: bool,
}

struct Budget {
    entries: usize,
    matches: usize,
    steps: usize,
}

#[derive(Clone)]
struct WalkState {
    done: Vec<String>,
    links: Vec<String>,
    missing: Option<usize>,
    unmatched_at: Option<usize>,
    respelled: bool,
}

/// The physical spelling of the absolute path `raw`, or `None` when no reading crosses a link.
/// Every component holding `*`, `?` or `[` is evaluated both as a plain name and as a pattern
/// against entries in its folder; diverging readings that cross a link yield the unresolvable
/// placeholder.
pub(in crate::pathctx) fn resolve(raw: &str, follow_last: bool) -> Option<String> {
    resolve_with(raw, follow_last, false)
}

/// Like [`resolve`] for a directory a command changes into (`chdir`, reported `cwd`, workspace
/// `root`): when nothing exists under either reading and the resolved folder still holds a pattern
/// character without existing as a plain name, it is unresolvable.
pub(in crate::pathctx) fn resolve_chdir(raw: &str) -> Option<String> {
    #[cfg(test)]
    CHDIR_RESOLUTIONS.set(CHDIR_RESOLUTIONS.get() + 1);
    resolve_with(raw, true, true)
}

fn resolve_with(raw: &str, follow_last: bool, chdir: bool) -> Option<String> {
    if crate::pathctx::names_data_volume_dotdot(raw) {
        return Some(crate::pathctx::UNRESOLVED_CWD.to_string());
    }
    if crate::pathctx::target_is_remote() || !raw.starts_with('/') {
        return None;
    }
    let stripped = crate::engine::resolve::locus::lookup_prefix::strip_lookup_prefixes(raw);
    let path = stripped.as_deref().unwrap_or(raw);
    let follow_last = follow_last || path.ends_with('/') || path.ends_with("/.");
    let mut budget = Budget { entries: 0, matches: 0, steps: 0 };
    let state = WalkState { done: Vec::new(), links: Vec::new(), missing: None, unmatched_at: None, respelled: false };
    let Some(readings) = walk_readings(state, parts(path, true), follow_last, chdir, &mut budget) else {
        return Some(crate::pathctx::UNRESOLVED_CWD.to_string());
    };
    if readings.is_empty() {
        return None;
    }
    let norm = crate::pathctx::lexical::lexical_join("/", path);
    let agreed = readings.iter().all(|r| r.path == readings[0].path && r.links == readings[0].links);
    let resolved_place = if readings.iter().all(|r| r.links.is_empty()) {
        if readings[0].respelled && !path.contains(['*', '?', '[']) { readings[0].path.clone() } else { norm.clone() }
    } else if agreed {
        readings[0].path.clone()
    } else {
        return Some(crate::pathctx::UNRESOLVED_CWD.to_string());
    };
    if chdir
        && readings.iter().any(|r| r.unmatched)
        && resolved_place.contains(['*', '?', '['])
        && matches!(lookup(&resolved_place), Lookup::Missing)
    {
        return Some(crate::pathctx::UNRESOLVED_CWD.to_string());
    }
    (resolved_place != norm).then_some(resolved_place)
}

/// The project root as the kernel sees it, so a path resolved through links is compared with a root
/// resolved the same way.
pub(in crate::pathctx) fn root(root: &str) -> String {
    resolve(root, true).unwrap_or_else(|| root.to_string())
}

fn parts(path: &str, expandable: bool) -> VecDeque<(String, bool)> {
    path.split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .map(|s| (s.to_string(), expandable))
        .collect()
}

fn joined(done: &[String]) -> String {
    format!("/{}", done.join("/"))
}

fn join_one(dir: &str, part: &str) -> String {
    format!("{}/{part}", dir.trim_end_matches('/'))
}

fn is_system_link(candidate: &str, target: &str) -> bool {
    let resolved = if target.starts_with('/') { target.to_string() } else { format!("/{target}") };
    let trimmed = resolved.trim_end_matches('/');
    SYSTEM_LINKS.contains(&trimmed) && system_spelling(trimmed.to_string()) == candidate
}

pub(crate) fn system_spelling(path: String) -> String {
    if crate::pathctx::names_data_volume_dotdot(&path) {
        return path;
    }
    crate::pathctx::macos_links::fold(&path, crate::pathctx::macos_links::FoldKind::SystemLinks).into_owned()
}

fn step_parent(state: &mut WalkState) -> bool {
    if crate::pathctx::is_data_volume_prefix(&state.done) {
        return false;
    }
    if state.done.pop().is_some_and(|p| p.contains("__SAFE_CHAINS_") || p == "safe-chains-unknown-workdir") {
        return false;
    }
    let len = state.done.len();
    if state.missing.is_some_and(|at| len <= at) {
        state.missing = None;
    }
    if state.unmatched_at.is_some_and(|at| len <= at) {
        state.unmatched_at = None;
    }
    true
}

fn blocked_by_line_links(dir: &str, part: &str, expandable: bool) -> bool {
    if !super::super::line_links::has_named_or_unpinned() {
        return false;
    }
    super::super::line_links::is_unpinned()
        || if expandable && part.contains(['*', '?', '[']) {
            super::super::line_links::glob_hits_link(dir, part)
        } else {
            super::super::line_links::hits_named(&join_one(dir, part))
        }
}

fn branch_names(
    state: &WalkState,
    todo: &VecDeque<(String, bool)>,
    names: Vec<String>,
    follow_last: bool,
    chdir: bool,
    budget: &mut Budget,
) -> Option<Vec<Reading>> {
    let mut out = Vec::new();
    for name in names {
        let mut next = todo.clone();
        next.push_front((name, false));
        out.extend(walk_readings(state.clone(), next, follow_last, chdir, budget)?);
    }
    Some(out)
}

fn walk_readings(
    mut state: WalkState,
    mut todo: VecDeque<(String, bool)>,
    follow_last: bool,
    chdir: bool,
    budget: &mut Budget,
) -> Option<Vec<Reading>> {
    while let Some((part, expandable)) = todo.pop_front() {
        if part == "." {
            continue;
        }
        budget.steps += 1;
        if budget.steps > MAX_STEPS {
            return None;
        }
        if part == ".." {
            if !state.done.is_empty() && super::super::line_links::blocks_dotdot(&joined(&state.done)) {
                return None;
            }
            if !step_parent(&mut state) {
                return None;
            }
            continue;
        }
        let is_last = todo.is_empty();
        if (!is_last || follow_last) && blocked_by_line_links(&joined(&state.done), &part, expandable) {
            return None;
        }
        if state.missing.is_some() {
            if expandable && part.contains(['*', '?', '[']) {
                let extra = super::super::line_links::glob_ancestors(&joined(&state.done), &part);
                if !extra.is_empty() {
                    return branch_names(&state, &todo, extra, follow_last, chdir, budget);
                }
                state.unmatched_at = state.unmatched_at.or(Some(state.done.len()));
            }
            state.done.push(part);
            continue;
        }
        if is_last && !follow_last {
            state.done.push(part);
            continue;
        }
        if expandable && part.contains(['*', '?', '[']) {
            let mut candidates = expand_candidates(&state, &part, budget)?;
            for name in super::super::line_links::glob_ancestors(&joined(&state.done), &part) {
                if !candidates.contains(&name) {
                    candidates.push(name);
                }
            }
            if candidates.is_empty() {
                state.unmatched_at = state.unmatched_at.or(Some(state.done.len()));
                state.missing = Some(state.done.len());
                state.done.push(part);
                continue;
            }
            return branch_names(&state, &todo, candidates, follow_last, chdir, budget);
        }
        let candidate = join_one(&joined(&state.done), &part);
        match lookup(&candidate) {
            Lookup::Link(target) => {
                if state.links.len() >= MAX_LINKS {
                    return None;
                }
                let target = target?;
                if crate::pathctx::names_data_volume_dotdot(&target) {
                    return None;
                }
                if is_system_link(&candidate, &target) {
                    state.respelled = true;
                } else {
                    state.links.push(candidate);
                }
                if target.starts_with('/') {
                    state.done.clear();
                    state.missing = None;
                    state.unmatched_at = None;
                }
                for item in parts(&target, false).into_iter().rev() {
                    todo.push_front(item);
                }
            }
            Lookup::Other => state.done.push(part),
            Lookup::Missing => {
                state.missing = Some(state.done.len());
                state.done.push(part);
            }
            Lookup::Unreadable => {
                if chdir || todo.iter().any(|(p, _)| p == "..") {
                    return None;
                }
                state.missing = Some(state.done.len());
                state.done.push(part);
            }
        }
    }
    Some(vec![Reading {
        path: system_spelling(joined(&state.done)),
        links: state.links,
        unmatched: state.unmatched_at.is_some(),
        respelled: state.respelled,
    }])
}

fn expand_candidates(state: &WalkState, part: &str, budget: &mut Budget) -> Option<Vec<String>> {
    let dir = joined(&state.done);
    let plain_exists = !matches!(lookup(&join_one(&dir, part)), Lookup::Missing);
    let mut names = Vec::new();
    if plain_exists {
        names.push(part.to_string());
    }
    #[cfg(test)]
    crate::pathctx::guard_listing(&dir);
    match std::fs::read_dir(&dir) {
        Ok(entries) => {
            if part.starts_with('.') {
                for dot in [".", ".."] {
                    if dot != part && crate::cst::opaque::glob::matches(part.as_bytes(), dot.as_bytes()) != Some(false) {
                        budget.matches += 1;
                        if budget.matches > MAX_MATCHES {
                            return None;
                        }
                        names.push(dot.to_string());
                    }
                }
            }
            for entry in entries {
                budget.entries += 1;
                if budget.entries > MAX_ENTRIES {
                    return None;
                }
                let name = entry.ok().and_then(|e| e.file_name().into_string().ok())?;
                if name.starts_with('.') && !part.starts_with('.') && !crate::cst::opaque::glob::dot_names_matched() {
                    continue;
                }
                if crate::cst::opaque::glob::matches(part.as_bytes(), name.as_bytes()) == Some(false) {
                    continue;
                }
                budget.matches += 1;
                if budget.matches > MAX_MATCHES {
                    return None;
                }
                if !plain_exists || name != part {
                    names.push(name);
                }
            }
        }
        Err(_) if std::fs::metadata(&dir).is_ok_and(|m| m.is_dir()) => return None,
        Err(_) => {}
    }
    Some(names)
}

#[cfg(test)]
#[path = "physical_tests.rs"]
mod tests;
