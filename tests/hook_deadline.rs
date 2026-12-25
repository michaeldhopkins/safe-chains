//! A hook answers within its own time limit, whatever the input. Cursor runs a command whose hook
//! timed out, unless the entry says `failClosed`, and setup gives the hook 30 seconds.

#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/hooks.rs"]
mod hooks;

use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// Well under the 30 seconds, with room for a loaded machine to start the process.
const LIMIT: Duration = Duration::from_secs(20);

/// Long enough that judging and explaining it takes far longer than the limit, the more so in the
/// test build.
fn long_commands() -> Vec<(&'static str, String)> {
    vec![
        ("refused after many words", format!("touch /etc/x; echo {}", "if ".repeat(9_000))),
        ("an unknown command with many words", "zzfoo ".repeat(60_000)),
        ("an approved command with many words", format!("echo {}", "zzfoo ".repeat(60_000))),
    ]
}

#[test]
fn a_hook_answers_within_the_limit_however_long_the_command() {
    let home = hooks::canonical_tempdir();
    for (name, command) in long_commands() {
        let envelope = json!({"hook_event_name": "beforeShellExecution", "command": command, "cwd": home.path()});
        let started = Instant::now();
        let (stdout, stderr, code) = hooks::run_hook_in(&["hook", "cursor"], &envelope.to_string(), Some(home.path()), Some(home.path()));
        let took = started.elapsed();
        assert!(took < LIMIT, "{name}: answered after {took:?}");
        let answer: Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| panic!("{name}: exit {code}, {e}: {stderr}"));
        assert!(matches!(answer["permission"].as_str(), Some("allow" | "deny")), "{name}: {answer}");
    }
}

/// Cursor runs a command whose hook crashed, timed out or answered nothing unless the entry says
/// `failClosed`.
#[test]
fn cursor_setup_writes_fail_closed_and_tells_about_an_entry_without_it() {
    let home = hooks::canonical_tempdir();
    std::fs::create_dir(home.path().join(".cursor")).expect("create .cursor");
    let path = home.path().join(".cursor/hooks.json");
    let setup = || hooks::run_hook_in(&["--setup", "--tool=cursor"], "", Some(home.path()), Some(home.path()));

    let (stdout, stderr, _) = setup();
    let written: Value = serde_json::from_str(&std::fs::read_to_string(&path).expect("hooks.json")).expect("JSON");
    assert_eq!(written.pointer("/hooks/beforeShellExecution/0/failClosed"), Some(&json!(true)), "{stdout}{stderr}");
    let (stdout, stderr, _) = setup();
    assert!(!format!("{stdout}{stderr}").contains("failClosed"), "nothing to tell: {stdout}{stderr}");

    let old = r#"{"version":1,"hooks":{"beforeShellExecution":[{"command":"safe-chains hook cursor","timeout":30}]}}"#;
    std::fs::write(&path, old).expect("write the old entry");
    let (stdout, stderr, _) = setup();
    assert!(format!("{stdout}{stderr}").contains("\"failClosed\": true"), "not told: {stdout}{stderr}");
    assert_eq!(std::fs::read_to_string(&path).expect("read"), old, "the person's file is theirs");
}
