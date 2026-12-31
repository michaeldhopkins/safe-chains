//! An entry whose own text says it runs a program given to it must not approve the words after it as
//! operands: it is a wrapper, which judges them as a command, or it refuses them.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::path::Path;

use toml::Value;

const SAYS_IT_RUNS: &[&str] = &[
    "<cmd>", "<command>", "<program>", "<utility>", "execs a command", "execs the", "execute a command", "execute an arbitrary",
    "executes a command", "executes a target", "launch a new process", "run a command", "run a fresh command", "run an arbitrary",
    "run the given", "runs a child process", "runs a command", "runs a given", "runs a target", "runs an arbitrary",
    "runs an inner command", "runs arbitrary", "runs that command", "runs the command", "runs the given", "runs the inner command",
    "target program", "wraps a child command",
];

/// Entries that say so and still approve free words, each with why those words run nothing.
const EXCEPTIONS: &[(&str, &str)] = &[
    ("awk", "the first word is awk source, which the handler reads for `system` and pipes; the rest are input files"),
    ("fd", "free words are a pattern and paths; the command after `-x`/`-X` is judged by its own rules"),
    ("find", "free words are paths; the command after `-exec` is judged by its own rules"),
    ("ippfind", "free words are service types to search for; `--exec`, which launches, is refused"),
    ("prove", "a word after `--` is a test file of the project, run as its tests are"),
    ("pytest", "a word after `--` is a test path of the project, run as its tests are"),
    ("sc_usage", "a free word is the pid or name of a running process; `-E`, the form that launches one, is refused"),
    ("stackprof", "free words are saved profiles to read; `run`, the form that launches one, is refused"),
    ("xctest", "the word is a test bundle, run as `cargo test` runs a project's tests, never a command line"),
];

const PROBES: &[&str] = &["zzfirst zzprogram", "zzfirst rm -rf /", "-- zzfirst zzprogram"];

fn collect(entry: &Value, path: &str, out: &mut Vec<String>) {
    let text: String = ["description", "doc_body"]
        .iter()
        .filter_map(|k| entry.get(k)?.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let text = text.to_lowercase();
    if SAYS_IT_RUNS.iter().any(|phrase| text.contains(phrase)) {
        out.push(path.to_string());
    }
    for sub in entry.get("sub").and_then(Value::as_array).into_iter().flatten() {
        if let Some(name) = sub.get("name").and_then(Value::as_str) {
            collect(sub, &format!("{path} {name}"), out);
        }
    }
}

fn read(folder: &Path, out: &mut Vec<String>) {
    for file in std::fs::read_dir(folder).expect("commands folder") {
        let file = file.expect("entry").path();
        if file.is_dir() {
            read(&file, out);
        } else if file.extension().is_some_and(|e| e == "toml") && !file.ends_with("SAMPLE.toml") {
            let table: toml::Table = std::fs::read_to_string(&file).expect("readable").parse().expect("toml");
            for command in table.get("command").and_then(Value::as_array).into_iter().flatten() {
                collect(command, command["name"].as_str().expect("name"), out);
            }
        }
    }
}

fn approves_free_words(entry: &str) -> bool {
    PROBES.iter().any(|probe| safe_chains::is_safe_command(&format!("{entry} {probe}")))
}

#[test]
fn an_entry_that_runs_a_given_program_judges_it_or_refuses_it() {
    let mut said = Vec::new();
    read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("commands"), &mut said);
    for known in ["dtruss", "kinit", "par.pl", "parl", "plockstat", "sc_usage", "ssh-agent", "stackprof", "taskpolicy"] {
        assert!(said.iter().any(|entry| entry == known), "{known}'s text no longer says it runs a program");
    }
    let excepted = |entry: &str| EXCEPTIONS.iter().any(|(name, _)| *name == entry);
    let loose: Vec<&String> = said.iter().filter(|entry| !excepted(entry) && approves_free_words(entry)).collect();
    assert!(loose.is_empty(), "say they run a given program, yet approve free words: {loose:?}");
    for (name, _) in EXCEPTIONS {
        assert!(approves_free_words(name), "{name} no longer needs its exception");
    }
}

#[test]
fn the_forms_that_launch_a_program_are_not_approved() {
    for command in [
        "dtruss rm -rf ~", "dtruss sh -c 'rm -rf ~'", "plockstat rm", "plockstat -- rm -rf ~", "plockstat -p 1 rm", "ssh-agent sh -c ls",
        "ssh-agent rm", "ssh-agent -- ls", "kinit me rm", "kinit rm -rf ~", "kinit -- me rm", "sc_usage -E ./x", "sc_usage -E/bin/ls",
        "stackprof run -- rm -rf ~", "stackprof run rm", "par.pl x.par", "par.pl -A x.par rm", "parl ./x", "pp -x x.pl", "pp -r x.pl",
        "pp -c x.pl", "pp -vx x.pl", "pp --execute x.pl", "asdf env node rm", "asdf env -- rm -rf ~",
    ] {
        assert!(!safe_chains::is_safe_command(command), "{command}");
    }
    for command in ["dtruss -p 123", "dtruss -n name", "dtruss ls", "plockstat -p 1", "plockstat ls", "ssh-agent -s", "kinit me"] {
        assert!(safe_chains::is_safe_command(command), "{command}");
    }
}
