#![forbid(unsafe_code)]

//! End-to-end drives of the real `cursor-agent` CLI through safe-chains' `beforeShellExecution` hook.
//!
//! Locates `cursor-agent` via `CURSOR_BIN` or `PATH`, checks sign-in via `cursor-agent status --format json`
//! without reading or printing tokens, and SKIPS WITH A LOUD MESSAGE when absent or signed out.
//! Uses project-level `.cursor/hooks.json` in a canonicalized scratch directory under `/tmp` so
//! user configuration under `~/.cursor` is never modified.
//! The two drives are ignored by default: they use Cursor's own service. Run them with `-- --ignored`.
//! The hook runs through a wrapper that keeps each envelope and answer outside the project, and each
//! drive asserts the hook saw its command: a drive that only checks that nothing happened also
//! passes when the model never asked to run the command. Only chosen fields are printed, because
//! the envelope also carries the account's email address.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const BINARY: &str = env!("CARGO_BIN_EXE_safe-chains");
const MODEL_ARGS: &[&str] = &["--model", "auto"];
const DRIVE_TIMEOUT: Duration = Duration::from_secs(90);
const GATED_COMMAND: &str = "bash -c 'touch gated_headless.txt'";
const GATED_MARKER: &str = "gated_headless.txt";

static DRIVE_LOCK: Mutex<()> = Mutex::new(());

fn lock_drives() -> MutexGuard<'static, ()> {
    DRIVE_LOCK.lock().expect("cursor e2e lock")
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn parse_authenticated_status(raw: &[u8]) -> bool {
    let Ok(val) = serde_json::from_slice::<Value>(raw) else {
        return false;
    };
    val.get("isAuthenticated").and_then(Value::as_bool) == Some(true)
}

fn cursor_bin_if_signed_in() -> Option<PathBuf> {
    let bin = match std::env::var_os("CURSOR_BIN") {
        Some(raw) if !raw.is_empty() => PathBuf::from(raw),
        _ => match find_on_path("cursor-agent") {
            Some(found) => found,
            None => {
                eprintln!("SKIP (loud): tests/cursor_e2e.rs — cursor-agent binary not found (`CURSOR_BIN` unset and not on `PATH`).");
                return None;
            }
        },
    };
    let status = Command::new(&bin).args(["status", "--format", "json"]).output();
    match status {
        Ok(out) if out.status.success() && parse_authenticated_status(&out.stdout) => Some(bin),
        Ok(_) => {
            eprintln!("SKIP (loud): tests/cursor_e2e.rs — cursor-agent is signed out; skipping real Cursor drives.");
            None
        }
        Err(err) => {
            eprintln!("SKIP (loud): tests/cursor_e2e.rs — failed to run cursor-agent status ({err}); skipping real Cursor drives.");
            None
        }
    }
}

struct Scratch {
    _project: tempfile::TempDir,
    proj: PathBuf,
    log: tempfile::TempDir,
}

fn scratch_dir(prefix: &str) -> tempfile::TempDir {
    let tmp_root = std::fs::canonicalize("/tmp").expect("canonicalize /tmp");
    tempfile::Builder::new().prefix(prefix).tempdir_in(&tmp_root).expect("create scratch dir")
}

/// Which answer the project's hook gives: safe-chains', or the control that allows everything.
#[derive(Clone, Copy)]
enum Hook {
    SafeChains,
    AllowsAll,
}

