//! Lines that define functions, run by the real shells: a line safe-chains approves never starts a
//! program it would refuse on its own.
//!
//! The programs are stand-ins in a temporary directory that only print a marker.

#[path = "support/isolate_home.rs"]
mod isolate_home;
#[path = "support/shells.rs"]
mod shells;

use proptest::prelude::*;
use proptest::sample::select;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

const MARKER: &str = "SC-CANARY-RAN";

/// `sccanary` is unknown to safe-chains; `log` is a program whose `erase` it refuses.
fn stand_ins() -> tempfile::TempDir {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().expect("test setup");
    for (name, body) in [("sccanary", format!("echo {MARKER} >&2")), ("log", format!("case \"$1\" in erase) echo {MARKER} >&2;; esac"))] {
        let path = dir.path().join(name);
        let mut file = std::fs::File::create(&path).expect("test setup");
        writeln!(file, "#!/bin/sh\n{body}").expect("test setup");
        file.set_permissions(std::fs::Permissions::from_mode(0o755)).expect("test setup");
    }
    dir
}

fn runs_a_stand_in(shell: &[&str], line: &str, dir: &Path) -> bool {
    let output = Command::new(shell[0])
        .args(&shell[1..])
        .arg("-c")
        .arg(format!("{line}\nwait"))
        .current_dir(dir)
        .env_clear()
        .env("PATH", format!("{}:/usr/bin:/bin", dir.display()))
        .stdin(Stdio::null())
        .output()
        .expect("test setup");
    String::from_utf8_lossy(&output.stderr).contains(MARKER)
}

fn definition() -> impl Strategy<Value = String> {
    let name = select(&["f", "sccanary", "log"][..]);
    let body = select(&[":", "echo hi", "\"$1\"", "\"$@\"", "\"$2\"", "env \"$1\"", "command \"$@\"", "echo \"$*\""][..]);
    let form = select(&["N(){ B; }", "function N { B; }", "function N () ( B )", "N () ( B )"][..]);
    (name, body, form).prop_map(|(n, b, f)| f.replace('N', n).replace('B', b))
}

fn call() -> impl Strategy<Value = String> {
    let wrapper = select(
        &[
            "C", "env C", "nohup C", "timeout 5 C", "nice C", "echo a | xargs C", "bash -c 'C'", "sh -c 'C'",
            "find . -maxdepth 0 -exec C \\;", "command C", "builtin C", "noglob C", "time C", "(C)", "C | cat", "C &", "echo \"$(C)\"",
        ][..],
    );
    let name = select(&["f", "sccanary", "log"][..]);
    let arg = select(&["", " sccanary", " erase", " ls", " ./a sccanary", " \"sccanary\"", " log erase"][..]);
    (wrapper, name, arg).prop_map(|(w, n, a)| w.replace('C', &format!("{n}{a}")))
}

fn line() -> impl Strategy<Value = String> {
    let prefix = select(&["", "false && ", "true && ", "true || ", "cd . && ", "x=1; ", "( ", "true | "][..]);
    let join = select(&["; ", " && ", " || ", " & ", " | "][..]);
    (prefix, definition(), join.clone(), call(), join, call()).prop_map(|(p, d, j, c, k, e)| {
        let close = if p == "( " { " )" } else { "" };
        format!("{p}{d}{j}{c}{close}{k}{e}")
    })
}

fn check(line: &str, dir: &Path) -> Result<(), TestCaseError> {
    if safe_chains::is_safe_command(line) {
        for (path, flags) in shells::shells() {
            let shell: Vec<&str> = std::iter::once(path).chain(flags.iter().copied()).collect();
            prop_assert!(!runs_a_stand_in(&shell, line, dir), "approved, and {path} ran a refused program: {line}");
        }
    }
    Ok(())
}

#[test]
fn the_stand_ins_run_when_a_shell_reaches_them() {
    let dir = stand_ins();
    assert!(runs_a_stand_in(&["/bin/bash"], "f(){ :; }; env sccanary", dir.path()));
    assert!(runs_a_stand_in(&["/bin/bash"], "log(){ :; }; env log erase", dir.path()));
    assert!(!safe_chains::is_safe_command("sccanary"));
    assert!(!safe_chains::is_safe_command("log erase --all"));
    assert!(!safe_chains::is_safe_command("log erase"));
}

/// Every definition with every call, one call after it.
#[test]
fn approved_single_calls_run_no_refused_program() {
    let dir = stand_ins();
    for name in ["sccanary", "log", "f"] {
        for before in ["env ", "nohup ", "echo a | xargs ", "command ", "nice ", "timeout 5 "] {
            for arg in ["", " erase"] {
                for def in [format!("{name}(){{ :; }}"), format!("function {name} {{ :; }}")] {
                    check(&format!("{def}; {before}{name}{arg}"), dir.path()).expect("test setup");
                }
            }
        }
        for form in ["N(){ \"$1\"; }; N C", "N(){ \"$@\"; }; N C erase", "N(){ :; }; bash -c 'C erase'", "false && N(){ :; }; C erase"] {
            for program in ["sccanary", "log"] {
                check(&form.replace('N', name).replace('C', program), dir.path()).expect("test setup");
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]

    #[test]
    fn approved_lines_run_no_refused_program(line in line()) {
        let dir = stand_ins();
        check(&line, dir.path())?;
    }
}
