use std::path::{Path, PathBuf};

use super::{
    Anchor, Asked, Comparison, Extent, OpenCodePlaces, anchor, anchors_below, could_land, normalize_lexical, placed_folder_pair,
    push_unique, resolve_physical, session_folders,
};
use crate::pathctx;

#[derive(Default)]
pub(crate) struct SafeChainsPrograms {
    files: Vec<Anchor>,
}

impl SafeChainsPrograms {
    pub(crate) fn gather(folders: &[PathBuf]) -> Self {
        let mut bases = folders.to_vec();
        bases.extend(std::env::current_dir().ok());
        bases.dedup();
        let mut files = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            push_unique(&mut files, anchor(&exe, false));
        }
        if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                if dir.is_absolute() {
                    push_unique(&mut files, anchor(&dir.join("safe-chains"), false));
                } else {
                    for base in &bases {
                        push_unique(&mut files, anchor(&base.join(&dir).join("safe-chains"), false));
                    }
                }
            }
        }
        Self { files }
    }

    #[cfg(test)]
    pub(crate) fn of(files: &[&Path]) -> Self {
        Self { files: files.iter().map(|f| anchor(f, false)).collect() }
    }

    pub(crate) fn covers(&self, candidate: &Path, fold: bool, asked: Asked) -> bool {
        self.files.iter().any(|a| {
            let globs = asked.shell && (a.pointed_at || a.exists);
            let how = Comparison { fold, extent: Extent::Itself, globs };
            [&a.lexical, &a.physical].iter().any(|place| could_land(candidate, place, how))
        })
    }

    pub(crate) fn below<'a>(&'a self, candidate: &'a Path, fold: bool, globs: bool) -> impl Iterator<Item = (&'a Path, PathBuf)> {
        anchors_below(self.files.iter(), candidate, fold, globs)
    }
}

pub(crate) fn programs_below(base: &str) -> Vec<String> {
    let folders = session_folders();
    let Some((folder, physical)) = placed_folder_pair(base, &folders) else {
        return Vec::new();
    };
    let programs = SafeChainsPrograms::gather(&folders);
    let fold = super::super::current_os() == "macos";
    let globbed = base.contains(['*', '?', '[']);
    [&folder, &physical]
        .into_iter()
        .flat_map(|candidate| programs.below(candidate, fold, true))
        .filter_map(|(place, rest)| {
            if globbed {
                place.to_str().map(str::to_string)
            } else {
                rest.to_str().map(|rest| format!("{}/{rest}", base.trim_end_matches('/')))
            }
        })
        .collect()
}

pub(crate) fn folder_holds_protected(base: &str) -> bool {
    let folders = session_folders();
    let places = OpenCodePlaces::gather(&folders);
    if places.unplaceable {
        return true;
    }
    let Some((folder, physical)) = placed_folder_pair(base, &folders) else {
        return false;
    };
    let programs = SafeChainsPrograms::gather(&folders);
    let fold = super::super::current_os() == "macos";
    let asked = Asked { shell: true, moves: true };
    let start_cwd = (!pathctx::moved_by_cd())
        .then(pathctx::cwd)
        .flatten()
        .filter(|c| c.starts_with('/'))
        .map(|c| normalize_lexical(Path::new(&c)));
    let start_phys = start_cwd.as_deref().map(resolve_physical);
    [&folder, &physical].into_iter().any(|cand| {
        places.covers(cand, fold, asked)
            || programs.below(cand, fold, true).next().is_some()
            || start_cwd.as_deref().is_some_and(|s| s == cand)
            || start_phys.as_deref().is_some_and(|s| s == cand)
            || places
                .files
                .iter()
                .any(|f| f.exists && [f.lexical.parent(), f.physical.parent()].into_iter().flatten().any(|p| p == cand))
    })
}
