//! What the hook says and what it decides are one answer.
//!
//! Text telling a model that a command was stopped, beside an output its tool does not read as a
//! deny, leaves a command that runs and a transcript saying it did not. A deny with no words leaves
//! a model nothing to act on. Every outcome is driven through the real hook output of every tool.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tool {
    Claude,
    Codex,
    CodexPermission,
    Antigravity,
    Cursor,
    Gemini,
    Grok,
    Copilot,
    Qwen,
    Droid,
    OpenCode,
}

struct Run {
    tool: Tool,
    target: &'static str,
    flags: &'static [&'static str],
    mode: Option<&'static str>,
}

const fn run(tool: Tool, target: &'static str) -> Run {
    Run { tool, target, flags: &[], mode: None }
}

const DENY: &[&str] = &["--deny-unapproved"];

const RUNS: &[Run] = &[
    run(Tool::Claude, "claude"),
    run(Tool::Codex, "codex"),
    Run { tool: Tool::Codex, target: "codex", flags: DENY, mode: None },
    run(Tool::CodexPermission, "codex"),
    run(Tool::Antigravity, "antigravity"),
    Run { tool: Tool::Antigravity, target: "antigravity", flags: DENY, mode: None },
    run(Tool::Cursor, "cursor"),
    run(Tool::Gemini, "gemini"),
    run(Tool::Grok, "grok"),
    Run { tool: Tool::Grok, target: "grok", flags: &[], mode: Some("default") },
    Run { tool: Tool::Grok, target: "grok", flags: &[], mode: Some("auto") },
    Run { tool: Tool::Grok, target: "grok", flags: &[], mode: Some("plan") },
    Run { tool: Tool::Grok, target: "grok", flags: &[], mode: Some("bypassPermissions") },
    run(Tool::Copilot, "copilot"),
    run(Tool::Qwen, "qwen"),
    run(Tool::Droid, "droid"),
    run(Tool::OpenCode, "opencode"),
    Run { tool: Tool::OpenCode, target: "opencode", flags: DENY, mode: None },
];

fn envelope(run: &Run, command: &str, cwd: &str) -> String {
    let shell = |name: &str| json!({ "tool_name": name, "tool_input": { "command": command }, "cwd": cwd });
    match run.tool {
        Tool::Claude | Tool::Codex => shell("Bash"),
        Tool::Gemini | Tool::Qwen => shell("run_shell_command"),
        Tool::Droid => shell("Execute"),
        Tool::CodexPermission => {
            let mut event = shell("Bash");
            event["hook_event_name"] = json!("PermissionRequest");
            event
        }
        Tool::Antigravity => {
            json!({ "toolCall": { "name": "run_command", "args": { "CommandLine": command, "Cwd": cwd } }, "workspacePaths": [cwd] })
        }
        Tool::Cursor => json!({ "command": command, "cwd": cwd, "workspace_roots": [cwd] }),
        Tool::OpenCode => json!({ "tool": "shell", "action": "shell", "command": command, "cwd": cwd, "root": cwd }),
        Tool::Grok => {
            let mut event = json!({ "toolName": "run_terminal_command", "toolInput": { "command": command }, "cwd": cwd });
            if let Some(mode) = run.mode {
                event["permissionMode"] = json!(mode);
            }
            event
        }
        Tool::Copilot => json!({ "toolName": "bash", "toolArgs": { "command": command }, "cwd": cwd }),
    }
    .to_string()
}

struct Answer {
    stdout: String,
    stderr: String,
    code: i32,
}

impl Answer {
    fn body(&self) -> Value {
        serde_json::from_str(&self.stdout).unwrap_or(Value::Null)
    }

    fn at(&self, pointer: &str) -> String {
        self.body().pointer(pointer).and_then(Value::as_str).unwrap_or_default().to_string()
    }

    /// The tool's own form of deny. See HARNESS-BEHAVIORS.md.
    fn denies(&self, tool: Tool) -> bool {
        let exit_two = self.code == 2;
        let nested = self.at("/hookSpecificOutput/permissionDecision");
        match tool {
            Tool::Claude | Tool::Codex | Tool::Qwen | Tool::Droid => exit_two || nested == "deny",
            Tool::CodexPermission => exit_two || self.at("/hookSpecificOutput/decision/behavior") == "deny",
            Tool::Antigravity => self.at("/decision") == "deny",
            Tool::Cursor => exit_two || self.at("/permission") == "deny",
            Tool::Gemini => exit_two || self.at("/decision") == "deny",
            // Grok reads the nested field ahead of `decision`, so an ask is not a deny.
            Tool::Grok => exit_two || (nested != "ask" && self.at("/decision") == "deny"),
            Tool::Copilot => exit_two || self.at("/permissionDecision") == "deny",
            // The plugin asks when the hook exits without an answer, so only its own effect denies.
            Tool::OpenCode => self.at("/effect") == "deny",
        }
    }

    fn says_it_was_stopped(&self) -> bool {
        let said = format!("{}\n{}", self.stdout, self.stderr).to_lowercase();
        ["did not run", "safe-chains stopped", "blocked"].iter().any(|claim| said.contains(claim))
    }

    fn has_words(&self) -> bool {
        const FIELDS: &[&str] = &[
            "/hookSpecificOutput/permissionDecisionReason", "/hookSpecificOutput/decision/message", "/permissionDecisionReason",
            "/agent_message", "/reason", "/message",
        ];
        !self.stderr.trim().is_empty() || FIELDS.iter().any(|field| !self.at(field).trim().is_empty())
    }
}

