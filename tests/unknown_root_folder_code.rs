//! Table test over every entry point for folder-code tools (`prove`, `golangci-lint`, `pytest`,
//! `make`, `npm test`) across `known root and inside`, `known root and outside`, and `unknown root`.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::Value;

use proptest::prelude::*;
use safe_chains::pathctx::{PathCtx, Root};
use safe_chains::targets::UNKNOWN_WORKDIR;
use safe_chains::verdict::Verdict;

const COMMANDS: &[&str] = &["prove", "golangci-lint run", "pytest", "make -n", "npm test"];

#[derive(Clone, Copy)]
enum Case {
    KnownRootInside,
    KnownRootOutside,
    UnknownRoot,
}

impl Case {
    const ALL: [Self; 3] = [Self::KnownRootInside, Self::KnownRootOutside, Self::UnknownRoot];

    fn want_allow(self) -> bool {
        matches!(self, Self::KnownRootInside)
    }

    fn label(self) -> &'static str {
        match self {
            Self::KnownRootInside => "known-root-inside",
            Self::KnownRootOutside => "known-root-outside",
            Self::UnknownRoot => "unknown-root",
        }
    }
}

fn canonical_tempdir() -> tempfile::TempDir {
    let base = std::fs::canonicalize(std::env::var_os("TMPDIR").unwrap_or_else(|| "/tmp".into())).expect("temp dir");
    tempfile::Builder::new().tempdir_in(base).expect("tempdir")
}

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_safe-chains")
}

struct EnvSetup {
    _home_dir: tempfile::TempDir,
    _outside_dir: tempfile::TempDir,
    _scratchpad_dir: tempfile::TempDir,
    home: String,
    inside: String,
    outside: String,
    scratchpad: String,
    session_id: String,
}

impl EnvSetup {
    fn new() -> Self {
        let home_dir = canonical_tempdir();
        let outside_dir = canonical_tempdir();
        let scratchpad_dir = canonical_tempdir();
        let inside_path = home_dir.path().join("projects/app");
        fs::create_dir_all(&inside_path).expect("create inside dir");
        // These rows are about what the `developer` level approves where the folder is unknown.
        fs::create_dir_all(home_dir.path().join(".config")).expect("mkdir .config");
        fs::write(home_dir.path().join(".config/safe-chains.toml"), "[unknown_folder]\nwrites = \"developer\"\n").expect("write config");
        let session_id = "sess-12345678".to_string();
        let scratch_under_tmp = scratchpad_dir.path().join(&session_id).join("work");
        fs::create_dir_all(&scratch_under_tmp).expect("create scratchpad dir");
        Self {
            home: home_dir.path().to_str().expect("home path utf8").to_string(),
            inside: inside_path.to_str().expect("inside path utf8").to_string(),
            outside: outside_dir.path().to_str().expect("outside path utf8").to_string(),
            scratchpad: scratch_under_tmp.to_str().expect("scratchpad path utf8").to_string(),
            session_id,
            _home_dir: home_dir,
            _outside_dir: outside_dir,
            _scratchpad_dir: scratchpad_dir,
        }
    }
}

fn run_cli(home: &str, current_dir: Option<&str>, args: &[&str]) -> bool {
    let mut cmd = Command::new(binary());
    cmd.args(args)
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("CLAUDE_PROJECT_DIR")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(dir) = current_dir {
        cmd.current_dir(dir);
    }
    cmd.status().expect("run cli").code() == Some(0)
}

fn run_hook_with_env(args: &[&str], payload: &str, dir: Option<&Path>, home: &Path, envs: &[(&str, Option<&str>)]) -> (String, i32) {
    let mut cmd = Command::new(binary());
    if let Some(dir) = dir {
        cmd.current_dir(dir);
    }
    cmd.args(args)
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("CLAUDE_PROJECT_DIR")
        .env_remove("GEMINI_PROJECT_DIR")
        .env_remove("QWEN_PROJECT_DIR")
        .env_remove("FACTORY_PROJECT_DIR")
        .env_remove("GROK_WORKSPACE_ROOT")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in envs {
        match v {
            Some(val) => cmd.env(k, val),
            None => cmd.env_remove(k),
        };
    }
    let mut child = cmd.spawn().expect("spawn hook");
    let _ = child.stdin.as_mut().expect("piped stdin").write_all(payload.as_bytes());
    let out = child.wait_with_output().expect("wait hook");
    (String::from_utf8_lossy(&out.stdout).into_owned(), out.status.code().unwrap_or(-1))
}

fn json_pointer_str(stdout: &str, ptr: &str) -> Option<String> {
    serde_json::from_str::<Value>(stdout.trim())
        .ok()
        .and_then(|v| v.pointer(ptr).and_then(Value::as_str).map(str::to_string))
}

