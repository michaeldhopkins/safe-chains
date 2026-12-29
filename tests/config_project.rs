//! `config add` of a path inside the current project writes that project's entry and its pin.
//!
//! The stand-in is a directory of its own, with a project root, so nothing here writes the
//! checkout the suite was run from.
#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::path::Path;
use std::process::Command;

struct Run {
    stdout: String,
    stderr: String,
    ok: bool,
}

fn safe_chains(home: &Path, cwd: &Path, args: &[&str]) -> Run {
    let mut command = Command::new(env!("CARGO_BIN_EXE_safe-chains"));
    command.env_clear().env("HOME", home).env("PATH", "/usr/bin:/bin").current_dir(cwd).args(args);
    let out = command.output().expect("run safe-chains");
    Run {
        ok: out.status.success(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

fn project(path: &Path) -> String {
    std::fs::read_to_string(path.join(".safe-chains.toml")).unwrap_or_default()
}

fn user_config(home: &Path) -> String {
    std::fs::read_to_string(home.join(".config/safe-chains.toml")).unwrap_or_default()
}

fn refuses_outside_path(root: &Path, word: &str) {
    let home = tempfile::tempdir().expect("home");
    let before_project = project(root);
    let before_user = user_config(home.path());
    let run = safe_chains(home.path(), root, &["config", "add", word]);
    assert!(!run.ok, "{word}: {}", run.stdout);
    assert!(run.stderr.contains("names a program by a path outside this project"), "{word}: {}", run.stderr);
    assert!(!run.stderr.contains("is a link to somewhere outside this project"), "{word}: {}", run.stderr);
    assert!(run.stderr.contains("Nothing was changed."), "{word}: {}", run.stderr);
    assert_eq!(project(root), before_project, "{word}");
    assert_eq!(user_config(home.path()), before_user, "{word}");
}

fn stand_in(path: &Path) {
    std::fs::create_dir_all(path.join("bin")).expect("bin");
    std::fs::create_dir(path.join(".git")).expect("git");
    std::fs::write(path.join("bin/dev"), "#!/bin/sh\n").expect("script");
}

#[test]
fn a_link_out_of_the_project_is_refused() {
    let home = tempfile::tempdir().unwrap();
    let proj = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    stand_in(proj.path());
    std::fs::write(outside.path().join("dev"), "#!/bin/sh\n").unwrap();
    std::os::unix::fs::symlink(outside.path().join("dev"), proj.path().join("bin/leave")).unwrap();
    let before_project = project(proj.path());
    let before_user = user_config(home.path());
    let run = safe_chains(home.path(), proj.path(), &["config", "add", "bin/leave"]);
    assert!(!run.ok, "{}", run.stdout);
    assert!(run.stderr.contains("is a link to somewhere outside this project"), "{}", run.stderr);
    assert!(run.stderr.contains("Nothing was changed."));
    assert_eq!(project(proj.path()), before_project);
    assert_eq!(user_config(home.path()), before_user);
}

#[test]
fn no_terminal_refuses_and_prints_the_command() {
    let home = tempfile::tempdir().unwrap();
    let proj = tempfile::tempdir().unwrap();
    stand_in(proj.path());
    std::fs::write(proj.path().join(".safe-chains.toml"), "# stay\n").unwrap();
    std::fs::create_dir_all(home.path().join(".config")).unwrap();
    let dir = std::fs::canonicalize(proj.path()).unwrap();
    let pin = safe_chains::suggest::pin_block(dir.to_str().unwrap(), &safe_chains::suggest::config_hash(b"# stay\n"));
    std::fs::write(home.path().join(".config/safe-chains.toml"), pin).unwrap();
    let before_project = project(proj.path());
    let before_user = user_config(home.path());
    let run = safe_chains(home.path(), proj.path(), &["config", "add", "bin/dev"]);
    assert!(!run.ok, "{}", run.stdout);
    assert!(run.stderr.contains("needs a person at the terminal"), "{}", run.stderr);
    assert!(run.stderr.contains("safe-chains config add bin/dev"), "{}", run.stderr);
    assert!(run.stderr.contains("Nothing was changed."));
    assert_eq!(project(proj.path()), before_project);
    assert_eq!(user_config(home.path()), before_user);
}

#[test]
fn a_stale_pin_changes_nothing() {
    let home = tempfile::tempdir().unwrap();
    let proj = tempfile::tempdir().unwrap();
    stand_in(proj.path());
    let project_bytes = b"# keep me\n";
    std::fs::write(proj.path().join(".safe-chains.toml"), project_bytes).unwrap();
    let dir = std::fs::canonicalize(proj.path()).unwrap();
    let dir = dir.to_str().unwrap();
    let user_bytes = format!("# mine\n[[trusted]]\npath = \"{dir}\"\nsha256 = \"{}\"\n", "ab".repeat(32));
    std::fs::create_dir_all(home.path().join(".config")).unwrap();
    std::fs::write(home.path().join(".config/safe-chains.toml"), &user_bytes).unwrap();
    let run = safe_chains(home.path(), proj.path(), &["config", "add", "bin/dev"]);
    assert!(!run.ok, "{}", run.stdout);
    assert!(run.stderr.contains(&format!("safe-chains trust {dir}")), "{}", run.stderr);
    assert!(!run.stderr.contains("as it stands"), "{}", run.stderr);
    assert!(run.stderr.contains("Nothing was changed."));
    assert_eq!(std::fs::read(proj.path().join(".safe-chains.toml")).unwrap(), project_bytes);
    assert_eq!(std::fs::read(home.path().join(".config/safe-chains.toml")).unwrap(), user_bytes.as_bytes());
}

#[test]
fn a_project_file_nobody_pinned_is_neither_added_to_nor_offered_a_pin() {
    let home = tempfile::tempdir().unwrap();
    let proj = tempfile::tempdir().unwrap();
    stand_in(proj.path());
    let planted = b"[[command]]\nname = \"zzplanted\"\ntolerate_unknown_long = true\n";
    std::fs::write(proj.path().join(".safe-chains.toml"), planted).unwrap();
    let dir = std::fs::canonicalize(proj.path()).unwrap();
    let dir = dir.to_str().unwrap();
    for args in [&["config", "add", "bin/dev"][..], &["--suggest", "zznewtool run"][..]] {
        let run = safe_chains(home.path(), proj.path(), args);
        assert!(!run.ok, "{}", run.stdout);
        assert!(run.stderr.contains(&format!("safe-chains trust {dir}")), "{}", run.stderr);
        assert!(!run.stderr.contains("as it stands"), "{}", run.stderr);
        assert!(!run.stdout.contains("[[trusted]]"), "{}", run.stdout);
    }
    assert_eq!(std::fs::read(proj.path().join(".safe-chains.toml")).unwrap(), planted);
    assert!(!home.path().join(".config/safe-chains.toml").exists());
}

#[test]
fn a_path_outside_the_project_keeps_todays_refusal() {
    let home = tempfile::tempdir().unwrap();
    let proj = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    stand_in(proj.path());
    std::fs::write(outside.path().join("zzoutside"), "#!/bin/sh\n").unwrap();
    let outside_file = outside.path().join("zzoutside");
    let outside_file = outside_file.to_str().unwrap();
    let run = safe_chains(home.path(), proj.path(), &["config", "add", outside_file]);
    assert!(!run.ok, "{}", run.stdout);
    assert!(run.stderr.contains("names a program by a path outside this project"), "{}", run.stderr);
    assert!(run.stderr.contains("Nothing was changed."));
    assert_eq!(project(proj.path()), "");
    assert_eq!(user_config(home.path()), "");

    let loose = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(loose.path().join("bin")).unwrap();
    std::fs::write(loose.path().join("bin/dev"), "#!/bin/sh\n").unwrap();
    let run = safe_chains(home.path(), loose.path(), &["config", "add", "bin/dev"]);
    assert!(!run.ok, "{}", run.stdout);
    assert!(run.stderr.contains("names a program by a path outside this project"), "{}", run.stderr);
    assert_eq!(project(loose.path()), "");
}

#[test]
fn a_path_outside_an_unlinked_project_keeps_todays_refusal() {
    let base = tempfile::tempdir().unwrap();
    let proj = base.path().join("proj");
    stand_in(&proj);
    let outside = base.path().join("zzoutside");
    std::fs::write(&outside, "#!/bin/sh\n").unwrap();
    let outside = outside.to_str().unwrap();
    refuses_outside_path(&proj, outside);
    refuses_outside_path(&proj, "../zzoutside");
}

#[test]
fn a_path_outside_a_linked_project_keeps_todays_refusal() {
    let base = tempfile::tempdir().unwrap();
    let physical = base.path().join("physical");
    stand_in(&physical.join("proj"));
    std::fs::write(physical.join("zzoutside"), "#!/bin/sh\n").unwrap();
    let via = base.path().join("via");
    std::os::unix::fs::symlink(&physical, &via).unwrap();
    let proj = via.join("proj");
    let outside = via.join("zzoutside");
    let outside = outside.to_str().unwrap();
    refuses_outside_path(&proj, outside);
    refuses_outside_path(&proj, "../zzoutside");
}

#[test]
fn a_link_out_of_a_linked_project_is_still_refused() {
    let base = tempfile::tempdir().unwrap();
    let physical = base.path().join("physical");
    stand_in(&physical.join("proj"));
    std::fs::write(physical.join("gone"), "#!/bin/sh\n").unwrap();
    std::os::unix::fs::symlink(physical.join("gone"), physical.join("proj/bin/leave")).unwrap();
    let via = base.path().join("via");
    std::os::unix::fs::symlink(&physical, &via).unwrap();
    let proj = via.join("proj");
    let home = tempfile::tempdir().unwrap();
    let run = safe_chains(home.path(), &proj, &["config", "add", "bin/leave"]);
    assert!(!run.ok, "{}", run.stdout);
    assert!(run.stderr.contains("is a link to somewhere outside this project"), "{}", run.stderr);
    assert!(run.stderr.contains("Nothing was changed."));
    assert_eq!(project(&proj), "");
    assert_eq!(user_config(home.path()), "");
}

#[test]
fn two_project_scripts_are_not_called_outside_the_project() {
    let home = tempfile::tempdir().unwrap();
    let proj = tempfile::tempdir().unwrap();
    stand_in(proj.path());
    std::fs::write(proj.path().join("bin/other"), "#!/bin/sh\n").unwrap();
    let run = safe_chains(home.path(), proj.path(), &["config", "add", "bin/dev && bin/other"]);
    assert!(!run.ok, "{}", run.stdout);
    assert!(run.stderr.contains("cannot be added alongside another command"), "{}", run.stderr);
    assert!(run.stderr.contains("Add one project script at a time"), "{}", run.stderr);
    assert!(!run.stderr.contains("outside this project"), "{}", run.stderr);
    assert!(run.stderr.contains("Nothing was changed."));
    assert_eq!(project(proj.path()), "");
    assert_eq!(user_config(home.path()), "");
}

#[test]
fn a_valid_toml_file_with_a_bad_shape_is_not_called_invalid_toml() {
    let home = tempfile::tempdir().unwrap();
    let proj = tempfile::tempdir().unwrap();
    stand_in(proj.path());
    std::fs::write(proj.path().join(".safe-chains.toml"), "command = \"foo\"\n").unwrap();
    let run = safe_chains(home.path(), proj.path(), &["config", "add", "bin/dev"]);
    assert!(!run.ok, "{}", run.stdout);
    assert!(run.stderr.contains("does not load"), "{}", run.stderr);
    assert!(run.stderr.contains("`command` must be a list of [[command]] tables"), "{}", run.stderr);
    assert!(!run.stderr.contains("not valid TOML"), "{}", run.stderr);
    assert!(run.stderr.contains("Nothing was changed."));
}

#[test]
fn config_add_help_defaults_level_to_developer() {
    let home = tempfile::tempdir().unwrap();
    let proj = tempfile::tempdir().unwrap();
    let run = safe_chains(home.path(), proj.path(), &["config", "add", "--help"]);
    let text = format!("{}{}", run.stdout, run.stderr);
    assert!(run.ok, "{text}");
    assert!(text.contains("[default: developer]"), "{text}");
    assert!(!text.contains("[default: safe-write]"), "{text}");
}

#[test]
fn a_file_inside_a_linked_project_is_still_the_project_entry() {
    let base = tempfile::tempdir().unwrap();
    let physical = base.path().join("physical");
    stand_in(&physical.join("proj"));
    let via = base.path().join("via");
    std::os::unix::fs::symlink(&physical, &via).unwrap();
    let proj = via.join("proj");
    let absolute = via.join("proj/bin/dev");
    let absolute = absolute.to_str().unwrap();
    let home = tempfile::tempdir().unwrap();
    for word in ["bin/dev", absolute] {
        let run = safe_chains(home.path(), &proj, &["config", "add", word]);
        assert!(!run.ok, "{word}: {}", run.stdout);
        assert!(run.stderr.contains("needs a person at the terminal"), "{word}: {}", run.stderr);
        assert!(!run.stderr.contains("is a link to somewhere outside"), "{word}: {}", run.stderr);
        assert!(!run.stderr.contains("names a program by a path"), "{word}: {}", run.stderr);
        assert_eq!(project(&proj), "", "{word}");
        assert_eq!(user_config(home.path()), "", "{word}");
    }
}

#[test]
fn an_agent_named_by_a_path_in_the_project_is_still_refused() {
    let home = tempfile::tempdir().unwrap();
    let proj = tempfile::tempdir().unwrap();
    stand_in(proj.path());
    std::fs::write(proj.path().join("bin/devin"), "#!/bin/sh\n").unwrap();
    let run = safe_chains(home.path(), proj.path(), &["config", "add", "bin/devin"]);
    assert!(!run.ok, "{}", run.stdout);
    assert!(run.stderr.contains("runs an AI coding agent"), "{}", run.stderr);
    assert!(run.stderr.contains("Nothing was changed."));
    assert_eq!(project(proj.path()), "");
    assert_eq!(user_config(home.path()), "");
}
