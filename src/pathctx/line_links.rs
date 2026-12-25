//! Names earlier parts of the same command line may have created, copied, moved, or unpacked as
//! links.
//!
//! safe-chains inspects the disk before the shell runs the line, so a symlink made by an earlier
//! command on the line is not on disk yet. Every path checked later on that line goes through
//! `place/physical.rs` and `chdir_lands`, which consult this record under two rules:
//! 1. a path at or below a name the line may have made as a link asks;
//! 2. a path with `..` after a component asks once anything on the line may have made a link
//!    anywhere it could cross.

use std::cell::RefCell;

use super::lexical::{expand_home, lexical_join, names_data_volume_dotdot};
use super::place::{here_below, physical};
use super::{UNRESOLVED_CWD, cwd, folder, root};
use crate::engine::resolve::regions::AnyCase;

const MAX_RECORDED: usize = 128;
const NO_CWD_BASE: &str = "/__SAFE_CHAINS_REL__";

#[derive(Clone, Default, Debug)]
pub(crate) struct LineLinks {
    named: Vec<AnyCase>,
    opaque_dirs: Vec<AnyCase>,
    opaque_anywhere: bool,
    unpinned_link: bool,
}

impl LineLinks {
    pub(crate) fn is_empty(&self) -> bool {
        self.named.is_empty() && self.opaque_dirs.is_empty() && !self.opaque_anywhere && !self.unpinned_link
    }

    pub(crate) fn merge(&mut self, other: LineLinks) {
        self.opaque_anywhere |= other.opaque_anywhere;
        self.unpinned_link |= other.unpinned_link;
        for path in other.named {
            self.push_named(path);
        }
        for dir in other.opaque_dirs {
            self.push_opaque_dir(dir);
        }
    }

    fn push_named(&mut self, path: AnyCase) {
        if self.unpinned_link || self.named.iter().any(|p| p.after(&path).is_some() && path.after(p).is_some()) {
            return;
        }
        if self.named.len() >= MAX_RECORDED {
            self.unpinned_link = true;
            self.opaque_anywhere = true;
            return;
        }
        self.named.push(path);
    }

    fn push_opaque_dir(&mut self, dir: AnyCase) {
        if self.opaque_anywhere || self.opaque_dirs.iter().any(|p| p.after(&dir).is_some() && dir.after(p).is_some()) {
            return;
        }
        if self.opaque_dirs.len() >= MAX_RECORDED {
            self.opaque_anywhere = true;
            return;
        }
        self.opaque_dirs.push(dir);
    }
}

thread_local! {
    static LINE_LINKS: RefCell<LineLinks> = const { RefCell::new(LineLinks {
        named: Vec::new(),
        opaque_dirs: Vec::new(),
        opaque_anywhere: false,
        unpinned_link: false,
    }) };
    static PROBE_BATCHES: RefCell<Vec<(LineLinks, LineLinks)>> = const { RefCell::new(Vec::new()) };
}

pub(crate) struct ProbeBatchGuard;

impl Drop for ProbeBatchGuard {
    fn drop(&mut self) {
        if let Some((_, merged)) = PROBE_BATCHES.with(|s| s.borrow_mut().pop()) {
            restore(merged);
        }
    }
}

/// Group synthetic probes of one delegated invocation (`find -exec`, `fd -x`, `xargs`) so probes
/// start from the same pre-command state and merge their effects once the command finishes.
pub(crate) fn enter_probe_batch() -> ProbeBatchGuard {
    let base = snapshot();
    PROBE_BATCHES.with(|s| s.borrow_mut().push((base.clone(), base)));
    ProbeBatchGuard
}

pub(crate) fn run_probe<T>(probe: impl FnOnce() -> T) -> T {
    let base = PROBE_BATCHES.with(|s| s.borrow().last().map(|(b, _)| b.clone()));
    if let Some(b) = base {
        restore(b);
        let out = probe();
        let after = snapshot();
        PROBE_BATCHES.with(|s| {
            if let Some((_, merged)) = s.borrow_mut().last_mut() {
                merged.merge(after);
            }
        });
        out
    } else {
        probe()
    }
}

pub(crate) fn clear() {
    LINE_LINKS.with(|slot| *slot.borrow_mut() = LineLinks::default());
    PROBE_BATCHES.with(|s| s.borrow_mut().clear());
}
pub(crate) fn snapshot() -> LineLinks {
    LINE_LINKS.with(|slot| slot.borrow().clone())
}
pub(crate) fn restore(state: LineLinks) {
    LINE_LINKS.with(|slot| *slot.borrow_mut() = state);
}
pub(crate) fn any_active() -> bool {
    LINE_LINKS.with(|slot| !slot.borrow().is_empty())
}
pub(crate) fn has_named_or_unpinned() -> bool {
    LINE_LINKS.with(|slot| {
        let s = slot.borrow();
        s.unpinned_link || !s.named.is_empty()
    })
}
pub(crate) fn is_unpinned() -> bool {
    LINE_LINKS.with(|slot| slot.borrow().unpinned_link)
}