fn drive(run: &Run, stdin: &str, home: &Path, seam: Option<&str>) -> Answer {
    let mut command = Command::new(env!("CARGO_BIN_EXE_safe-chains"));
    command
        .args(["hook", run.target])
        .args(run.flags)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env("HOME", home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for root in ["CLAUDE_PROJECT_DIR", "COPILOT_PROJECT_DIR", "FACTORY_PROJECT_DIR", "GROK_WORKSPACE_ROOT", "QWEN_PROJECT_DIR"] {
        command.env_remove(root);
    }
    if let Some(seam) = seam {
        command.env(seam, "1");
    }
    let mut child = command.spawn().expect("spawn safe-chains");
    // A hook that dies before reading closes the pipe; its output is what is under test.
    let _ = child.stdin.take().expect("piped").write_all(stdin.as_bytes());
    let out = child.wait_with_output().expect("wait");
    Answer {
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        code: out.status.code().unwrap_or(-1),
    }
}

/// Two folders outside the project and a script in one of them: a grant covers the copy and an
/// entry covers the script, so neither alone approves the chain.
const COPY_THEN_RUN: &str = "rsync -a --delete /opt/sc/a/ /opt/sc/b/ && /opt/sc/b/check.sh && echo OK";

/// A write no grant and no entry lifts.
const BOUNDARY: &str = "tee /etc/sudoers";

const COMMANDS: &[&str] = &[
    "ls", "", "frobnicate --wizz", "frobnicate && blorp", "git push --force", "echo x > /other/repo/x.rs", "cat $(frobnicate)",
    COPY_THEN_RUN, "cat ~/.ssh/id_rsa", BOUNDARY, "cat ~/.ssh/id_rsa && frobnicate", "safe-chains config add frobnicate",
];

fn check(failures: &mut Vec<String>, run: &Run, label: &str, answer: &Answer) {
    let denies = answer.denies(run.tool);
    let who = format!("{:?} {:?} {:?} on {label:?}", run.tool, run.flags, run.mode);
    let seen = format!("exit {} stdout `{}` stderr `{}`", answer.code, answer.stdout, answer.stderr.trim());
    if answer.says_it_was_stopped() && !denies {
        failures.push(format!("{who}: says the command was stopped and does not deny it: {seen}"));
    }
    if denies && !answer.has_words() {
        failures.push(format!("{who}: denies without words: {seen}"));
    }
}

#[test]
fn stopped_is_said_only_with_a_deny_and_a_deny_has_words() {
    let home = tempfile::tempdir().expect("home");
    let cwd = env!("CARGO_MANIFEST_DIR");
    let mut failures = Vec::new();
    for run in RUNS {
        for command in COMMANDS {
            let answer = drive(run, &envelope(run, command, cwd), home.path(), None);
            check(&mut failures, run, command, &answer);
        }
        for stdin in ["", "not json {[", "{}"] {
            check(&mut failures, run, stdin, &drive(run, stdin, home.path(), None));
        }
        for seam in ["SAFE_CHAINS_TEST_PANIC_CLASSIFY", "SAFE_CHAINS_TEST_PANIC_FORMAT"] {
            let answer = drive(run, &envelope(run, "ls", cwd), home.path(), Some(seam));
            check(&mut failures, run, seam, &answer);
        }
    }
    assert!(failures.is_empty(), "{} failures:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn a_boundary_is_worded_by_what_the_hook_emits() {
    let home = tempfile::tempdir().expect("home");
    let cwd = env!("CARGO_MANIFEST_DIR");
    for run in RUNS {
        let answer = drive(run, &envelope(run, BOUNDARY, cwd), home.path(), None);
        // These tools give the hook no words of their own for a command they are left to judge.
        if matches!(run.tool, Tool::Copilot | Tool::CodexPermission | Tool::Gemini) {
            continue;
        }
        let said = format!("{}{}", answer.stdout, answer.stderr);
        assert!(said.contains("This boundary is deliberate"), "{:?}: {said}", run.tool);
        assert_eq!(answer.says_it_was_stopped(), answer.denies(run.tool), "{:?}: {said}", run.tool);
    }
}

#[test]
fn a_chain_a_grant_and_an_entry_would_approve_is_not_called_a_boundary() {
    let home = tempfile::tempdir().expect("home");
    let cwd = env!("CARGO_MANIFEST_DIR");
    for run in RUNS {
        let answer = drive(run, &envelope(run, COPY_THEN_RUN, cwd), home.path(), None);
        let said = format!("{}{}", answer.stdout, answer.stderr);
        assert!(!said.contains("boundary is deliberate"), "{:?}: {said}", run.tool);
    }
}

#[test]
fn every_hook_target_is_driven() {
    for target in safe_chains::targets::registry() {
        if target.hook_format().is_some() {
            assert!(RUNS.iter().any(|run| run.target == target.name()), "{} is not driven here", target.name());
        }
    }
}

#[test]
fn a_chain_too_large_to_read_that_leaves_the_workspace_is_denied_not_asked() {
    let home = tempfile::tempdir().expect("home");
    let cwd = env!("CARGO_MANIFEST_DIR");
    let grok = Run { tool: Tool::Grok, target: "grok", flags: &[], mode: Some("default") };
    let too_large = vec!["fd -x zzz"; 120].join(" && ");
    let alone = drive(&grok, &envelope(&grok, &too_large, cwd), home.path(), None);
    assert!(!alone.denies(Tool::Grok), "{}", alone.stdout);
    for command in [
        format!("cat /opt/sc/a/f && {too_large}"),
        format!("{too_large} && cat /opt/sc/a/f"),
        format!("frobnicate /opt/sc/x && {too_large}"),
    ] {
        let answer = drive(&grok, &envelope(&grok, &command, cwd), home.path(), None);
        assert!(answer.denies(Tool::Grok), "{command}: {}", answer.stdout);
    }
}
