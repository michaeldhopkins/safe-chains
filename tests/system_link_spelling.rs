//! macOS spells one folder two ways (`/var/...` and `/private/var/...`). The Grok hook rewrites the
//! folders it is given to the short spelling while `HOME` may carry the long one, so a project inside
//! the home has to be recognized as such under either.
#![cfg(target_os = "macos")]

#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/hooks.rs"]
mod hooks;

use std::path::Path;

fn grok_allows(command: &str, project: &str, home: &Path) -> bool {
    let envelope = serde_json::json!({
        "toolName": "run_terminal_command",
        "permissionMode": "default",
        "cwd": project,
        "workspaceRoot": project,
        "toolInput": { "command": command },
    });
    let (stdout, _, _) = hooks::run_hook_in(&["hook", "grok"], &envelope.to_string(), Some(Path::new(project)), Some(home));
    let reply: serde_json::Value = serde_json::from_str(&stdout).expect("grok reply");
    reply["decision"] == "allow"
}

#[test]
fn grok_places_a_project_in_the_home_however_the_system_link_is_spelled() {
    let tmp = hooks::canonical_tempdir();
    let long = tmp.path().to_str().expect("utf-8").to_string();
    let short = long.strip_prefix("/private").expect("the temporary folder is behind a system link").to_string();
    std::fs::create_dir_all(tmp.path().join("projects/proj/.git")).expect("mkdir project");
    for home in [&long, &short] {
        for spelled in [&long, &short] {
            let project = format!("{spelled}/projects/proj");
            assert!(grok_allows("mkdir made", &project, Path::new(home)), "HOME={home} project={project}");
            assert!(!grok_allows("cat ~/.ssh/id_rsa", &project, Path::new(home)), "HOME={home} project={project}");
            assert!(!grok_allows("echo x > .git/hooks/pre-commit", &project, Path::new(home)), "HOME={home} project={project}");
            assert!(!grok_allows("mkdir ~/outside-ran", &project, Path::new(home)), "HOME={home} project={project}");
        }
    }
}
