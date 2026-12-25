//! Code a tool loads from the folder it runs in and from each folder above that one.
//!
//! Cargo reads `.cargo/config.toml` and the older `.cargo/config` in the working directory and in
//! every directory above it, merging them, and a `build.rustc-wrapper` in any of them runs in place
//! of the compiler. The copy in the cargo home (`$CARGO_HOME`, or `$HOME/.cargo` when that is unset)
//! is cargo's own user configuration, which it loads whether or not a project has a config, so that
//! file is not an ancestor of the project. Rails walks upward for `bin/rails` or `script/rails` and
//! runs the nearest one; finding none means the installed `rails` does not boot an application.
//!
//! An unresolved working directory or an unknown project root refuses. A directory that does not
//! exist yet walks up from its nearest existing parent, so `mkdir new && cd new && cargo metadata`
//! still sees every ancestor config or binstub it inherits. A file in the directory that contains
//! the project is still outside it.

use std::path::{Path, PathBuf};

/// Whether cargo would load a config from outside the project.
pub(crate) fn cargo_loads_config_out_of_sight() -> bool {
    out_of_sight(any_cargo_config_untrusted)
}

/// Whether rails would run a binstub from outside the project.
pub(crate) fn rails_loads_a_binstub_out_of_sight() -> bool {
    out_of_sight(|start, root, phys_root| nearest_untrusted(start, &["bin/rails", "script/rails"], root, phys_root))
}

fn out_of_sight(found: impl Fn(&Path, &str, Option<&Path>) -> bool) -> bool {
    if crate::pathctx::cwd().as_deref() == Some(crate::pathctx::UNRESOLVED_CWD) {
        return true;
    }
    let crate::pathctx::Root::Known(root) = crate::pathctx::root() else {
        return true;
    };
    let Some(start) = starting_directory(&root) else {
        return false;
    };
    let phys_root = std::fs::canonicalize(&root).ok();
    found(&start, &root, phys_root.as_deref())
}

fn starting_directory(root: &str) -> Option<PathBuf> {
    let cwd = crate::pathctx::cwd()
        .filter(|c| c.starts_with('/') && c != crate::pathctx::UNRESOLVED_CWD && !crate::pathctx::folder::is_unknown(c))
        .or_else(|| Some(root.to_string()))
        .filter(|c| c.starts_with('/'))?;
    nearest_existing_canonical(Path::new(&cwd))
}

fn nearest_existing_canonical(path: &Path) -> Option<PathBuf> {
    path.ancestors().find_map(|ancestor| std::fs::canonicalize(ancestor).ok())
}

fn any_cargo_config_untrusted(start: &Path, root: &str, phys_root: Option<&Path>) -> bool {
    const NAMES: [&str; 2] = [".cargo/config.toml", ".cargo/config"];
    start.ancestors().any(|dir| {
        NAMES.iter().any(|name| {
            let path = dir.join(name);
            path.is_file() && !cargo_home_file(&path) && !trusted(&path, root, phys_root)
        })
    })
}

fn nearest_untrusted(start: &Path, names: &[&str], root: &str, phys_root: Option<&Path>) -> bool {
    start
        .ancestors()
        .find_map(|dir| names.iter().map(|name| dir.join(name)).find(|path| path.is_file()))
        .is_some_and(|path| !trusted(&path, root, phys_root))
}

fn trusted(path: &Path, root: &str, phys_root: Option<&Path>) -> bool {
    let Some(rel) = phys_root.and_then(|base| path.strip_prefix(base).ok()) else {
        return false;
    };
    let spelled = Path::new(root).join(rel);
    let spelled = spelled.to_string_lossy();
    crate::engine::resolve::execute_file_verdict(&spelled).is_allowed() && in_this_project(&spelled)
}

fn in_this_project(path: &str) -> bool {
    !crate::pathctx::place(path, None).judged().starts_with('/')
}

fn cargo_home_file(path: &Path) -> bool {
    let Ok(path) = std::fs::canonicalize(path) else {
        return false;
    };
    cargo_home_files()
        .iter()
        .any(|candidate| std::fs::canonicalize(candidate).ok().as_ref() == Some(&path))
}

fn cargo_home_files() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(dir) = std::env::var_os("CARGO_HOME").filter(|value| !value.is_empty()) {
        dirs.push(PathBuf::from(dir));
    }
    for home in [crate::process_home::var().ok(), std::env::var("HOME").ok()] {
        if let Some(home) = home.filter(|home| !home.is_empty()) {
            dirs.push(Path::new(&home).join(".cargo"));
        }
    }
    dirs.into_iter().flat_map(|dir| [dir.join("config.toml"), dir.join("config")]).collect()
}

#[cfg(test)]
mod tests {
    use crate::pathctx::{PathCtx, enter};

    #[test]
    fn an_unresolved_folder_or_an_unknown_root_refuses() {
        let unresolved =
            enter(PathCtx::new(Some(crate::pathctx::UNRESOLVED_CWD.to_string()), crate::pathctx::Root::Known("/proj".to_string()), None));
        assert!(super::cargo_loads_config_out_of_sight());
        assert!(super::rails_loads_a_binstub_out_of_sight());
        drop(unresolved);
        let unknown = enter(PathCtx::new(Some(crate::targets::UNKNOWN_WORKDIR.to_string()), crate::pathctx::Root::Unknown, None));
        assert!(super::cargo_loads_config_out_of_sight());
        assert!(super::rails_loads_a_binstub_out_of_sight());
        drop(unknown);
    }
}
