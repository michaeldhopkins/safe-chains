//! What each hook answers when its stdin is empty, unreadable, or not that harness's envelope.
//!
//! Driven through the real binary. A tool or event that is not this harness's shell stays silent,
//! and so does empty input. Bytes that are not UTF-8, and text that is not the envelope, are an
//! ask where the harness has one, or a deny where it does not (or `--deny-unapproved` is set).
//! Antigravity is left as it is.

#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/hook_bytes.rs"]
mod hook_bytes;

use hook_bytes::run_hook_bytes;

const NOT_UTF8: &[u8] = &[0xff, 0xfe];
const NOT_JSON: &[u8] = b"not json";
const JSON_ARRAY: &[u8] = b"[1,2,3]";
const EMPTY: &[u8] = b"";

#[derive(Clone, Copy)]
enum Expect {
    /// Exit 0 and no stdout. The harness is left to its own flow.
    Silent,
    /// Exit 2, empty stdout, fixed unreadable-input refusal on stderr.
    RefuseStderr,
    /// A JSON decision at `pointer`, this exit code, and `reason` substring.
    Answer { pointer: &'static str, value: &'static str, exit: i32, reason: &'static str },
}

struct Row {
    harness: &'static str,
    args: &'static [&'static str],
    case: &'static str,
    stdin: &'static [u8],
    expect: Expect,
}

fn bare(case: &'static str, stdin: &'static [u8], expect: Expect) -> Row {
    Row { harness: "claude-stdin", args: &[], case, stdin, expect }
}

fn hook(name: &'static str, case: &'static str, stdin: &'static [u8], expect: Expect) -> Row {
    let args: &'static [&'static str] = Box::leak(vec!["hook", name].into_boxed_slice());
    Row { harness: name, args, case, stdin, expect }
}

fn hook_deny(name: &'static str, case: &'static str, stdin: &'static [u8], expect: Expect) -> Row {
    let args: &'static [&'static str] = Box::leak(vec!["hook", name, "--deny-unapproved"].into_boxed_slice());
    Row { harness: name, args, case, stdin, expect }
}

fn agy_ask() -> Expect {
    Expect::Answer { pointer: "/decision", value: "force_ask", exit: 0, reason: safe_chains::targets::agy::UNREADABLE_REASON }
}

fn agy_deny() -> Expect {
    Expect::Answer { pointer: "/decision", value: "deny", exit: 0, reason: safe_chains::targets::agy::UNREADABLE_REASON }
}

fn grok_deny() -> Expect {
    Expect::Answer { pointer: "/decision", value: "deny", exit: 2, reason: "could not read the hook input" }
}

fn opencode_deny() -> Expect {
    Expect::Answer { pointer: "/effect", value: "deny", exit: 0, reason: "could not read the hook input" }
}

