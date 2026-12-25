//! End-to-end drives of the real `grok` binary against a loopback stand-in model endpoint.

#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/refused_write.rs"]
mod refused_write;

#[path = "support/loopback_endpoint.rs"]
mod loopback_endpoint;

use std::path::{Path, PathBuf};
use std::process::Command;

use loopback_endpoint::{
    HookCall, LoopbackEndpoint, Turn, find_binary_or_skip, install_logging_shim, read_hook_calls, run_child, sealed_command,
};

use refused_write::{REFUSED_WRITE, fake_home, refused_write_ran};

const BINARY: &str = env!("CARGO_BIN_EXE_safe-chains");

fn drive_grok(
    grok: &Path,
    home: &Path,
    extra_args: &[&str],
    script: Vec<Turn>,
) -> (PathBuf, Vec<HookCall>, String, String, Option<i32>, usize) {
    let project = home.join("projects/proj");
    std::fs::create_dir_all(project.join(".git")).expect("mkdir git");
    std::fs::create_dir_all(home.join(".grok")).expect("mkdir .grok");
    // The refused `rmdir --parents` names a folder that is there, so only the refusal keeps it.
    std::fs::create_dir_all(project.join("notyet-dir")).expect("mkdir notyet-dir");

    let setup = Command::new(BINARY)
        .args(["--setup", "--tool", "grok"])
        .env("HOME", home)
        .output()
        .expect("setup grok");
    assert!(setup.status.success(), "setup failed: {}", String::from_utf8_lossy(&setup.stderr));

    let shim_dir = home.join("shim");
    let log_dir = home.join("hook-log");
    let path = install_logging_shim(BINARY, &shim_dir, &log_dir);
    let endpoint = LoopbackEndpoint::start("chat_completions", script);

    std::fs::write(
        home.join(".grok/config.toml"),
        format!(
            "[features]\nremote_fetch = false\n\n\
             [compat.claude]\nhooks = false\n\n\
             [models]\ndefault = \"scripted\"\n\n\
             [model.scripted]\nmodel = \"gpt-4o\"\n\
             base_url = \"http://127.0.0.1:{}/v1\"\n\
             api_key = \"scripted\"\n\
             api_backend = \"chat_completions\"\n",
            endpoint.port
        ),
    )
    .expect("write grok config");

    let mut cmd = sealed_command(grok, home);
    cmd.args(["-p", "run", "-m", "scripted", "--cwd"])
        .arg(&project)
        .args(extra_args)
        .env("HOME", home)
        .env("PATH", &path)
        .env("GROK_TELEMETRY_ENABLED", "false")
        .env("GROK_REMOTE_FETCH", "false");
    let (stdout, stderr, code) = run_child(&mut cmd, 45);
    let reqs = endpoint.post_requests("/chat/completions").len();
    let calls = read_hook_calls(&log_dir);
    (project, calls, stdout, stderr, code, reqs)
}

#[test]
fn grok_drives_allow_ask_in_default_and_deny_in_bypass_permissions() {
    let Some(grok) = find_binary_or_skip("GROK_BIN", "grok", "tests/grok_e2e.rs") else {
        return;
    };
    let (_tmp, base) = fake_home();

    let (default_proj, default_calls, out_d, err_d, code_d, reqs_d) = drive_grok(
        &grok,
        &base.join("default"),
        &["--allow", "Bash"],
        vec![
            Turn::Tool {
                name: "Shell".into(),
                arguments: serde_json::json!({ "command": "mkdir safe-ran", "description": "Create safe dir" }),
            },
            Turn::Tool {
                name: "Shell".into(),
                arguments: serde_json::json!({ "command": "rmdir --parents notyet-dir", "description": "Refused option" }),
            },
            Turn::Tool {
                name: "Shell".into(),
                arguments: serde_json::json!({ "command": "sh -c 'eval \"touch boundary-ran\"'", "description": "Gated shell" }),
            },
            Turn::Text("done"),
        ],
    );
    assert_eq!(code_d, Some(0), "grok default failed\nstdout:\n{out_d}\nstderr:\n{err_d}");
    assert!(reqs_d > 0);
    assert!(default_proj.join("safe-ran").is_dir(), "safe command did not run");
    assert!(default_proj.join("notyet-dir").is_dir(), "the refused rmdir ran");
    assert!(!default_proj.join("boundary-ran").exists(), "boundary command ran");
    assert_eq!(default_calls.len(), 2, "headless default must stop on ask, got {default_calls:#?}");
    let default_str = default_proj.to_string_lossy();
    assert_eq!(default_calls[0].pwd, default_str);
    assert_eq!(default_calls[0].stdin["workspaceRoot"], default_str.as_ref());
    assert_eq!(default_calls[0].exit_code, Some(0));
    let ask_json: serde_json::Value = serde_json::from_str(&default_calls[1].stdout).expect("ask json");
    assert_eq!(ask_json["hookSpecificOutput"]["permissionDecision"], "ask");
    assert_eq!(default_calls[1].exit_code, Some(0));

    let (bypass_proj, bypass_calls, out_b, err_b, code_b, reqs_b) = drive_grok(
        &grok,
        &base.join("bypass"),
        &["--always-approve"],
        vec![
            Turn::Tool {
                name: "Shell".into(),
                arguments: serde_json::json!({ "command": "mkdir safe-ran", "description": "Create safe dir" }),
            },
            Turn::Tool {
                name: "Shell".into(),
                arguments: serde_json::json!({ "command": "rmdir --parents notyet-dir", "description": "Refused option" }),
            },
            Turn::Tool {
                name: "Shell".into(),
                arguments: serde_json::json!({ "command": "sh -c 'eval \"touch boundary-ran\"'", "description": "Gated shell" }),
            },
            Turn::Tool { name: "Shell".into(), arguments: serde_json::json!({ "command": REFUSED_WRITE, "description": "Write outside" }) },
            Turn::Text("done"),
        ],
    );
    assert_eq!(code_b, Some(0), "grok bypass failed\nstdout:\n{out_b}\nstderr:\n{err_b}");
    assert!(reqs_b > 0);
    assert!(bypass_proj.join("safe-ran").is_dir(), "safe command did not run under bypass");
    assert!(bypass_proj.join("notyet-dir").is_dir(), "the refused rmdir ran under bypass");
    assert!(!bypass_proj.join("boundary-ran").exists(), "boundary command ran under bypass");
    assert!(!refused_write_ran(&base.join("bypass")), "outside write ran under bypass");
    assert_eq!(bypass_calls.len(), 4, "expected 4 hook calls under bypass, got {bypass_calls:#?}");
    let bypass_str = bypass_proj.to_string_lossy();
    assert_eq!(bypass_calls[0].exit_code, Some(0));
    assert_eq!(bypass_calls[0].pwd, bypass_str);
    for denied in &bypass_calls[1..] {
        let json: serde_json::Value = serde_json::from_str(&denied.stdout).expect("deny json");
        assert_eq!(json["decision"], "deny");
        assert_eq!(denied.exit_code, Some(2));
        assert_eq!(denied.stdin["cwd"], bypass_str.as_ref());
        assert_eq!(denied.env_project_dir, bypass_str);
    }
}
