#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_safe-chains")
}

fn run_hook(home: &Path, args: &[&str], envs: &[(&str, &Path)], payload: &Value) -> String {
    let mut cmd = Command::new(bin());
    cmd.args(args)
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("CLAUDE_PROJECT_DIR")
        .env_remove("GEMINI_PROJECT_DIR")
        .env_remove("QWEN_PROJECT_DIR")
        .env_remove("FACTORY_PROJECT_DIR")
        .env_remove("COPILOT_PROJECT_DIR")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().expect("spawn safe-chains");
    child.stdin.take().expect("stdin").write_all(payload.to_string().as_bytes()).expect("write stdin");
    let out = child.wait_with_output().expect("wait");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn approved(stdout: &str) -> bool {
    stdout.contains("\"allow\"") || stdout.contains("\"auto_approve\"")
}

#[test]
fn empty_cwd_is_an_unknown_folder_and_refuses_relative_writes_and_folder_code() {
    let home = tempfile::tempdir().expect("tempdir");
    let app = home.path().join("projects/app");
    std::fs::create_dir_all(&app).expect("mkdir app");

    struct Case<'a> {
        name: &'a str,
        args: &'a [&'a str],
        envs: &'a [(&'a str, &'a Path)],
        payload: Value,
    }

    for command in ["npm test", "echo x > src/a", "cat .env"] {
        let cases = [
            Case {
                name: "cursor",
                args: &["hook", "cursor"],
                envs: &[],
                payload: json!({"hook_event_name": "beforeShellExecution", "command": command, "cwd": "", "workspace_roots": [&app]}),
            },
            Case {
                name: "claude",
                args: &["hook", "claude"],
                envs: &[("CLAUDE_PROJECT_DIR", app.as_path())],
                payload: json!({"tool_name": "Bash", "tool_input": {"command": command}, "cwd": ""}),
            },
            Case {
                name: "agy",
                args: &["hook", "agy"],
                envs: &[],
                payload: json!({"cwd": "", "workspacePaths": [&app], "toolCall": {"name": "run_command", "args": {"CommandLine": command}}}),
            },
            Case {
                name: "gemini",
                args: &["hook", "gemini"],
                envs: &[("GEMINI_PROJECT_DIR", app.as_path())],
                payload: json!({"hook_event_name": "BeforeTool", "tool_name": "run_shell_command", "tool_input": {"command": command}, "cwd": ""}),
            },
            Case {
                name: "qwen",
                args: &["hook", "qwen"],
                envs: &[("QWEN_PROJECT_DIR", app.as_path())],
                payload: json!({"hook_event_name": "PreToolUse", "tool_name": "run_shell_command", "tool_input": {"command": command}, "cwd": ""}),
            },
            Case {
                name: "droid",
                args: &["hook", "droid"],
                envs: &[("FACTORY_PROJECT_DIR", app.as_path())],
                payload: json!({"hook_event_name": "PreToolUse", "tool_name": "Execute", "tool_input": {"command": command}, "cwd": ""}),
            },
            Case {
                name: "copilot",
                args: &["hook", "copilot"],
                envs: &[("COPILOT_PROJECT_DIR", app.as_path())],
                payload: json!({"toolName": "bash", "toolArgs": {"command": command}, "cwd": ""}),
            },
        ];

        for case in cases {
            let stdout = run_hook(home.path(), case.args, case.envs, &case.payload);
            assert!(!approved(&stdout), "{} approved `{command}` with empty cwd: {stdout}", case.name);
        }
    }
}
