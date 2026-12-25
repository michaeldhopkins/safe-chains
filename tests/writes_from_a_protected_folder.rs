//! A tool that writes the folder it runs in writes files inside it. Inside a protected part of the
//! project those files are as protected as when they are named.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::pathctx::{PathCtx, Root, enter};

fn approved(folder: &str, command: &str) -> bool {
    let root = env!("CARGO_MANIFEST_DIR").to_string();
    let _ctx = enter(PathCtx::new(Some(format!("{root}{folder}")), Root::Known(root), None));
    safe_chains::is_safe_command(command)
}

const WRITERS: &[&str] = &["mise use node", "mise set X=1", "mise unset X", "cargo init", "terraform fmt", "cargo fmt"];

#[test]
fn a_write_into_the_folder_asks_from_inside_a_protected_one() {
    for folder in ["/.git", "/.git/hooks", "/.jj/repo"] {
        assert!(!approved(folder, "echo x > config"), "precondition: {folder}");
        for command in WRITERS {
            assert!(!approved(folder, command), "`{command}` was approved in {folder}");
        }
    }
}

#[test]
fn an_ordinary_folder_of_the_project_keeps_the_verdict() {
    for folder in ["", "/src", "/docs"] {
        for command in WRITERS {
            assert!(approved(folder, command), "`{command}` was refused in {folder:?}");
        }
    }
}

#[test]
fn a_session_rooted_at_the_home_folder_keeps_the_verdict() {
    for home in ["/Users/probeuser", "/Users/probeuser/.claude"] {
        let _ctx = enter(PathCtx::new(Some(home.to_string()), Root::Known(home.to_string()), None));
        for command in WRITERS {
            assert!(safe_chains::is_safe_command(command), "`{command}` was refused in {home}");
        }
    }
}
