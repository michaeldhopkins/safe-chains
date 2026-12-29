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
    let told = format!("{stdout}{stderr}");
    assert!(told.contains("lacks \"failClosed\": true"), "not told: {told}");
    assert!(told.contains("Cursor will run commands if the hook fails"), "not told: {told}");
    assert!(!told.contains("already configured"), "a fail-open entry is not already configured: {told}");
    assert_eq!(std::fs::read_to_string(&path).expect("read"), old, "the person's file is theirs");
}

#[test]
fn a_timeout_asks_or_steps_aside_where_the_harness_can_ask() {
    use safe_chains::targets::GatedPolicy;

    let home = hooks::canonical_tempdir();
    let run_timeout = |args: &[&str], envelope: &str| {
        let mut command = std::process::Command::new(hooks::binary());
        command
            .args(args)
            .env("HOME", home.path())
            .env_remove("XDG_CONFIG_HOME")
            .env("SAFE_CHAINS_TEST_HOOK_DEADLINE_MS", "0")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let mut child = command.spawn().expect("spawn");
        let _ = std::io::Write::write_all(&mut child.stdin.take().expect("stdin"), envelope.as_bytes());
        let out = child.wait_with_output().expect("wait");
        (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned(), out.status.code())
    };

    for target in safe_chains::targets::registry() {
        let Some(format) = target.hook_format() else { continue };
        let envelope = format.cwd_envelope("ls", Some(&json!(home.path())));
        let (stdout, stderr, code) = run_timeout(&["hook", target.name()], &envelope);
        let expected = format.render_failure(safe_chains::targets::RefusalCause::TooSlow);
        assert_eq!((stdout.as_str(), code), (expected.stdout.as_str(), Some(expected.exit_code)), "{}", target.name());
        match format.gated_policy() {
            GatedPolicy::Defer => {
                assert_eq!((stdout.as_str(), stderr.as_str(), code), ("", "", Some(0)), "{} should step aside on timeout", target.name());
            }
            GatedPolicy::Ask => {
                assert_eq!(code, Some(0), "{} timeout exit", target.name());
                let body: Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| panic!("{}: {e}: {stdout}", target.name()));
                let ask: Value = serde_json::from_str(format.render_ask("probe").stdout.trim()).expect("ask json");
                let want = ask.pointer(format.decision_pointer()).and_then(Value::as_str).expect("ask decision");
                assert!(want.ends_with("ask"), "{}: {want}", target.name());
                assert_eq!(body.pointer(format.decision_pointer()).and_then(Value::as_str), Some(want), "{}: {body}", target.name());
                assert!(stdout.contains("took too long"), "{}: {body}", target.name());
                assert!(!stdout.contains("did not run"), "{}: ask must not claim command did not run: {body}", target.name());
            }
            GatedPolicy::Deny => {
                let want_code = if target.name() == "grok" { 2 } else { 0 };
                assert_eq!(code, Some(want_code), "{} timeout exit", target.name());
                let body: Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| panic!("{}: {e}: {stdout}", target.name()));
                assert_eq!(body.pointer(format.decision_pointer()).and_then(Value::as_str), Some("deny"), "{}: {body}", target.name());
            }
        }
    }

    let agy_env =
        json!({"hookEventName": "PreToolUse", "toolCall": {"name": "run_command", "args": {"CommandLine": "ls"}}, "cwd": home.path()})
            .to_string();
    let (stdout, _, code) = run_timeout(&["hook", "antigravity", "--deny-unapproved"], &agy_env);
    assert_eq!(code, Some(0));
    let body: Value = serde_json::from_str(stdout.trim()).expect("agy deny json");
    assert_eq!(body.pointer("/decision").and_then(Value::as_str), Some("deny"), "{body}");

    let codex = safe_chains::targets::find("codex").expect("codex");
    let perm_fmt = codex
        .hook_formats()
        .into_iter()
        .find(|f| f.gated_policy() == GatedPolicy::Defer)
        .expect("codex PermissionRequest format");
    let perm_resp = perm_fmt.render_failure(safe_chains::targets::RefusalCause::TooSlow);
    assert_eq!((perm_resp.stdout.as_str(), perm_resp.exit_code), ("", 0), "codex PermissionRequest should step aside on timeout");
}

fn collect_installed_timeouts(value: &Value, is_ms: bool, out: &mut Vec<Duration>) {
    match value {
        Value::Object(map) => {
            for (key, val) in map {
                if (key == "timeout" || key == "timeoutSec")
                    && let Some(n) = val.as_u64()
                {
                    out.push(if is_ms { Duration::from_millis(n) } else { Duration::from_secs(n) });
                } else {
                    collect_installed_timeouts(val, is_ms, out);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_installed_timeouts(item, is_ms, out);
            }
        }
        _ => {}
    }
}

#[test]
fn hook_deadline_leaves_at_least_two_seconds_before_the_smallest_installed_timeout() {
    use safe_chains::targets::{HOOK_DEADLINE, InstallOutcome};

    let margin = Duration::from_secs(2);
    let mut installed = Vec::new();
    for target in safe_chains::targets::registry() {
        let home = hooks::canonical_tempdir();
        for dir in target.detect_paths(home.path()) {
            std::fs::create_dir_all(&dir).expect("create target detect dir");
        }
        let Ok(InstallOutcome::Installed { path }) = target.install(home.path()) else {
            continue;
        };
        let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        let mut timeouts = Vec::new();
        if path.extension().is_some_and(|ext| ext == "js") {
            let millis = raw
                .lines()
                .find_map(|line| line.strip_prefix("const HOOK_TIMEOUT_MS = "))
                .and_then(|rest| rest.trim_end_matches(';').replace('_', "").parse().ok())
                .unwrap_or_else(|| panic!("no HOOK_TIMEOUT_MS in {}", path.display()));
            timeouts.push(Duration::from_millis(millis));
        } else {
            let settings: Value = serde_json::from_str(&raw).unwrap_or_else(|e| panic!("parse {}: {e}", path.display()));
            collect_installed_timeouts(&settings, target.name() == "gemini", &mut timeouts);
        }
        for timeout in timeouts {
            installed.push((target.name(), timeout));
        }
    }

    assert!(installed.iter().any(|(name, _)| *name == "grok"), "expected grok installed timeout, found: {installed:?}");
    assert!(installed.len() >= 6, "expected timeouts from all timeout-installing targets, found: {installed:?}");

    let (smallest_tool, smallest) = installed.iter().copied().min_by_key(|(_, d)| *d).expect("at least one installed timeout");
    assert!(
        HOOK_DEADLINE + margin <= smallest,
        "HOOK_DEADLINE ({HOOK_DEADLINE:?}) must finish at least {margin:?} before {smallest_tool}'s installed timeout ({smallest:?})"
    );
}
