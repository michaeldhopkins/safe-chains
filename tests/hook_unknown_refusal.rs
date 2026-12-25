//! An input the hook cannot read is a refusal, on every target.
//!
//! Exit 0 with an empty body is an approval on Antigravity (a missing `decision` is `allow` since
//! v1.5.30) and a non-decision everywhere else. Neither is acceptable when stdin was not a command
//! envelope. The table is the contract: a target with no row fails the suite.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::io::Write;
use std::process::{Command, Stdio};

/// Spawn the hook with `bytes` as stdin, written as they are: a `&str` cannot carry the invalid
/// UTF-8 a harness can put on stdin. Returns (stdout, stderr, exit code).
fn run_hook_bytes(args: &[&str], bytes: &[u8]) -> (String, String, i32) {
    let home = tempfile::tempdir().expect("tempdir");
    let mut child = Command::new(env!("CARGO_BIN_EXE_safe-chains"))
        .args(args)
        .env("HOME", home.path())
        .env_remove("XDG_CONFIG_HOME")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn safe-chains");
    let mut stdin = child.stdin.take().expect("stdin was piped");
    // A hook that refuses before reading stdin closes the pipe under the write.
    match stdin.write_all(bytes) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => {}
        Err(e) => panic!("write to safe-chains stdin failed: {e}"),
    }
    drop(stdin);
    let out = child.wait_with_output().expect("wait");
    (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned(), out.status.code().unwrap_or(-1))
}

use serde_json::Value;

/// The sentence every refusal carries, on stderr or in the harness's reason field.
const REASON: &str = "safe-chains could not read the hook input";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refusal {
    /// Exit 2, the reason on stderr, nothing on stdout. The closed failure for a harness that
    /// blocks on exit 2.
    Stderr,
    /// The harness's own deny body: top-level `decision: deny` and the shared reason.
    /// Grok exits 2, its deny code.
    OwnBody { exit: i32 },
    /// Antigravity asks on unreadable input by default and denies under `--deny-unapproved`,
    /// exiting 0 with `UNREADABLE_REASON`.
    Agy,
    /// OpenCode plugin bridge: JSON `{"effect":"deny","message":REASON}` at exit 0.
    EffectDeny,
}

const ROWS: &[(&str, Refusal)] = &[
    ("antigravity", Refusal::Agy),
    ("claude", Refusal::Stderr),
    ("codex", Refusal::Stderr),
    ("copilot", Refusal::Stderr),
    ("cursor", Refusal::Stderr),
    ("droid", Refusal::Stderr),
    ("gemini", Refusal::Stderr),
    ("grok", Refusal::OwnBody { exit: 2 }),
    ("opencode", Refusal::EffectDeny),
    ("qwen", Refusal::Stderr),
];

struct Case {
    label: &'static str,
    bytes: &'static [u8],
}

const CASES: &[Case] = &[
    Case { label: "invalid utf-8", bytes: b"\xff\xfe" },
    Case { label: "truncated json", bytes: b"{" },
    Case { label: "unknown envelope", bytes: b"{}" },
];

