use std::collections::{HashSet, VecDeque};
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use super::metadata::{could_be_the_component, glob_names_protected};
use crate::pathctx;

mod programs;
pub(crate) use programs::{SafeChainsPrograms, folder_holds_protected, programs_below};

#[derive(PartialEq)]
struct Anchor {
    lexical: PathBuf,
    physical: PathBuf,
    pointed_at: bool,
    exists: bool,
}

#[derive(Default)]
pub(crate) struct OpenCodePlaces {
    dirs: Vec<Anchor>,
    files: Vec<Anchor>,
    pub(crate) unplaceable: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Asked {
    pub(crate) shell: bool,
    pub(crate) moves: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Extent {
    Itself,
    Within,
}

pub(crate) fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(comp.as_os_str());
                }
            }
            _ => out.push(comp.as_os_str()),
        }
    }
    out
}

pub(crate) fn resolve_physical(path: &Path) -> PathBuf {
    let lex = normalize_lexical(path);
    let mut prefix = PathBuf::new();
    let mut tail = PathBuf::new();
    let mut in_tail = false;
    for comp in lex.components() {
        if !in_tail && comp.as_os_str().to_str().is_some_and(|s| s.contains(['*', '?', '['])) {
            in_tail = true;
        }
        if in_tail {
            tail.push(comp.as_os_str());
        } else {
            prefix.push(comp.as_os_str());
        }
    }
    let resolved = match prefix.to_str() {
        Some(raw) if raw.starts_with('/') => PathBuf::from(pathctx::resolve_physical(raw)),
        _ => prefix,
    };
    if tail.as_os_str().is_empty() { resolved } else { resolved.join(tail) }
}

pub(crate) fn gather_homes() -> Vec<PathBuf> {
    let mut homes = Vec::new();
    if let Some(home) = pathctx::home_dir() {
        let p = PathBuf::from(home);
        if p.is_absolute() {
            homes.push(p);
        }
    }
    if let Some(val) = std::env::var_os("OPENCODE_TEST_HOME").filter(|v| !v.is_empty()) {
        let p = PathBuf::from(val);
        if p.is_absolute() && !homes.contains(&p) {
            homes.push(p);
        }
    }
    homes
}

/// The places a setting's value may name, or `None` when it names none that can be worked out.
/// OpenCode resolves a relative value against the folder its service runs in, which need not be the
/// session's, so every base is read.
fn setting_places(raw: &OsStr, homes: &[PathBuf], bases: &[PathBuf]) -> Option<Vec<PathBuf>> {
    if raw.is_empty() {
        return Some(Vec::new());
    }
    let text = raw.to_str()?;
    if Path::new(text).is_absolute() {
        return Some(vec![PathBuf::from(text)]);
    }
    let mut out: Vec<PathBuf> = bases.iter().map(|base| base.join(text)).collect();
    if out.is_empty() {
        return None;
    }
    if let Some(rest) = text.strip_prefix('~') {
        let rest = match rest.strip_prefix('/') {
            Some(below) => below,
            None if rest.is_empty() => "",
            None => return None,
        };
        if homes.is_empty() {
            return None;
        }
        out.extend(homes.iter().map(|home| home.join(rest)));
    }
    out.dedup();
    Some(out)
}

fn anchor(raw: &Path, from_setting: bool) -> Anchor {
    let lexical = normalize_lexical(raw);
    let physical = resolve_physical(&lexical);
    let meta = if pathctx::target_is_remote() { None } else { std::fs::symlink_metadata(&lexical).ok() };
    let exists = meta.is_some();
    let linked = meta.is_some_and(|meta| meta.file_type().is_symlink());
    Anchor { lexical, physical, pointed_at: from_setting || linked, exists }
}

fn push_unique(list: &mut Vec<Anchor>, new: Anchor) {
    if !list.contains(&new) {
        list.push(new);
    }
}

const MAX_PLUGIN_ENTRIES: usize = 2048;

