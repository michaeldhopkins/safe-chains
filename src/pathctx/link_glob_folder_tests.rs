//! A folder named through a link is resolved before it is searched for a guarded name, whatever
//! characters its name holds and however many links lead to it.

use super::spelled_apart::listable_home;
use super::verdict_from;
use crate::pathctx::enter_home;

const NAMES: [&str; 5] = ["plain", "only[ok]", "a*b", "q?", "x[1]"];

/// A project holding `repo/.git`, and a link called `name` that reaches `target` through `hops`
/// links in all.
fn linked(name: &str, hops: usize, target: &str) -> (tempfile::TempDir, String, String) {
    let (dir, home) = listable_home();
    let app = format!("{home}/scfixture/app");
    std::fs::create_dir_all(format!("{app}/repo/.git")).expect("repository");
    std::fs::create_dir_all(format!("{app}/clean")).expect("folder");
    let mut to = target.to_string();
    for hop in 1..hops {
        let link = format!("hop{hop}");
        std::os::unix::fs::symlink(&to, format!("{app}/{link}")).expect("link");
        to = link;
    }
    std::os::unix::fs::symlink(&to, format!("{app}/{name}")).expect("named link");
    (dir, home, app)
}

/// The link spelled literally, and as a pattern that matches it.
fn operands(name: &str) -> Vec<String> {
    let start: String = name.chars().take_while(|c| !"[*?".contains(*c)).collect();
    vec![format!("'{name}'"), format!("{start}*")]
}

#[test]
fn a_recursive_chmod_searches_the_folder_a_link_leads_to() {
    let mut approved = Vec::new();
    for name in NAMES {
        for hops in 1..4 {
            for target in ["repo", "."] {
                let (_dir, home, app) = linked(name, hops, target);
                let _home = enter_home(home);
                for operand in operands(name) {
                    let command = format!("chmod -R 777 {operand}");
                    if verdict_from(&app, &app, &command).is_allowed() {
                        approved.push(format!("{command}  ({name} over {hops} links to {target})"));
                    }
                }
            }
        }
    }
    assert!(approved.is_empty(), "approved:\n{}", approved.join("\n"));
}

#[test]
fn a_link_to_a_folder_with_nothing_guarded_is_still_approved() {
    for name in NAMES {
        for hops in 1..3 {
            let (_dir, home, app) = linked(name, hops, "clean");
            let _home = enter_home(home);
            for command in [format!("chmod -R 755 '{name}'"), format!("chmod -R -P 755 '{name}'")] {
                assert!(verdict_from(&app, &app, &command).is_allowed(), "{command} over {hops} links");
            }
        }
    }
}