fn target_approved(target_mode: &str, env: &EnvSetup, case: Case, command: &str) -> bool {
    let cwd = match case {
        Case::KnownRootInside => &env.inside,
        Case::KnownRootOutside | Case::UnknownRoot => &env.outside,
    };
    let root = match case {
        Case::KnownRootInside | Case::KnownRootOutside => Some(env.inside.as_str()),
        Case::UnknownRoot => None,
    };
    let home = Path::new(&env.home);
    match target_mode {
        "bare-stdin" | "claude" => {
            let payload = format!(r#"{{"tool_name":"Bash","tool_input":{{"command":"{command}"}},"cwd":"{cwd}"}}"#);
            let args: &[&str] = if target_mode == "bare-stdin" { &[] } else { &["hook", "claude"] };
            let (out, code) = run_hook_with_env(args, &payload, None, home, &[("CLAUDE_PROJECT_DIR", root)]);
            assert_eq!(code, 0, "{target_mode} exited {code}");
            json_pointer_str(&out, "/hookSpecificOutput/permissionDecision").as_deref() == Some("allow")
        }
        "codex-pretooluse" => {
            let payload =
                format!(r#"{{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{{"command":"{command}"}},"cwd":"{cwd}"}}"#);
            let dir = root.map_or_else(|| Path::new("/"), Path::new);
            let (out, code) = run_hook_with_env(&["hook", "codex"], &payload, Some(dir), home, &[]);
            assert_eq!(code, 0, "codex-pretooluse exited {code}");
            if out.trim().is_empty() {
                true
            } else {
                assert_eq!(json_pointer_str(&out, "/hookSpecificOutput/permissionDecision").as_deref(), Some("deny"), "{out}");
                false
            }
        }
        "codex-permission-request" => {
            let payload = format!(
                r#"{{"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{{"command":"{command}"}},"cwd":"{cwd}"}}"#
            );
            let dir = root.map_or_else(|| Path::new("/"), Path::new);
            let (out, code) = run_hook_with_env(&["hook", "codex"], &payload, Some(dir), home, &[]);
            assert_eq!(code, 0, "codex-permission-request exited {code}");
            json_pointer_str(&out, "/hookSpecificOutput/decision/behavior").as_deref() == Some("allow")
        }
        "antigravity" => {
            let ws = root.map_or_else(String::new, |r| format!(r#","workspacePaths":["{r}"]"#));
            let payload =
                format!(r#"{{"toolCall":{{"name":"run_command","args":{{"CommandLine":"{command}","Cwd":"{cwd}"}}}},"cwd":"{cwd}"{ws}}}"#);
            let (out, code) = run_hook_with_env(&["hook", "antigravity"], &payload, None, home, &[]);
            assert_eq!(code, 0, "antigravity exited {code}");
            json_pointer_str(&out, "/decision").as_deref() == Some("auto_approve")
        }
        "cursor" => {
            let ws = root.map_or_else(String::new, |r| format!(r#","workspace_roots":["{r}"]"#));
            let payload = format!(r#"{{"hook_event_name":"beforeShellExecution","command":"{command}","cwd":"{cwd}"{ws}}}"#);
            let (out, code) = run_hook_with_env(&["hook", "cursor"], &payload, None, home, &[]);
            assert_eq!(code, 0, "cursor exited {code}");
            json_pointer_str(&out, "/permission").as_deref() == Some("allow")
        }
        "gemini" => {
            let payload =
                format!(r#"{{"tool_name":"run_shell_command","tool_input":{{"command":"{command}","dir_path":"{cwd}"}},"cwd":"{cwd}"}}"#);
            let (out, code) = run_hook_with_env(&["hook", "gemini"], &payload, None, home, &[("GEMINI_PROJECT_DIR", root)]);
            assert_eq!(code, 0, "gemini exited {code}");
            json_pointer_str(&out, "/decision").as_deref() == Some("allow")
        }
        "grok" => {
            let ws = root.map_or_else(String::new, |r| format!(r#","workspaceRoot":"{r}""#));
            let payload = format!(r#"{{"toolName":"run_terminal_command","toolInput":{{"command":"{command}"}},"cwd":"{cwd}"{ws}}}"#);
            let grok_home = env.home.strip_prefix("/private").filter(|r| r.starts_with("/var")).unwrap_or(&env.home);
            let (out, code) = run_hook_with_env(&["hook", "grok"], &payload, None, Path::new(grok_home), &[]);
            if code == 2 {
                assert_eq!(json_pointer_str(&out, "/decision").as_deref(), Some("deny"), "{out}");
                false
            } else {
                assert_eq!(code, 0, "grok exited {code}: {out}");
                json_pointer_str(&out, "/decision").as_deref() == Some("allow")
            }
        }
        "copilot" => {
            let args_json = serde_json::json!({ "command": command }).to_string();
            let payload = serde_json::json!({ "toolName": "bash", "toolArgs": args_json, "cwd": cwd }).to_string();
            let (out, code) = run_hook_with_env(&["hook", "copilot"], &payload, None, home, &[]);
            assert_eq!(code, 0, "copilot exited {code}");
            json_pointer_str(&out, "/permissionDecision").as_deref() == Some("allow")
        }
        "qwen" => {
            let payload =
                format!(r#"{{"tool_name":"run_shell_command","tool_input":{{"command":"{command}","directory":"{cwd}"}},"cwd":"{cwd}"}}"#);
            let (out, code) = run_hook_with_env(&["hook", "qwen"], &payload, None, home, &[("QWEN_PROJECT_DIR", root)]);
            assert_eq!(code, 0, "qwen exited {code}");
            json_pointer_str(&out, "/hookSpecificOutput/permissionDecision").as_deref() == Some("allow")
        }
        "droid" => {
            let payload = format!(r#"{{"tool_name":"Execute","tool_input":{{"command":"{command}"}},"cwd":"{cwd}"}}"#);
            let (out, code) = run_hook_with_env(&["hook", "droid"], &payload, None, home, &[("FACTORY_PROJECT_DIR", root)]);
            assert_eq!(code, 0, "droid exited {code}");
            json_pointer_str(&out, "/hookSpecificOutput/permissionDecision").as_deref() == Some("allow")
        }
        other => panic!("unknown target mode {other}"),
    }
}

fn check_entry_point(name: &str, f: impl Fn(Case, &str) -> bool) -> Vec<String> {
    let mut failures = Vec::new();
    for case in Case::ALL {
        let want = case.want_allow();
        for &cmd in COMMANDS {
            let got = f(case, cmd);
            if got != want {
                failures.push(format!("{name} [{}] `{cmd}`: expected allow={want}, got {got}", case.label()));
            }
        }
    }
    failures
}

#[test]
fn table_test_every_entry_point() {
    let env = EnvSetup::new();
    let mut failures = Vec::new();

    failures.extend(check_entry_point("library-command_verdict_in", |case, cmd| {
        let (cwd, root) = match case {
            Case::KnownRootInside => (Some(env.inside.clone()), Root::Known(env.inside.clone())),
            Case::KnownRootOutside => (Some(env.outside.clone()), Root::Known(env.inside.clone())),
            Case::UnknownRoot => (Some(env.outside.clone()), Root::Unknown),
        };
        let ctx = PathCtx::new(cwd, root, None);
        matches!(safe_chains::command_verdict_in(cmd, ctx), Verdict::Allowed(_))
    }));

    failures.extend(check_entry_point("cli-flag-cwd", |case, cmd| match case {
        Case::KnownRootInside => run_cli(&env.home, None, &["--cwd", &env.inside, "--root", &env.inside, cmd]),
        Case::KnownRootOutside => run_cli(&env.home, None, &["--cwd", &env.outside, "--root", &env.inside, cmd]),
        Case::UnknownRoot => run_cli(&env.home, None, &["--cwd", &env.outside, cmd]),
    }));

    failures.extend(check_entry_point("cli-process-cwd", |case, cmd| match case {
        Case::KnownRootInside => run_cli(&env.home, Some(&env.inside), &[cmd]),
        Case::KnownRootOutside => run_cli(&env.home, Some(&env.outside), &["--root", &env.inside, cmd]),
        Case::UnknownRoot => run_cli(&env.home, Some(&env.outside), &[cmd]),
    }));

    failures.extend(check_entry_point("cli-unknown-folder", |case, cmd| match case {
        Case::KnownRootInside => run_cli(&env.home, None, &["--root", &env.inside, "--unknown-folder", "developer", cmd]),
        Case::KnownRootOutside => run_cli(&env.home, None, &["--cwd", &env.outside, "--root", &env.inside, cmd]),
        Case::UnknownRoot => run_cli(&env.home, Some(&env.outside), &["--unknown-folder", "developer", cmd]),
    }));

    let hook_modes = [
        "bare-stdin", "claude", "codex-pretooluse", "codex-permission-request", "antigravity", "cursor", "gemini", "grok", "copilot",
        "qwen", "droid",
    ];
    for mode in hook_modes {
        failures.extend(check_entry_point(mode, |case, cmd| target_approved(mode, &env, case, cmd)));
    }

    assert!(failures.is_empty(), "entry-point mismatches:\n{}", failures.join("\n"));
}

#[test]
fn unknown_root_asks_even_with_scratchpad_or_none_cwd() {
    let env = EnvSetup::new();
    let home = Path::new(&env.home);
    let mut failures = Vec::new();
    for &cmd in COMMANDS {
        let none_ctx = PathCtx::new(None, Root::Unknown, None);
        if matches!(safe_chains::command_verdict_in(cmd, none_ctx), Verdict::Allowed(_)) {
            failures.push(format!("library cwd=None unknown root approved `{cmd}`"));
        }
        let scratch_ctx = PathCtx::new(Some(env.scratchpad.clone()), Root::Unknown, Some(env.session_id.clone()));
        if matches!(safe_chains::command_verdict_in(cmd, scratch_ctx), Verdict::Allowed(_)) {
            failures.push(format!("library scratchpad unknown root approved `{cmd}`"));
        }
        let payload = format!(
            r#"{{"tool_name":"Bash","tool_input":{{"command":"{cmd}"}},"cwd":"{}","session_id":"{}"}}"#,
            env.scratchpad, env.session_id
        );
        let (out, _) = run_hook_with_env(&["hook", "claude"], &payload, None, home, &[]);
        if json_pointer_str(&out, "/hookSpecificOutput/permissionDecision").as_deref() == Some("allow") {
            failures.push(format!("hook claude scratchpad unknown root approved `{cmd}`"));
        }

        let codex_pre =
            format!(r#"{{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{{"command":"{cmd}"}},"cwd":"{}"}}"#, env.inside);
        let (out, _) = run_hook_with_env(&["hook", "codex"], &codex_pre, Some(Path::new("/")), home, &[]);
        if out.trim().is_empty() {
            failures.push(format!("hook codex-pretooluse unknown root declared-inside approved `{cmd}`"));
        }

        let codex_perm = format!(
            r#"{{"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{{"command":"{cmd}"}},"cwd":"{}"}}"#,
            env.inside
        );
        let (out, _) = run_hook_with_env(&["hook", "codex"], &codex_perm, Some(Path::new("/")), home, &[]);
        if json_pointer_str(&out, "/hookSpecificOutput/decision/behavior").as_deref() == Some("allow") {
            failures.push(format!("hook codex-permission-request unknown root declared-inside approved `{cmd}`"));
        }

        let agy_payload = format!(r#"{{"toolCall":{{"name":"run_command","args":{{"CommandLine":"{cmd}","Cwd":"{}"}}}}}}"#, env.inside);
        let (out, _) = run_hook_with_env(&["hook", "antigravity"], &agy_payload, None, home, &[]);
        if json_pointer_str(&out, "/decision").as_deref() == Some("auto_approve") {
            failures.push(format!("hook antigravity unknown root declared-inside approved `{cmd}`"));
        }

        let gemini_payload =
            format!(r#"{{"tool_name":"run_shell_command","tool_input":{{"command":"{cmd}","dir_path":"{}"}}}}"#, env.inside);
        let (out, _) = run_hook_with_env(&["hook", "gemini"], &gemini_payload, None, home, &[]);
        if json_pointer_str(&out, "/decision").as_deref() == Some("allow") {
            failures.push(format!("hook gemini unknown root declared-inside approved `{cmd}`"));
        }

        let qwen_payload =
            format!(r#"{{"tool_name":"run_shell_command","tool_input":{{"command":"{cmd}","directory":"{}"}}}}"#, env.inside);
        let (out, _) = run_hook_with_env(&["hook", "qwen"], &qwen_payload, None, home, &[]);
        if json_pointer_str(&out, "/hookSpecificOutput/permissionDecision").as_deref() == Some("allow") {
            failures.push(format!("hook qwen unknown root declared-inside approved `{cmd}`"));
        }
    }
    assert!(failures.is_empty(), "unknown root failures:\n{}", failures.join("\n"));
}

proptest! {
    #[test]
    fn root_unknown_always_refuses_folder_code_across_cwds(
        cwd in proptest::option::of(prop_oneof![
            Just(UNKNOWN_WORKDIR.to_string()),
            Just("/__SAFE_CHAINS_CMDSUB__".to_string()),
            Just("/tmp/any".to_string()),
            Just("/Users/someone/other-project".to_string()),
            "[a-z0-9_/.-]{1,24}",
        ]),
        sid in proptest::option::of("[a-z0-9_-]{8,16}"),
        cmd in proptest::sample::select(COMMANDS),
    ) {
        let ctx = PathCtx::new(cwd.clone(), Root::Unknown, sid.clone());
        prop_assert!(!matches!(safe_chains::command_verdict_in(cmd, ctx), Verdict::Allowed(_)), "{cmd} with cwd={cwd:?}");
        for bad_root in ["", UNKNOWN_WORKDIR, "/__SAFE_CHAINS_CMDSUB__"] {
            let ctx = PathCtx::new(cwd.clone(), Root::Known(bad_root.to_string()), sid.clone());
            prop_assert!(!matches!(safe_chains::command_verdict_in(cmd, ctx), Verdict::Allowed(_)), "{cmd} with bad_root={bad_root:?}");
        }
    }
}
