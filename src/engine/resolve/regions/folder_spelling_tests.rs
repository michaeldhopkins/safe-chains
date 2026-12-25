//! A folder is judged the same however its path, or the home's, is spelled.

use crate::engine::resolve::locus::{read_locus, write_locus};
use crate::engine::resolve::regions::{is_explicit_workspace_root, is_workspace_root, with_os};

/// Each group is one home folder under the names macOS gives it, the plain one first.
const HOMES: &[&[&str]] = &[
    &["/Users/zz-review", "/System/Volumes/Data/Users/zz-review"],
    &[
        "/var/folders/zz/review/home",
        "/private/var/folders/zz/review/home",
        "/System/Volumes/Data/private/var/folders/zz/review/home",
    ],
];

const FOLDERS: &[&str] = &[
    "projects/app",
    "projects",
    "projects/.hidden/repo",
    "projects/.repo",
    ".worktrees/wt",
    ".worktrees/.x/sub",
    ".worktrees/wt/.hidden",
    ".ssh",
    "Library/LaunchAgents",
    "elsewhere",
];

const FILES: &[&str] = &[".ssh/id_rsa", ".config/safe-chains.toml", "Library/LaunchAgents/x.plist", "projects/app/src/x.rs"];

fn differences<T: PartialEq + std::fmt::Debug>(names: &[&str], ask: impl Fn(&str) -> T) -> Vec<String> {
    let mut out = Vec::new();
    for group in HOMES {
        for name in names {
            let plain = {
                let _home = crate::pathctx::enter_home(group[0].to_string());
                ask(&format!("{}/{name}", group[0]))
            };
            for home in *group {
                let _home = crate::pathctx::enter_home((*home).to_string());
                for spelled in *group {
                    let path = format!("{spelled}/{name}");
                    let got = ask(&path);
                    if got != plain {
                        out.push(format!("HOME={home} {path}: {got:?}, plain {plain:?}"));
                    }
                }
            }
        }
    }
    out
}

#[test]
fn a_workspace_root_is_judged_alike_under_every_spelling() {
    with_os("macos", || {
        let found = differences(FOLDERS, |path| (is_workspace_root(path), is_explicit_workspace_root(path)));
        assert!(found.is_empty(), "{found:#?}");
    });
}

#[test]
fn a_file_under_the_home_is_judged_alike_under_every_spelling() {
    with_os("macos", || {
        let found = differences(FILES, |path| (read_locus(path), write_locus(path)));
        assert!(found.is_empty(), "{found:#?}");
    });
}

#[test]
fn the_plain_spelling_accepts_projects_and_refuses_hidden_and_protected_folders() {
    with_os("macos", || {
        let home = HOMES[0][0];
        let _home = crate::pathctx::enter_home(home.to_string());
        for folder in FOLDERS {
            let expected = matches!(*folder, "projects/app" | "projects" | ".worktrees/wt");
            assert_eq!(is_workspace_root(&format!("{home}/{folder}")), expected, "{folder}");
        }
    });
}
