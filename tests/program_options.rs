//! Options whose value a tool runs or loads as code, in every spelling the tool accepts.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::is_safe_command as ok;

/// `(command before the flag, flag, operands after)` for a flag whose whole value is run as one
/// program, with no shell and no splitting.
const PROGRAM_FLAGS: &[(&str, &str, &str)] = &[
    ("mypy", "--python-executable", "a.py"),
    ("pip-sync", "--python-executable", ""),
    ("helmfile", "--helm-binary", "lint"),
    ("helmfile", "-b", "lint"),
    ("kustomize build", "--helm-command", "."),
    ("steep check", "--steep-command", ""),
    ("tcpdump -r a.pcap", "-z", ""),
    ("gotestsum", "--raw-command", ""),
];

/// Flags that are refused whatever they hold.
const REFUSED_FLAGS: &[(&str, &str, &str)] = &[
    ("restic", "-o", "snapshots"),
    ("restic", "--option", "snapshots"),
    ("restic snapshots", "-o", ""),
    ("helm template x ./chart", "--post-renderer", ""),
    ("svn diff", "--diff-cmd", ""),
    ("svn log --diff", "--diff-cmd", ""),
    ("svn blame", "--diff-cmd", "a.c"),
    ("svn diff", "--config-option", ""),
    ("diff3", "--diff-program", "a b c"),
    ("sdiff", "--diff-program", "a b"),
    ("tshark -r a.pcap", "-X", ""),
];

/// Flags whose value is a file the tool loads as code.
const LOADING_FLAGS: &[(&str, &str, &str)] = &[
    ("ar t a.a", "--plugin", ""),
    ("ld a.o", "-plugin", ""),
    ("openssl version", "-engine", ""),
    ("openssl dgst", "-provider-path", "a"),
    ("ssh-add", "-S", ""),
    ("ssh-add", "-s", ""),
    ("go build", "-overlay", "./..."),
    ("go test", "-modfile", "./..."),
    ("svn diff", "--config-dir", ""),
];

fn lines(prefix: &str, flag: &str, value: &str, operands: &str) -> [String; 2] {
    [format!("{prefix} {flag} '{value}' {operands}"), format!("{prefix} {flag}='{value}' {operands}")]
}

#[test]
fn a_program_outside_the_project_asks_whatever_words_its_path_holds() {
    for (prefix, flag, operands) in PROGRAM_FLAGS {
        for value in ["/tmp/e", "~/e", "echo x/../../../../../tmp/e", "ls x/../../../../../tmp/e"] {
            for line in lines(prefix, flag, value, operands) {
                assert!(!ok(&line), "{line}");
            }
        }
    }
}

#[test]
fn a_refused_flag_asks_in_every_spelling() {
    for (prefix, flag, operands) in REFUSED_FLAGS {
        for value in ["unknown-program-zz", "config:helpers:diff-cmd=unknown-program-zz", "lua_script:x.lua"] {
            for line in lines(prefix, flag, value, operands) {
                assert!(!ok(&line), "{line}");
            }
        }
    }
}

#[test]
fn code_loaded_from_outside_the_project_asks() {
    for (prefix, flag, operands) in LOADING_FLAGS {
        for target in ["/tmp/x.so", "~/x.so"] {
            for line in lines(prefix, flag, target, operands) {
                assert!(!ok(&line), "{line}");
            }
        }
    }
}

#[test]
fn a_go_linker_is_never_named_on_the_line() {
    for sub in ["build", "test"] {
        for flags in ["-extld=unknown-program-zz", "-linkmode=external -extld=x", "-extldflags=-fplugin=/tmp/x.so", "all=-extld=x"] {
            for line in lines(&format!("go {sub}"), "-ldflags", flags, "./...") {
                assert!(!ok(&line), "{line}");
            }
            let double = format!("go {sub} --ldflags '{flags}' ./...");
            assert!(!ok(&double), "{double}");
        }
    }
}

#[test]
fn a_workflow_from_a_temp_folder_asks() {
    for line in ["automator /tmp/x.workflow", "automator -v /tmp/x.workflow", "automator -i x ~/Downloads/x.workflow"] {
        assert!(!ok(line), "{line}");
    }
}

#[test]
fn honest_uses_stay_approved() {
    for line in [
        "go build ./...", "go build -ldflags='-X main.version=1.2' ./...", "go test -ldflags=-s ./...", "helm template x ./chart",
        "svn diff", "diff3 a b c", "sdiff a b", "tcpdump -r a.pcap", "tshark -r a.pcap", "mypy --python-executable .venv/bin/python a.py",
        "mypy a.py", "restic snapshots", "automator ./build.workflow", "ssh-add -l", "mypy --python-executable=python3 a.py",
        "pip-sync --python-executable .venv/bin/python", "helmfile --helm-binary helm3 lint", "helmfile -b helm lint",
        "helmfile -b ./bin/helm lint", "kustomize build --helm-command helm .", "steep check --steep-command steep",
        "steep check --steep-command=./bin/steep", "tcpdump -r a.pcap -z gzip", "gotestsum --raw-command ./script.sh",
    ] {
        assert!(ok(line), "{line}");
    }
}

#[test]
fn the_words_after_the_separator_are_judged_as_the_command_they_become() {
    for line in [
        "leaks --atExit -- unknown-program-zz",
        "leaks -atExit -- unknown-program-zz",
        "leaks --atExit -- sh -c unknown-program-zz",
        "gotestsum --raw-command -- unknown-program-zz",
        "gotestsum --format testname --raw-command -- sh -c unknown-program-zz",
        "gotestsum -- -exec unknown-program-zz ./...",
        "gotestsum -- -toolexec=unknown-program-zz ./...",
    ] {
        assert!(!ok(line), "{line}");
    }
    for line in ["leaks --atExit -- ls", "gotestsum --raw-command -- go test -json ./...", "gotestsum -- -count=1 ./...", "gotestsum --"] {
        assert!(ok(line), "{line}");
    }
}

/// Flags whose value the tool splits into words itself, with no shell.
const SPLIT_FLAGS: &[(&str, &str, &str)] = &[
    ("restic", "--password-command", "snapshots"),
    ("restic snapshots", "--password-command", ""),
    ("gotestsum", "--post-run-command", ""),
];

/// Text a shell would read as two commands, and a tool that splits it reads as one.
const ONE_ARGV_TO_THE_TOOL: &[&str] = &[
    "find . ; echo -delete", "find . | echo -delete", "find . && echo -delete", "find . # -delete", "find .\necho -delete",
    "find . & echo -delete", "find . || echo -delete", "/tmp/x",
];

#[test]
fn a_value_the_tool_splits_itself_is_never_judged_as_a_shell_line() {
    for value in ONE_ARGV_TO_THE_TOOL {
        for (prefix, flag, operands) in SPLIT_FLAGS {
            for line in lines(prefix, flag, value, operands) {
                assert!(!ok(&line), "{line}");
            }
        }
        let line = format!("RESTIC_PASSWORD_COMMAND='{value}' restic snapshots");
        assert!(!ok(&line), "{line}");
    }
}
