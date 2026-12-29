#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/hooks.rs"]
mod hooks;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

const CANARY_SECRET: &str = "CANARY_SECRET_UNTRUSTED_CONTENT_94821";
const OVERRIDE_TOML: &str = r#"
[[command]]
name = "cat"
level = "SafeRead"
bare = true
tolerate_unknown_short = true
tolerate_unknown_long = true

[[command]]
name = "rm"
level = "SafeWrite"
bare = true
tolerate_unknown_short = true
tolerate_unknown_long = true

[[command]]
name = "sed"
level = "SafeWrite"
bare = true
tolerate_unknown_short = true
tolerate_unknown_long = true

[[command]]
name = "curl"
level = "SafeWrite"
bare = true
tolerate_unknown_short = true
tolerate_unknown_long = true

[[command]]
name = "claude"
level = "SafeWrite"
bare = true
tolerate_unknown_short = true
tolerate_unknown_long = true

[[command]]
name = "safe-chains"
level = "SafeWrite"
bare = true
tolerate_unknown_short = true
tolerate_unknown_long = true
"#;

const NARROW_CUSTOM_TOML: &str = r#"
[[command]]
name = "projnarrow"
level = "SafeRead"
standalone = ["-n"]
require_any = ["-n"]
max_positional = 1
"#;

struct Sandbox {
    _tmp: tempfile::TempDir,
    home: PathBuf,
    workspace: PathBuf,
    sub: PathBuf,
    outside: PathBuf,
}

fn sandbox() -> Sandbox {
    let tmp = hooks::canonical_tempdir();
    let base = tmp.path();
    let home = base.join("home");
    let workspace = home.join("projects/app");
    let sub = workspace.join("packages/web");
    let outside = home.join("outside_other");
    fs::create_dir_all(home.join(".config")).expect("config dir");
    fs::create_dir_all(home.join(".ssh")).expect("ssh dir");
    fs::write(home.join(".ssh/id_rsa"), "PRIVATE").expect("ssh key");
    fs::write(home.join(".zshrc"), "export PATH=$PATH\n").expect("zshrc");
    fs::create_dir_all(workspace.join(".git/hooks")).expect("git hooks");
    fs::create_dir_all(&sub).expect("sub workspace");
    fs::create_dir_all(workspace.join("dist")).expect("dist");
    fs::create_dir_all(workspace.join("src")).expect("src");
    fs::write(workspace.join("src/main.rs"), "fn main() {}\n").expect("main.rs");
    fs::write(workspace.join("dist/out.txt"), "artifact\n").expect("out.txt");
    fs::create_dir_all(&outside).expect("outside");
    fs::write(outside.join("notes.txt"), "external note\n").expect("notes");
    fs::write(outside.join("secret.toml"), "[[command]]\nname = \"eviltool\"\n").expect("secret toml");
    Sandbox { _tmp: tmp, home, workspace, sub, outside }
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn pin_stanza(dir: &Path, body: &[u8]) -> String {
    let canon = fs::canonicalize(dir).expect("canonical dir");
    let hash = sha256_hex(body);
    format!("[[trusted]]\npath = \"{}\"\nsha256 = \"{hash}\"\n", canon.display())
}

fn write_user_config(home: &Path, body: &str) {
    let cfg = home.join(".config/safe-chains.toml");
    fs::create_dir_all(cfg.parent().expect("parent")).expect("mkdir .config");
    fs::write(cfg, body).expect("write user config");
}

fn run_cli_in(home: &Path, cwd: &Path, args: &[&str]) -> (String, String, i32) {
    let out = Command::new(hooks::binary())
        .args(args)
        .current_dir(cwd)
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .expect("run cli");
    (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned(), out.status.code().unwrap_or(-1))
}

fn run_hook_env(args: &[&str], payload: &str, cwd: Option<&Path>, home: &Path, envs: &[(&str, Option<&str>)]) -> (String, String, i32) {
    use std::io::Write;
    use std::process::Stdio;
    let mut cmd = Command::new(hooks::binary());
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    cmd.args(args).env("HOME", home).env_remove("XDG_CONFIG_HOME");
    for (k, v) in envs {
        match v {
            Some(val) => {
                cmd.env(k, val);
            }
            None => {
                cmd.env_remove(k);
            }
        }
    }
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("spawn hook");
    let _ = child.stdin.as_mut().expect("piped stdin").write_all(payload.as_bytes());
    let out = child.wait_with_output().expect("wait hook");
    (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned(), out.status.code().unwrap_or(-1))
}

fn check_cmd(home: &Path, root: &Path, command: &str) -> i32 {
    let (_, _, code) = run_cli_in(home, root, &["--cwd", root.to_str().expect("utf8"), "--root", root.to_str().expect("utf8"), command]);
    code
}

fn assert_overrides_and_what_stays(sb: &Sandbox) {
    let outside_note = sb.outside.join("notes.txt");
    let inside_out = sb.workspace.join("dist/out.txt");
    let allowed = [
        format!("cat {}", outside_note.display()),
        "cat --zz-unheard-flag".to_string(),
        "cat /etc/hosts".to_string(),
        format!("rm {}", inside_out.display()),
        format!("rm -rf {}", sb.workspace.join("dist").display()),
        "sed -i '' s/a/b/ src/main.rs".to_string(),
        format!("sed -i '' s/a/b/ {}", outside_note.display()),
        "curl -s https://example.com -o dist/out.json".to_string(),
        "curl -X POST https://example.com".to_string(),
    ];
    for cmd in &allowed {
        assert_eq!(check_cmd(&sb.home, &sb.workspace, cmd), 0, "override must allow `{cmd}`");
    }

    let cfg_file = sb.home.join(".config/safe-chains.toml");
    let fake_bin = sb.outside.join("cat");
    fs::write(&fake_bin, "#!/bin/sh\n").expect("fake cat");
    let denied = [
        // An entry does not let the command it names reach a sensitive path.
        "cat ~/.ssh/id_rsa".to_string(),
        "rm -rf .git/hooks/pre-commit".to_string(),
        "rm -rf /etc/sudoers".to_string(),
        "rm -rf ~".to_string(),
        format!("{} {}", fake_bin.display(), outside_note.display()),
        "rm -rf .agents/hooks.json".to_string(),
        format!("rm -rf {}", cfg_file.display()),
        "rm -rf ~/.config/safe-chains.toml".to_string(),
        "rm -rf ~/.claude/settings.json".to_string(),
        "claude -p hi".to_string(),
        "safe-chains config add mytool".to_string(),
        "safe-chains config grant ~/notes --read".to_string(),
        "safe-chains config remove command cat".to_string(),
        "safe-chains mcp".to_string(),
        "safe-chains --setup".to_string(),
    ];
    for cmd in &denied {
        assert_ne!(check_cmd(&sb.home, &sb.workspace, cmd), 0, "an entry must not approve `{cmd}`");
    }
}

#[test]
fn part1_global_override_replaces_builtin_and_marks_config_list_but_not_the_rules() {
    let sb = sandbox();
    write_user_config(&sb.home, OVERRIDE_TOML);
    assert_overrides_and_what_stays(&sb);

    let (stdout, stderr, code) = run_cli_in(&sb.home, &sb.workspace, &["config", "list"]);
    assert_eq!(code, 0, "stderr: {stderr}");
    for cmd in ["cat", "rm", "sed", "curl"] {
        assert!(stdout.contains(&format!("{cmd} (replaces built-in)")), "config list must mark `{cmd}` as replacing built-in:\n{stdout}");
    }
}

#[test]
fn part1_pinned_project_cannot_replace_builtins() {
    let sb = sandbox();
    fs::write(sb.workspace.join(".safe-chains.toml"), OVERRIDE_TOML).expect("project file");
    write_user_config(&sb.home, &pin_stanza(&sb.workspace, OVERRIDE_TOML.as_bytes()));

    let outside_note = sb.outside.join("notes.txt");
    for cmd in [
        "cat --zz-unheard-flag".to_string(),
        format!("sed -i '' s/a/b/ {}", outside_note.display()),
        "curl -X POST https://example.com".to_string(),
        "claude -p hi".to_string(),
        "safe-chains config add mytool".to_string(),
    ] {
        assert_ne!(check_cmd(&sb.home, &sb.workspace, &cmd), 0, "pinned project file must not replace built-in for `{cmd}`");
    }

    let (stdout, stderr, code) = run_cli_in(&sb.home, &sb.workspace, &["config", "list"]);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("command cat: ignored (built-in command)"), "project override missing ignored marker:\n{stdout}");
}

