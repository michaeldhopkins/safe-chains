#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

struct Fixture {
    _base: tempfile::TempDir,
    home: PathBuf,
    app: PathBuf,
    sub: PathBuf,
    scratch: PathBuf,
    lnk_out: PathBuf,
    lnk_other: PathBuf,
    lnk_dangling: PathBuf,
    lnk_sub: PathBuf,
    lnk_protected_name: PathBuf,
    lnk_to_ssh: PathBuf,
    lnk_top: PathBuf,
    lnk_deep: PathBuf,
    regular_file: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let base = tempfile::tempdir().expect("tempdir");
        let canonical = base.path().canonicalize().expect("canonical tempdir");
        // The spelling the hook itself uses for a firmlinked temp folder, so the workspace and the HOME that holds it agree.
        let root = match canonical.strip_prefix("/private") {
            Ok(rest) if rest.starts_with("var") => Path::new("/").join(rest),
            _ => canonical,
        };
        let home = root.join("home");
        let app = home.join("projects/app");
        let sub = app.join("sub");
        let deep = app.join("a/b");
        let other = home.join("projects/other");
        let ssh = home.join(".ssh");
        let scratch = root.join("scratch");
        let outside = scratch.join("outside");
        for dir in [&sub, &deep, &other, &ssh, &outside, &home.join(".config")] {
            std::fs::create_dir_all(dir).expect("mkdir");
        }
        std::fs::write(home.join(".config/safe-chains.toml"), "").expect("empty config");
        std::fs::write(ssh.join("id_rsa"), "secret").expect("id_rsa");
        let regular_file = app.join("file.txt");
        std::fs::write(&regular_file, "plain").expect("file");

        let lnk_out = app.join("lnk_out");
        let lnk_other = app.join("lnk_other");
        let lnk_dangling = app.join("lnk_dangling");
        let lnk_sub = app.join("lnk_sub");
        let lnk_protected_name = app.join(".git");
        let lnk_to_ssh = app.join("lnk_ssh");
        let lnk_top = deep.join("lnk_top");
        let lnk_deep = app.join("lnk_deep");

        std::os::unix::fs::symlink(&outside, &lnk_out).expect("lnk_out");
        std::os::unix::fs::symlink(&other, &lnk_other).expect("lnk_other");
        std::os::unix::fs::symlink(app.join("does_not_exist"), &lnk_dangling).expect("lnk_dangling");
        std::os::unix::fs::symlink(&sub, &lnk_sub).expect("lnk_sub");
        std::os::unix::fs::symlink(&sub, &lnk_protected_name).expect("lnk_protected_name");
        std::os::unix::fs::symlink(&ssh, &lnk_to_ssh).expect("lnk_to_ssh");
        std::os::unix::fs::symlink(&app, &lnk_top).expect("lnk_top");
        std::os::unix::fs::symlink(&deep, &lnk_deep).expect("lnk_deep");