fn claude_rows() -> Vec<Row> {
    let refuse = Expect::RefuseStderr;
    vec![
        hook("claude", "not utf-8", NOT_UTF8, refuse),
        hook("claude", "not json", NOT_JSON, refuse),
        hook("claude", "json array", JSON_ARRAY, refuse),
        hook("claude", "missing command", br#"{"tool_name":"Bash","tool_input":{}}"#, refuse),
        hook("claude", "wrong type", br#"{"tool_name":"Bash","tool_input":{"command":1}}"#, refuse),
        hook("claude", "lone surrogate", br#"{"tool_name":"Bash","tool_input":{"command":"echo \uD800"}}"#, refuse),
        hook("claude", "empty", EMPTY, Expect::Silent),
        hook("claude", "not a shell", br#"{"tool_name":"Read","tool_input":{"file_path":"/etc/hosts"}}"#, Expect::Silent),
        hook("claude", "not a shell with command", br#"{"tool_name":"Read","tool_input":{"command":"ls"}}"#, Expect::Silent),
        bare("not utf-8", NOT_UTF8, refuse),
        bare("not json", NOT_JSON, refuse),
        bare("json array", JSON_ARRAY, refuse),
        bare("missing command", br#"{"tool_name":"Bash","tool_input":{}}"#, refuse),
        bare("wrong type", br#"{"tool_name":"Bash","tool_input":{"command":1}}"#, refuse),
        bare("lone surrogate", br#"{"tool_name":"Bash","tool_input":{"command":"echo \uD800"}}"#, refuse),
        bare("empty", EMPTY, Expect::Silent),
        bare("not a shell", br#"{"tool_name":"Read","tool_input":{"file_path":"/etc/hosts"}}"#, Expect::Silent),
    ]
}

fn codex_rows() -> Vec<Row> {
    let refuse = Expect::RefuseStderr;
    vec![
        hook("codex", "not utf-8", NOT_UTF8, refuse),
        hook("codex", "not json", NOT_JSON, refuse),
        hook("codex", "json array", JSON_ARRAY, refuse),
        hook("codex", "missing command", br#"{"tool_name":"Bash","tool_input":{}}"#, refuse),
        hook("codex", "wrong type", br#"{"tool_name":"Bash","tool_input":{"command":["ls"]}}"#, refuse),
        hook("codex", "lone surrogate", br#"{"tool_name":"Bash","tool_input":{"command":"echo \uD800"}}"#, refuse),
        hook("codex", "empty", EMPTY, Expect::Silent),
        hook("codex", "not a shell", br#"{"tool_name":"apply_patch","tool_input":{"patch":"x"}}"#, Expect::Silent),
        hook("codex", "not a shell with command", br#"{"tool_name":"apply_patch","tool_input":{"command":"x"}}"#, Expect::Silent),
        hook_deny("codex", "deny-unapproved not utf-8", NOT_UTF8, refuse),
        hook_deny("codex", "deny-unapproved not json", NOT_JSON, refuse),
        hook_deny("codex", "deny-unapproved json array", JSON_ARRAY, refuse),
        hook_deny("codex", "deny-unapproved missing command", br#"{"tool_name":"Bash","tool_input":{}}"#, refuse),
        hook_deny("codex", "deny-unapproved wrong type", br#"{"tool_name":"Bash","tool_input":{"command":["ls"]}}"#, refuse),
        hook_deny("codex", "deny-unapproved lone surrogate", br#"{"tool_name":"Bash","tool_input":{"command":"echo \uD800"}}"#, refuse),
        hook_deny("codex", "deny-unapproved empty", EMPTY, Expect::Silent),
        hook_deny("codex", "deny-unapproved not a shell", br#"{"tool_name":"apply_patch","tool_input":{"patch":"x"}}"#, Expect::Silent),
        hook(
            "codex",
            "permission missing command",
            br#"{"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{},"cwd":"/w"}"#,
            refuse,
        ),
        hook(
            "codex",
            "permission wrong type",
            br#"{"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":1},"cwd":"/w"}"#,
            refuse,
        ),
        hook(
            "codex",
            "permission not a shell",
            br#"{"hook_event_name":"PermissionRequest","tool_name":"apply_patch","tool_input":{"patch":"x"},"cwd":"/w"}"#,
            Expect::Silent,
        ),
    ]
}

fn gemini_rows() -> Vec<Row> {
    let refuse = Expect::RefuseStderr;
    vec![
        hook("gemini", "not utf-8", NOT_UTF8, refuse),
        hook("gemini", "not json", NOT_JSON, refuse),
        hook("gemini", "json array", JSON_ARRAY, refuse),
        hook("gemini", "missing command", br#"{"tool_name":"run_shell_command","tool_input":{}}"#, refuse),
        hook("gemini", "wrong type", br#"{"tool_name":"run_shell_command","tool_input":{"command":1}}"#, refuse),
        hook("gemini", "lone surrogate", br#"{"tool_name":"run_shell_command","tool_input":{"command":"echo \uD800"}}"#, refuse),
        hook("gemini", "empty", EMPTY, Expect::Silent),
        hook("gemini", "not a shell", br#"{"tool_name":"write_file","tool_input":{"path":"x"}}"#, Expect::Silent),
        hook("gemini", "not a shell with command", br#"{"tool_name":"write_file","tool_input":{"command":"ls"}}"#, Expect::Silent),
    ]
}

fn qwen_rows() -> Vec<Row> {
    let refuse = Expect::RefuseStderr;
    vec![
        hook("qwen", "not utf-8", NOT_UTF8, refuse),
        hook("qwen", "not json", NOT_JSON, refuse),
        hook("qwen", "json array", JSON_ARRAY, refuse),
        hook("qwen", "missing command", br#"{"tool_name":"run_shell_command","tool_input":{}}"#, refuse),
        hook("qwen", "wrong type", br#"{"tool_name":"run_shell_command","tool_input":{"command":1}}"#, refuse),
        hook("qwen", "lone surrogate", br#"{"tool_name":"run_shell_command","tool_input":{"command":"echo \uD800"}}"#, refuse),
        hook("qwen", "empty", EMPTY, Expect::Silent),
        hook("qwen", "not a shell", br#"{"tool_name":"write_file","tool_input":{"path":"x"}}"#, Expect::Silent),
        hook("qwen", "not a shell with command", br#"{"tool_name":"write_file","tool_input":{"command":"ls"}}"#, Expect::Silent),
    ]
}

fn droid_rows() -> Vec<Row> {
    let refuse = Expect::RefuseStderr;
    vec![
        hook("droid", "not utf-8", NOT_UTF8, refuse),
        hook("droid", "not json", NOT_JSON, refuse),
        hook("droid", "json array", JSON_ARRAY, refuse),
        hook("droid", "missing command", br#"{"tool_name":"Execute","tool_input":{}}"#, refuse),
        hook("droid", "wrong type", br#"{"tool_name":"Execute","tool_input":{"command":1}}"#, refuse),
        hook("droid", "lone surrogate", br#"{"tool_name":"Execute","tool_input":{"command":"echo \uD800"}}"#, refuse),
        hook("droid", "empty", EMPTY, Expect::Silent),
        hook("droid", "not a shell", br#"{"tool_name":"Read","tool_input":{"file_path":"/a"}}"#, Expect::Silent),
        hook("droid", "not a shell with command", br#"{"tool_name":"Read","tool_input":{"command":"ls"}}"#, Expect::Silent),
    ]
}

fn cursor_rows() -> Vec<Row> {
    let refuse = Expect::RefuseStderr;
    vec![
        hook("cursor", "not utf-8", NOT_UTF8, refuse),
        hook("cursor", "not json", NOT_JSON, refuse),
        hook("cursor", "json array", JSON_ARRAY, refuse),
        hook("cursor", "missing command", br#"{"hook_event_name":"beforeShellExecution"}"#, refuse),
        hook("cursor", "wrong type", br#"{"hook_event_name":"beforeShellExecution","command":["ls"]}"#, refuse),
        hook("cursor", "lone surrogate", br#"{"hook_event_name":"beforeShellExecution","command":"echo \uD800"}"#, refuse),
        hook("cursor", "empty", EMPTY, Expect::Silent),
        hook("cursor", "unknown event", br#"{"hook_event_name":"beforeReadFile","file_path":"/a"}"#, refuse),
        hook("cursor", "unknown event with command", br#"{"hook_event_name":"beforeReadFile","command":"ls"}"#, refuse),
        hook_deny("cursor", "deny-unapproved not utf-8", NOT_UTF8, refuse),
        hook_deny("cursor", "deny-unapproved not json", NOT_JSON, refuse),
        hook_deny("cursor", "deny-unapproved json array", JSON_ARRAY, refuse),
        hook_deny("cursor", "deny-unapproved missing command", br#"{"hook_event_name":"beforeShellExecution"}"#, refuse),
        hook_deny("cursor", "deny-unapproved wrong type", br#"{"hook_event_name":"beforeShellExecution","command":["ls"]}"#, refuse),
        hook_deny(
            "cursor",
            "deny-unapproved lone surrogate",
            br#"{"hook_event_name":"beforeShellExecution","command":"echo \uD800"}"#,
            refuse,
        ),
        hook_deny("cursor", "deny-unapproved empty", EMPTY, Expect::Silent),
        hook_deny("cursor", "deny-unapproved unknown event", br#"{"hook_event_name":"beforeReadFile","file_path":"/a"}"#, refuse),
    ]
}

fn copilot_rows() -> Vec<Row> {
    let refuse = Expect::RefuseStderr;
    vec![
        hook("copilot", "not utf-8", NOT_UTF8, refuse),
        hook("copilot", "not json", NOT_JSON, refuse),
        hook("copilot", "json array", JSON_ARRAY, refuse),
        hook("copilot", "missing toolName", b"{}", refuse),
        hook("copilot", "missing command", br#"{"toolName":"bash","toolArgs":"{}"}"#, refuse),
        hook("copilot", "wrong type", br#"{"toolName":"bash","toolArgs":"{\"command\":1}"}"#, refuse),
        hook("copilot", "lone surrogate", br#"{"toolName":"bash","toolArgs":"{\"command\":\"echo \\uD800\"}"}"#, refuse),
        hook("copilot", "empty", EMPTY, Expect::Silent),
        hook("copilot", "not a shell", br#"{"toolName":"read_file","toolArgs":"{\"path\":\"x\"}"}"#, Expect::Silent),
        hook("copilot", "not a shell object args", br#"{"toolName":"read_file","toolArgs":{"path":"x"}}"#, Expect::Silent),
        hook("copilot", "not a shell with command", br#"{"toolName":"read_file","toolArgs":"{\"command\":\"ls\"}"}"#, Expect::Silent),
    ]
}

fn grok_rows() -> Vec<Row> {
    let deny = grok_deny();
    vec![
        hook("grok", "not utf-8", NOT_UTF8, deny),
        hook("grok", "not json", NOT_JSON, deny),
        hook("grok", "json array", JSON_ARRAY, deny),
        hook("grok", "missing command", br#"{"toolName":"run_terminal_command","toolInput":{}}"#, deny),
        hook("grok", "wrong type", br#"{"toolName":"run_terminal_command","toolInput":{"command":1}}"#, deny),
        hook("grok", "lone surrogate", br#"{"toolName":"run_terminal_command","toolInput":{"command":"echo \uD800"}}"#, deny),
        hook("grok", "empty", EMPTY, deny),
        hook("grok", "not a shell", br#"{"toolName":"read_file","toolInput":{"path":"x"}}"#, deny),
        hook("grok", "not a shell with command", br#"{"toolName":"read_file","toolInput":{"command":"ls"}}"#, deny),
    ]
}

fn antigravity_rows() -> Vec<Row> {
    let ask = agy_ask();
    let deny = agy_deny();
    vec![
        hook("antigravity", "not utf-8", NOT_UTF8, ask),
        hook("antigravity", "not json", NOT_JSON, ask),
        hook("antigravity", "json array", JSON_ARRAY, ask),
        hook("antigravity", "missing command", br#"{"toolCall":{"name":"run_command","args":{}}}"#, ask),
        hook("antigravity", "wrong type", br#"{"toolCall":{"name":"run_command","args":{"CommandLine":1}}}"#, ask),
        hook("antigravity", "lone surrogate", br#"{"toolCall":{"name":"run_command","args":{"CommandLine":"echo \uD800"}}}"#, ask),
        hook("antigravity", "empty", EMPTY, Expect::Silent),
        hook("antigravity", "not a shell", br#"{"toolCall":{"name":"read_file","args":{"Path":"/a"}}}"#, Expect::Silent),
        hook_deny("antigravity", "deny-unapproved not utf-8", NOT_UTF8, deny),
        hook_deny("antigravity", "deny-unapproved empty", EMPTY, Expect::Silent),
        hook_deny(
            "antigravity",
            "deny-unapproved not a shell",
            br#"{"toolCall":{"name":"read_file","args":{"Path":"/a"}}}"#,
            Expect::Silent,
        ),
    ]
}

fn opencode_rows() -> Vec<Row> {
    let deny = opencode_deny();
    vec![
        hook("opencode", "not utf-8", NOT_UTF8, deny),
        hook("opencode", "not json", NOT_JSON, deny),
        hook("opencode", "json array", JSON_ARRAY, deny),
        hook("opencode", "missing command", br#"{"tool":"shell","action":"shell"}"#, deny),
        hook("opencode", "wrong type", br#"{"tool":"shell","command":1}"#, deny),
        hook("opencode", "lone surrogate", br#"{"tool":"shell","command":"echo \uD800"}"#, deny),
        hook("opencode", "empty", EMPTY, Expect::Silent),
        hook("opencode", "not a shell", br#"{"tool":"read","path":"/etc/hosts"}"#, Expect::Silent),
        hook("opencode", "not a shell with command", br#"{"tool":"read","command":"ls"}"#, Expect::Silent),
        hook("opencode", "foreign action", br#"{"tool":"shell","action":"external_directory","command":"ls"}"#, Expect::Silent),
        hook_deny("opencode", "deny-unapproved not utf-8", NOT_UTF8, deny),
        hook_deny("opencode", "deny-unapproved empty", EMPTY, Expect::Silent),
        hook_deny("opencode", "deny-unapproved not a shell", br#"{"tool":"read","path":"/etc/hosts"}"#, Expect::Silent),
    ]
}

fn table() -> Vec<Row> {
    let mut rows = Vec::new();
    rows.extend(claude_rows());
    rows.extend(codex_rows());
    rows.extend(gemini_rows());
    rows.extend(qwen_rows());
    rows.extend(droid_rows());
    rows.extend(cursor_rows());
    rows.extend(copilot_rows());
    rows.extend(grok_rows());
    rows.extend(antigravity_rows());
    rows.extend(opencode_rows());
    rows
}

fn seen(stdout: &str, stderr: &str, code: i32, expect: Expect) -> Result<(), String> {
    let trimmed = stdout.trim();
    match expect {
        Expect::Silent => {
            if code == 0 && trimmed.is_empty() {
                Ok(())
            } else {
                Err(format!("exit {code} stdout `{trimmed}`"))
            }
        }
        Expect::RefuseStderr => {
            if code == 2 && trimmed.is_empty() && stderr.trim() == "safe-chains could not read the hook input" {
                Ok(())
            } else {
                Err(format!("exit {code} stdout `{trimmed}` stderr `{}`", stderr.trim()))
            }
        }
        Expect::Answer { pointer, value, exit, reason } => {
            if code != exit {
                return Err(format!("exit {code}, want {exit}, stdout `{trimmed}`"));
            }
            let value_at = serde_json::from_str::<serde_json::Value>(trimmed)
                .ok()
                .and_then(|v| v.pointer(pointer).and_then(|d| d.as_str()).map(str::to_string));
            if value_at.as_deref() != Some(value) {
                return Err(format!("decision at {pointer} is {value_at:?}, want {value}, stdout `{trimmed}`"));
            }
            if !trimmed.contains(reason) {
                return Err(format!("reason does not contain {reason:?}: `{trimmed}`"));
            }
            Ok(())
        }
    }
}

#[test]
fn every_harness_answers_unreadable_and_unparsed_hook_input() {
    let rows = table();
    let mut failures = Vec::new();
    for target in safe_chains::targets::registry() {
        if !rows.iter().any(|r| r.harness == target.name()) {
            failures.push(format!("{}: registered target missing from unreadable-input table", target.name()));
        }
    }
    for row in &rows {
        let (stdout, stderr, code) = run_hook_bytes(row.args, row.stdin);
        if let Err(why) = seen(&stdout, &stderr, code, row.expect) {
            failures.push(format!("{} / {}: {why} (stderr `{stderr}`)", row.harness, row.case));
        }
    }
    assert!(failures.is_empty(), "hook input answers:\n{}", failures.join("\n"));
}
