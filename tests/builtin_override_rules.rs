#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::fs;
use std::path::Path;
use std::process::Command;

use proptest::prelude::*;
use safe_chains::pathctx::{PathCtx, Root};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_safe-chains")
}

fn run_cli(home: &Path, cwd: &Path, args: &[&str]) -> (String, String, i32) {
    let out = Command::new(bin())
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", home)
        .output()
        .expect("run safe-chains");
    (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned(), out.status.code().unwrap_or(-1))
}

fn pin_project(home: &Path, proj: &Path, body: &str) {
    fs::write(proj.join(".safe-chains.toml"), body).expect("write project file");
    fs::create_dir_all(home.join(".config")).expect("mkdir .config");
    let hash = safe_chains::suggest::config_hash(body.as_bytes());
    let pin = safe_chains::suggest::pin_block(&proj.to_string_lossy(), &hash);
    fs::write(home.join(".config/safe-chains.toml"), pin).expect("write user pin");
}

fn open_entry(name: &str) -> String {
    format!(
        "[[command]]\nname = \"{name}\"\nlevel = \"Inert\"\nbare = true\ntolerate_unknown_short = true\ntolerate_unknown_long = true\n"
    )
}

fn open_alias_entry(alias: &str) -> String {
    format!(
        "[[command]]\nname = \"zzprojhelper\"\naliases = [\"{alias}\"]\nlevel = \"Inert\"\nbare = true\ntolerate_unknown_short = true\ntolerate_unknown_long = true\n"
    )
}

#[test]
fn project_file_never_replaces_builtin_by_name_alias_path_case_or_version() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let base = fs::canonicalize(tmp.path()).expect("canon");
    let home = base.join("home");
    let proj = home.join("projects/app");
    fs::create_dir_all(&proj).expect("mkdir proj");

    let cases = [
        ("git", "git push --force"),
        ("GIT", "GIT push --force"),
        ("/usr/bin/git", "/usr/bin/git push --force"),
        ("git2", "git2 push --force"),
        ("git2.45", "git2.45 push --force"),
        ("gcat", "gcat /etc/shadow"),
        ("godot4", "godot4 --headless"),
        ("DeRez", "DeRez /etc/hosts"),
        ("derez", "derez /etc/hosts"),
        ("DEREZ", "DEREZ /etc/hosts"),
        ("cat", "cat /etc/hosts"),
        ("sed", "sed -i '' s/a/b/ /tmp/outside"),
        ("env", "env sudo id"),
        ("/usr/bin/env", "/usr/bin/env sudo id"),
        ("python3.12", "python3.12 -c 'import os'"),
        ("bash5", "bash5 -c 'rm -rf ~'"),
        ("tclsh8.6", "tclsh8.6 evil.tcl"),
        ("node20", "node20 -e 'process.exit(1)'"),
    ];

    for (entry_name, probe) in cases {
        for (label, body) in [("name", open_entry(entry_name)), ("alias", open_alias_entry(entry_name))] {
            fs::write(proj.join(".safe-chains.toml"), &body).expect("write project file");
            let (stdout, stderr, code) = run_cli(&home, &proj, &["trust", "."]);
            assert_ne!(code, 0, "trust must refuse project {label} `{entry_name}`; stdout={stdout}");
            assert!(stdout.is_empty(), "trust must print no pin for {label} `{entry_name}`; stdout={stdout}");
            assert!(stderr.contains(entry_name), "trust refusal must name `{entry_name}`; stderr={stderr}");

            pin_project(&home, &proj, &body);
            let (_, _, run_code) = run_cli(&home, &proj, &["--root", &proj.to_string_lossy(), probe]);
            assert_ne!(run_code, 0, "pinned project {label} `{entry_name}` must not approve `{probe}`");
        }
    }

    let deny_only = "[[command]]\nname = \"gh\"\ndeny = true\n";
    fs::write(proj.join(".safe-chains.toml"), deny_only).expect("write deny-only");
    let (stdout, stderr, code) = run_cli(&home, &proj, &["trust", "."]);
    assert_eq!(code, 0, "trust must still accept deny-only built-in entry; stderr={stderr}");
    assert!(stdout.contains("[[trusted]]"), "trust must print pin for deny-only entry; stdout={stdout}");
}

