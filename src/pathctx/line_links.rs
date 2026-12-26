//! Names earlier parts of the same command line may have created, copied, or moved as links,
//! moved directories whose `..` can no longer be trusted, and plain files made by `>` redirects.

use std::cell::{Cell, RefCell};

use super::lexical::{expand_home, lexical_join, names_data_volume_dotdot};
use super::place::{folder_below, here_below, physical};
use super::{UNRESOLVED_CWD, cwd, folder};
use crate::engine::resolve::regions::AnyCase;

const MAX_RECORDED: usize = 256;
const NO_CWD_BASE: &str = "/__SAFE_CHAINS_REL__";

#[derive(Clone, Default, Debug)]
pub(crate) struct LineLinks {
    named: Vec<AnyCase>,
    moved_sources: Vec<AnyCase>,
    plain_files: Vec<AnyCase>,
    unpinned_link: bool,
    moved_any: bool,
    link_version: u64,
    moved_version: u64,
}

impl LineLinks {
    pub(crate) fn is_empty(&self) -> bool {
        self.named.is_empty() && self.moved_sources.is_empty() && !self.unpinned_link && !self.moved_any
    }

    pub(crate) fn merge(&mut self, other: LineLinks) {
        if other.unpinned_link {
            self.mark_flag(true);
        }
        if other.moved_any {
            self.mark_flag(false);
        }
        other.named.into_iter().for_each(|p| self.push_entry(p, true));
        other.moved_sources.into_iter().for_each(|p| self.push_entry(p, false));
        for file in other.plain_files {
            if !self.named.iter().any(|n| at_or_below(&file, n) || at_or_below(n, &file)) {
                self.push_plain_file(file);
            }
        }
    }

    fn mark_flag(&mut self, unpinned: bool) {
        let (slot, ver) =
            if unpinned { (&mut self.unpinned_link, &mut self.link_version) } else { (&mut self.moved_any, &mut self.moved_version) };
        if !*slot {
            *slot = true;
            *ver += 1;
        }
        self.plain_files.clear();
    }

    fn push_entry(&mut self, path: AnyCase, is_named: bool) {
        let (flag, list, ver) = if is_named {
            (self.unpinned_link, &mut self.named, &mut self.link_version)
        } else {
            (self.moved_any, &mut self.moved_sources, &mut self.moved_version)
        };
        if flag || list.iter().any(|p| same_path(p, &path)) {
            return;
        }
        if list.len() >= MAX_RECORDED {
            self.mark_flag(is_named);
            return;
        }
        self.plain_files.retain(|f| !at_or_below(f, &path) && !at_or_below(&path, f));
        list.push(path);
        *ver += 1;
    }

    fn push_plain_file(&mut self, path: AnyCase) {
        if !self.unpinned_link && self.plain_files.len() < MAX_RECORDED && !self.plain_files.iter().any(|p| same_path(p, &path)) {
            self.plain_files.push(path);
        }
    }
}

thread_local! {
    static LINE_LINKS: RefCell<LineLinks> = const { RefCell::new(LineLinks {
        named: Vec::new(),
        moved_sources: Vec::new(),
        plain_files: Vec::new(),
        unpinned_link: false,
        moved_any: false,
        link_version: 0,
        moved_version: 0,
    }) };
    static CONCURRENT_DEPTH: Cell<u32> = const { Cell::new(0) };
    static SAW_ASYNC: Cell<bool> = const { Cell::new(false) };
}

pub(crate) struct ConcurrentGuard;
impl Drop for ConcurrentGuard {
    fn drop(&mut self) {
        CONCURRENT_DEPTH.set(CONCURRENT_DEPTH.get().saturating_sub(1));
    }
}