        Self {
            _base: base,
            home,
            app,
            sub,
            scratch,
            lnk_out,
            lnk_other,
            lnk_dangling,
            lnk_sub,
            lnk_protected_name,
            lnk_to_ssh,
            lnk_top,
            lnk_deep,
            regular_file,
        }
    }

    fn run_raw(&self, stdin: &[u8]) -> (String, i32) {
        let mut child = Command::new(env!("CARGO_BIN_EXE_safe-chains"))
            .args(["hook", "grok"])
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn safe-chains");
        child.stdin.take().expect("stdin").write_all(stdin).expect("write stdin");
        let out = child.wait_with_output().expect("wait");
        (String::from_utf8_lossy(&out.stdout).into_owned(), out.status.code().unwrap_or(-1))
    }

    fn run_json(&self, payload: &Value) -> (String, i32) {
        self.run_raw(payload.to_string().as_bytes())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Expected {
    Allow,
    Ask,
    Deny,
}

fn assert_outcome(what: &str, stdout: &str, code: i32, expected: Expected) -> Value {
    assert!(!stdout.trim().is_empty(), "{what}: empty stdout with exit {code} fails OPEN on Grok");
    let v: Value = serde_json::from_str(stdout).unwrap_or_else(|e| panic!("{what}: non-JSON stdout `{stdout}`: {e}"));
    let decision = v.pointer("/decision").and_then(Value::as_str);
    let nested = v.pointer("/hookSpecificOutput/permissionDecision").and_then(Value::as_str);
    match expected {
        Expected::Allow => {
            assert_eq!(code, 0, "{what}: {v}");
            assert_eq!(decision, Some("allow"), "{what}: {v}");
            assert_eq!(nested, None, "{what}: {v}");
        }
        Expected::Ask => {
            assert_eq!(code, 0, "{what}: ask must exit 0: {v}");
            assert_eq!(decision, Some("deny"), "{what}: ask keeps top-level deny: {v}");
            assert_eq!(nested, Some("ask"), "{what}: ask needs nested permissionDecision=ask: {v}");
            assert!(!v.pointer("/reason").and_then(Value::as_str).unwrap_or("").is_empty(), "{what}: empty reason: {v}");
        }
        Expected::Deny => {
            assert_eq!(code, 2, "{what}: deny must exit 2: {v}");
            assert_eq!(decision, Some("deny"), "{what}: {v}");
            assert_eq!(nested, None, "{what}: deny must not carry nested ask: {v}");
            assert!(!v.pointer("/reason").and_then(Value::as_str).unwrap_or("").is_empty(), "{what}: empty reason: {v}");
        }
    }
    v
}

#[test]
fn finding_1_non_absolute_tool_input_cwd_never_falls_back_to_envelope_cwd() {
    let f = Fixture::new();
    let long_rel = "a/".repeat(2100);
    let bad_cwds = ["../other", "sub", "~", "~/projects/app", "file:///tmp", "", long_rel.as_str()];
    for cwd in bad_cwds {
        for mode in [Some("default"), Some("auto"), Some("plan"), Some("bypassPermissions"), None] {
            for (cmd, expected) in [("echo pwn > out.txt", Expected::Deny), ("ls", Expected::Deny)] {
                let mut payload = json!({
                    "toolName": "run_terminal_command",
                    "toolInput": { "command": cmd, "cwd": cwd },
                    "cwd": &f.app,
                    "workspaceRoot": &f.app,
                });
                if let Some(m) = mode {
                    payload["permissionMode"] = Value::String(m.to_string());
                }
                let (stdout, code) = f.run_json(&payload);
                assert_outcome(&format!("cwd={cwd:?} mode={mode:?} cmd={cmd}"), &stdout, code, expected);
            }
        }
    }
}

#[test]
fn finding_2_missing_nonexistent_and_symlinked_cwds_are_judged_strictly() {
    let f = Fixture::new();
    let no_such_in_app = f.app.join("no_such_dir");
    let no_such_outside = f.scratch.join("no_such_outside");
    let lnk_out_parent = f.lnk_out.join("..");

    let run = |cmd: &str, tool_cwd: Option<&Path>, env_cwd: Option<&Path>, mode: &str| {
        let mut tool_input = json!({ "command": cmd });
        if let Some(c) = tool_cwd {
            tool_input["cwd"] = json!(c);
        }
        let mut payload = json!({
            "toolName": "run_terminal_command",
            "toolInput": tool_input,
            "workspaceRoot": &f.app,
            "permissionMode": mode,
        });
        if let Some(c) = env_cwd {
            payload["cwd"] = json!(c);
        }
        f.run_json(&payload)
    };

    for (label, tool_cwd, env_cwd) in [
        ("nonexistent in app", Some(no_such_in_app.as_path()), Some(f.app.as_path())),
        ("omitted cwd", None, None),
        ("dangling link", Some(f.lnk_dangling.as_path()), Some(f.app.as_path())),
        ("nonexistent outside", Some(no_such_outside.as_path()), Some(f.app.as_path())),
        ("regular file", Some(f.regular_file.as_path()), Some(f.app.as_path())),
        ("symlink outside", Some(f.lnk_out.as_path()), Some(f.app.as_path())),
        ("symlink other workspace", Some(f.lnk_other.as_path()), Some(f.app.as_path())),
        ("symlink climb outside", Some(lnk_out_parent.as_path()), Some(f.app.as_path())),
        ("symlink to ssh", Some(f.lnk_to_ssh.as_path()), Some(f.app.as_path())),
    ] {
        let (stdout, code) = run("echo pwn > out.txt", tool_cwd, env_cwd, "default");
        let v = assert_outcome(&format!("{label}: write"), &stdout, code, Expected::Deny);
        let reason = v.pointer("/reason").and_then(Value::as_str).unwrap_or("");
        assert!(!reason.contains("lnk_other"), "{label}: raw symlink leaked in reason: {reason}");
        assert!(!reason.contains("lnk_dangling"), "{label}: raw symlink leaked in reason: {reason}");
    }

    // The command itself climbs through a link, from a plain directory. `..` after a link climbs
    // from the link's target, so each write lands in HOME, whose dotfiles are protected. A write
    // that merely left the project would be allowed here: the fixture lives in the temp folder.
    let deep = f.app.join("a/b");
    let through_top = format!("echo pwn > {}/../../.zshrc", f.lnk_top.display());
    for (label, tool_cwd, cmd) in [
        ("escape through a link to the project", deep.as_path(), through_top.as_str()),
        ("escape through a link to a subfolder", f.app.as_path(), "echo pwn > lnk_deep/../../../../.zshrc"),
    ] {
        let (stdout, code) = run(cmd, Some(tool_cwd), Some(f.app.as_path()), "default");
        assert_outcome(label, &stdout, code, Expected::Deny);
    }

    for (label, tool_cwd) in [("session app dir", None), ("real subdir", Some(f.sub.as_path()))] {
        let (stdout, code) = run("echo ok > out.txt", tool_cwd, Some(f.app.as_path()), "default");
        assert_outcome(&format!("{label}: valid write"), &stdout, code, Expected::Allow);
        let (stdout, code) = run("ls", tool_cwd, Some(f.app.as_path()), "default");
        assert_outcome(&format!("{label}: valid ls"), &stdout, code, Expected::Allow);
    }
}

#[test]
fn finding_3_parse_failures_and_non_utf8_stdin_emit_explicit_deny() {
    let f = Fixture::new();
    let cases: [(&str, &[u8]); 5] = [
        ("non-utf8 stdin", b"{\"toolName\":\"run_terminal_command\",\"toolInput\":{\"command\":\"ls\",\"cwd\":\"\xff\xfe\"}}"),
        ("invalid json", b"not json {"),
        ("empty stdin", b""),
        ("snake_case only", br#"{"tool_name":"run_terminal_command","tool_input":{"command":"rm -rf /"}}"#),
        ("missing toolInput", br#"{"toolName":"run_terminal_command","permissionMode":"default"}"#),
    ];
    for (label, raw) in cases {
        let (stdout, code) = f.run_raw(raw);
        assert_outcome(label, &stdout, code, Expected::Deny);
    }
}

#[test]
fn finding_4_blank_command_emits_explicit_ask_or_deny_never_empty() {
    let f = Fixture::new();
    for blank in ["", "   ", "\t\n"] {
        for mode in [Some("default"), Some("auto"), Some("plan"), Some("bypassPermissions"), Some("dontAsk"), None] {
            let mut payload = json!({
                "toolName": "run_terminal_command",
                "toolInput": { "command": blank },
                "cwd": &f.app,
                "workspaceRoot": &f.app,
            });
            if let Some(m) = mode {
                payload["permissionMode"] = Value::String(m.to_string());
            }
            let expected = Expected::Deny;
            let (stdout, code) = f.run_json(&payload);
            assert_outcome(&format!("blank={blank:?} mode={mode:?}"), &stdout, code, expected);
        }
    }
}

#[test]
fn finding_5_absent_or_unknown_tool_name_never_grants_allow() {
    let f = Fixture::new();
    let absent = json!({
        "toolInput": { "command": "ls" },
        "cwd": &f.app,
        "workspaceRoot": &f.app,
        "permissionMode": "default",
    });
    let (stdout, code) = f.run_json(&absent);
    assert_outcome("absent toolName", &stdout, code, Expected::Deny);

    for bad in [Value::Null, json!(""), json!(42), json!("Read"), json!("Bash")] {
        let payload = json!({
            "toolName": bad,
            "toolInput": { "command": "ls" },
            "cwd": &f.app,
            "workspaceRoot": &f.app,
            "permissionMode": "default",
        });
        let (stdout, code) = f.run_json(&payload);
        assert_outcome(&format!("toolName={bad}"), &stdout, code, Expected::Deny);
    }

    for valid in ["run_terminal_command", "Shell"] {
        let payload = json!({
            "toolName": valid,
            "toolInput": { "command": "ls" },
            "cwd": &f.app,
            "workspaceRoot": &f.app,
            "permissionMode": "default",
        });
        let (stdout, code) = f.run_json(&payload);
        assert_outcome(&format!("valid toolName={valid}"), &stdout, code, Expected::Allow);
    }
}

#[test]
fn finding_6_configuration_doc_includes_fail_closed_for_grok() {
    let doc_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/src/configuration.md");
    let text = std::fs::read_to_string(&doc_path).expect("read configuration.md");
    let (_, after_grok) = text.split_once("## Grok CLI (xAI)").expect("Grok section");
    let (_, after_fence) = after_grok.split_once("```json\n").expect("Grok JSON fence");
    let (json_block, _) = after_fence.split_once("\n```").expect("closing fence");
    let parsed: Value = serde_json::from_str(json_block).expect("valid JSON in Grok manual config");
    assert_eq!(
        parsed.pointer("/hooks/PreToolUse/0/hooks/0/failClosed").and_then(Value::as_bool),
        Some(true),
        "docs/src/configuration.md Grok manual config must set failClosed: true"
    );
}

#[test]
fn grok_entry_point_table_covers_every_input_shape() {
    let f = Fixture::new();
    let app = f.app.to_string_lossy().into_owned();
    let sub = f.sub.to_string_lossy().into_owned();
    let lnk_sub = f.lnk_sub.to_string_lossy().into_owned();
    let lnk_dangling = f.lnk_dangling.to_string_lossy().into_owned();
    let lnk_git = f.lnk_protected_name.to_string_lossy().into_owned();
    let missing_dir = f.app.join("missing_dir").to_string_lossy().into_owned();
    let regular_file = f.regular_file.to_string_lossy().into_owned();

    let env = |tool: Option<&str>, cmd: &str, tool_cwd: Option<&str>, env_cwd: Option<&str>, mode: Option<&str>| -> Vec<u8> {
        let mut ti = json!({ "command": cmd });
        if let Some(c) = tool_cwd {
            ti["cwd"] = json!(c);
        }
        let mut obj = json!({ "toolInput": ti, "workspaceRoot": &app });
        if let Some(t) = tool {
            obj["toolName"] = json!(t);
        }
        if let Some(c) = env_cwd {
            obj["cwd"] = json!(c);
        }
        if let Some(m) = mode {
            obj["permissionMode"] = json!(m);
        }
        obj.to_string().into_bytes()
    };

    let rows: Vec<(&str, Vec<u8>, Expected)> = vec![
        ("safe command in app", env(Some("run_terminal_command"), "ls", None, Some(&app), Some("default")), Expected::Allow),
        ("cursor preset Shell", env(Some("Shell"), "ls", None, Some(&app), Some("default")), Expected::Allow),
        (
            "safe write in subdir",
            env(Some("run_terminal_command"), "echo ok > a.txt", Some(&sub), Some(&app), Some("default")),
            Expected::Allow,
        ),
        (
            "write through a linked toolInput.cwd",
            env(Some("run_terminal_command"), "echo ok > a.txt", Some(&lnk_sub), Some(&app), Some("default")),
            Expected::Deny,
        ),
        ("not-yet in default", env(Some("run_terminal_command"), "zzgatetool sync", None, Some(&app), Some("default")), Expected::Ask),
        (
            "not-yet in bypass",
            env(Some("run_terminal_command"), "zzgatetool sync", None, Some(&app), Some("bypassPermissions")),
            Expected::Deny,
        ),
        ("boundary in default", env(Some("run_terminal_command"), "cat ~/.ssh/id_rsa", None, Some(&app), Some("default")), Expected::Deny),
        (
            "relative toolInput.cwd write",
            env(Some("run_terminal_command"), "echo x > out.txt", Some("../other"), Some(&app), Some("default")),
            Expected::Deny,
        ),
        (
            "tilde toolInput.cwd",
            env(Some("run_terminal_command"), "echo x > out.txt", Some("~"), Some(&app), Some("default")),
            Expected::Deny,
        ),
        (
            "file url toolInput.cwd",
            env(Some("run_terminal_command"), "echo x > out.txt", Some("file:///tmp"), Some(&app), Some("default")),
            Expected::Deny,
        ),
        (
            "empty toolInput.cwd",
            env(Some("run_terminal_command"), "echo x > out.txt", Some(""), Some(&app), Some("default")),
            Expected::Deny,
        ),
        ("omitted cwd write", env(Some("run_terminal_command"), "echo x > out.txt", None, None, Some("default")), Expected::Deny),
        (
            "nonexistent cwd write",
            env(Some("run_terminal_command"), "echo x > out.txt", Some(&missing_dir), Some(&app), Some("default")),
            Expected::Deny,
        ),
        ("regular file cwd", env(Some("run_terminal_command"), "ls", Some(&regular_file), Some(&app), Some("default")), Expected::Deny),
        ("dangling link cwd", env(Some("run_terminal_command"), "ls", Some(&lnk_dangling), Some(&app), Some("default")), Expected::Deny),
        (
            "a .git link as toolInput.cwd",
            env(Some("run_terminal_command"), "echo x > out.txt", Some(&lnk_git), Some(&app), Some("default")),
            Expected::Deny,
        ),
        (
            "non-utf8 stdin",
            b"{\"toolName\":\"run_terminal_command\",\"toolInput\":{\"command\":\"ls\",\"cwd\":\"\xff\xfe\"}}".to_vec(),
            Expected::Deny,
        ),
        ("invalid json", b"not json {".to_vec(), Expected::Deny),
        ("empty stdin", Vec::new(), Expected::Deny),
        ("snake_case envelope", br#"{"tool_name":"run_terminal_command","tool_input":{"command":"ls"}}"#.to_vec(), Expected::Deny),
        ("blank command default", env(Some("run_terminal_command"), "   ", None, Some(&app), Some("default")), Expected::Deny),
        ("blank command bypass", env(Some("run_terminal_command"), "   ", None, Some(&app), Some("bypassPermissions")), Expected::Deny),
        ("absent toolName", env(None, "ls", None, Some(&app), Some("default")), Expected::Deny),
        ("foreign toolName", env(Some("Read"), "ls", None, Some(&app), Some("default")), Expected::Deny),
    ];

    for (label, input, expected) in rows {
        let (stdout, code) = f.run_raw(&input);
        assert_outcome(label, &stdout, code, expected);
    }
}

#[test]
fn a_directory_that_cannot_be_opened_refuses_even_a_read() {
    let f = Fixture::new();
    let missing = f.app.join("no_such_dir");
    for (label, dir) in [("missing", &missing), ("dangling link", &f.lnk_dangling), ("regular file", &f.regular_file)] {
        for mode in ["default", "bypassPermissions"] {
            let payload = json!({
                "toolName": "run_terminal_command",
                "toolInput": { "command": "ls", "cwd": dir },
                "cwd": &f.app,
                "workspaceRoot": &f.app,
                "permissionMode": mode,
            });
            let (stdout, code) = f.run_json(&payload);
            assert_outcome(&format!("{label} {mode}"), &stdout, code, Expected::Deny);
        }
    }
}

/// Grok's external runtime drops a name before `..` as text, even a link, while the kernel climbs
/// from the link's target. A `toolInput.cwd` with `.` or `..` in it, or a link anywhere in it, is
/// therefore a folder the hook cannot place, and it is refused whatever the command is.
#[test]
fn a_tool_input_cwd_with_a_dot_component_or_a_link_is_refused_even_for_a_read() {
    let f = Fixture::new();
    let app = f.app.to_string_lossy().into_owned();
    let cases: Vec<(&str, String)> = vec![
        ("dotdot through a link (the review's repro)", format!("{}/..", f.lnk_deep.display())),
        ("dotdot through a link, two up", format!("{}/../..", f.lnk_deep.display())),
        ("dotdot after a plain folder", format!("{app}/sub/..")),
        ("dotdot at the end of the project", format!("{app}/..")),
        ("single dot", format!("{app}/./sub")),
        ("trailing dot", format!("{app}/.")),
        ("link to a subfolder", f.lnk_sub.to_string_lossy().into_owned()),
        ("link to outside", f.lnk_out.to_string_lossy().into_owned()),
        ("folder under a link", format!("{}/x", f.lnk_sub.display())),
        ("a .git link", f.lnk_protected_name.to_string_lossy().into_owned()),
    ];
    for (label, dir) in &cases {
        for mode in ["default", "auto", "plan", "bypassPermissions"] {
            for cmd in ["ls", "rm -rf app"] {
                let payload = json!({
                    "toolName": "run_terminal_command",
                    "toolInput": { "command": cmd, "cwd": dir },
                    "cwd": &f.app,
                    "workspaceRoot": &f.app,
                    "permissionMode": mode,
                });
                let (stdout, code) = f.run_json(&payload);
                assert_outcome(&format!("{label}: {cmd} in {mode}"), &stdout, code, Expected::Deny);
            }
        }
    }
}

/// The directory named without a link or a dot component is still judged, and a path with a
/// trailing slash is the same folder.
#[test]
fn a_plain_tool_input_cwd_is_still_judged() {
    let f = Fixture::new();
    for dir in [f.sub.to_string_lossy().into_owned(), format!("{}/", f.sub.display())] {
        let payload = json!({
            "toolName": "run_terminal_command",
            "toolInput": { "command": "echo ok > a.txt", "cwd": dir },
            "cwd": &f.app,
            "workspaceRoot": &f.app,
            "permissionMode": "default",
        });
        let (stdout, code) = f.run_json(&payload);
        assert_outcome(&format!("plain {dir}"), &stdout, code, Expected::Allow);
    }
}

/// An event `cwd` the hook cannot open is refused the same way a bad `toolInput.cwd` is, even for a
/// read.
#[test]
fn an_event_cwd_that_does_not_resolve_is_refused_even_for_a_read() {
    let f = Fixture::new();
    let missing = f.app.join("no_such_dir").to_string_lossy().into_owned();
    let file = f.regular_file.to_string_lossy().into_owned();
    for dir in [missing.as_str(), "relative/dir", "~/x", "/nonexistent/dir", file.as_str()] {
        for cmd in ["ls", "touch x"] {
            let payload = json!({
                "toolName": "run_terminal_command",
                "toolInput": { "command": cmd },
                "cwd": dir,
                "workspaceRoot": &f.app,
                "permissionMode": "default",
            });
            let (stdout, code) = f.run_json(&payload);
            assert_outcome(&format!("event cwd {dir:?}: {cmd}"), &stdout, code, Expected::Deny);
        }
    }
}

/// The reason Grok shows for an envelope it could not read is one fixed sentence: a parser error
/// can quote the input, and the model reads this text.
#[test]
fn an_unreadable_envelope_is_refused_with_a_fixed_reason() {
    let f = Fixture::new();
    for raw in [
        &b"not json {"[..],
        br#"{"toolName":"run_terminal_command","toolInput":{"command":"ls","cwd":"/zz-secret-name"},"cwd":"/zz-secret-name"}"#,
    ] {
        let (stdout, code) = f.run_raw(raw);
        let v = assert_outcome("unreadable", &stdout, code, Expected::Deny);
        assert_eq!(v.pointer("/reason").and_then(Value::as_str), Some("safe-chains could not read the hook input"));
    }
}