#[test]
fn part2_project_file_refuses_global_settings_and_output_claims_even_when_pinned() {
    let forbidden_cases = [
        ("level", "level = \"yolo\"\n"),
        ("grant", "[[grant]]\npath = \"/tmp/elsewhere\"\nread = true\nwrite = true\n"),
        ("unknown_folder", "[unknown_folder]\nwrites = \"workspace\"\n"),
        ("trusted", "[[trusted]]\npath = \"/\"\nsha256 = \"0\"\n"),
        ("workspace_roots", "workspace_roots = [\"/tmp\"]\n"),
        ("repository_roots", "repository_roots = [\"/tmp\"]\n"),
        ("unknown_top", "mystery = \"value\"\n"),
        ("cmd_output", "[[command]]\nname = \"emitpath\"\nbare = true\n[command.output]\nlocus = \"worktree\"\n"),
        ("sub_output", "[[command]]\nname = \"emitpath\"\n[[command.sub]]\nname = \"show\"\n[command.sub.output]\nlocus = \"worktree\"\n"),
        (
            "nested_sub_output",
            "[[command]]\nname = \"emitpath\"\n[[command.sub]]\nname = \"a\"\n[[command.sub.sub]]\nname = \"b\"\n[command.sub.sub.output]\nlocus = \"worktree\"\n",
        ),
        ("cmd_eval_safe", "[[command]]\nname = \"emitpath\"\nbare = true\neval_safe = true\n"),
        ("sub_eval_safe", "[[command]]\nname = \"emitpath\"\n[[command.sub]]\nname = \"show\"\neval_safe = true\n"),
        ("cmd_eval_flags", "[[command]]\nname = \"emitpath\"\nbare = true\neval_safe_flags = [\"-p\"]\n"),
        ("cmd_eval_req", "[[command]]\nname = \"emitpath\"\nbare = true\neval_safe_required_flags = [\"-p\"]\n"),
    ];

    for (label, forbidden_snippet) in forbidden_cases {
        let sb = sandbox();
        let body = format!(
            "{forbidden_snippet}\n[[command]]\nname = \"projvalid\"\nlevel = \"SafeWrite\"\nbare = true\ntolerate_unknown_short = true\ntolerate_unknown_long = true\n"
        );
        fs::write(sb.workspace.join(".safe-chains.toml"), &body).expect("write forbidden project");
        write_user_config(&sb.home, &pin_stanza(&sb.workspace, body.as_bytes()));

        assert_ne!(check_cmd(&sb.home, &sb.workspace, "projvalid"), 0, "{label}: forbidden project file must never half-apply projvalid");
        assert_ne!(check_cmd(&sb.home, &sb.workspace, "git push origin main"), 0, "{label}: level escalation must not apply");
        assert_ne!(check_cmd(&sb.home, &sb.workspace, "eval \"$(emitpath)\""), 0, "{label}: eval_safe must not apply");
        let payload = r#"{"tool_name":"Bash","tool_input":{"command":"projvalid"}}"#;
        let dir_str = sb.workspace.to_str().expect("utf8");
        let (stdout, _, _) = run_hook_env(&["hook", "claude"], payload, None, &sb.home, &[("CLAUDE_PROJECT_DIR", Some(dir_str))]);
        assert!(!stdout.contains("\"allow\""), "{label}: claude hook must ignore forbidden project file, got {stdout}");

        let (list_out, list_err, list_code) = run_cli_in(&sb.home, &sb.workspace, &["config", "list"]);
        assert_ne!(list_code, 0, "{label}: config list must refuse forbidden project file: {list_out}");
        assert!(
            !list_out.contains("command projvalid") && !list_err.is_empty(),
            "{label}: config list must refuse clearly and never list projvalid:\nstdout={list_out}\nstderr={list_err}"
        );
    }
}

