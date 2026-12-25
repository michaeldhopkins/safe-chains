//! A command that starts with `-` must never read as one of safe-chains' own options, or a
//! caller that takes exit 0 as approval runs it unasked.
#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::io::Write;
use std::process::{Command, Stdio};

use proptest::prelude::*;

fn run(words: &[&str], stdin: &str) -> (Option<i32>, String) {
    let home = tempfile::tempdir().expect("tempdir");
    let mut child = Command::new(env!("CARGO_BIN_EXE_safe-chains"))
        .env("HOME", home.path())
        .env_remove("XDG_CONFIG_HOME")
        .args(words)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn safe-chains");
    let _ = child.stdin.take().expect("stdin was piped").write_all(stdin.as_bytes());
    let out = child.wait_with_output().expect("wait for safe-chains");
    (out.status.code(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn code(words: &[&str]) -> Option<i32> {
    run(words, "").0
}

#[test]
fn a_dash_leading_argument_that_is_not_an_option_is_refused() {
    let lines = [
        "-v; echo hi", "-V; echo hi", "-h; echo hi", "-vh", "-hx", "--help; echo hi", "--version; echo hi", "--cwd=x; echo hi",
        "--root=x; echo hi", "--level=x; echo hi", "--session-id=x;id", "--tool=x; echo hi", "--explain; echo hi", "--list-tools; echo hi",
        "-; echo hi", "-x", "--nope",
    ];
    let approved: Vec<&str> = lines.into_iter().filter(|line| code(&[line]) != Some(1)).collect();
    assert!(approved.is_empty(), "not refused with 1: {approved:?}");
}

#[test]
fn a_value_option_with_no_command_and_no_hook_input_is_not_an_approval() {
    for words in [&["--cwd=x"][..], &["--level", "reader"], &["--explain"], &["--suggest"], &["--cwd=x", "--log"]] {
        let (code, stderr) = run(words, "");
        assert_eq!(code, Some(1), "{words:?}: {stderr}");
    }
    assert_eq!(code(&[]), Some(0));
    assert_eq!(code(&["--log"]), Some(0));
    let envelope = r#"{"tool_name":"Bash","tool_input":{"command":"ls"}}"#;
    assert_eq!(run(&["--level=reader"], envelope).0, Some(0));
}

#[test]
fn the_options_spelled_exactly_still_work() {
    for words in [&["-v"][..], &["-V"], &["-h"], &["--help"], &["--version"], &["--list-tools"], &["--level=reader", "ls"]] {
        assert_eq!(code(words), Some(0), "{words:?}");
    }
    assert_eq!(code(&["--level", "reader", "ls"]), Some(0));
    assert_eq!(code(&["config", "add", "--help"]), Some(0));
}

#[test]
fn after_two_dashes_the_argument_is_always_the_command() {
    for line in ["-v; echo hi", "-h; echo hi", "--cwd=x; echo hi", "mcp; rm -rf /", "-v"] {
        assert_eq!(code(&["--", line]), Some(1), "{line:?}");
    }
    assert_eq!(code(&["--", "ls"]), Some(0));
    assert_eq!(code(&["--", "hook claude; rm -rf /"]), Some(1));
}

#[test]
fn the_opencode_plugin_passes_commands_on_stdin_not_argv() {
    let plugin = include_str!("../opencode-plugin.js");
    assert!(plugin.contains(r#"askSafeChains(["hook", "opencode"], envelope)"#), "{plugin}");
    assert!(plugin.contains("child.stdin.end(JSON.stringify(envelope))"), "{plugin}");
    assert!(!plugin.contains("execFileSync(\"safe-chains\""), "{plugin}");
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn a_dash_leading_line_with_a_second_command_never_exits_0(
        start in prop_oneof![
            Just("-v"), Just("-V"), Just("-h"), Just("--help"), Just("--version"), Just("--cwd="), Just("--root="),
            Just("--level="), Just("--explain"), Just("--log"), Just("--list-tools"), Just("--setup"), Just("--"), Just("-"),
        ],
        glue in prop_oneof![Just(";"), Just("; "), Just("&&"), Just("|"), Just("\n"), Just(" ; ")],
        tail in "[a-z]{1,8}",
    ) {
        let line = format!("{start}{glue}{tail}");
        prop_assert_ne!(code(&[line.as_str()]), Some(0), "{:?}", line);
    }
}