fn anchor_plugin_links(plugin_dir: &Path, places: &mut OpenCodePlaces) {
    let mut visited = HashSet::new();
    let mut queue = VecDeque::from([plugin_dir.to_path_buf()]);
    if let Ok(canon) = std::fs::canonicalize(plugin_dir) {
        visited.insert(canon);
    }
    let mut seen = 0usize;
    while let Some(dir) = queue.pop_front() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > MAX_PLUGIN_ENTRIES {
                places.unplaceable = true;
                return;
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if ft.is_symlink() {
                let is_dir = std::fs::metadata(&path).is_ok_and(|meta| meta.is_dir());
                let list = if is_dir { &mut places.dirs } else { &mut places.files };
                push_unique(list, anchor(&path, false));
                if is_dir
                    && let Ok(canon) = std::fs::canonicalize(&path)
                    && visited.insert(canon)
                {
                    queue.push_back(path);
                }
            } else if ft.is_dir()
                && entry.file_name() != ".git"
                && let Ok(canon) = std::fs::canonicalize(&path)
                && visited.insert(canon)
            {
                queue.push_back(path);
            }
        }
    }
}

impl OpenCodePlaces {
    pub(crate) fn gather(folders: &[PathBuf]) -> Self {
        let mut bases = folders.to_vec();
        bases.extend(std::env::current_dir().ok());
        bases.dedup();
        let homes = gather_homes();
        let mut places = Self::default();
        for home in &homes {
            push_unique(&mut places.dirs, anchor(&home.join(".config").join("opencode"), false));
        }
        for (name, below, is_dir) in
            [("XDG_CONFIG_HOME", Some("opencode"), true), ("OPENCODE_CONFIG_DIR", None, true), ("OPENCODE_CONFIG", None, false)]
        {
            let Some(value) = std::env::var_os(name) else {
                continue;
            };
            let Some(found) = setting_places(&value, &homes, &bases) else {
                places.unplaceable = true;
                continue;
            };
            for place in found {
                let place = below.map_or_else(|| place.clone(), |below| place.join(below));
                let list = if is_dir { &mut places.dirs } else { &mut places.files };
                push_unique(list, anchor(&place, true));
            }
        }

        for folder in folders.iter().flat_map(|f| f.ancestors()) {
            for name in ["opencode.json", "opencode.jsonc"] {
                push_unique(&mut places.files, anchor(&folder.join(name), false));
            }
            push_unique(&mut places.dirs, anchor(&folder.join(".opencode"), false));
        }

        // A linked file is written through its target, whose own name says nothing.
        let config_dirs: Vec<PathBuf> = places.dirs.iter().map(|a| a.lexical.clone()).collect();
        for dir in config_dirs {
            for name in ["opencode.json", "opencode.jsonc"] {
                push_unique(&mut places.files, anchor(&dir.join(name), false));
            }
            for name in ["plugin", "plugins"] {
                let plugin_dir = dir.join(name);
                let plugin_anchor = anchor(&plugin_dir, false);
                let dir_exists = plugin_anchor.exists;
                push_unique(&mut places.dirs, plugin_anchor);
                if dir_exists && !pathctx::target_is_remote() {
                    anchor_plugin_links(&plugin_dir, &mut places);
                }
            }
        }
        places
    }

    #[cfg(test)]
    pub(crate) fn of(dirs: &[&Path], files: &[&Path]) -> Self {
        Self {
            dirs: dirs.iter().map(|d| anchor(d, false)).collect(),
            files: files.iter().map(|f| anchor(f, false)).collect(),
            unplaceable: false,
        }
    }

    pub(crate) fn covers(&self, candidate: &Path, fold: bool, asked: Asked) -> bool {
        let lands = |a: &Anchor, extent: Extent| {
            let globs = asked.shell && (a.pointed_at || a.exists);
            let how = Comparison { fold, extent, globs };
            [&a.lexical, &a.physical].iter().any(|place| could_land(candidate, place, how))
        };
        self.unplaceable
            || self.dirs.iter().any(|d| lands(d, Extent::Within))
            || self.files.iter().any(|f| lands(f, Extent::Itself))
            || (asked.moves && self.below(candidate, fold, asked.shell).next().is_some())
    }

    pub(crate) fn below<'a>(&'a self, candidate: &'a Path, fold: bool, globs: bool) -> impl Iterator<Item = (&'a Path, PathBuf)> {
        anchors_below(self.dirs.iter().chain(&self.files).filter(|a| a.pointed_at), candidate, fold, globs)
    }
}