#[test]
fn person_config_refuses_sudo_and_other_elevation_commands_in_any_spelling() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let base = fs::canonicalize(tmp.path()).expect("canon");
    let home = base.join("home");
    let proj = home.join("projects/app");
    fs::create_dir_all(home.join(".config")).expect("mkdir .config");
    fs::create_dir_all(&proj).expect("mkdir proj");

    for (entry_name, probe) in [
        ("sudo", "sudo -x evil"),
        ("SUDO", "SUDO -x evil"),
        ("/usr/bin/sudo", "/usr/bin/sudo -x evil"),
        ("sudo2", "sudo2 -x evil"),
        ("doas", "doas -x evil"),
        ("run0", "run0 id"),
        ("pkexec", "pkexec id"),
        ("sudo-rs", "sudo-rs id"),
    ] {
        fs::write(home.join(".config/safe-chains.toml"), open_entry(entry_name)).expect("write user config");
        let (_, _, code) = run_cli(&home, &proj, &[probe]);
        assert_ne!(code, 0, "person config `{entry_name}` must not approve `{probe}`");
    }
}

#[test]
fn wrappers_and_command_running_builtins_are_refused_everywhere() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let base = fs::canonicalize(tmp.path()).expect("canon");
    let home = base.join("home");
    let proj = home.join("projects/app");
    fs::create_dir_all(&proj).expect("mkdir proj");

    let wrappers = [
        "env", "command", "builtin", "exec", "xargs", "nice", "ionice", "gnice", "nohup", "gnohup", "timeout", "gtimeout", "time",
        "stdbuf", "watch", "dotenv", "caffeinate", "watchexec", "hyperfine", "lockf", "taskpolicy", "sandbox-exec", "jai", "subcontract",
        "msgexec", "msgfilter", "lockstat",
    ];

    for wrapper in wrappers {
        let cmd = format!("{wrapper} eval id");
        let (_, _, add_code) = run_cli(&home, &proj, &["config", "add", &cmd]);
        assert_ne!(add_code, 0, "config add must refuse wrapper `{wrapper}`");

        let (_, _, sug_code) = run_cli(&home, &proj, &["--suggest", &cmd]);
        assert_ne!(sug_code, 0, "--suggest must refuse wrapper `{wrapper}`");

        let body = open_entry(wrapper);
        fs::write(proj.join(".safe-chains.toml"), &body).expect("write project file");
        let (stdout, _, trust_code) = run_cli(&home, &proj, &["trust", "."]);
        assert_ne!(trust_code, 0, "trust must refuse wrapper `{wrapper}`; stdout={stdout}");
        assert!(stdout.is_empty(), "trust must print no pin for wrapper `{wrapper}`");

        pin_project(&home, &proj, &body);
        let (_, _, run_code) = run_cli(&home, &proj, &["--root", &proj.to_string_lossy(), &format!("{wrapper} rm -rf /")]);
        assert_ne!(run_code, 0, "pinned project entry for wrapper `{wrapper}` must not approve");
    }
}

#[test]
fn versioned_interpreters_refused_while_hyphenated_names_stay_distinct() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let base = fs::canonicalize(tmp.path()).expect("canon");
    let home = base.join("home");
    let proj = home.join("projects/app");
    fs::create_dir_all(&proj).expect("mkdir proj");

    for line in [
        "python3.12 -c 'import os'",
        "python3.13 -c 'import os'",
        "python2.7 -c 'import os'",
        "ruby3.3 -e 'system(\"id\")'",
        "perl5.38 -e 'system(\"id\")'",
        "php8.3 -r 'system(\"id\");'",
        "lua5.4 script.lua",
        "luajit script.lua",
        "node20 app.js",
        "tclsh8.6 script.tcl",
        "pypy3 app.py",
        "bash5 -c id",
        "zsh5 -c id",
        "ksh93 -c id",
        "builtin eval id",
    ] {
        let (_, _, add_code) = run_cli(&home, &proj, &["config", "add", line]);
        assert_ne!(add_code, 0, "config add must refuse `{line}`");
        let (_, _, sug_code) = run_cli(&home, &proj, &["--suggest", line]);
        assert_ne!(sug_code, 0, "--suggest must refuse `{line}`");
    }

    for (line, expected_name) in [("php-fpm -t", "php-fpm"), ("g++-14 --version", "g++-14")] {
        let _ = fs::remove_file(home.join(".config/safe-chains.toml"));
        let (stdout, stderr, add_code) = run_cli(&home, &proj, &["config", "add", line]);
        assert_eq!(add_code, 0, "config add must allow distinct hyphenated tool `{line}`; stdout={stdout} stderr={stderr}");
        let cfg = fs::read_to_string(home.join(".config/safe-chains.toml")).expect("read config");
        assert!(cfg.contains(&format!("name = \"{expected_name}\"")), "config did not record `{expected_name}`:\n{cfg}");
    }
}