pub(crate) fn enter_concurrent() -> ConcurrentGuard {
    CONCURRENT_DEPTH.set(CONCURRENT_DEPTH.get().saturating_add(1));
    ConcurrentGuard
}
pub(crate) fn mark_saw_async() {
    SAW_ASYNC.set(true);
}
pub(crate) fn saw_async() -> bool {
    SAW_ASYNC.get()
}
pub(crate) fn is_concurrent() -> bool {
    CONCURRENT_DEPTH.get() > 0 || SAW_ASYNC.get()
}
pub(crate) fn clear() {
    LINE_LINKS.with(|slot| *slot.borrow_mut() = LineLinks::default());
    CONCURRENT_DEPTH.set(0);
    SAW_ASYNC.set(false);
}
pub(crate) fn snapshot() -> LineLinks {
    LINE_LINKS.with(|slot| slot.borrow().clone())
}
pub(crate) fn restore(state: LineLinks) {
    LINE_LINKS.with(|slot| *slot.borrow_mut() = state);
}
pub(crate) fn effect_version() -> u64 {
    LINE_LINKS.with(|slot| {
        let s = slot.borrow();
        s.link_version + s.moved_version
    })
}
pub(crate) fn link_version() -> u64 {
    LINE_LINKS.with(|slot| slot.borrow().link_version)
}
pub(crate) fn moved_version() -> u64 {
    LINE_LINKS.with(|slot| slot.borrow().moved_version)
}
pub(crate) fn any_active() -> bool {
    LINE_LINKS.with(|slot| !slot.borrow().is_empty())
}
pub(crate) fn has_named_or_unpinned() -> bool {
    LINE_LINKS.with(|slot| slot.borrow().unpinned_link || !slot.borrow().named.is_empty())
}
pub(crate) fn is_unpinned() -> bool {
    LINE_LINKS.with(|slot| slot.borrow().unpinned_link)
}
pub(crate) fn record_unpinned() {
    LINE_LINKS.with(|slot| slot.borrow_mut().mark_flag(true));
}
pub(crate) fn record_moved_any() {
    LINE_LINKS.with(|slot| slot.borrow_mut().mark_flag(false));
}

fn canon(path: &str) -> AnyCase {
    let trimmed = path.trim_end_matches('/');
    AnyCase::of(if trimmed.is_empty() { "/" } else { trimmed })
}

