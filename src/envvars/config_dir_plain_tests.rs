//! A folder in an environment value is approved only in its plainest spelling: a peer project the
//! agent may write to must not be admitted because of how its name, or a name inside it, is written.

use crate::pathctx::{PathCtx, Root, enter, enter_home};

const HOME: &str = "/Users/sc-rev";

fn allowed_in(home: &str, root: &str, cmd: &str) -> bool {
    let _home = enter_home(home.to_string());
    let _ctx = enter(PathCtx::new(Some(root.to_string()), Root::Known(root.to_string()), None));
    crate::command_verdict(cmd).is_allowed()
}

fn allowed(cmd: &str) -> bool {
    allowed_in(HOME, "/Users/sc-rev/projects/app", cmd)
}

fn approved_among(home: &str, root: &str, commands: &[String]) -> Vec<String> {
    commands.iter().filter(|cmd| allowed_in(home, root, cmd)).cloned().collect()
}

fn none_approved(home: &str, root: &str, commands: &[String]) {
    let approved = approved_among(home, root, commands);
    assert!(approved.is_empty(), "approved with project {root}:\n{}", approved.join("\n"));
}

#[test]
fn a_peer_spelled_with_a_folding_letter_is_not_a_config_folder() {
    let peer = "/Users/sc-rev/project\u{17F}/sib";
    let mut commands = vec![
        format!("HOME={peer} git log"),
        format!("HOME={peer} git status"),
        format!("HOME={peer} jj log"),
        format!("env HOME={peer} git log"),
        format!("export HOME={peer}; git log"),
        format!("HOME=/System/Volumes/Data{peer} git log"),
        "HOME=~/project\u{17F}/sib git log".to_string(),
        "HOME=/Users/sc-rev/project\u{17F} git log".to_string(),
    ];
    for variable in ["XDG_CONFIG_HOME", "GH_CONFIG_DIR", "CARGO_HOME", "DOCKER_CONFIG", "ZDOTDIR", "RUSTUP_HOME"] {
        commands.push(format!("{variable}={peer}/x git log"));
        commands.push(format!("{variable}={peer}/x ls"));
    }
    none_approved(HOME, "/Users/sc-rev/projects/app", &commands);
}

#[test]
fn a_peer_of_a_project_is_refused_whichever_side_is_spelled_outside_ascii() {
    for (root, value) in [
        ("work/app", "wor\u{212A}/sib"),
        ("proj\u{E9}/app", "proje\u{301}/sib"),
        ("proje\u{301}/app", "proj\u{E9}/sib"),
        ("proj\u{E9}/app", "proj\u{C9}/sib"),
        ("proj\u{E9}/app", "proj\u{E9}/sib"),
        ("\u{E9}/app", "\u{C9}/sib"),
        ("con\u{FB01}g/app", "config/sib"),
        ("project\u{17F}/app", "projects/sib"),
    ] {
        let root = format!("{HOME}/{root}");
        none_approved(HOME, &root, &[format!("HOME={HOME}/{value} git log"), format!("HOME=~/{value} git log")]);
    }
}

#[test]
fn a_home_value_that_is_not_written_plainly_is_refused() {
    let commands: Vec<String> = [
        "/System/Volumes/Data/Users/sc-rev", "/System/Volumes/Data/Users/sc-rev/.cache/x", "/USERS/sc-rev/.cache/x", "/Users/SC-REV",
        "/Users/sc-rev/./.cache", "/Users/sc-rev/projects/../.cache", "/Users/sc-rev//.cache", "/Users/sc-rev/r\u{E9}sum\u{E9}",
        "'/Users/sc-rev/a\u{1}b'",
    ]
    .iter()
    .map(|value| format!("HOME={value} git log"))
    .collect();
    none_approved(HOME, "/Users/sc-rev/projects/app", &commands);
}