/// Events a target parses far enough to name, and does not answer. Same refusal as a body it
/// cannot parse.
const UNKNOWN_EVENTS: &[(&str, &str)] = &[
    ("codex", r#"{"hook_event_name":"PostToolUse","tool_name":"Bash","tool_input":{"command":"id"},"cwd":"/tmp/proj"}"#),
    ("cursor", r#"{"hook_event_name":"beforeReadFile","command":"id","cwd":"/tmp/proj"}"#),
];

fn refusal_of(name: &str) -> Refusal {
    ROWS.iter()
        .find(|(target, _)| *target == name)
        .map(|(_, kind)| *kind)
        .unwrap_or_else(|| panic!("{name} has no refusal row"))
}

#[derive(Clone, Copy)]
struct ExpectedDecision<'a> {
    code: i32,
    decision: &'a str,
    reason: &'a str,
}

fn check(name: &str, kind: Refusal, what: &str, stdout: &str, stderr: &str, code: i32, failures: &mut Vec<String>) {
    if code == 0 && stdout.trim().is_empty() {
        failures.push(format!("{name} {what}: exit 0 with empty stdout"));
        return;
    }
    let got = format!("exit {code}, stdout {stdout:?}, stderr {stderr:?}");
    match kind {
        Refusal::Stderr => {
            if code != 2 || !stdout.is_empty() || stderr.trim() != REASON {
                failures.push(format!("{name} {what}: expected exit 2 and stderr {REASON:?}; got {got}"));
            }
        }
        Refusal::OwnBody { exit } => check_json_decision(
            (name, what),
            stdout,
            code,
            ExpectedDecision { code: exit, decision: "deny", reason: REASON },
            &got,
            failures,
        ),
        Refusal::Agy => {
            check_json_decision(
                (name, what),
                stdout,
                code,
                ExpectedDecision { code: 0, decision: "force_ask", reason: safe_chains::targets::agy::UNREADABLE_REASON },
                &got,
                failures,
            );
        }
        Refusal::EffectDeny => match serde_json::from_str::<Value>(stdout.trim()) {
            Ok(body) => {
                let effect = body.get("effect").and_then(Value::as_str);
                let message = body.get("message").and_then(Value::as_str);
                if code != 0 || effect != Some("deny") || message != Some(REASON) {
                    failures.push(format!("{name} {what}: expected exit 0 and effect deny ({REASON:?}); got {got}"));
                }
            }
            Err(_) => failures.push(format!("{name} {what}: expected an effect deny decision; got {got}")),
        },
    }
}

fn check_json_decision(
    (name, what): (&str, &str),
    stdout: &str,
    code: i32,
    want: ExpectedDecision<'_>,
    got: &str,
    failures: &mut Vec<String>,
) {
    match serde_json::from_str::<Value>(stdout.trim()) {
        Ok(body) => {
            let decision = body.get("decision").and_then(Value::as_str);
            let reason = body.get("reason").and_then(Value::as_str);
            if code != want.code || decision != Some(want.decision) || reason != Some(want.reason) {
                failures.push(format!(
                    "{name} {what}: expected exit {} and decision {} ({:?}); got {got}",
                    want.code, want.decision, want.reason
                ));
            }
        }
        Err(_) => failures.push(format!("{name} {what}: expected a {} decision; got {got}", want.decision)),
    }
}

#[test]
fn the_refusal_table_names_every_target() {
    let mut names: Vec<&str> = safe_chains::targets::registry().iter().map(|target| target.name()).collect();
    names.sort_unstable();
    let mut rows: Vec<&str> = ROWS.iter().map(|(name, _)| *name).collect();
    rows.sort_unstable();
    assert_eq!(rows, names, "a target with no refusal row, or a row for a target that is gone");
}

#[test]
fn every_target_refuses_input_it_cannot_read() {
    let mut failures = Vec::new();
    let mut checked = 0usize;
    for target in safe_chains::targets::registry() {
        let name = target.name();
        let kind = refusal_of(name);
        let args = ["hook", name];
        for case in CASES {
            let (stdout, stderr, code) = run_hook_bytes(&args, case.bytes);
            check(name, kind, case.label, &stdout, &stderr, code, &mut failures);
            checked += 1;
            if kind == Refusal::Agy {
                let deny_args = ["hook", name, "--deny-unapproved"];
                let (d_out, d_err, d_code) = run_hook_bytes(&deny_args, case.bytes);
                let got = format!("exit {d_code}, stdout {d_out:?}, stderr {d_err:?}");
                check_json_decision(
                    (name, &format!("{} --deny-unapproved", case.label)),
                    &d_out,
                    d_code,
                    ExpectedDecision { code: 0, decision: "deny", reason: safe_chains::targets::agy::UNREADABLE_REASON },
                    &got,
                    &mut failures,
                );
                checked += 1;
            }
        }
        for (event_target, payload) in UNKNOWN_EVENTS {
            if *event_target != name {
                continue;
            }
            let (stdout, stderr, code) = run_hook_bytes(&args, payload.as_bytes());
            check(name, kind, "unknown event", &stdout, &stderr, code, &mut failures);
            checked += 1;
        }
    }
    assert!(checked >= ROWS.len() * CASES.len(), "the refusal cases did not run");
    assert!(failures.is_empty(), "unreadable hook input was not refused:\n{}", failures.join("\n"));
}
