//! A folder is judged the same however its path, or the home's, is spelled.

use crate::engine::resolve::locus::{read_locus, write_locus};
use crate::engine::resolve::regions::{is_explicit_workspace_root, is_workspace_root, with_os};

/// Each group is one home folder under the names macOS gives it, the plain one first.
const HOMES: &[&[&str]] = &[
    &["/Users/zz-review", "/System/Volumes/Data/Users/zz-review"],
    &["/var/folders/zz/review/home", "/private/var/folders/zz/review/home", "/System/Volumes/Data/private/var/folders/zz/review/home"],
];

const FOLDERS: &[&str] = &[
    "projects/app", "projects", "projects/.hidden/repo", "projects/.repo", ".worktrees/wt", ".worktrees/.x/sub", ".worktrees/wt/.hidden",
    ".ssh", "Library/LaunchAgents", "elsewhere",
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

/// The home, the project and a path, each under every name, against all three plain.
#[test]
fn a_path_is_placed_against_the_root_alike_under_every_spelling() {
    with_os("macos", || {
        for group in HOMES {
            let plain_home = group[0];
            for below in ["projects/app", "projects/app/src/x.rs", "projects/app/.envrc", "projects/appx", ".ssh/id_rsa"] {
                let ask = |home: &str, root_home: &str, path_home: &str| {
                    let _home = crate::pathctx::enter_home(home.to_string());
                    let root = format!("{root_home}/projects/app");
                    let _ctx =
                        crate::pathctx::enter(crate::pathctx::PathCtx::new(Some(root.clone()), crate::pathctx::Root::Known(root), None));
                    crate::pathctx::place(&format!("{path_home}/{below}"), None).into_judged()
                };
                let plain = ask(plain_home, plain_home, plain_home);
                for home in *group {
                    for root_home in *group {
                        for path_home in *group {
                            let got = ask(home, root_home, path_home);
                            let relative = |p: &str| !p.starts_with('/') && !p.starts_with('~');
                            assert_eq!(relative(&got), relative(&plain), "HOME={home} root under {root_home}, {path_home}/{below}");
                        }
                    }
                }
            }
        }
    });
}

#[test]
fn an_installed_tool_under_the_home_is_trusted_alike_under_every_spelling() {
    with_os("macos", || {
        let tools = [
            (".cargo/bin/ls", true),
            (".local/share/mise/installs/node/22/bin/ls", true),
            (".rustup/toolchains/stable/bin/ls", true),
            (".hidden/bin/ls", false),
        ];
        for group in HOMES {
            for (tool, trusted) in tools {
                for home in *group {
                    let _home = crate::pathctx::enter_home((*home).to_string());
                    for spelled in *group {
                        let path = format!("{spelled}/{tool}");
                        assert_eq!(crate::engine::resolve::trusted_command_path(&path), trusted, "HOME={home} {path}");
                    }
                }
            }
        }
    });
}

/// An allow rule in the user's settings is matched on the words as written: another spelling of
/// the home can lose it and never gain one.
#[test]
fn an_allow_rule_covers_no_spelling_it_does_not_name() {
    let Some(home) = crate::process_home::var().ok().filter(|h| h.starts_with('/') && h.len() > 1) else {
        return;
    };
    let rules = crate::allowlist::Matcher::covering(&["~/bin/tool *"]);
    let covered = |path: &str| {
        let script = crate::cst::parse(&format!("{path}/bin/tool x")).expect("parses");
        script.0.iter().flat_map(|stmt| &stmt.pipeline.commands).any(|cmd| rules.matches_cmd(cmd))
    };
    assert!(covered(&home) && covered("~"));
    for other in [format!("/System/Volumes/Data{home}"), home.to_uppercase()] {
        assert!(!covered(&other), "{other}");
    }
}

proptest::proptest! {
    /// A folder under its data volume name holds what the plain one holds, and nothing else does.
    #[test]
    fn a_spelled_folder_holds_the_same_under_either_name(
        folder in "/(Users|private/tmp|private/var|opt)(/[a-z.]{1,6}){0,3}",
        below in "(/[a-z.]{1,6}){0,3}",
    ) {
        proptest::prop_assume!(!folder.split('/').any(|s| s == "..") && !below.split('/').any(|s| s == ".."));
        with_os("macos", || {
            let path = format!("{folder}{below}");
            let data = |p: &str| format!("/System/Volumes/Data{p}");
            for (f, p) in [(&folder, &path), (&folder, &data(&path)), (&data(&folder), &path)] {
                proptest::prop_assert!(crate::engine::resolve::regions::holds(f, p), "{f} {p}");
                proptest::prop_assert!(!crate::engine::resolve::regions::holds(f, &format!("{folder}x")), "{f}");
            }
            Ok(())
        })?;
    }

    #[test]
    fn a_private_firmlink_grant_matches_its_short_spelling_on_macos_only(
        stem in proptest::sample::select(vec!["var", "tmp"]),
        tail in "/[a-z]{2,8}/[a-z]{2,8}",
    ) {
        let short = format!("/{stem}{tail}");
        let private = format!("/private{short}");
        let file = format!("{short}/out.txt");
        let private_file = format!("/private{file}");
        with_os("macos", || {
            crate::engine::resolve::regions::with_grants(&[(&private, true, true)], || {
                proptest::prop_assert!(crate::engine::resolve::regions::granted_for_writing(&file));
                proptest::prop_assert!(crate::engine::resolve::regions::granted_for_writing(&private_file));
                Ok(())
            })
        })?;
        with_os("linux", || {
            crate::engine::resolve::regions::with_grants(&[(&private, true, true)], || {
                proptest::prop_assert!(!crate::engine::resolve::regions::granted_for_writing(&file));
                proptest::prop_assert!(crate::engine::resolve::regions::granted_for_writing(&private_file));
                Ok(())
            })
        })?;
    }
}