fn same_path(a: &AnyCase, b: &AnyCase) -> bool {
    a.after(b).is_some() && b.after(a).is_some()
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

fn collect_forms(raw: &str, follow_last: bool) -> Option<Vec<AnyCase>> {
    let lex = lexical_join("/", raw);
    if lex == UNRESOLVED_CWD {
        return None;
    }
    let mut forms = vec![canon(&lex)];
    if !raw.starts_with(NO_CWD_BASE) && !folder::is_unknown(raw) {
        match physical::resolve(raw, follow_last) {
            Some(ref real) if real == UNRESOLVED_CWD => return None,
            Some(real) => forms.push(canon(&real)),
            None => {}
        }
    }
    Some(forms)
}

fn all_forms(path: &str, fallback_no_cwd: bool, follow_last: bool) -> Option<Vec<AnyCase>> {
    let raw = resolve_input_raw(path, fallback_no_cwd)?;
    let mut forms = collect_forms(&raw, follow_last)?;
    if let Some(disk) = here_below(&raw) {
        forms.extend(collect_forms(&disk, follow_last)?);
    }
    Some(forms)
}

fn record_path(path: &str, is_named: bool) {
    match all_forms(path, true, false) {
        Some(forms) => LINE_LINKS.with(|slot| {
            let mut s = slot.borrow_mut();
            forms.into_iter().for_each(|f| s.push_entry(f, is_named));
        }),
        None => LINE_LINKS.with(|slot| slot.borrow_mut().mark_flag(is_named)),
    }
}

pub(crate) fn record_named(dest: &str) {
    record_path(dest, true);
}
pub(crate) fn record_moved_source(src: &str) {
    record_path(src, false);
}

pub(crate) fn disk_path_for_exemption(path: &str, allow_trailing_slash: bool) -> Option<String> {
    if path.is_empty() || (!allow_trailing_slash && path.ends_with('/')) || has_unpinnable(path) {
        return None;
    }
    let trimmed = path.trim_end_matches('/');
    let resolved = (!trimmed.is_empty()).then(|| expand_home(trimmed)).flatten()?;
    if resolved.starts_with('~') || has_unpinnable(&resolved) {
        return None;
    }
    let raw = if resolved.starts_with('/') {
        (!folder::is_unknown(&resolved)).then(|| resolved.into_owned())?
    } else {
        let c = cwd().filter(|c| c.starts_with('/') && c != UNRESOLVED_CWD)?;
        let base = if folder::is_unknown(&c) { folder_below(&c)? } else { c };
        format!("{}/{resolved}", base.trim_end_matches('/'))
    };
    let lex = lexical_join("/", &raw);
    if lex == UNRESOLVED_CWD {
        return None;
    }
    match physical::resolve(&raw, false) {
        Some(ref real) if real == UNRESOLVED_CWD => None,
        Some(real) => Some(real),
        None => Some(lex),
    }
}

pub(crate) fn is_untouched(path: &str) -> bool {
    let Some(forms) = all_forms(path, false, false) else { return false };
    LINE_LINKS.with(|slot| {
        let s = slot.borrow();
        !s.unpinned_link && forms.iter().all(|c| !s.named.iter().any(|n| at_or_below(c, n) || at_or_below(n, c)))
    })
}

pub(crate) fn record_plain_file(target: &str) {
    if is_concurrent() || !is_untouched(target) {
        return;
    }
    let Some(disk) = disk_path_for_exemption(target, false) else { return };
    let ok = match std::fs::symlink_metadata(&disk) {
        Ok(meta) => meta.file_type().is_file(),
        Err(err) => err.kind() == std::io::ErrorKind::NotFound,
    };
    if ok && let Some(forms) = all_forms(target, false, false) {
        LINE_LINKS.with(|slot| {
            let mut s = slot.borrow_mut();
            forms.into_iter().for_each(|f| s.push_plain_file(f));
        });
    }
}

pub(crate) fn is_plain_file_on_line(src: &str) -> bool {
    if is_concurrent() || !is_untouched(src) {
        return false;
    }
    let Some(forms) = all_forms(src, false, false) else { return false };
    LINE_LINKS.with(|slot| forms.iter().any(|c| slot.borrow().plain_files.iter().any(|p| same_path(c, p))))
}

pub(crate) fn any_named_under_operand(base: &str) -> bool {
    if !has_named_or_unpinned() || is_unpinned() {
        return is_unpinned();
    }
    let Some(dirs) = all_forms(base, true, true) else { return true };
    LINE_LINKS.with(|slot| {
        dirs.iter()
            .any(|dir| slot.borrow().named.iter().any(|l| at_or_below(l, dir) || at_or_below(dir, l)))
    })
}

pub(crate) fn hits_named(candidate: &str) -> bool {
    LINE_LINKS.with(|slot| slot.borrow().unpinned_link || slot.borrow().named.iter().any(|l| at_or_below(&canon(candidate), l)))
}

fn fold_for_glob(text: &str) -> String {
    if crate::engine::resolve::regions::current_os() == "macos" { text.to_lowercase() } else { text.to_string() }
}

pub(crate) fn glob_hits_link(dir: &str, pattern: &str) -> bool {
    LINE_LINKS.with(|slot| {
        let s = slot.borrow();
        if s.unpinned_link || s.named.is_empty() {
            return s.unpinned_link;
        }
        let (dir_c, pat) = (canon(dir), fold_for_glob(pattern));
        s.named.iter().any(|link| {
            strip_dir_prefix(link, &dir_c).is_some_and(|rest| {
                !rest.contains('/') && crate::cst::opaque::glob::matches(pat.as_bytes(), fold_for_glob(rest).as_bytes()) != Some(false)
            })
        })
    })
}

pub(crate) fn glob_ancestors(dir: &str, pattern: &str) -> Vec<String> {
    LINE_LINKS.with(|slot| {
        let s = slot.borrow();
        if s.named.is_empty() {
            return Vec::new();
        }
        let (dir_c, pat) = (canon(dir), fold_for_glob(pattern));
        let mut out = Vec::new();
        for link in &s.named {
            if let Some((first, _)) = strip_dir_prefix(link, &dir_c).and_then(|rest| rest.split_once('/'))
                && crate::cst::opaque::glob::matches(pat.as_bytes(), fold_for_glob(first).as_bytes()) != Some(false)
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
        if s.unpinned_link || s.moved_any {
            return true;
        }
        let c = canon(dir_before_dotdot);
        s.named.iter().any(|link| at_or_below(&c, link)) || s.moved_sources.iter().any(|src| at_or_below(&c, src))
    })
}

pub(crate) fn blocks_virtual(raw: &str, follow_last: bool) -> bool {
    if !any_active() || is_unpinned() {
        return is_unpinned();
    }
    let full = if raw.starts_with('/') { raw.to_string() } else { format!("{NO_CWD_BASE}/{raw}") };
    let follow_last = follow_last || full.ends_with('/') || full.ends_with("/.");
    let parts: Vec<&str> = full.split('/').filter(|p| !matches!(*p, "" | ".")).collect();
    let mut done: Vec<&str> = Vec::new();
    for (idx, part) in parts.iter().enumerate() {
        if *part == ".." {
            let at_base = done.as_slice() == ["__SAFE_CHAINS_REL__"] || done.as_slice() == ["safe-chains-unknown-workdir"];
            if !done.is_empty() && !at_base && blocks_dotdot(&format!("/{}", done.join("/"))) {
                return true;
            }
            if at_base {
                return false;
            }
            done.pop();
            continue;
        }
        if (idx + 1 < parts.len() || follow_last) && has_named_or_unpinned() {
            let dir = format!("/{}", done.join("/"));
            let hit = if part.contains(['*', '?', '[']) {
                glob_hits_link(&dir, part)
            } else {
                hits_named(&if done.is_empty() { format!("/{part}") } else { format!("{dir}/{part}") })
            };
            if hit {
                return true;
            }
        }
        done.push(part);
    }
    false
}