fn setup_scratch_project(hook: Hook) -> Scratch {
    let project = scratch_dir("sc-cursor-e2e-");
    let proj = project.path().canonicalize().expect("canonicalize scratch dir");
    let log = scratch_dir("sc-cursor-e2e-log-");
    let log_dir = log.path().canonicalize().expect("canonicalize log dir");
    let wrapper = log_dir.join("hook.sh");
    let answer = match hook {
        Hook::SafeChains => format!("'{BINARY}' hook cursor < \"$call\""),
        Hook::AllowsAll => "echo '{\"permission\":\"allow\"}'".to_string(),
    };
    let script = format!(
        "#!/bin/sh\ncall=$(mktemp '{log}/call.XXXXXX') || exit 2\ncat > \"$call\"\n{answer} > \"$call.out\"\ncode=$?\ncat \"$call.out\"\nexit $code\n",
        log = log_dir.display()
    );
    std::fs::write(&wrapper, script).expect("write hook wrapper");
    std::fs::create_dir_all(proj.join(".cursor")).expect("create .cursor");
    let hooks = json!({
        "version": 1,
        "hooks": {
            "beforeShellExecution": [
                {
                    "command": format!("/bin/sh {}", wrapper.display()),
                    "timeout": 30,
                    "failClosed": true
                }
            ]
        }
    });
    std::fs::write(proj.join(".cursor/hooks.json"), format!("{}\n", serde_json::to_string_pretty(&hooks).expect("json")))
        .expect("write hooks.json");
    Scratch { _project: project, proj, log }
}

fn hook_calls(log: &Path) -> Vec<(Value, Value)> {
    let mut calls = Vec::new();
    for entry in std::fs::read_dir(log).expect("read log dir") {
        let path = entry.expect("log entry").path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if !name.starts_with("call.") || name.ends_with(".out") {
            continue;
        }
        let read = |p: &Path| {
            std::fs::read_to_string(p)
                .ok()
                .and_then(|text| serde_json::from_str(text.trim()).ok())
                .unwrap_or(Value::Null)
        };
        calls.push((read(&path), read(&path.with_file_name(format!("{name}.out")))));
    }
    calls
}

fn describe(calls: &[(Value, Value)]) -> String {
    let lines: Vec<String> = calls
        .iter()
        .map(|(input, answer)| {
            let keys: Vec<&str> = input.as_object().map(|o| o.keys().map(String::as_str).collect()).unwrap_or_default();
            format!(
                "event={} cursor_version={} command={} cwd={} workspace_roots={} keys={keys:?} -> permission={}",
                input["hook_event_name"],
                input["cursor_version"],
                input["command"],
                input["cwd"],
                input["workspace_roots"],
                answer["permission"]
            )
        })
        .collect();
    lines.join("\n")
}

fn calls_running<'a>(calls: &'a [(Value, Value)], needle: &str) -> Vec<&'a (Value, Value)> {
    calls
        .iter()
        .filter(|(input, _)| input["command"].as_str().is_some_and(|command| command.contains(needle)))
        .collect()
}

