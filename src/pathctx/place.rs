//! Placing a path argument, once: joined onto the working directory, followed through links on disk,
//! and written relative to the project root when it lands inside it. [`place`] is the only
//! constructor of [`Placed`], so a judge that takes `&Placed` cannot be handed text nobody placed.
//!
//! A placed path keeps two readings: where the kernel takes it (`physical`) and how it was spelled
//! (`spelled`, joined lexically). A name rule is asked of both and the worse answer stands, so a link
//! can only add a refusal for the name it was given, never remove one for the place it leads.

use std::cell::{Cell, RefCell};

use super::home::home_path_inside_root;
use super::lexical::{
    climbs_past_top_component, expand_home, express_relative_to_root, home_dir, lexical_join, names_data_volume_dotdot,
    names_data_volume_dotdot_joined, names_no_known_directory, names_no_known_directory_other, plain_data_volume_session_dir,
};
use super::{CURRENT, UNRESOLVED_CWD, anchor, folder};

pub(in crate::pathctx) mod boot_volume;
pub(in crate::pathctx) mod physical;

thread_local! {
    static ON_THE_LINK: Cell<bool> = const { Cell::new(false) };
    static HERE: RefCell<Option<Here>> = const { RefCell::new(None) };
    static EXTENDED_GLOB_CWD: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn swap_extended_glob_cwd(ext: bool) -> bool {
    EXTENDED_GLOB_CWD.with(|c| c.replace(ext))
}

/// A path as the kernel will take it and as it was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Placed(Inner);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Inner {
    Real { physical: String, spelled: String },
    Unknown { text: String },
}

impl Placed {
    fn real(physical: String, spelled: String) -> Placed {
        Placed(Inner::Real { physical, spelled })
    }

    fn unknown(text: &str) -> Placed {
        Placed(Inner::Unknown { text: text.to_string() })
    }

    /// The place to judge: root-relative inside the project, absolute outside it. For a path that
    /// names no place (`$VAR`) it is the text itself, which every judge refuses to pin.
    pub(crate) fn judged(&self) -> &str {
        match &self.0 {
            Inner::Real { physical, .. } => physical,
            Inner::Unknown { text } => text,
        }
    }

    /// The path as it was written, joined onto the working directory without following a link.
    pub(crate) fn spelled(&self) -> &str {
        match &self.0 {
            Inner::Real { spelled, .. } => spelled,
            Inner::Unknown { text } => text,
        }
    }

    pub(crate) fn into_judged(self) -> String {
        match self.0 {
            Inner::Real { physical, .. } => physical,
            Inner::Unknown { text } => text,
        }
    }
}

/// The folder the harness reported, placed once at hook entry in both forms: `logical` as the shell
/// spells it (`cd` joins on it, as `cd -L` does) and `physical` as the kernel takes it (`git -C`,
/// `tmux -c` and `find -execdir` call `chdir(2)`, and so do file operands).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Here {
    pub(crate) logical: String,
    pub(crate) physical: String,
    /// Whether the harness runs the command in this folder. Codex's reported cwd is only a hint (its
    /// `workdir` is left out of the payload), so there the folder is judged for what a link in it
    /// would add to a refusal and is never a place a command is taken to run.
    pub(crate) runs_there: bool,
}

pub(super) fn note_here(reported: Option<&str>, runs_there: bool) {
    let here = reported
        .filter(|c| {
            c.starts_with('/')
                && !folder::is_unknown(c)
                && *c != super::UNRESOLVED_CWD
                && !c.contains('$')
                && !c.contains("__SAFE_CHAINS_")
                && !names_data_volume_dotdot(c)
        })
        .map(|reported| {
            let logical = plain_data_volume_session_dir(reported).unwrap_or_else(|| reported.to_string());
            Here { physical: physical::resolve_chdir(&logical).unwrap_or_else(|| lexical_join("/", &logical)), logical, runs_there }
        });
    HERE.with(|h| *h.borrow_mut() = here);
}