#[test]
fn a_config_file_or_repository_that_is_not_written_plainly_is_refused() {
    let mut commands = Vec::new();
    for variable in ["GIT_DIR", "GIT_COMMON_DIR", "GIT_CONFIG_GLOBAL", "JJ_CONFIG"] {
        for value in ["/System/Volumes/Data/Users/sc-rev/projects/app/x", "/Users/sc-rev/projects/app/./x", "/Users/SC-REV/projects/app/x"] {
            commands.push(format!("{variable}={value} git log"));
        }
    }
    none_approved(HOME, "/Users/sc-rev/projects/app", &commands);
    for variable in ["GIT_DIR", "GIT_CONFIG_GLOBAL"] {
        assert!(allowed(&format!("{variable}=/Users/sc-rev/projects/app/x git log")), "{variable}");
    }
}

#[test]
fn a_plainly_written_folder_is_still_approved() {
    for value in ["/Users/sc-rev", "/Users/sc-rev/", "/Users/sc-rev/.cache/x", "~", "~/.config", "/Users/sc-rev/projects/app/.git"] {
        assert!(allowed(&format!("HOME={value} git log")), "{value}");
    }
    let home = "/Users/sc-r\u{E9}v";
    let root = "/Users/sc-r\u{E9}v/projects/app";
    for value in [home, "/Users/sc-r\u{E9}v/.cache/x", "~/.config", root] {
        assert!(allowed_in(home, root, &format!("HOME={value} git log")), "{value}");
    }
    let root = "/Users/sc-rev/proj\u{E9}/app";
    for value in [root.to_string(), format!("{root}/fixtures")] {
        assert!(allowed_in(HOME, root, &format!("HOME={value} git log")), "{value}");
    }
    assert!(allowed_in(HOME, "/work/u/proj", "HOME=/work/u/proj/fixtures git log"), "a project outside the home");
}

#[test]
fn a_frozen_name_inside_a_peer_is_refused_as_the_peer_is() {
    let mut commands = Vec::new();
    for inside in [".git", ".git/x", ".jj", ".envrc", ".envrc/x", ".hg", ".claude"] {
        for variable in ["HOME", "XDG_CONFIG_HOME", "CARGO_HOME"] {
            for command in ["git log", "git status"] {
                commands.push(format!("{variable}={HOME}/projects/sib/{inside} {command}"));
            }
        }
    }
    commands.push(format!("GIT_DIR={HOME}/projects/sib/.git git log"));
    none_approved(HOME, "/Users/sc-rev/projects/app", &commands);
}

#[test]
fn a_frozen_name_inside_a_granted_peer_stays_a_config_folder() {
    // Grants are matched against the process home, so this one cannot use a made-up home.
    let home = crate::process_home::var().expect("the grant case needs HOME");
    let root = format!("{home}/projects/app");
    crate::engine::resolve::regions::with_grants(&[(&format!("{home}/projects/sib"), true, true)], || {
        for value in ["sib", "sib/.git", "sib/cfg"] {
            assert!(allowed_in(&home, &root, &format!("HOME={home}/projects/{value} git log")), "{value}");
        }
        for value in ["other", "other/.git"] {
            assert!(!allowed_in(&home, &root, &format!("HOME={home}/projects/{value} git log")), "{value}");
        }
    });
}

#[test]
fn a_dot_worktrees_project_in_any_case_has_the_same_peers() {
    for root in [".worktrees/wt", ".WORKTREES/wt", ".Worktrees/wt"] {
        let root = format!("{HOME}/{root}");
        none_approved(HOME, &root, &[format!("HOME={HOME}/.worktrees/sib git log"), format!("HOME={HOME}/.WorkTrees/sib git log")]);
    }
}

#[test]
fn a_root_with_a_dot_component_answers_as_without_it() {
    let plain = "/Users/sc-rev/projects/app";
    let commands: Vec<String> = [
        "HOME=/Users/sc-rev/projects/sib git log", "HOME=/Users/sc-rev/projects/app git log", "HOME=/Users/sc-rev/.cache git log",
        "echo x > /Users/sc-rev/projects/sib/notes.txt", "cat /Users/sc-rev/projects/sib/notes.txt",
        "rm /Users/sc-rev/projects/app/notes.txt",
    ]
    .map(String::from)
    .to_vec();
    for root in [format!("{plain}/."), format!("{plain}/./"), "/Users/sc-rev/./projects//app".to_string()] {
        for cmd in &commands {
            assert_eq!(allowed_in(HOME, &root, cmd), allowed_in(HOME, plain, cmd), "{cmd} with root {root}");
        }
    }
}