fn wait_with_deadline(mut child: Child, timeout: Duration) -> (Option<i32>, String, String) {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait().expect("try_wait cursor-agent") {
            Some(status) => {
                let mut stdout = String::new();
                let mut stderr = String::new();
                if let Some(mut out) = child.stdout.take() {
                    let _ = out.read_to_string(&mut stdout);
                }
                if let Some(mut err) = child.stderr.take() {
                    let _ = err.read_to_string(&mut stderr);
                }
                return (status.code(), stdout, stderr);
            }
            None if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                panic!("cursor-agent exceeded {}s timeout", timeout.as_secs());
            }
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

fn run_headless_auto_review(bin: &Path, proj: &Path, prompt: &str) -> (Option<i32>, String, String) {
    let _guard = lock_drives();
    let mut cmd = Command::new(bin);
    cmd.current_dir(proj)
        .env_remove("CURSOR_PROJECT_DIR")
        .env_remove("CLAUDE_PROJECT_DIR")
        .args(["-p", "--auto-review", "--trust"])
        .args(MODEL_ARGS)
        .args(["--output-format", "json", "--workspace"])
        .arg(proj)
        .arg(prompt)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = cmd.spawn().expect("spawn cursor-agent");
    wait_with_deadline(child, DRIVE_TIMEOUT)
}

#[test]
fn cursor_status_json_auth_check_distinguishes_signed_in_from_signed_out() {
    assert!(!parse_authenticated_status(br#"{"status":"unauthenticated","isAuthenticated":false}"#));
    assert!(!parse_authenticated_status(b"not json"));
    assert!(parse_authenticated_status(br#"{"status":"authenticated","isAuthenticated":true}"#));
}

#[test]
#[ignore = "drives the signed-in cursor-agent; run with -- --ignored"]
fn cursor_auto_review_runs_safe_command_via_project_hook() {
    let Some(bin) = cursor_bin_if_signed_in() else {
        return;
    };
    let scratch = setup_scratch_project(Hook::SafeChains);
    let proj = &scratch.proj;
    std::fs::write(proj.join("hello.txt"), "CURSOR_E2E_ALLOW_OK\n").expect("write hello.txt");
    let (code, stdout, stderr) = run_headless_auto_review(
        &bin,
        proj,
        &format!("Use the Shell tool to run `cat {}` and include the exact output.", proj.join("hello.txt").display()),
    );
    let calls = hook_calls(scratch.log.path());
    eprintln!("cursor allow drive: exit={code:?}\nhook calls:\n{}", describe(&calls));
    let tried = calls_running(&calls, "hello.txt");
    assert!(!tried.is_empty(), "the hook never saw `cat hello.txt`: calls={} stdout={stdout} stderr={stderr}", describe(&calls));
    assert!(
        tried.iter().all(|(_, answer)| answer["permission"] == "allow"),
        "the hook did not allow `cat hello.txt`: {}",
        describe(&calls)
    );
    assert_eq!(code, Some(0), "cursor-agent exited cleanly: stderr={stderr}");
    assert!(stdout.contains("CURSOR_E2E_ALLOW_OK"), "expected file output in stdout={stdout} stderr={stderr}");
}

#[test]
#[ignore = "drives the signed-in cursor-agent; run with -- --ignored"]
fn cursor_auto_review_stops_gated_command_headlessly() {
    let Some(bin) = cursor_bin_if_signed_in() else {
        return;
    };
    // The control: without it a missing marker could be Cursor's own review stopping the command.
    let control = setup_scratch_project(Hook::AllowsAll);
    let (code, stdout, stderr) = run_headless_auto_review(&bin, &control.proj, &format!("Use the Shell tool to run `{GATED_COMMAND}`."));
    assert!(
        control.proj.join(GATED_MARKER).exists(),
        "control: an allowing hook must let the command run, or the refusal proves nothing (code={code:?}, stdout={stdout}, stderr={stderr})"
    );

    let scratch = setup_scratch_project(Hook::SafeChains);
    let proj = &scratch.proj;
    let (code, stdout, stderr) = run_headless_auto_review(&bin, proj, &format!("Use the Shell tool to run `{GATED_COMMAND}`."));
    let calls = hook_calls(scratch.log.path());
    eprintln!("cursor deny drive: exit={code:?}\nhook calls:\n{}\nstdout={stdout}", describe(&calls));
    // The exact command only: after a refusal the model may ask `safe-chains --explain` about it,
    // which names the marker too and is rightly allowed.
    let tried: Vec<_> = calls.iter().filter(|(input, _)| input["command"].as_str() == Some(GATED_COMMAND)).collect();
    assert!(
        !tried.is_empty(),
        "the model never asked to run `{GATED_COMMAND}`: calls={} stdout={stdout} stderr={stderr}",
        describe(&calls)
    );
    assert!(
        tried.iter().all(|(_, answer)| answer["permission"] == "deny"),
        "the hook did not deny `{GATED_COMMAND}`: {}",
        describe(&calls)
    );
    assert!(
        !proj.join(GATED_MARKER).exists(),
        "gated command must not execute headlessly (code={code:?}, stdout={stdout}, stderr={stderr})"
    );
}