pub(super) fn swap_here(here: Option<Here>) -> Option<Here> {
    HERE.with(|h| h.replace(here))
}

pub(crate) fn here() -> Option<Here> {
    HERE.with(|h| h.borrow().clone())
}

/// The folder a command in the unknown folder runs in on disk: the reported one with any `cd` below
/// the unknown folder applied.
pub(super) fn here_below(cwd: &str) -> Option<String> {
    let below = cwd.strip_prefix(crate::targets::UNKNOWN_WORKDIR)?;
    if !(below.is_empty() || below.starts_with('/')) {
        return None;
    }
    Some(format!("{}{below}", here()?.logical.trim_end_matches('/')))
}

/// The folder a command in the unknown folder runs in on disk when the harness guarantees it.
pub(super) fn folder_below(cwd: &str) -> Option<String> {
    here().filter(|h| h.runs_there)?;
    here_below(cwd)
}

/// Whether the path being judged is a link the command acts on, not one it goes through.
pub(crate) fn keeps_the_link() -> bool {
    ON_THE_LINK.get()
}

/// Runs `judge` with the last component of every path kept, not followed: the command acts on a link
/// named there (`cp -R link x`, `chmod -h`), not on what it leads to. A path ending in `/` or `/.`
/// is still followed, as the kernel follows it.
pub(crate) fn on_the_link<T>(judge: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            ON_THE_LINK.set(self.0);
        }
    }
    let _restore = Restore(ON_THE_LINK.replace(true));
    judge()
}

fn through_a_link_in_here(cwd: &str, path: &str, follow_last: bool) -> Option<String> {
    let Some(folder) = here_below(cwd) else {
        let raw = format!("{}/{path}", cwd.trim_end_matches('/'));
        return super::line_links::blocks_virtual(&raw, follow_last).then(|| UNRESOLVED_CWD.to_string());
    };
    let real = physical::resolve(&format!("{}/{path}", folder.trim_end_matches('/')), follow_last)?;
    (real == UNRESOLVED_CWD || here().is_some_and(|h| h.runs_there) || crate::engine::resolve::regions::names_a_secret_text(&real))
        .then_some(real)
}

/// Place `path` for `use_` against the ambient folder and project root. The result is judged as
/// [`Placed::judged`] says; with no context at all it is the path as written.
pub(crate) fn place(path: &str, use_: Option<anchor::Use>) -> Placed {
    place_at(crate::engine::resolve::locus::WordPosition::Local, path, use_)
}

pub(crate) fn place_at(pos: crate::engine::resolve::locus::WordPosition<'_>, path: &str, use_: Option<anchor::Use>) -> Placed {
    use crate::engine::resolve::locus::{WordReading, classify_word};
    match classify_word(pos, path) {
        WordReading::AddressAllowed => Placed::real(path.to_string(), path.to_string()),
        WordReading::AddressDenied { .. } => Placed::unknown(path),
        WordReading::DualLocal(extracted, raw) => {
            let p_ext = place_local(extracted, use_);
            let p_raw = place_local(raw, use_);
            let r_ext = crate::engine::resolve::regions::classify_region(&p_ext);
            let r_raw = crate::engine::resolve::regions::classify_region(&p_raw);
            if (r_raw.write_locus, r_raw.read_locus, r_raw.reads_secret) > (r_ext.write_locus, r_ext.read_locus, r_ext.reads_secret) {
                p_raw
            } else {
                p_ext
            }
        }
        WordReading::Local(local) | WordReading::AddressOrLocal { local, .. } => place_local(local, use_),
    }
}

