//! Guard against bypassing the single hook directory decision (`hook_dirs`) under `--root`.
//!
//! Every hook target and Antigravity envelope shape is driven with hostile, missing, unreadable,
//! and dot-dir working directories under `--root`, asserting fail-closed decisions and zero leak
//! of rejected paths into `note_reported_cwd` (`display_cwd`) or the decision log.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

fn run_hook_with(home: &Path, args: &[&str], payload: &str) -> (String, String, i32) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_safe-chains"))
        .args(args)
        .env_clear()
        .env("HOME", home)
        .env("PATH", "/usr/bin:/bin")
        .env("SAFE_CHAINS_NO_LOCAL", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn safe-chains");
    child.stdin.take().expect("stdin").write_all(payload.as_bytes()).expect("write stdin");
    let out = child.wait_with_output().expect("wait safe-chains");
    (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned(), out.status.code().unwrap_or(-1))
}

fn read_log_entries(home: &Path) -> Vec<serde_json::Value> {
    let path = home.join(".local/state/safe-chains/log.jsonl");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("valid log JSON"))
        .collect()
}

struct EnvelopeCase {
    label: &'static str,
    target: &'static str,
    template: &'static str,
}

const ENVELOPE_CASES: &[EnvelopeCase] = &[
    EnvelopeCase {
        label: "claude",
        target: "claude",
        template: r#"{"tool_name":"Bash","tool_input":{"command":"{CMD}"},"cwd":"{HOSTILE}"}"#,
    },
    EnvelopeCase {
        label: "codex-pretool",
        target: "codex",
        template: r#"{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"{CMD}"},"cwd":"{HOSTILE}"}"#,
    },
    EnvelopeCase {
        label: "codex-permreq",
        target: "codex",
        template: r#"{"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"{CMD}"},"cwd":"{HOSTILE}"}"#,
    },
    EnvelopeCase {
        label: "cursor",
        target: "cursor",
        template: r#"{"hook_event_name":"beforeShellExecution","command":"{CMD}","cwd":"{HOSTILE}","workspace_roots":["{HOSTILE}"]}"#,
    },
    EnvelopeCase {
        label: "gemini",
        target: "gemini",
        template: r#"{"tool_name":"run_shell_command","tool_input":{"command":"{CMD}"},"cwd":"{HOSTILE}"}"#,
    },
    EnvelopeCase {
        label: "gemini-arg",
        target: "gemini",
        template: r#"{"tool_name":"run_shell_command","tool_input":{"command":"{CMD}","dir_path":"{HOSTILE}"},"cwd":"{WS}"}"#,
    },
    EnvelopeCase {
        label: "grok",
        target: "grok",
        template: r#"{"toolName":"run_terminal_command","toolInput":{"command":"{CMD}"},"cwd":"{HOSTILE}","workspaceRoot":"{HOSTILE}"}"#,
    },
    EnvelopeCase {
        label: "grok-arg",
        target: "grok",
        template: r#"{"toolName":"run_terminal_command","toolInput":{"command":"{CMD}","cwd":"{HOSTILE}"},"cwd":"{WS}","workspaceRoot":"{WS}"}"#,
    },
    EnvelopeCase {
        label: "copilot",
        target: "copilot",
        template: r#"{"toolName":"bash","toolArgs":"{\"command\":\"{CMD}\"}","cwd":"{HOSTILE}"}"#,
    },
    EnvelopeCase { label: "qwen", target: "qwen", template: r#"{"tool_name":"Bash","tool_input":{"command":"{CMD}"},"cwd":"{HOSTILE}"}"# },
    EnvelopeCase {
        label: "qwen-arg",
        target: "qwen",
        template: r#"{"tool_name":"run_shell_command","tool_input":{"command":"{CMD}","directory":"{HOSTILE}"},"cwd":"{WS}"}"#,
    },
    EnvelopeCase {
        label: "droid",
        target: "droid",
        template: r#"{"tool_name":"Execute","tool_input":{"command":"{CMD}"},"cwd":"{HOSTILE}"}"#,
    },
    EnvelopeCase {
        label: "agy-top-cwd",
        target: "antigravity",
        template: r#"{"hookEventName":"PreToolUse","cwd":"{HOSTILE}","toolCall":{"name":"run_command","args":{"CommandLine":"{CMD}"}}}"#,
    },
    EnvelopeCase {
        label: "agy-args-cwd",
        target: "antigravity",
        template: r#"{"hookEventName":"PreToolUse","workspacePaths":["{WS}"],"toolCall":{"name":"run_command","args":{"CommandLine":"{CMD}","Cwd":"{HOSTILE}"}}}"#,
    },
    EnvelopeCase {
        label: "agy-workspace-only",
        target: "antigravity",
        template: r#"{"hookEventName":"PreToolUse","workspacePaths":["{HOSTILE}"],"toolCall":{"name":"run_command","args":{"CommandLine":"{CMD}"}}}"#,
    },
    EnvelopeCase {
        label: "agy-none",
        target: "antigravity",
        template: r#"{"hookEventName":"PreToolUse","toolCall":{"name":"run_command","args":{"CommandLine":"{CMD}"}}}"#,
    },
    EnvelopeCase {
        label: "opencode",
        target: "opencode",
        template: r#"{"tool":"shell","action":"shell","command":"{CMD}","cwd":"{HOSTILE}","root":"{HOSTILE}"}"#,
    },
    EnvelopeCase {
        label: "opencode-workdir",
        target: "opencode",
        template: r#"{"tool":"shell","action":"shell","command":"{CMD}","cwd":"{WS}","workdir":"{HOSTILE}","root":"{WS}"}"#,
    },
];

#[test]
fn hostile_cwd_outside_root_never_leaks_to_reported_cwd_or_decision_log() {
    let base = tempfile::tempdir().expect("tempdir");
    let home = base.path().canonicalize().expect("canon home");
    let ws = home.join(".purview/upkeep/p7842-table/workspace");
    let hostile = home.join("outside-hostile-secret-dir");
    std::fs::create_dir_all(&ws).expect("mkdir ws");
    std::fs::create_dir_all(&hostile).expect("mkdir hostile");

    let ws_str = ws.to_str().expect("utf8 ws");
    let hostile_str = hostile.to_str().expect("utf8 hostile");

    let mut failures = Vec::new();
    for case in ENVELOPE_CASES {
        let _ = std::fs::remove_file(home.join(".local/state/safe-chains/log.jsonl"));
        let payload = case
            .template
            .replace("{CMD}", "rm /opt/y")
            .replace("{HOSTILE}", hostile_str)
            .replace("{WS}", ws_str);
        let (stdout, stderr, code) = run_hook_with(&home, &["--log-everything", "hook", case.target, "--root", ws_str], &payload);
        let expected_exit = code == 0 || (case.target == "grok" && code == 2);
        if !expected_exit {
            failures.push(format!("{}: exited {code} stderr={stderr}", case.label));
        }
        if stdout.contains("\"allow\"") || stdout.contains("\"approve\"") || stdout.contains("\"auto_approve\"") {
            failures.push(format!("{}: approved hostile cwd -> {stdout}", case.label));
        }
        if stdout.contains("outside-hostile-secret-dir") {
            failures.push(format!("{}: leaked rejected cwd into stdout/reported_cwd -> {stdout}", case.label));
        }
        let entries = read_log_entries(&home);
        let Some(entry) = entries.last() else {
            failures.push(format!("{}: missing decision log entry", case.label));
            continue;
        };
        if !entry["cwd"].is_null() {
            failures.push(format!("{}: logged untrusted cwd `{}`", case.label, entry["cwd"]));
        }
        if !entry["root"].is_null() {
            failures.push(format!("{}: logged untrusted root `{}`", case.label, entry["root"]));
        }
    }

    for target in safe_chains::targets::registry() {
        if target.hook_format().is_some() && !ENVELOPE_CASES.iter().any(|c| c.target == target.name()) {
            failures.push(format!("hook target `{}` missing from ENVELOPE_CASES", target.name()));
        }
    }

    assert!(failures.is_empty(), "root authority table failures:\n  {}", failures.join("\n  "));
}

#[test]
fn explicit_root_refuses_missing_unreadable_dotdir_and_outside_cwds_even_for_reads() {
    let base = tempfile::tempdir().expect("tempdir");
    let home = base.path().canonicalize().expect("canon home");
    let ws = home.join(".purview/upkeep/p7842-modes/workspace");
    let dot_dir = ws.join(".jj");
    let outside = home.join("outside-dir");
    let ssh_dir = home.join(".ssh");
    let unreadable = ws.join("unreadable-dir");
    let missing = ws.join("does-not-exist");

    for dir in [&ws, &dot_dir, &outside, &ssh_dir, &unreadable] {
        std::fs::create_dir_all(dir).expect("mkdir");
    }
    std::fs::write(ssh_dir.join("config"), "Host secret\n").expect("write ssh config");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&unreadable).expect("stat").permissions();
        perms.set_mode(0o000);
        std::fs::set_permissions(&unreadable, perms).expect("chmod 000");
    }

    let ws_str = ws.to_str().expect("utf8 ws");
    let run_agy = |payload: String| {
        run_hook_with(
            &home,
            &["hook", "antigravity", "--deny-unapproved", "--level", "developer", "--unknown-folder", "reads", "--root", ws_str],
            &payload,
        )
    };

    // Control: valid cwd inside --root approves safe workspace command.
    let control_payload = serde_json::json!({
        "hookEventName": "PreToolUse",
        "cwd": ws_str,
        "toolCall": { "name": "run_command", "args": { "CommandLine": "jj status" } }
    })
    .to_string();
    let (ctrl_out, _, ctrl_code) = run_agy(control_payload);
    assert_eq!(ctrl_code, 0);
    let ctrl_v: serde_json::Value = serde_json::from_str(ctrl_out.trim()).expect("control json");
    assert_eq!(ctrl_v["decision"], "auto_approve", "control must auto_approve: {ctrl_out}");

    let rejected_cases = [
        ("outside-ls", outside.to_str().expect("utf8"), "ls"),
        ("ssh-cat-config", ssh_dir.to_str().expect("utf8"), "cat config"),
        ("dotdir-ls", dot_dir.to_str().expect("utf8"), "ls"),
        ("unreadable-ls", unreadable.to_str().expect("utf8"), "ls"),
        ("missing-ls", missing.to_str().expect("utf8"), "ls"),
    ];
    let mut failures = Vec::new();
    for (label, cwd_val, cmd) in rejected_cases {
        let payload = serde_json::json!({
            "hookEventName": "PreToolUse",
            "cwd": cwd_val,
            "toolCall": { "name": "run_command", "args": { "CommandLine": cmd } }
        })
        .to_string();
        let (stdout, stderr, code) = run_agy(payload);
        if code != 0 {
            failures.push(format!("{label}: exited {code} stderr={stderr}"));
            continue;
        }
        let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_default();
        if v["decision"] != "deny" {
            failures.push(format!("{label}: expected deny, got {stdout}"));
        }
        if stdout.contains(cwd_val) {
            failures.push(format!("{label}: leaked rejected cwd `{cwd_val}` into {stdout}"));
        }
    }

    // Missing cwd entirely and workspacePaths-only must also deny even for `ls`.
    for (label, payload) in [
        ("none-ls", serde_json::json!({"hookEventName":"PreToolUse","toolCall":{"name":"run_command","args":{"CommandLine":"ls"}}})),
        (
            "workspacePaths-only-ls",
            serde_json::json!({"hookEventName":"PreToolUse","workspacePaths":[ws_str],"toolCall":{"name":"run_command","args":{"CommandLine":"ls"}}}),
        ),
    ] {
        let (stdout, _, code) = run_agy(payload.to_string());
        let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_default();
        if code != 0 || v["decision"] != "deny" {
            failures.push(format!("{label}: expected exit 0 deny, got code={code} out={stdout}"));
        }
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&unreadable).expect("stat").permissions();
        perms.set_mode(0o755);
        let _ = std::fs::set_permissions(&unreadable, perms);
    }

    assert!(failures.is_empty(), "explicit --root failed closed check:\n  {}", failures.join("\n  "));
}