fn canon(path: &str) -> AnyCase {
    let trimmed = path.trim_end_matches('/');
    AnyCase::of(if trimmed.is_empty() { "/" } else { trimmed })
}

fn has_unpinnable(path: &str) -> bool {
    path.is_empty()
        || path.contains(['$', '*', '?', '['])
        || path.contains("__SAFE_CHAINS_")
        || path == UNRESOLVED_CWD
        || names_data_volume_dotdot(path)
}

fn at_or_below(candidate: &AnyCase, prefix: &AnyCase) -> bool {
    candidate.after(prefix).is_some()
}

fn strictly_below(candidate: &AnyCase, prefix: &AnyCase) -> bool {
    candidate.after(prefix).and_then(|rest| rest.strip_prefix('/')).is_some_and(|rest| !rest.is_empty())
}

pub(crate) fn record_unpinned() {
    LINE_LINKS.with(|slot| {
        let mut s = slot.borrow_mut();
        s.unpinned_link = true;
        s.opaque_anywhere = true;
    });
}

pub(crate) fn record_opaque_anywhere() {
    LINE_LINKS.with(|slot| slot.borrow_mut().opaque_anywhere = true);
}

fn resolve_input_raw(path: &str, fallback_no_cwd: bool) -> Option<String> {
    let expanded = super::expand_vars(path, false);
    if has_unpinnable(&expanded) {
        return None;
    }
    let resolved = expand_home(&expanded)?;
    if resolved.starts_with('~') || has_unpinnable(&resolved) {
        return None;
    }
    if resolved.starts_with('/') {
        return Some(resolved.into_owned());
    }
    if let Some(c) = cwd().filter(|c| c.starts_with('/')) {
        return (c != UNRESOLVED_CWD).then(|| format!("{}/{resolved}", c.trim_end_matches('/')));
    }
    fallback_no_cwd.then(|| format!("{NO_CWD_BASE}/{resolved}"))
}

pub(crate) fn record_named(dest: &str) {
    let Some(raw) = resolve_input_raw(dest, true) else {
        record_unpinned();
        return;
    };
    record_resolved_named(&raw);
    if let Some(disk) = here_below(&raw) {
        record_resolved_named(&disk);
    }
}

fn record_resolved_named(raw: &str) {
    let lex = lexical_join("/", raw);
    if lex == UNRESOLVED_CWD {
        record_unpinned();
        return;
    }
    if !raw.starts_with(NO_CWD_BASE) && !folder::is_unknown(raw) {
        match physical::resolve(raw, false) {
            Some(ref real) if real == UNRESOLVED_CWD => {
                record_unpinned();
                return;
            }
            Some(real) => LINE_LINKS.with(|slot| slot.borrow_mut().push_named(canon(&real))),
            None => {}
        }
    }
    LINE_LINKS.with(|slot| slot.borrow_mut().push_named(canon(&lex)));
}

pub(crate) fn record_opaque_in(dir: Option<&str>) {
    if let Some(d) = dir {
        let Some(raw) = resolve_input_raw(d, false) else {
            record_opaque_anywhere();
            return;
        };
        push_opaque_path(&raw);
        if let Some(disk) = here_below(&raw) {
            push_opaque_path(&disk);
        }
        return;
    }
    let mut added = false;
    if let super::Root::Known(r) = root()
        && r.starts_with('/')
        && !folder::is_unknown(&r)
        && r != UNRESOLVED_CWD
    {
        push_opaque_path(&r);
        added = true;
    }
    if let Some(c) = cwd().filter(|c| c.starts_with('/') && c != UNRESOLVED_CWD) {
        push_opaque_path(&c);
        if let Some(disk) = here_below(&c) {
            push_opaque_path(&disk);
        }
        added = true;
    }
    if !added {
        push_opaque_path(NO_CWD_BASE);
    }
}

fn push_opaque_path(raw: &str) {
    let lex = lexical_join("/", raw);
    if lex == UNRESOLVED_CWD {
        record_opaque_anywhere();
        return;
    }
    if !raw.starts_with(NO_CWD_BASE) && !folder::is_unknown(raw) {
        match physical::resolve(raw, true) {
            Some(ref real) if real == UNRESOLVED_CWD => {
                record_opaque_anywhere();
                return;
            }
            Some(real) => LINE_LINKS.with(|slot| slot.borrow_mut().push_opaque_dir(canon(&real))),
            None => {}
        }
    }
    LINE_LINKS.with(|slot| slot.borrow_mut().push_opaque_dir(canon(&lex)));
}