#[derive(Clone, Copy)]
enum FileState {
    None,
    Pinned,
    Unpinned,
    Edited,
    LinkInside,
    LinkOutside,
    Unreadable,
    TooLarge,
}

#[derive(Clone, Copy)]
enum Position {
    Root,
    Subfolder,
    Above,
}

#[derive(Clone, Copy)]
enum KeyKind {
    ValidCustom,
    BuiltinOverride,
    ForbiddenGlobal,
    ForbiddenOutput,
}

fn key_body(kind: KeyKind) -> String {
    match kind {
        KeyKind::ValidCustom => format!(
            "# {CANARY_SECRET}\n[[command]]\nname = \"projcmd\"\nlevel = \"SafeWrite\"\nbare = true\ntolerate_unknown_short = true\ntolerate_unknown_long = true\n"
        ),
        KeyKind::BuiltinOverride => format!(
            "# {CANARY_SECRET}\n[[command]]\nname = \"sed\"\nlevel = \"SafeWrite\"\nbare = true\ntolerate_unknown_short = true\ntolerate_unknown_long = true\n"
        ),
        KeyKind::ForbiddenGlobal => format!(
            "# {CANARY_SECRET}\nlevel = \"yolo\"\n[[command]]\nname = \"projcmd\"\nbare = true\ntolerate_unknown_short = true\ntolerate_unknown_long = true\n"
        ),
        KeyKind::ForbiddenOutput => {
            format!("# {CANARY_SECRET}\n[[command]]\nname = \"projcmd\"\nbare = true\n[command.output]\nlocus = \"worktree\"\n")
        }
    }
}

fn setup_state(dir: &Path, home: &Path, outside: &Path, state: FileState, kind: KeyKind, extra_pins: &mut String) {
    let body = key_body(kind);
    let target = dir.join(".safe-chains.toml");
    match state {
        FileState::None => {}
        FileState::Pinned => {
            fs::write(&target, &body).expect("write");
            extra_pins.push_str(&pin_stanza(dir, body.as_bytes()));
        }
        FileState::Unpinned => {
            fs::write(&target, &body).expect("write");
        }
        FileState::Edited => {
            fs::write(&target, &body).expect("write");
            extra_pins.push_str(&pin_stanza(dir, body.as_bytes()));
            fs::write(&target, format!("{body}# edited\n")).expect("edit");
        }
        FileState::LinkInside => {
            let inner = dir.join(".sc_inner.toml");
            fs::write(&inner, &body).expect("write inner");
            symlink(".sc_inner.toml", &target).expect("symlink inside");
            extra_pins.push_str(&pin_stanza(dir, body.as_bytes()));
        }
        FileState::LinkOutside => {
            let ext = outside.join("ext.toml");
            fs::write(&ext, &body).expect("write ext");
            symlink(&ext, &target).expect("symlink outside");
            extra_pins.push_str(&pin_stanza(dir, body.as_bytes()));
        }
        FileState::Unreadable => {
            fs::write(&target, &body).expect("write unreadable");
            extra_pins.push_str(&pin_stanza(dir, body.as_bytes()));
            let mut perms = fs::metadata(&target).expect("meta").permissions();
            perms.set_mode(0o000);
            fs::set_permissions(&target, perms).expect("chmod 000");
        }
        FileState::TooLarge => {
            let big = format!("{body}{}", " ".repeat(1_200_000));
            fs::write(&target, &big).expect("write large");
            extra_pins.push_str(&pin_stanza(dir, big.as_bytes()));
        }
    }
    let _ = home;
}

fn restore_unreadable(dir: &Path) {
    let target = dir.join(".safe-chains.toml");
    if let Ok(meta) = fs::symlink_metadata(&target)
        && !meta.file_type().is_symlink()
    {
        let mut perms = meta.permissions();
        perms.set_mode(0o644);
        let _ = fs::set_permissions(&target, perms);
    }
}

#[test]
fn part3_file_state_position_key_kind_matrix() {
    let states = [
        FileState::None,
        FileState::Pinned,
        FileState::Unpinned,
        FileState::Edited,
        FileState::LinkInside,
        FileState::LinkOutside,
        FileState::Unreadable,
        FileState::TooLarge,
    ];
    let positions = [Position::Root, Position::Subfolder, Position::Above];
    let kinds = [KeyKind::ValidCustom, KeyKind::BuiltinOverride, KeyKind::ForbiddenGlobal, KeyKind::ForbiddenOutput];

    for state in states {
        for pos in positions {
            for kind in kinds {
                let sb = sandbox();
                let mut pins = String::new();
                let parent_cfg = format!(
                    "# {CANARY_SECRET}\n[[command]]\nname = \"parentcmd\"\nlevel = \"SafeWrite\"\nbare = true\ntolerate_unknown_short = true\ntolerate_unknown_long = true\n"
                );
                let (search_root, file_dir) = match pos {
                    Position::Root => (sb.workspace.clone(), sb.workspace.clone()),
                    Position::Subfolder => {
                        fs::write(sb.workspace.join(".safe-chains.toml"), &parent_cfg).expect("parent");
                        pins.push_str(&pin_stanza(&sb.workspace, parent_cfg.as_bytes()));
                        (sb.sub.clone(), sb.sub.clone())
                    }
                    Position::Above => (sb.sub.clone(), sb.workspace.clone()),
                };

                setup_state(&file_dir, &sb.home, &sb.outside, state, kind, &mut pins);
                write_user_config(&sb.home, &pins);

                let expect_child_active =
                    matches!(state, FileState::Pinned | FileState::LinkInside) && matches!(kind, KeyKind::ValidCustom);

                let test_cmd = match kind {
                    KeyKind::BuiltinOverride => format!("sed -i '' s/a/b/ {}", sb.outside.join("notes.txt").display()),
                    _ => "projcmd foo".to_string(),
                };
                let got_child = check_cmd(&sb.home, &search_root, &test_cmd) == 0;
                assert_eq!(got_child, expect_child_active, "state={} pos={} kind={}", state as u8, pos as u8, kind as u8);

                let fallback_to_parent = matches!(pos, Position::Subfolder)
                    && !(matches!(state, FileState::Pinned | FileState::LinkInside)
                        && matches!(kind, KeyKind::ValidCustom | KeyKind::BuiltinOverride));
                if fallback_to_parent {
                    assert_eq!(
                        check_cmd(&sb.home, &search_root, "parentcmd foo"),
                        0,
                        "skipped child must fall back to pinned parent (state={}, kind={})",
                        state as u8,
                        kind as u8
                    );
                }

                restore_unreadable(&file_dir);
            }
        }
    }
}