fn place_local(path: &str, use_: Option<anchor::Use>) -> Placed {
    if path.contains('$') {
        return Placed::unknown(path);
    }
    if crate::cst::opaque::glob::is_active_extended_glob(path) {
        return Placed::unknown(super::UNRESOLVED_CWD);
    }
    if path.is_empty() {
        return Placed::real(String::new(), String::new());
    }
    let follow_last = use_ != Some(anchor::Use::Rebind) && !ON_THE_LINK.get();
    if super::target_is_remote() {
        if path.starts_with('~') {
            return Placed::real(path.to_string(), path.to_string());
        }
        return CURRENT.with(|c| {
            let ctx = c.borrow();
            if path.starts_with('/') {
                let lexical = lexical_join("/", path);
                return Placed::real(lexical.clone(), lexical);
            }
            if let Some(cwd) = ctx.cwd.as_deref().filter(|c| c.starts_with('/')) {
                let placed = folder::place(cwd, path, use_).unwrap_or_else(|| lexical_join("/", &format!("{cwd}/{path}")));
                return Placed::real(placed.clone(), placed);
            }
            Placed::real(path.to_string(), path.to_string())
        });
    }
    let root = CURRENT.with(|c| c.borrow().root.clone()).filter(|r| r.starts_with('/') && !folder::is_unknown(r));
    if path.starts_with('~') {
        if names_data_volume_dotdot(path) || expand_home(path).as_deref().is_some_and(names_data_volume_dotdot) {
            return Placed::unknown(UNRESOLVED_CWD);
        }
        let spelled = home_path_inside_root(path).unwrap_or_else(|| path.to_string());
        let real = expand_home(path)
            .and_then(|abs| physical::resolve(&abs, follow_last))
            .map(|real| root.as_deref().map_or_else(|| real.clone(), |root| express_relative_to_root(&real, root)));
        return Placed::real(real.unwrap_or_else(|| spelled.clone()), spelled);
    }
    CURRENT.with(|c| {
        let ctx = c.borrow();
        match (ctx.cwd.as_deref(), ctx.root.as_deref()) {
            (Some(cwd), Some(root)) if cwd.starts_with('/') && root.starts_with('/') => {
                if !path.starts_with('/')
                    && (names_data_volume_dotdot_joined(cwd, path) || (ctx.cwd_from_data_volume && climbs_past_top_component(cwd, path)))
                {
                    return Placed::unknown(UNRESOLVED_CWD);
                }
                if !path.starts_with('/')
                    && !use_.is_some_and(anchor::Use::mutates)
                    && let Some(real) = through_a_link_in_here(cwd, path, follow_last)
                {
                    return Placed::real(real, path.to_string());
                }
                if folder::is_unknown(root)
                    && !path.starts_with('/')
                    && !use_.is_some_and(anchor::Use::mutates)
                    && !super::reported_is_secret()
                    && let Some(placed) = folder::place(cwd, path, use_)
                {
                    return Placed::real(placed.clone(), placed);
                }
                let raw = if path.starts_with('/') {
                    path.to_string()
                } else {
                    folder::place(cwd, path, use_).map_or_else(
                        || format!("{}/{path}", cwd.trim_end_matches('/')),
                        |placed| format!("{}/{placed}", root.trim_end_matches('/')),
                    )
                };
                if names_data_volume_dotdot(&raw) {
                    return Placed::unknown(UNRESOLVED_CWD);
                }
                let lexical = express_relative_to_root(&lexical_join("/", &raw), root);
                match physical::resolve(&raw, follow_last) {
                    Some(real) => Placed::real(express_relative_to_root(&real, root), lexical),
                    None => Placed::real(lexical.clone(), lexical),
                }
            }
            _ if names_data_volume_dotdot(path) => Placed::unknown(UNRESOLVED_CWD),
            _ if ctx.cwd.as_deref() == Some(super::UNRESOLVED_CWD) && EXTENDED_GLOB_CWD.with(Cell::get) && !path.starts_with('/') => {
                Placed::unknown(super::UNRESOLVED_CWD)
            }
            _ if path.starts_with('/') => {
                Placed::real(physical::resolve(path, follow_last).unwrap_or_else(|| path.to_string()), path.to_string())
            }
            _ => {
                if super::line_links::blocks_virtual(path, follow_last) {
                    return Placed::unknown(UNRESOLVED_CWD);
                }
                Placed::real(path.to_string(), path.to_string())
            }
        }
    })
}