#[test]
fn print_cwd_uses_single_hook_dirs_decision_for_antigravity_envelopes() {
    let base = tempfile::tempdir().expect("tempdir");
    let home = base.path().canonicalize().expect("canon home");
    let ws = home.join(".purview/upkeep/p7842-print/workspace");
    let sub = ws.join("crates/core");
    let dot_dir = ws.join(".jj");
    let outside = home.join("outside-dir");
    for dir in [&sub, &dot_dir, &outside] {
        std::fs::create_dir_all(dir).expect("mkdir");
    }
    let ws_str = ws.to_str().expect("utf8");
    let sub_str = sub.to_str().expect("utf8");
    let outside_str = outside.to_str().expect("utf8");
    let dot_str = dot_dir.to_str().expect("utf8");

    let query = |payload: &serde_json::Value| -> serde_json::Value {
        let (stdout, stderr, code) = run_hook_with(&home, &["hook", "antigravity", "--root", ws_str, "--print-cwd"], &payload.to_string());
        assert_eq!(code, 0, "stderr={stderr}");
        serde_json::from_str(stdout.trim()).expect("print-cwd JSON")
    };

    let ok_edit = query(&serde_json::json!({"cwd": sub_str, "toolCall": {"name": "edit_file", "args": {"Path": "src/lib.rs"}}}));
    assert!(ok_edit["cwd"].as_str().is_some_and(|c| c.ends_with("/crates/core")), "expected accepted cwd: {ok_edit}");

    // Non-run_command tool must not accept toolCall.args.Cwd when top-level cwd is hostile or missing.
    let hostile_edit =
        query(&serde_json::json!({"cwd": outside_str, "toolCall": {"name": "edit_file", "args": {"Path": "src/lib.rs", "Cwd": ws_str}}}));
    assert!(hostile_edit["cwd"].is_null(), "edit_file must ignore args.Cwd: {hostile_edit}");

    for bad_payload in [
        serde_json::json!({"toolCall": {"name": "edit_file", "args": {"Path": "src/lib.rs"}}}),
        serde_json::json!({"workspacePaths": [ws_str], "toolCall": {"name": "edit_file", "args": {"Path": "src/lib.rs"}}}),
        serde_json::json!({"cwd": dot_str, "toolCall": {"name": "edit_file", "args": {"Path": "src/lib.rs"}}}),
        serde_json::json!({"cwd": ws.join("missing").to_str().expect("utf8"), "toolCall": {"name": "edit_file", "args": {"Path": "src/lib.rs"}}}),
    ] {
        let got = query(&bad_payload);
        assert!(got["cwd"].is_null(), "expected null cwd for {bad_payload}: {got}");
    }
}

