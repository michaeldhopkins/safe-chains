//! The folder a session starts in gets the same answer from the hook under every spelling macOS has
//! for it and for the home, including when a link or `link/..` is on the way.
#![cfg(target_os = "macos")]

#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/hooks.rs"]
mod hooks;

use std::path::Path;

fn allows(folder: &str, home: &str) -> bool {
    let envelope = serde_json::json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Bash",
        "cwd": folder,
        "tool_input": { "command": "cargo test" },
    });
    let (stdout, _, code) = hooks::run_hook_in(&[], &envelope.to_string(), None, Some(Path::new(home)));
    assert_eq!(code, 0, "HOME={home} cwd={folder}");
    stdout.contains(r#""permissionDecision":"allow""#)
}

#[test]
fn a_project_folder_gets_one_answer_however_it_and_the_home_are_spelled() {
    let tmp = hooks::canonical_tempdir();
    let long = tmp.path().to_str().expect("utf-8").to_string();
    let short = long.strip_prefix("/private").expect("the temporary folder is behind a system link").to_string();
    let data = format!("/System/Volumes/Data{long}");
    for dir in ["projects/app", "projects/.hidden/repo", "projects/.repo", ".worktrees/.x/sub", "elsewhere/inner"] {
        std::fs::create_dir_all(tmp.path().join(dir)).expect("mkdir");
    }
    std::os::unix::fs::symlink(tmp.path().join("elsewhere/inner"), tmp.path().join("projects/app/out")).expect("link");
    let folders = [
        ("projects/app", true),
        ("projects/.hidden/repo", false),
        ("projects/.repo", false),
        (".worktrees/.x/sub", false),
        ("projects/app/out", false),
        ("projects/app/out/..", false),
    ];
    let spellings = [&short, &long, &data];
    let mut found = Vec::new();
    for (folder, expected) in folders {
        for home in spellings {
            for spelled in spellings {
                let cwd = format!("{spelled}/{folder}");
                if allows(&cwd, home) != expected {
                    found.push(format!("HOME={home} cwd={cwd}: expected allow={expected}"));
                }
            }
        }
    }
    assert!(found.is_empty(), "{found:#?}");
}