fn anchors_below<'a>(
    anchors: impl Iterator<Item = &'a Anchor> + 'a,
    candidate: &'a Path,
    fold: bool,
    globs: bool,
) -> impl Iterator<Item = (&'a Path, PathBuf)> {
    let depth = candidate.components().count();
    anchors.flat_map(move |a| {
        [&a.lexical, &a.physical].into_iter().filter_map(move |place| {
            let mut parts = place.components();
            for part in candidate.components() {
                if !same_component(part, parts.next()?, fold, globs) {
                    return None;
                }
            }
            let rest: PathBuf = place.components().skip(depth).collect();
            (!rest.as_os_str().is_empty()).then_some((place.as_path(), rest))
        })
    })
}

fn same_component(spelled: Component<'_>, expected: Component<'_>, fold: bool, globs: bool) -> bool {
    match (spelled.as_os_str().to_str(), expected.as_os_str().to_str()) {
        (Some(p), Some(e)) => could_be_the_component(p, e, fold) || (globs && glob_names_protected(p, e)),
        _ => spelled == expected,
    }
}

#[derive(Clone, Copy)]
struct Comparison {
    fold: bool,
    extent: Extent,
    globs: bool,
}

/// Whether `candidate` could be `place` or, unless `exact`, lie inside it, comparing every folder
/// by the rule the region shields use.
fn could_land(candidate: &Path, place: &Path, how: Comparison) -> bool {
    let mut parts = candidate.components();
    for expected in place.components() {
        let Some(part) = parts.next() else {
            return false;
        };
        if !same_component(part, expected, how.fold, how.globs) {
            return false;
        }
    }
    how.extent == Extent::Within || parts.next().is_none()
}

fn session_folders() -> Vec<PathBuf> {
    let root = match pathctx::root() {
        pathctx::Root::Known(root) => Some(root),
        pathctx::Root::Unknown => None,
    };
    let mut out: Vec<PathBuf> = [root, pathctx::cwd()]
        .into_iter()
        .flatten()
        .filter(|f| f.starts_with('/'))
        .map(PathBuf::from)
        .collect();
    out.dedup();
    out
}

fn absolute(form: &str, folders: &[PathBuf]) -> Option<PathBuf> {
    if form.is_empty() {
        return None;
    }
    if let Some(rest) = form.strip_prefix("~/") {
        return gather_homes().first().map(|home| home.join(rest));
    }
    if form.starts_with('/') {
        return Some(PathBuf::from(form));
    }
    folders.first().map(|base| base.join(form))
}

pub(crate) fn shell_write_reaches(placed: &pathctx::Placed, moves: bool) -> bool {
    let folders = session_folders();
    let places = OpenCodePlaces::gather(&folders);
    if places.unplaceable {
        return true;
    }
    let programs = SafeChainsPrograms::gather(&folders);
    let fold = super::current_os() == "macos";
    let asked = Asked { shell: true, moves };
    [placed.spelled(), placed.judged()]
        .into_iter()
        .filter_map(|form| absolute(form, &folders))
        .flat_map(|path| {
            // A linked file's target is held in its system spelling (`/var`, not `/private/var`),
            // while the word, the folder and a link itself may be spelled either way.
            let lexical = normalize_lexical(&path);
            let system = lexical.to_str().map(|text| PathBuf::from(pathctx::system_spelling(text.to_string())));
            [Some(lexical), system].into_iter().flatten()
        })
        .any(|path| places.covers(&path, fold, asked) || programs.covers(&path, fold, asked))
}

fn placed_folder_pair(base: &str, folders: &[PathBuf]) -> Option<(PathBuf, PathBuf)> {
    let placed = pathctx::place(if base.is_empty() { "." } else { base }, None);
    let raw = absolute(placed.judged(), folders).or_else(|| absolute(placed.spelled(), folders))?;
    let lexical = normalize_lexical(&raw);
    let physical = resolve_physical(&lexical);
    Some((lexical, physical))
}

pub(crate) fn reached_below(base: &str) -> Vec<String> {
    let folders = session_folders();
    let Some((folder, physical)) = placed_folder_pair(base, &folders) else {
        return Vec::new();
    };
    let places = OpenCodePlaces::gather(&folders);
    let fold = super::current_os() == "macos";
    let globbed = base.contains(['*', '?', '[']);
    [&folder, &physical]
        .into_iter()
        .flat_map(|candidate| places.below(candidate, fold, true))
        .filter_map(|(place, rest)| {
            if globbed {
                place.to_str().map(str::to_string)
            } else {
                rest.to_str().map(|rest| format!("{}/{rest}", base.trim_end_matches('/')))
            }
        })
        .collect()
}