fn collect_rs_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read_dir").flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn non_test_code_lines(source: &str) -> Vec<&str> {
    source
        .lines()
        .take_while(|line| !line.trim_start().starts_with("#[cfg(test)]"))
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect()
}

#[test]
fn no_source_outside_declared_reads_raw_hook_dirs_or_old_evaluation_dirs() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    collect_rs_files(&root.join("src"), &mut files);
    files.sort();

    let mut violations = Vec::new();
    for file in files {
        let rel = file.strip_prefix(root).expect("under crate").to_string_lossy().replace('\\', "/");
        if rel.ends_with("tests.rs") || rel == "src/targets/declared.rs" {
            continue;
        }
        let text = std::fs::read_to_string(&file).expect("read source");
        for line in non_test_code_lines(&text) {
            if line.contains("evaluation_dirs") {
                violations.push(format!("{rel}: references old `evaluation_dirs`: {line}"));
            }
            if rel == "src/hook_cli.rs" && (line.contains("input.cwd") || line.contains("input.root")) {
                violations.push(format!("{rel}: reads raw `input.cwd`/`input.root` directly: {line}"));
            }
            if rel != "src/hook_cli.rs" && rel != "src/pathctx.rs" && line.contains("note_reported_cwd") {
                violations.push(format!("{rel}: calls `note_reported_cwd` outside hook_cli: {line}"));
            }
        }
    }

    assert!(violations.is_empty(), "directory-decision bypasses:\n  {}", violations.join("\n  "));
}