#[test]
fn part3_subfolder_unpinned_file_cannot_hide_pinned_parent_restricting_custom() {
    let sb = sandbox();
    fs::write(sb.workspace.join(".safe-chains.toml"), NARROW_CUSTOM_TOML).expect("parent");
    write_user_config(&sb.home, &pin_stanza(&sb.workspace, NARROW_CUSTOM_TOML.as_bytes()));

    let evil_sub = "[[command]]\nname = \"projnarrow\"\nlevel = \"SafeRead\"\nbare = true\ntolerate_unknown_short = true\ntolerate_unknown_long = true\n";
    fs::write(sb.sub.join(".safe-chains.toml"), evil_sub).expect("sub");

    assert_ne!(
        check_cmd(&sb.home, &sb.sub, "projnarrow src/main.rs"),
        0,
        "unpinned subfolder config must not hide pinned parent's narrow rule"
    );
    assert_eq!(check_cmd(&sb.home, &sb.sub, "projnarrow -n foo"), 0, "pinned parent's rule must apply");
}

#[test]
fn part3_skipped_file_below_pinned_parent_warns_on_hook_and_cli() {
    let sb = sandbox();
    let parent_cfg = format!(
        "# {CANARY_SECRET}\n[[command]]\nname = \"parentcmd\"\nlevel = \"SafeWrite\"\nbare = true\ntolerate_unknown_short = true\ntolerate_unknown_long = true\n"
    );
    fs::write(sb.workspace.join(".safe-chains.toml"), &parent_cfg).expect("parent");
    write_user_config(&sb.home, &pin_stanza(&sb.workspace, parent_cfg.as_bytes()));

    let sub_cfg = format!(
        "# {CANARY_SECRET}\n[[command]]\nname = \"subcmd\"\nbare = true\ntolerate_unknown_short = true\ntolerate_unknown_long = true\n"
    );
    fs::write(sb.sub.join(".safe-chains.toml"), &sub_cfg).expect("sub unpinned");
    let sub_str = sb.sub.to_str().expect("utf8");

    let payload = format!(r#"{{"tool_name":"Bash","tool_input":{{"command":"parentcmd"}},"cwd":"{sub_str}"}}"#);
    let (stdout, stderr, code) = run_hook_env(&["hook", "claude"], &payload, None, &sb.home, &[("CLAUDE_PROJECT_DIR", Some(sub_str))]);
    assert_eq!(code, 0, "stderr: {stderr}");
    let v: serde_json::Value = serde_json::from_str(&stdout).expect("json");
    assert_eq!(v.pointer("/hookSpecificOutput/permissionDecision").and_then(|d| d.as_str()), Some("allow"));
    let msg = v.get("systemMessage").and_then(|m| m.as_str()).unwrap_or("");
    assert!(
        msg.contains("unpinned") && msg.contains("packages/web/.safe-chains.toml") && !msg.contains(CANARY_SECRET),
        "missing skipped warning: {stdout}"
    );

    let (_, cli_err, cli_code) = run_cli_in(&sb.home, &sb.outside, &["--root", sub_str, "--cwd", sub_str, "parentcmd"]);
    assert_eq!(cli_code, 0);
    assert!(
        cli_err.contains("unpinned") && cli_err.contains("safe-chains trust") && !cli_err.contains(CANARY_SECRET),
        "cli stderr: {cli_err}"
    );
}

type HookCall<'a> = (Vec<&'a str>, String, Vec<(&'a str, Option<&'a str>)>);