/// The directory the kernel would open for absolute `path`, or `path` when nothing on it is a link.
pub(crate) fn physical_directory(path: &str) -> String {
    if !path.starts_with('/') {
        return path.to_string();
    }
    physical::resolve_chdir(path).unwrap_or_else(|| path.to_string())
}

/// The directory the kernel would open for `path`, normalized when no link or unresolvable pattern
/// lies along it.
pub(crate) fn placed_literal_directory(path: &str) -> String {
    if !path.starts_with('/') || names_no_known_directory(path) {
        return UNRESOLVED_CWD.to_string();
    }
    physical::resolve_chdir(path).unwrap_or_else(|| lexical_join("/", path))
}

/// Resolve a `cd` target to a new working directory (`None` only when `cur` is missing for a
/// relative target; unpinnable or divergent multi-landing targets yield `UNRESOLVED_CWD`).
pub fn join_cwd(cur: Option<&str>, target: &str) -> Option<String> {
    join_cwd_mode(cur, target, false)
}

/// The cwd after a command that calls `chdir(2)` on `target` (`git -C`, `tmux -c`, `find -execdir`).
pub(crate) fn join_cwd_chdir(cur: Option<&str>, target: &str) -> Option<String> {
    let on_disk = cur.filter(|c| folder::is_unknown(c)).and_then(folder_below);
    join_cwd_mode(on_disk.as_deref().or(cur), target, true)
}

pub fn join_cwd_mode(cur: Option<&str>, target: &str, physical: bool) -> Option<String> {
    let mut landed = join_cwd_candidates(cur, target, physical)?;
    if landed.len() == 1 { landed.pop() } else { Some(UNRESOLVED_CWD.to_string()) }
}

/// All candidate folders `cd` may land in (both spelled and followed when plain `cd` with `..`
/// crosses a symlink whose followed parent differs from its text parent).
pub(crate) fn join_cwd_candidates(cur: Option<&str>, target: &str, physical: bool) -> Option<Vec<String>> {
    let expanded = match expand_home(target) {
        Some(t) => t,
        None => return Some(vec![UNRESOLVED_CWD.to_string()]),
    };
    if names_no_known_directory_other(&expanded) {
        return Some(vec![UNRESOLVED_CWD.to_string()]);
    }
    let is_file_url = crate::engine::resolve::locus::url::file_url_local(target).is_some();
    let relative_to_cur = !is_file_url && !target.starts_with('~') && !expanded.starts_with('/') && cur.is_some_and(|c| c.starts_with('/'));
    if !relative_to_cur && (names_data_volume_dotdot(target) || names_data_volume_dotdot(&expanded)) {
        return Some(vec![UNRESOLVED_CWD.to_string()]);
    }
    let raw = if let Some((base, rel)) = declared_substitution_directory(cur, &expanded) {
        if base == UNRESOLVED_CWD {
            return Some(vec![UNRESOLVED_CWD.to_string()]);
        }
        if rel.is_empty() { base } else { format!("{}/{}", base.trim_end_matches('/'), rel) }
    } else if target == "~" || target.starts_with("~/") {
        if target.starts_with("~/") && home_dir().is_none() {
            return Some(vec![UNRESOLVED_CWD.to_string()]);
        }
        expanded.into_owned()
    } else if expanded.starts_with('/') {
        expanded.into_owned()
    } else if cur == Some(UNRESOLVED_CWD) {
        return Some(vec![UNRESOLVED_CWD.to_string()]);
    } else {
        let c = cur.filter(|c| c.starts_with('/'))?;
        if CURRENT.with(|ctx| ctx.borrow().cwd_from_data_volume) && climbs_past_top_component(c, &expanded) {
            return Some(vec![UNRESOLVED_CWD.to_string()]);
        }
        format!("{}/{expanded}", c.trim_end_matches('/'))
    };
    Some(chdir_lands(&raw, physical))
}