pub(crate) fn hits_named(candidate: &str) -> bool {
    LINE_LINKS.with(|slot| {
        let s = slot.borrow();
        if s.unpinned_link {
            return true;
        }
        if s.named.is_empty() {
            return false;
        }
        let c = canon(candidate);
        s.named.iter().any(|link| at_or_below(&c, link))
    })
}

fn fold_for_glob(text: &str) -> String {
    if crate::engine::resolve::regions::current_os() == "macos" { text.to_lowercase() } else { text.to_string() }
}

pub(crate) fn glob_hits_link(dir: &str, pattern: &str) -> bool {
    LINE_LINKS.with(|slot| {
        let s = slot.borrow();
        if s.unpinned_link {
            return true;
        }
        if s.named.is_empty() {
            return false;
        }
        let dir_c = canon(dir);
        let pat = fold_for_glob(pattern);
        s.named.iter().any(|link| {
            let Some(rest) = strip_dir_prefix(link, &dir_c) else {
                return false;
            };
            !rest.contains('/') && crate::cst::opaque::glob::matches(pat.as_bytes(), fold_for_glob(rest).as_bytes()) != Some(false)
        })
    })
}

pub(crate) fn glob_ancestors(dir: &str, pattern: &str) -> Vec<String> {
    LINE_LINKS.with(|slot| {
        let s = slot.borrow();
        if s.named.is_empty() {
            return Vec::new();
        }
        let dir_c = canon(dir);
        let pat = fold_for_glob(pattern);
        let mut out = Vec::new();
        for link in &s.named {
            let Some(rest) = strip_dir_prefix(link, &dir_c) else {
                continue;
            };
            let Some((first, _)) = rest.split_once('/') else {
                continue;
            };
            if crate::cst::opaque::glob::matches(pat.as_bytes(), fold_for_glob(first).as_bytes()) != Some(false)
                && !out.iter().any(|existing| existing == first)
            {
                out.push(first.to_string());
            }
        }
        out
    })
}

fn strip_dir_prefix<'a>(path: &'a AnyCase, dir: &AnyCase) -> Option<&'a str> {
    path.after(dir)?.strip_prefix('/').filter(|r| !r.is_empty())
}

pub(crate) fn blocks_dotdot(dir_before_dotdot: &str) -> bool {
    LINE_LINKS.with(|slot| {
        let s = slot.borrow();
        if s.unpinned_link || s.opaque_anywhere {
            return true;
        }
        if s.opaque_dirs.is_empty() && s.named.is_empty() {
            return false;
        }
        let c = canon(dir_before_dotdot);
        s.opaque_dirs.iter().any(|dir| strictly_below(&c, dir)) || s.named.iter().any(|link| at_or_below(&c, link))
    })
}

/// Virtual walk for paths without a real filesystem folder (`cwd == None` relative paths or
/// `UNKNOWN_WORKDIR` with no reported folder).
pub(crate) fn blocks_virtual(raw: &str, follow_last: bool) -> bool {
    if !any_active() {
        return false;
    }
    if is_unpinned() {
        return true;
    }
    let full = if raw.starts_with('/') { raw.to_string() } else { format!("{NO_CWD_BASE}/{raw}") };
    let follow_last = follow_last || full.ends_with('/') || full.ends_with("/.");
    let parts: Vec<&str> = full.split('/').filter(|p| !matches!(*p, "" | ".")).collect();
    let mut done: Vec<&str> = Vec::new();
    for (idx, part) in parts.iter().enumerate() {
        if *part == ".." {
            let at_virtual_base = done.as_slice() == ["__SAFE_CHAINS_REL__"] || done.as_slice() == ["safe-chains-unknown-workdir"];
            if !done.is_empty() && !at_virtual_base && blocks_dotdot(&format!("/{}", done.join("/"))) {
                return true;
            }
            if at_virtual_base {
                return false;
            }
            done.pop();
            continue;
        }
        let is_last = idx + 1 == parts.len();
        let follow_this = !is_last || follow_last;
        if follow_this && has_named_or_unpinned() {
            let dir = format!("/{}", done.join("/"));
            if part.contains(['*', '?', '[']) {
                if glob_hits_link(&dir, part) {
                    return true;
                }
            } else {
                let candidate = if done.is_empty() { format!("/{part}") } else { format!("{dir}/{part}") };
                if hits_named(&candidate) {
                    return true;
                }
            }
        }
        done.push(part);
    }
    false
}