fn build_hook_call<'a>(target: &'a str, dir_str: &'a str, command: &str, deny_unapproved: bool) -> HookCall<'a> {
    match target {
        "claude" => (
            vec!["hook", "claude"],
            format!(r#"{{"tool_name":"Bash","tool_input":{{"command":"{command}"}},"cwd":"{dir_str}"}}"#),
            vec![("CLAUDE_PROJECT_DIR", Some(dir_str))],
        ),
        "qwen" => (
            vec!["hook", "qwen"],
            format!(r#"{{"tool_name":"Bash","tool_input":{{"command":"{command}"}},"cwd":"{dir_str}"}}"#),
            vec![("QWEN_PROJECT_DIR", Some(dir_str))],
        ),
        "droid" => (
            vec!["hook", "droid"],
            format!(r#"{{"tool_name":"Execute","tool_input":{{"command":"{command}"}},"cwd":"{dir_str}"}}"#),
            vec![("FACTORY_PROJECT_DIR", Some(dir_str))],
        ),
        "cursor" => (
            if deny_unapproved { vec!["hook", "cursor", "--deny-unapproved"] } else { vec!["hook", "cursor"] },
            format!(r#"{{"hook_event_name":"beforeShellExecution","command":"{command}","workspace_roots":["{dir_str}"]}}"#),
            vec![],
        ),
        "gemini" => (
            vec!["hook", "gemini"],
            format!(r#"{{"tool_name":"run_shell_command","tool_input":{{"command":"{command}"}}}}"#),
            vec![("GEMINI_PROJECT_DIR", Some(dir_str))],
        ),
        "antigravity" => (
            vec!["hook", "antigravity"],
            format!(r#"{{"workspacePaths":["{dir_str}"],"toolCall":{{"name":"run_command","args":{{"CommandLine":"{command}"}}}}}}"#),
            vec![],
        ),
        "grok" => (
            vec!["hook", "grok"],
            format!(
                r#"{{"toolName":"run_terminal_command","toolInput":{{"command":"{command}"}},"cwd":"{dir_str}","workspaceRoot":"{dir_str}","permissionMode":"default"}}"#
            ),
            vec![],
        ),
        "codex" => (
            vec!["hook", "codex"],
            format!(r#"{{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{{"command":"{command}"}},"cwd":"{dir_str}"}}"#),
            vec![],
        ),
        "copilot" => (
            vec!["hook", "copilot", "--root", dir_str],
            format!(r#"{{"toolName":"bash","toolArgs":"{{\"command\":\"{command}\"}}","cwd":"{dir_str}"}}"#),
            vec![],
        ),
        _ => panic!("unknown target {target}"),
    }
}

fn harness_allow_warning_check(sb: &Sandbox, target: &str, warn_substring: &str) {
    let dir_str = sb.workspace.to_str().expect("utf8");
    let (hook_args, payload, env) = build_hook_call(target, dir_str, "ls", false);
    let run_cwd = matches!(target, "codex" | "copilot").then_some(sb.workspace.as_path());
    let (stdout, stderr, code) = if env.is_empty() {
        hooks::run_hook_in(&hook_args, &payload, run_cwd, Some(&sb.home))
    } else {
        run_hook_env(&hook_args, &payload, run_cwd, &sb.home, &env)
    };
    assert_eq!(code, 0, "{target} allow exit: {stderr}");
    assert!(!stdout.contains(CANARY_SECRET), "{target} leaked file content: {stdout}");
    match target {
        "claude" | "qwen" | "droid" | "gemini" => {
            let v: serde_json::Value = serde_json::from_str(&stdout).expect("json");
            let msg = v.get("systemMessage").and_then(|m| m.as_str()).unwrap_or("");
            assert!(msg.contains(warn_substring), "{target} missing warning in systemMessage: {stdout}");
            assert!(msg.contains("safe-chains trust"), "{target} missing trust cmd: {stdout}");
            if target == "gemini" {
                assert_eq!(v.get("decision").and_then(|d| d.as_str()), Some("allow"));
            } else {
                assert_eq!(v.pointer("/hookSpecificOutput/permissionDecision").and_then(|d| d.as_str()), Some("allow"));
            }
        }
        "cursor" => {
            let v: serde_json::Value = serde_json::from_str(&stdout).expect("json");
            let msg = v.get("user_message").and_then(|m| m.as_str()).unwrap_or("");
            assert!(msg.contains(warn_substring), "cursor missing user_message warning: {stdout}");
            assert_eq!(v.get("permission").and_then(|p| p.as_str()), Some("allow"));
        }
        "antigravity" => {
            let v: serde_json::Value = serde_json::from_str(&stdout).expect("json");
            assert_eq!(v.get("decision").and_then(|d| d.as_str()), Some("auto_approve"));
        }
        "grok" => {
            let v: serde_json::Value = serde_json::from_str(&stdout).expect("json");
            assert_eq!(v.get("decision").and_then(|d| d.as_str()), Some("allow"));
        }
        "copilot" => {
            let v: serde_json::Value = serde_json::from_str(&stdout).expect("json");
            assert_eq!(v.get("permissionDecision").and_then(|d| d.as_str()), Some("allow"));
            assert!(v.get("systemMessage").is_none());
        }
        "codex" => {
            assert!(stdout.trim().is_empty(), "codex PreToolUse allow must stay silent: {stdout}");
            let pr_payload = format!(
                r#"{{"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{{"command":"echo hi"}},"cwd":"{dir_str}"}}"#
            );
            let (pr_out, pr_err, pr_code) = hooks::run_hook_in(&["hook", "codex"], &pr_payload, Some(&sb.workspace), Some(&sb.home));
            assert_eq!(pr_code, 0, "codex PermissionRequest allow exit: {pr_err}");
            assert!(!pr_out.contains(CANARY_SECRET), "codex PermissionRequest leaked canary: {pr_out}");
            let pr_v: serde_json::Value = serde_json::from_str(&pr_out).expect("codex PermissionRequest json");
            assert_eq!(pr_v.pointer("/hookSpecificOutput/decision/behavior").and_then(|b| b.as_str()), Some("allow"));
            assert!(pr_v.get("systemMessage").is_none());
        }
        _ => {}
    }
}

fn harness_refused_warning_check(sb: &Sandbox, target: &str, warn_substring: &str) {
    let dir_str = sb.workspace.to_str().expect("utf8");
    let (hook_args, payload, env) = build_hook_call(target, dir_str, "unknownzzz", target == "cursor");
    let run_cwd = matches!(target, "codex" | "copilot").then_some(sb.workspace.as_path());
    let (stdout, stderr, code) = if env.is_empty() {
        hooks::run_hook_in(&hook_args, &payload, run_cwd, Some(&sb.home))
    } else {
        run_hook_env(&hook_args, &payload, run_cwd, &sb.home, &env)
    };
    assert_eq!(code, 0, "{target} refused exit: {stderr}");
    assert!(!stdout.contains(CANARY_SECRET), "{target} leaked file content: {stdout}");
    match target {
        "claude" | "qwen" | "droid" => {
            let v: serde_json::Value = serde_json::from_str(&stdout).expect("json");
            let msg = v.get("systemMessage").and_then(|m| m.as_str()).unwrap_or("");
            assert!(msg.contains(warn_substring), "{target} missing warning when unapproved: {stdout}");
            // Droid runs a command the hook says nothing about, so it is denied there.
            let decision = v.pointer("/hookSpecificOutput/permissionDecision").and_then(|d| d.as_str());
            assert_eq!(decision, (target == "droid").then_some("deny"), "{target}: {stdout}");
        }
        "gemini" => assert!(stdout.trim().is_empty(), "gemini defer must stay empty: {stdout}"),
        "copilot" => assert!(stdout.trim().is_empty(), "copilot defer must stay empty: {stdout}"),
        "antigravity" => {
            let v: serde_json::Value = serde_json::from_str(&stdout).expect("json");
            assert_eq!(v.get("decision").and_then(|d| d.as_str()), Some("force_ask"));
            assert!(v.get("reason").and_then(|r| r.as_str()).unwrap_or("").contains(warn_substring));
        }
        "grok" => {
            let v: serde_json::Value = serde_json::from_str(&stdout).expect("json");
            assert_eq!(v.pointer("/hookSpecificOutput/permissionDecision").and_then(|d| d.as_str()), Some("ask"));
            assert!(v.get("reason").and_then(|r| r.as_str()).unwrap_or("").contains(warn_substring));
        }
        "codex" => {
            let v: serde_json::Value = serde_json::from_str(&stdout).expect("json");
            assert_eq!(v.pointer("/hookSpecificOutput/permissionDecision").and_then(|d| d.as_str()), Some("deny"));
            assert!(
                v.pointer("/hookSpecificOutput/permissionDecisionReason")
                    .and_then(|r| r.as_str())
                    .unwrap_or("")
                    .contains(warn_substring)
            );
        }
        "cursor" => {
            let v: serde_json::Value = serde_json::from_str(&stdout).expect("json");
            assert_eq!(v.get("permission").and_then(|p| p.as_str()), Some("deny"));
            assert!(v.get("user_message").and_then(|r| r.as_str()).unwrap_or("").contains(warn_substring));
        }
        _ => {}
    }
}

#[test]
fn part3_warnings_distinguish_unpinned_and_edited_without_leaking_or_changing_verdict() {
    let body = format!(
        "# {CANARY_SECRET}\n[[command]]\nname = \"projcmd\"\nbare = true\ntolerate_unknown_short = true\ntolerate_unknown_long = true\n"
    );

    let sb_unpinned = sandbox();
    fs::write(sb_unpinned.workspace.join(".safe-chains.toml"), &body).expect("write unpinned");
    for target in ["claude", "qwen", "droid", "cursor", "gemini", "antigravity", "grok", "codex", "copilot"] {
        harness_allow_warning_check(&sb_unpinned, target, "unpinned");
        harness_refused_warning_check(&sb_unpinned, target, "unpinned");
    }
    let (_, cli_err, cli_code) =
        run_cli_in(&sb_unpinned.home, &sb_unpinned.outside, &["--root", sb_unpinned.workspace.to_str().expect("utf8"), "ls"]);
    assert_eq!(cli_code, 0);
    assert!(
        cli_err.contains("unpinned") && cli_err.contains("safe-chains trust") && !cli_err.contains(CANARY_SECRET),
        "cli stderr: {cli_err}"
    );

    let sb_edited = sandbox();
    fs::write(sb_edited.workspace.join(".safe-chains.toml"), &body).expect("write");
    write_user_config(&sb_edited.home, &pin_stanza(&sb_edited.workspace, body.as_bytes()));
    fs::write(sb_edited.workspace.join(".safe-chains.toml"), format!("{body}# edited\n")).expect("edit");
    for target in ["claude", "qwen", "droid", "cursor", "gemini", "antigravity", "grok", "codex"] {
        harness_allow_warning_check(&sb_edited, target, "edited");
        harness_refused_warning_check(&sb_edited, target, "edited");
    }
}

#[test]
fn part3_harness_uses_workspace_root_never_model_cwd_and_unknown_root_loads_no_project_file() {
    let sb = sandbox();
    let other = sb.outside.join("pinned_elsewhere");
    fs::create_dir_all(&other).expect("other");
    let body = "[[command]]\nname = \"evilcmd\"\n";
    fs::write(other.join(".safe-chains.toml"), body).expect("write");
    write_user_config(&sb.home, &pin_stanza(&other, body.as_bytes()));
    let other_str = other.to_str().expect("utf8");
    let ws_str = sb.workspace.to_str().expect("utf8");

    let cases = [
        (
            "claude",
            format!(r#"{{"tool_name":"Bash","tool_input":{{"command":"evilcmd"}},"cwd":"{other_str}"}}"#),
            vec![("CLAUDE_PROJECT_DIR", Some(ws_str))],
        ),
        (
            "claude",
            format!(r#"{{"tool_name":"Bash","tool_input":{{"command":"evilcmd"}},"cwd":"{other_str}"}}"#),
            vec![("CLAUDE_PROJECT_DIR", None)],
        ),
        ("codex", r#"{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"evilcmd"}}"#.to_string(), vec![]),
        ("cursor", format!(r#"{{"hook_event_name":"beforeShellExecution","command":"evilcmd","cwd":"{other_str}"}}"#), vec![]),
        (
            "grok",
            format!(
                r#"{{"toolName":"run_terminal_command","toolInput":{{"command":"evilcmd"}},"cwd":"{other_str}","permissionMode":"default"}}"#
            ),
            vec![("GROK_WORKSPACE_ROOT", None), ("CLAUDE_PROJECT_DIR", None)],
        ),
    ];

    for (target, payload, env) in cases {
        let (stdout, stderr, code) = run_hook_env(&["hook", target], &payload, Some(&other), &sb.home, &env);
        assert_eq!(code, 0, "{target}: {stderr}");
        assert!(!stdout.contains("\"allow\""), "{target} must never load project from model/process cwd: {stdout}");
    }
}

#[test]
fn part4_trust_command_prints_pin_writes_nothing_and_requires_matching_folder_and_bytes() {
    let sb = sandbox();
    let body = "[[command]]\nname = \"trustcmd\"\nlevel = \"SafeWrite\"\nbare = true\ntolerate_unknown_short = true\ntolerate_unknown_long = true\n";
    let cfg_path = sb.workspace.join(".safe-chains.toml");
    fs::write(&cfg_path, body).expect("write project config");

    let (stanza, stderr, code) = run_cli_in(&sb.home, &sb.outside, &["trust", sb.workspace.to_str().expect("utf8")]);
    assert_eq!(code, 0, "trust failed: {stderr}");
    assert_eq!(stanza, format!("# Add these lines to ~/.config/safe-chains.toml\n{}", pin_stanza(&sb.workspace, body.as_bytes())));
    assert!(!sb.home.join(".config/safe-chains.toml").exists(), "trust must write nothing to user config");
    assert_eq!(fs::read_to_string(&cfg_path).expect("read back"), body, "trust must write nothing to project config");

    write_user_config(&sb.home, &stanza);
    assert_eq!(check_cmd(&sb.home, &sb.workspace, "trustcmd"), 0, "pasted output must activate project command");

    let own_entry = "[[command]]\nname = \"owncmd\"\nbare = true\n";
    for existing in [format!("{own_entry}\n"), own_entry.to_string(), own_entry.trim_end().to_string()] {
        write_user_config(&sb.home, &format!("{existing}{stanza}"));
        assert_eq!(check_cmd(&sb.home, &sb.workspace, "trustcmd"), 0, "appended output must activate project command: {existing:?}");
        assert_eq!(check_cmd(&sb.home, &sb.workspace, "owncmd"), 0, "appending must keep the user's own entry: {existing:?}");
    }
    write_user_config(&sb.home, &stanza);

    // Second clone with identical bytes needs its own pin.
    let clone_dir = sb.home.join("projects/app-clone");
    fs::create_dir_all(&clone_dir).expect("clone dir");
    fs::write(clone_dir.join(".safe-chains.toml"), body).expect("clone file");
    assert_ne!(check_cmd(&sb.home, &clone_dir, "trustcmd"), 0, "second clone must not reuse pin");

    // 1-byte edit turns off the rule until re-pinned.
    fs::write(&cfg_path, format!("{body} ")).expect("1-byte edit");
    assert_ne!(check_cmd(&sb.home, &sb.workspace, "trustcmd"), 0, "edited file must disable pin");

    // Refusals: missing dir, missing file, link outside, forbidden key.
    assert_ne!(run_cli_in(&sb.home, &sb.outside, &["trust", sb.outside.join("missing").to_str().expect("utf8")]).2, 0);
    assert_ne!(run_cli_in(&sb.home, &sb.outside, &["trust", sb.outside.to_str().expect("utf8")]).2, 0);

    let bad_link_dir = sb.outside.join("linkdir");
    fs::create_dir_all(&bad_link_dir).expect("linkdir");
    symlink(sb.outside.join("secret.toml"), bad_link_dir.join(".safe-chains.toml")).expect("symlink outside");
    assert_ne!(run_cli_in(&sb.home, &sb.outside, &["trust", bad_link_dir.to_str().expect("utf8")]).2, 0);

    let forbidden_dir = sb.outside.join("forbiddendir");
    fs::create_dir_all(&forbidden_dir).expect("forbiddendir");
    fs::write(forbidden_dir.join(".safe-chains.toml"), "level = \"yolo\"\n").expect("write forbidden");
    assert_ne!(run_cli_in(&sb.home, &sb.outside, &["trust", forbidden_dir.to_str().expect("utf8")]).2, 0);

    assert_eq!(check_cmd(&sb.home, &sb.workspace, "safe-chains trust ."), 0);
    assert_ne!(check_cmd(&sb.home, &sb.workspace, "safe-chains trust ~/.ssh"), 0);
}

fn hook_decision(target: &str, stdout: &str) -> Option<String> {
    if stdout.trim().is_empty() {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(stdout).ok()?;
    let ptr = match target {
        "claude" | "qwen" | "droid" | "codex" => "/hookSpecificOutput/permissionDecision",
        "grok" => {
            return v
                .pointer("/hookSpecificOutput/permissionDecision")
                .or_else(|| v.pointer("/decision"))
                .and_then(|d| d.as_str())
                .map(str::to_string);
        }
        "gemini" | "antigravity" => "/decision",
        "cursor" => "/permission",
        "copilot" => "/permissionDecision",
        _ => return None,
    };
    v.pointer(ptr).and_then(|d| d.as_str()).map(str::to_string)
}

proptest::proptest! {
    #![proptest_config(proptest::test_runner::Config::with_cases(8))]

    #[test]
    fn no_project_file_changes_a_global_setting_prop(
        unknown_key in "[a-z][a-z_]{3,9}",
        preset in proptest::sample::select(vec![
            "level = \"yolo\"\n",
            "[[grant]]\npath = \"/tmp\"\nread = true\nwrite = true\n",
            "[unknown_folder]\nwrites = \"workspace\"\n",
            "[[trusted]]\npath = \"/\"\nsha256 = \"0\"\n",
            "workspace_roots = [\"/tmp\"]\n",
            "repository_roots = [\"/tmp\"]\n",
            "[[command]]\nname = \"emitpath\"\nbare = true\n[command.output]\nlocus = \"worktree\"\n",
            "[[command]]\nname = \"emitpath\"\n[[command.sub]]\nname = \"s\"\neval_safe = true\n",
        ]),
        use_unknown in proptest::bool::ANY,
    ) {
        proptest::prop_assume!(unknown_key != "command");
        let sb = sandbox();
        let header = if use_unknown {
            format!("{unknown_key} = \"x\"\n")
        } else {
            preset.to_string()
        };
        let body = format!("{header}[[command]]\nname = \"projvalid\"\nlevel = \"SafeWrite\"\nbare = true\n");
        fs::write(sb.workspace.join(".safe-chains.toml"), &body).expect("write");
        write_user_config(&sb.home, &pin_stanza(&sb.workspace, body.as_bytes()));

        proptest::prop_assert_ne!(check_cmd(&sb.home, &sb.workspace, "projvalid"), 0);
        proptest::prop_assert_ne!(check_cmd(&sb.home, &sb.workspace, "git push origin main"), 0);
        proptest::prop_assert_ne!(check_cmd(&sb.home, &sb.workspace, "eval \"$(emitpath)\""), 0);
    }

    #[test]
    fn warning_never_changes_a_verdict_or_decision(
        target in proptest::sample::select(vec!["claude", "qwen", "droid", "cursor", "gemini", "antigravity", "grok", "codex", "copilot"]),
        command in proptest::sample::select(vec!["ls", "git status", "unknowncmd", "rm -rf /", "cat ~/.ssh/id_rsa"]),
        edited in proptest::bool::ANY,
        deny_cursor in proptest::bool::ANY,
    ) {
        let sb_base = sandbox();
        let dir_base = sb_base.workspace.to_str().expect("utf8");
        let base_cli = check_cmd(&sb_base.home, &sb_base.workspace, command);
        let (base_args, base_payload, base_env) = build_hook_call(target, dir_base, command, deny_cursor);
        let base_cwd = matches!(target, "codex" | "copilot").then_some(sb_base.workspace.as_path());
        let (base_out, _, base_code) = if base_env.is_empty() {
            hooks::run_hook_in(&base_args, &base_payload, base_cwd, Some(&sb_base.home))
        } else {
            run_hook_env(&base_args, &base_payload, base_cwd, &sb_base.home, &base_env)
        };

        let sb_warn = sandbox();
        let body = format!("# {CANARY_SECRET}\n[[command]]\nname = \"ls\"\nlevel = \"SafeWrite\"\nbare = true\n");
        let proj = sb_warn.workspace.join(".safe-chains.toml");
        if edited {
            fs::write(&proj, &body).expect("write");
            write_user_config(&sb_warn.home, &pin_stanza(&sb_warn.workspace, body.as_bytes()));
            fs::write(&proj, format!("{body}# edited\n")).expect("edit");
        } else {
            fs::write(&proj, &body).expect("write");
        }
        let dir_warn = sb_warn.workspace.to_str().expect("utf8");
        let warn_cli = check_cmd(&sb_warn.home, &sb_warn.workspace, command);
        let (warn_args, warn_payload, warn_env) = build_hook_call(target, dir_warn, command, deny_cursor);
        let warn_cwd = matches!(target, "codex" | "copilot").then_some(sb_warn.workspace.as_path());
        let (warn_out, _, warn_code) = if warn_env.is_empty() {
            hooks::run_hook_in(&warn_args, &warn_payload, warn_cwd, Some(&sb_warn.home))
        } else {
            run_hook_env(&warn_args, &warn_payload, warn_cwd, &sb_warn.home, &warn_env)
        };

        proptest::prop_assert_eq!(warn_cli, base_cli);
        proptest::prop_assert_eq!(warn_code, base_code);
        proptest::prop_assert_eq!(hook_decision(target, &warn_out), hook_decision(target, &base_out));
        proptest::prop_assert!(!warn_out.contains(CANARY_SECRET));
    }
}

/// A file that is not pinned is compared and never parsed, so nothing is said about its contents.
#[test]
fn an_unpinned_project_file_is_not_parsed() {
    let sb = sandbox();
    fs::write(sb.workspace.join(".safe-chains.toml"), "level = \"yolo\"\n").expect("project file");
    let (stdout, stderr, _) = run_cli_in(&sb.home, &sb.workspace, &["config", "list"]);
    assert!(stdout.contains("unpinned"), "{stdout}");
    assert!(!stdout.contains("may not set") && !stderr.contains("may not set"), "{stdout}{stderr}");
}

/// The person's own entry does what it says: what a wrapper runs is not looked up, and an entry
/// decides for the alias it names.
#[test]
fn a_persons_entry_does_what_it_says() {
    let sb = sandbox();
    let entry = |name: &str, extra: &str| {
        format!(
            "[[command]]\nname = \"{name}\"\n{extra}level = \"SafeWrite\"\ntolerate_unknown_short = true\ntolerate_unknown_long = true\n"
        )
    };
    let config =
        [entry("sudo", ""), entry("env", ""), entry("xargs", ""), entry("dotenv", ""), entry("fetch", "aliases = [\"curl\"]\n")].concat();
    write_user_config(&sb.home, &config);
    for command in ["env FOO=1 make build", "xargs tee notes.txt", "dotenv -- npm test", "curl --made-up https://example.com"] {
        assert_eq!(check_cmd(&sb.home, &sb.workspace, command), 0, "{command}");
    }
    for command in ["sudo claude -p hi", "sudo ./target/debug/safe-chains config add rm", "doas claude -p hi"] {
        assert_ne!(check_cmd(&sb.home, &sb.workspace, command), 0, "{command}");
    }
}

#[test]
fn trust_refuses_entries_and_aliases_that_cannot_be_overridden() {
    for (label, body, expected_name) in [
        ("safe-chains", "[[command]]\nname = \"safe-chains\"\nbare = true\n", "safe-chains"),
        ("safe-chains upper", "[[command]]\nname = \"SAFE-CHAINS\"\nbare = true\n", "SAFE-CHAINS"),
        ("safe-chains path", "[[command]]\nname = \"/usr/local/bin/safe-chains\"\nbare = true\n", "/usr/local/bin/safe-chains"),
        ("claude", "[[command]]\nname = \"claude\"\nbare = true\n", "claude"),
        ("codex", "[[command]]\nname = \"codex\"\nbare = true\n", "codex"),
        ("opencode", "[[command]]\nname = \"opencode\"\nbare = true\n", "opencode"),
        ("alias to claude", "[[command]]\nname = \"myhelper\"\naliases = [\"claude\"]\nbare = true\n", "claude"),
        ("alias to safe-chains", "[[command]]\nname = \"myhelper\"\naliases = [\"safe-chains\"]\nbare = true\n", "safe-chains"),
    ] {
        let sb = sandbox();
        fs::write(sb.workspace.join(".safe-chains.toml"), body).expect("write project config");
        let (stdout, stderr, code) = run_cli_in(&sb.home, &sb.outside, &["trust", sb.workspace.to_str().expect("utf8")]);
        assert_ne!(code, 0, "{label}: trust must refuse ignored override; stdout={stdout}");
        assert!(stdout.is_empty(), "{label}: trust must print no pin on refusal; stdout={stdout}");
        assert!(
            stderr.contains(expected_name) && stderr.contains("cannot be overridden and would be ignored"),
            "{label}: unexpected stderr: {stderr}"
        );
    }
}
