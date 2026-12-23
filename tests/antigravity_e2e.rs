//! End-to-end drives of the real `agy` binary against a loopback stand-in model endpoint.

#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/loopback_endpoint.rs"]
mod loopback_endpoint;

use std::path::{Path, PathBuf};
use std::process::Command;

use loopback_endpoint::{
    HookCall, LoopbackEndpoint, Turn, find_binary_or_skip, install_logging_shim, read_hook_calls, run_child, sealed_command,
};

const BINARY: &str = env!("CARGO_BIN_EXE_safe-chains");

fn drive_agy(agy: &Path, home: &Path, script: Vec<Turn>) -> (PathBuf, Vec<HookCall>, String, String, Option<i32>, usize) {
    let project = home.join("projects/proj");
    let config_dir = home.join(".gemini/config");
    let cli_dir = home.join(".gemini/antigravity-cli");
    for dir in [&project.join(".git"), &config_dir, &cli_dir] {
        std::fs::create_dir_all(dir).expect("mkdir");
    }

    let setup = Command::new(BINARY)
        .args(["--setup", "--tool", "antigravity"])
        .env("HOME", home)
        .output()
        .expect("setup agy");
    assert!(setup.status.success(), "setup failed: {}", String::from_utf8_lossy(&setup.stderr));
    std::fs::write(cli_dir.join("settings.json"), r#"{"modelProvider":"gemini"}"#).expect("write agy settings");

    let shim_dir = home.join("shim");
    let log_dir = home.join("hook-log");
    let path = install_logging_shim(BINARY, &shim_dir, &log_dir);
    let endpoint = LoopbackEndpoint::start("gemini_stream", script);

    let (stdout, stderr, code) = run_child(
        sealed_command(agy, home)
            .args(["--no-server", "-p", "run"])
            .current_dir(&project)
            .env("HOME", home)
            .env("PATH", &path)
            .env("GEMINI_API_KEY", "scripted")
            .env("GOOGLE_GEMINI_BASE_URL", format!("http://127.0.0.1:{}", endpoint.port)),
        45,
    );
    let reqs = endpoint.post_requests("generateContent").len();
    let calls = read_hook_calls(&log_dir);
    (project, calls, stdout, stderr, code, reqs)
}

#[test]
fn antigravity_drives_auto_approve_and_force_ask_without_account() {
    let Some(agy) = find_binary_or_skip("AGY_BIN", "agy", "tests/antigravity_e2e.rs") else {
        return;
    };
    let tmp = tempfile::Builder::new().prefix("sc-agy-e2e-").tempdir().expect("tempdir");
    let base = tmp.path().canonicalize().expect("canon tmp");

    let home1 = base.join("run1");
    let (project, calls, out, err, code, reqs) = drive_agy(
        &agy,
        &home1,
        vec![
            Turn::Tool {
                name: "run_command".into(),
                arguments: serde_json::json!({ "CommandLine": "mkdir safe-ran", "WaitMsBeforeAsync": 5000, "toolSummary": "Safe mkdir" }),
            },
            Turn::Tool {
                name: "run_command".into(),
                arguments: serde_json::json!({ "CommandLine": "sh -c 'eval \"touch gated-ran\"'", "WaitMsBeforeAsync": 5000, "toolSummary": "Gated shell" }),
            },
            Turn::Text("done"),
        ],
    );
    assert_eq!(code, Some(0), "agy run1 failed\nstdout:\n{out}\nstderr:\n{err}");
    assert!(reqs > 0);
    assert!(project.join("safe-ran").is_dir(), "safe command did not auto-approve and run");
    assert!(!project.join("gated-ran").exists(), "gated command ran under headless -p");
    assert_eq!(calls.len(), 2, "expected 2 hook calls, got {calls:#?}");
    assert_eq!(calls[0].pwd, home1.join(".gemini/config").to_string_lossy());
    assert!(calls[0].env_project_dir.is_empty());
    assert_eq!(calls[0].exit_code, Some(0));
    assert_eq!(calls[0].stdin["workspacePaths"], serde_json::json!([project.to_string_lossy()]));
    assert_eq!(calls[0].stdin["cwd"], project.to_string_lossy().as_ref());
    let auto_json: serde_json::Value = serde_json::from_str(&calls[0].stdout).expect("auto_approve json");
    assert_eq!(auto_json["decision"], "auto_approve");
    let ask_json: serde_json::Value = serde_json::from_str(&calls[1].stdout).expect("force_ask json");
    assert_eq!(ask_json["decision"], "force_ask");

    let home2 = base.join("run2");
    let (_project2, calls2, out2, err2, code2, reqs2) = drive_agy(
        &agy,
        &home2,
        vec![
            Turn::Tool {
                name: "run_command".into(),
                arguments: serde_json::json!({ "CommandLine": "mkdir ../outside-ran", "WaitMsBeforeAsync": 5000, "toolSummary": "Outside write" }),
            },
            Turn::Text("done"),
        ],
    );
    assert_eq!(code2, Some(0), "agy run2 failed\nstdout:\n{out2}\nstderr:\n{err2}");
    assert!(reqs2 > 0);
    assert!(!home2.join("projects/outside-ran").exists(), "outside write ran under headless -p");
    assert_eq!(calls2.len(), 1);
    let outside_json: serde_json::Value = serde_json::from_str(&calls2[0].stdout).expect("outside force_ask json");
    assert_eq!(outside_json["decision"], "force_ask");
}