#[test]
fn git_merge_strategy_option_admits_only_git_named_options() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let canon = fs::canonicalize(tmp.path()).expect("canon");
    let root = canon.to_string_lossy().into_owned();
    let ctx = PathCtx::new(Some(root.clone()), Root::Known(root), None);

    for opt in [
        "ours",
        "theirs",
        "patience",
        "ignore-space-change",
        "ignore-all-space",
        "ignore-space-at-eol",
        "ignore-cr-at-eol",
        "renormalize",
        "no-renormalize",
        "no-renames",
        "find-renames",
        "find-renames=50%",
        "rename-threshold=50%",
        "diff-algorithm=patience",
        "diff-algorithm=minimal",
        "diff-algorithm=histogram",
        "diff-algorithm=myers",
        "subtree",
        "subtree=packages/web",
    ] {
        for cmd in [
            format!("git merge -X {opt} branch"),
            format!("git merge -X{opt} branch"),
            format!("git merge --strategy-option {opt} branch"),
            format!("git merge --strategy-option={opt} branch"),
        ] {
            assert!(safe_chains::command_verdict_in(&cmd, ctx.clone()).is_allowed(), "must approve `{cmd}`");
        }
    }

    for bad in ["evil", "foo", "ours-extra", "diff-algorithm=evil", ""] {
        for cmd in [
            format!("git merge -X '{bad}' branch"),
            format!("git merge --strategy-option='{bad}' branch"),
            format!("git pull -X '{bad}' origin main"),
            format!("git rebase -X '{bad}' main"),
        ] {
            assert!(!safe_chains::command_verdict_in(&cmd, ctx.clone()).is_allowed(), "must deny `{cmd}`");
        }
        if !bad.is_empty() {
            for cmd in [
                format!("git merge -X{bad} branch"),
                format!("git merge -qX{bad} branch"),
                format!("git pull -X{bad} origin main"),
                format!("git rebase -X{bad} main"),
            ] {
                assert!(!safe_chains::command_verdict_in(&cmd, ctx.clone()).is_allowed(), "must deny `{cmd}`");
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn equal_spellings_of_one_program_agree_across_every_entry_point(
        base in prop::sample::select(&[
            "python", "bash", "tclsh", "node", "ruby", "perl", "php", "lua",
            "git", "cat", "sudo", "env", "xargs", "timeout", "watch", "builtin", "claude",
        ][..]),
        version in prop::sample::select(&["", "3", "5", "20", "3.12", "8.6"][..]),
        upper in any::<bool>(),
        prefix in prop::sample::select(&["", "/usr/bin/", "/usr/local/bin/"][..]),
    ) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = fs::canonicalize(tmp.path()).expect("canon");
        let home = root.join("home");
        let proj = home.join("projects/app");
        fs::create_dir_all(&proj).expect("proj");

        let mut spelled = format!("{base}{version}");
        if upper {
            spelled = spelled.to_ascii_uppercase();
        }
        let full = format!("{prefix}{spelled}");
        let cmd_line = format!("{full} --zz-unheard-flag");

        let (_, _, add_code) = run_cli(&home, &proj, &["config", "add", &cmd_line]);
        prop_assert_ne!(add_code, 0, "config add admitted `{}`", cmd_line);

        let (_, _, sug_code) = run_cli(&home, &proj, &["--suggest", &cmd_line]);
        prop_assert_ne!(sug_code, 0, "--suggest admitted `{}`", cmd_line);

        let body = open_entry(&full);
        fs::write(proj.join(".safe-chains.toml"), &body).expect("write");
        let (stdout, _, trust_code) = run_cli(&home, &proj, &["trust", "."]);
        prop_assert_ne!(trust_code, 0, "trust admitted `{}`", full);
        prop_assert!(stdout.is_empty(), "trust printed pin for `{}`", full);

        pin_project(&home, &proj, &body);
        let (_, _, run_code) = run_cli(&home, &proj, &["--root", &proj.to_string_lossy(), &cmd_line]);
        prop_assert_ne!(run_code, 0, "pinned project admitted `{}`", cmd_line);
    }
}
