//! hyperfine runs its shell and its benchmarked commands and writes its export files, so each is judged
//! as what it does, in every spelling. Its setup, prepare and cleanup commands are refused.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::is_safe_command as ok;

fn quoted(value: &str) -> String {
    format!("'{value}'")
}

fn spellings(long: &str, short: Option<&str>, value: &str) -> Vec<String> {
    let v = quoted(value);
    let mut out = vec![format!("{long} {v}"), format!("{long}={v}")];
    if let Some(s) = short {
        out.push(format!("{s} {v}"));
        out.push(format!("{s}={v}"));
        out.push(format!("{s}{value}"));
    }
    out
}

const PROGRAM_FLAGS: &[(&str, Option<&str>)] =
    &[("--shell", Some("-S")), ("--prepare", Some("-p")), ("--setup", Some("-s")), ("--cleanup", Some("-c")), ("--conclude", Some("-C"))];

#[test]
fn an_unknown_program_in_any_program_value_asks() {
    for (long, short) in PROGRAM_FLAGS {
        for value in ["unknown-program-zz", "unknown-program-zz --x", "ls; unknown-program-zz", "bash -c unknown-program-zz"] {
            for flag in spellings(long, *short, value) {
                let line = format!("hyperfine {flag} true");
                assert!(!ok(&line), "{line}");
                let after = format!("hyperfine true {flag}");
                assert!(!ok(&after), "{after}");
            }
        }
    }
}

#[test]
fn a_shell_is_a_known_shell_or_a_keyword() {
    for value in ["none", "default", "sh", "bash", "zsh", "dash", "/bin/bash", "bash --norc", "bash --norc --noprofile", "zsh -f"] {
        for flag in spellings("--shell", None, value) {
            let line = format!("hyperfine {flag} 'ls'");
            assert!(ok(&line), "{line}");
        }
    }
    for value in
        ["./bash", "/tmp/bash", "bash -i", "bash -l", "bash --rcfile /tmp/x", "bash -c unknown-program-zz", "env", "sudo sh", "$SHELL", ""]
    {
        for flag in spellings("--shell", None, value) {
            let line = format!("hyperfine {flag} 'ls'");
            assert!(!ok(&line), "{line}");
        }
    }
}

#[test]
fn an_export_file_is_judged_as_a_write() {
    for flag in ["--export-asciidoc", "--export-csv", "--export-json", "--export-markdown", "--output"] {
        for target in ["/etc/x", "~/.zshrc", "../../x"] {
            for line in [format!("hyperfine {flag} {target} true"), format!("hyperfine {flag}={target} true")] {
                assert!(!ok(&line), "{line}");
            }
        }
        for line in [format!("hyperfine {flag} ./bench.out true"), format!("hyperfine {flag}=./bench.out true")] {
            assert!(ok(&line), "{line}");
        }
    }
    for line in [
        "hyperfine --export-json - true", "hyperfine --output null true", "hyperfine --output=pipe true", "hyperfine --output inherit true",
    ] {
        assert!(ok(line), "{line}");
    }
}

#[test]
fn flags_that_are_not_listed_ask_in_every_spelling() {
    for flag in [
        "-L x unknown-program-zz", "--parameter-list x y", "--parameter-list=x", "-P n 1 2", "--env 'BASH_ENV=x'",
        "--reference unknown-program-zz", "--reference=unknown-program-zz", "-Sunknown-program-zz", "-NS unknown-program-zz",
    ] {
        let line = format!("hyperfine {flag} true");
        assert!(!ok(&line), "{line}");
    }
}

#[test]
fn honest_uses_stay_approved() {
    for line in [
        "hyperfine --runs 5 'cargo --version'",
        "hyperfine 'ls' 'ls -la'",
        "hyperfine -N 'ls'",
        "hyperfine -S 'ls | wc -l'",
        "hyperfine -S --runs 5 'ls'",
        "hyperfine -S bash 'ls'",
        "hyperfine --shell=none 'ls'",
        "hyperfine --warmup 3 --style basic 'cargo --version'",
        "hyperfine --export-markdown bench.md -- 'ls'",
    ] {
        assert!(ok(line), "{line}");
    }
}