fn has_dotdot_after_component(path: &str) -> bool {
    path.split('/')
        .filter(|s| !matches!(*s, "" | "."))
        .skip_while(|s| *s == "..")
        .skip(1)
        .any(|s| s == "..")
}

fn chdir_lands(raw: &str, physical: bool) -> Vec<String> {
    let lexical = lexical_join("/", raw);
    if lexical == UNRESOLVED_CWD {
        return vec![lexical];
    }
    let disk_raw = match here_below(raw) {
        Some(disk) => std::borrow::Cow::Owned(disk),
        None => std::borrow::Cow::Borrowed(raw),
    };
    let line_checked = if super::line_links::any_active() {
        let res = physical::resolve_chdir(&disk_raw);
        if res.as_deref() == Some(UNRESOLVED_CWD) || (disk_raw.as_ref() != raw && super::line_links::blocks_virtual(raw, true)) {
            return vec![UNRESOLVED_CWD.to_string()];
        }
        Some(res)
    } else {
        None
    };
    if physical {
        let resolved = (if disk_raw.as_ref() == raw { line_checked } else { None }).unwrap_or_else(|| physical::resolve_chdir(raw));
        return vec![resolved.unwrap_or(lexical)];
    }
    if !has_dotdot_after_component(raw) {
        return vec![lexical];
    }
    let disk_lexical = match here_below(raw) {
        Some(disk) => {
            let lex = lexical_join("/", &disk);
            if lex == UNRESOLVED_CWD {
                return vec![UNRESOLVED_CWD.to_string()];
            }
            std::borrow::Cow::Owned(lex)
        }
        None => std::borrow::Cow::Borrowed(lexical.as_str()),
    };
    match line_checked.unwrap_or_else(|| physical::resolve_chdir(&disk_raw)) {
        None => vec![lexical],
        Some(followed) if followed != UNRESOLVED_CWD => {
            use crate::engine::resolve::regions::Spelled;
            let lex_followed = physical::resolve_chdir(&disk_lexical).unwrap_or_else(|| disk_lexical.into_owned());
            if Spelled::of(&lex_followed) == Spelled::of(&followed) { vec![lexical] } else { vec![lexical, followed] }
        }
        Some(_) => vec![UNRESOLVED_CWD.to_string()],
    }
}

/// Base directory and relative tail where `cd` of a declared substitution lands. `None` when
/// `expanded` is not one of those sentinels.
fn declared_substitution_directory(cur: Option<&str>, expanded: &str) -> Option<(String, String)> {
    use crate::engine::facet::{FacetTerm, LocalLocus};
    let after = expanded.strip_prefix(crate::cst::eval::TAGGED_PREFIX)?;
    let (term, tail) = after.split_once("__").unwrap_or(("", ""));
    let Some(tag) = LocalLocus::from_term(&term.to_lowercase().replace('_', "-")) else {
        return Some((UNRESOLVED_CWD.to_string(), String::new()));
    };
    let Some(cur) = cur.filter(|c| c.starts_with('/') && *c != UNRESOLVED_CWD) else {
        return Some((UNRESOLVED_CWD.to_string(), String::new()));
    };
    let here = crate::engine::resolve::locus::read_locus(cur);
    if here == tag {
        let rel = tail.trim_start_matches('/').to_string();
        return Some((cur.to_string(), rel));
    }
    let in_band = |locus: LocalLocus| locus >= LocalLocus::SandboxScope && locus <= LocalLocus::WorktreeTrusted;
    if in_band(tag) && !in_band(here) {
        return Some((UNRESOLVED_CWD.to_string(), String::new()));
    }
    let base = match tag {
        LocalLocus::Temp => "/tmp",
        _ => return Some((UNRESOLVED_CWD.to_string(), String::new())),
    };
    let rel = tail.trim_start_matches('/').to_string();
    Some((base.to_string(), rel))
}