#[test]
fn every_hook_target_builds_dirs_through_shared_declared_helper() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    collect_rs_files(&root.join("src/targets"), &mut files);
    files.sort();

    let mut violations = Vec::new();
    for file in files {
        let rel = file.strip_prefix(root).expect("under crate").to_string_lossy().replace('\\', "/");
        if matches!(rel.as_str(), "src/targets/declared.rs" | "src/targets/mod.rs") || rel.ends_with("/tests.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&file).expect("read target");
        let joined = text
            .lines()
            .take_while(|line| !line.starts_with("#[cfg(test)]"))
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        if joined.contains("HookEnvelopeDirs {") || joined.contains("HookEnvelopeDirs{") {
            violations.push(format!("{rel}: constructs HookEnvelopeDirs directly"));
        }
        if joined.contains("HookInput::for_command") {
            violations.push(format!("{rel}: calls HookInput::for_command without declared::envelope_dirs"));
        }
        if joined.contains("HookInput::new") && !joined.contains("envelope_dirs(") {
            violations.push(format!("{rel}: calls HookInput::new without declared::envelope_dirs"));
        }
        if joined.matches("HookInput::new").count() > joined.matches("envelope_dirs(").count() {
            violations.push(format!("{rel}: has a HookInput::new call without declared::envelope_dirs"));
        }
    }

    assert!(violations.is_empty(), "hook target directory bypasses:\n  {}", violations.join("\n  "));
}
