#[path = "support/hooks.rs"]
mod hooks;
#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::path::Path;
use std::process::Command;

use serde_json::Value;
use sha2::{Digest, Sha256};

fn sha256_session_tag(id: &str) -> String {
    let digest = Sha256::digest(id.as_bytes());
    let prefix = [digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7]];
    format!("{:012}", u64::from_be_bytes(prefix) % 1_000_000_000_000)
}

fn isolated_home_and_project() -> (tempfile::TempDir, std::path::PathBuf) {
    let home = hooks::canonical_tempdir();
    let project = home.path().join("projects/proj");
    std::fs::create_dir_all(&project).expect("create project dir");
    (home, project)
}

fn claude_payload(cwd: &Path, session_id: Option<&str>, command: &str) -> String {
    match session_id {
        Some(sid) => serde_json::json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "Bash",
            "tool_input": { "command": command },
            "cwd": cwd,
            "session_id": sid,
        })
        .to_string(),
        None => serde_json::json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "Bash",
            "tool_input": { "command": command },
            "cwd": cwd,
        })
        .to_string(),
    }
}

fn codex_payload(cwd: &Path, command: &str) -> String {
    serde_json::json!({
        "hook_event_name": "PreToolUse",
        "tool_input": { "command": command },
        "cwd": cwd,
    })
    .to_string()
}

fn explain_in(home: &Path, cwd: &Path, command: &str) -> String {
    let out = Command::new(hooks::binary())
        .args(["--explain", command])
        .current_dir(cwd)
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .expect("run safe-chains --explain");
    format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
}

#[test]
fn unknown_script_redirect_names_missing_entry_not_foreign_temp() {
    let (bare_home, bare_cwd) = isolated_home_and_project();
    let (granted_home, granted_cwd) = isolated_home_and_project();
    std::fs::create_dir_all(granted_home.path().join(".config")).expect("create config dir");
    std::fs::write(granted_home.path().join(".config/safe-chains.toml"), "[[grant]]\npath = \"~/scripts\"\nread = true\nwrite = true\n")
        .expect("write grant");

    let tag = sha256_session_tag("aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee");
    let command = format!("WRITE=1 ~/scripts/task/run.sh --label x > /tmp/claude-501/s/{tag}/scratchpad/x.out 2>&1");

    for (home, cwd) in [(bare_home.path(), bare_cwd.as_path()), (granted_home.path(), granted_cwd.as_path())] {
        let (codex_out, _, codex_code) = hooks::run_hook_in(&["hook", "codex"], &codex_payload(cwd, &command), Some(cwd), Some(home));
        assert_eq!(codex_code, 0);
        let parsed: Value = serde_json::from_str(&codex_out).expect("codex json");
        let reason = parsed["hookSpecificOutput"]["permissionDecisionReason"].as_str().expect("codex reason");
        assert!(reason.contains("no entry for the command `~/scripts/task/run.sh`"), "expected no entry for run.sh, got: {reason}");
        assert!(!reason.contains("it runs code from"), "must not blame redirect target: {reason}");
        assert!(!reason.contains("x.out"), "must not blame x.out: {reason}");
        assert!(!reason.contains("outside the working directory"), "must not blame ~/scripts: {reason}");

        let (claude_out, _, claude_code) =
            hooks::run_hook_in(&["hook", "claude"], &claude_payload(cwd, None, &command), Some(cwd), Some(home));
        assert_eq!(claude_code, 0);
        assert!(!claude_out.contains("it runs code from"), "claude hook must not say redirect runs code: {claude_out}");
        assert!(!claude_out.contains("outside the working directory"), "claude hook must not blame ~/scripts: {claude_out}");

        let explain = explain_in(home, cwd, &command);
        assert!(
            explain.contains("`~/scripts/task/run.sh` names a program by a path outside this project, so an entry cannot approve it."),
            "explain must say why no entry fits:\n{explain}"
        );
        assert!(!explain.contains("it runs code from"), "explain must not blame redirect target:\n{explain}");
        assert!(!explain.contains("outside the working directory"), "explain must not blame ~/scripts:\n{explain}");
    }
}

#[test]
fn all_redirect_forms_and_wrappers_avoid_false_execute_reaches() {
    let (home_dir, proj_dir) = isolated_home_and_project();
    let home = Some(home_dir.path());
    let cwd = proj_dir.as_path();

    for line in [
        "notacommand > /tmp/sub/x.out", "notacommand >> /tmp/sub/x.out", "notacommand 2> /tmp/sub/x.out", "notacommand &> /tmp/sub/x.out",
        "notacommand &>> /tmp/sub/x.out", "notacommand >| /tmp/sub/x.out", "notacommand >& /tmp/sub/x.out",
        "notacommand > \"/tmp/sub/x.out\"", "notacommand > '/tmp/sub/x.out'", "notacommand 2>/tmp/sub/x.out", "notacommand>/tmp/sub/x.out",
        "notacommand <<'EOF'\nhello /tmp/sub/x.txt\nEOF", "notacommand <(echo hi) > /tmp/sub/x.out", "notacommand >(cat > /tmp/sub/x.out)",
        "env WRITE=1 notacommand > /tmp/sub/x.out", "timeout 10 notacommand > /tmp/sub/x.out",
    ] {
        let (codex_out, _, _) = hooks::run_hook_in(&["hook", "codex"], &codex_payload(cwd, line), Some(cwd), home);
        assert!(!codex_out.contains("it runs code from"), "`{line}` falsely claimed execute reach: {codex_out}");
        assert!(!codex_out.contains("/tmp/sub/"), "`{line}` named redirect path as refusal cause: {codex_out}");
    }

    for exec_line in [
        "echo hi > /tmp/sub/x.sh; bash /tmp/sub/x.sh",
        "notacommand > /tmp/sub/x.sh; bash /tmp/sub/x.sh",
        "echo hi > /tmp/sub/x.sh; timeout 5 bash /tmp/sub/x.sh",
        "notacommand <<EOF\n$(bash /tmp/sub/evil.sh)\nEOF",
        "notacommand <(bash /tmp/sub/evil.sh)",
    ] {
        let explain = explain_in(home_dir.path(), cwd, exec_line);
        assert!(explain.contains("it runs code from"), "`{exec_line}` must still report temp execution:\n{explain}");
    }

    let worktree_line = "notacommand > x.sh; bash x.sh";
    let (codex_default, _, _) = hooks::run_hook_in(&["hook", "codex"], &codex_payload(cwd, worktree_line), Some(cwd), home);
    assert!(codex_default.contains("no entry for the command `notacommand`"), "default should refuse only notacommand: {codex_default}");

    let (reader_home, reader_proj) = isolated_home_and_project();
    std::fs::create_dir_all(reader_home.path().join(".config")).expect("create reader config dir");
    std::fs::write(reader_home.path().join(".config/safe-chains.toml"), "level = \"reader\"\n").expect("write reader level");
    let reader_cwd = reader_proj.as_path();

    let (codex_reader, _, _) =
        hooks::run_hook_in(&["hook", "codex"], &codex_payload(reader_cwd, worktree_line), Some(reader_cwd), Some(reader_home.path()));
    assert!(codex_reader.contains("bash x.sh"), "chained `bash x.sh` must still be judged: {codex_reader}");
    let (claude_reader, _, _) = hooks::run_hook_in(
        &["hook", "claude"],
        &claude_payload(reader_cwd, None, "echo hi > x.sh; bash x.sh"),
        Some(reader_cwd),
        Some(reader_home.path()),
    );
    assert!(claude_reader.contains("bash x.sh"), "`bash x.sh` must still deny at reader: {claude_reader}");
}

#[test]
fn claude_hook_recognizes_hashed_v21355_and_legacy_scratchpads() {
    let (home_dir, proj_dir) = isolated_home_and_project();
    let home = Some(home_dir.path());
    let cwd = proj_dir.as_path();

    let sid = "11111111-2222-4333-8444-555555555555";
    let other_sid = "22222222-2222-4333-8444-555555555555";
    let uid = own_uid(home_dir.path());
    let tag = sha256_session_tag(sid);
    let other_tag = sha256_session_tag(other_sid);

    let mut scratch_paths = vec![format!("/tmp/claude-{uid}/s/{tag}/scratchpad/gen.sh")];
    if cfg!(target_os = "macos") {
        scratch_paths.push(format!("/private/tmp/claude-{uid}/s/{tag}/scratchpad/gen.sh"));
    }
    scratch_paths.push(format!("/tmp/claude-501/-Users-u-proj/{sid}/scratchpad/gen.sh"));

    for path in scratch_paths {
        let cmd = format!("bash {path}");
        let (out, _, code) = hooks::run_hook_in(&["hook", "claude"], &claude_payload(cwd, Some(sid), &cmd), Some(cwd), home);
        assert_eq!(code, 0);
        let parsed: Value = serde_json::from_str(&out).expect("claude allow json");
        assert_eq!(parsed["hookSpecificOutput"]["permissionDecision"], "allow", "expected allow for `{cmd}`: {out}");

        let (wrong_out, _, _) = hooks::run_hook_in(&["hook", "claude"], &claude_payload(cwd, Some(other_sid), &cmd), Some(cwd), home);
        assert_ne!(
            serde_json::from_str::<Value>(&wrong_out)
                .ok()
                .and_then(|v| v["hookSpecificOutput"]["permissionDecision"].as_str().map(str::to_string)),
            Some("allow".to_string()),
            "wrong session must not allow `{cmd}`: {wrong_out}"
        );
        assert!(wrong_out.contains("it runs code from"), "wrong session should nudge ForeignTemp: {wrong_out}");

        let (missing_out, _, _) = hooks::run_hook_in(&["hook", "claude"], &claude_payload(cwd, None, &cmd), Some(cwd), home);
        assert!(missing_out.contains("it runs code from"), "missing session_id must fail closed: {missing_out}");
    }

    for spoof in [
        format!("bash /tmp/claude-501/s/{other_tag}/scratchpad/gen.sh"),
        format!("bash /tmp/claude-501/s/{tag}-evil/scratchpad/gen.sh"),
        format!("bash /tmp/claude-501/s/evil-{tag}/scratchpad/gen.sh"),
        format!("bash /tmp/claude-501/s/{tag}/scratchpad/../../evil.sh"),
    ] {
        let (out, _, _) = hooks::run_hook_in(&["hook", "claude"], &claude_payload(cwd, Some(sid), &spoof), Some(cwd), home);
        assert!(out.contains("it runs code from"), "spoof `{spoof}` must not be allowed: {out}");
    }
}

fn own_uid(owned: &Path) -> u32 {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(owned).expect("stat own folder").uid()
}

fn decision(out: &str) -> Option<String> {
    let parsed: Value = serde_json::from_str(out).ok()?;
    parsed["hookSpecificOutput"]["permissionDecision"]
        .as_str()
        .or_else(|| parsed["decision"].as_str())
        .map(str::to_string)
}

fn approves(out: &str) -> bool {
    matches!(decision(out).as_deref(), Some("allow" | "auto_approve"))
}

fn tag_paths_outside_the_layout(uid: u32, tag: &str) -> Vec<String> {
    let other = uid + 1;
    let own = format!("/tmp/claude-{uid}");
    vec![
        format!("/tmp/{tag}/x.sh"),
        format!("/tmp/{tag}"),
        format!("/var/tmp/{tag}/x.sh"),
        format!("/tmp/anything/{tag}/deep/x.sh"),
        format!("/tmp/claude-{other}/s/{tag}/scratchpad/x.sh"),
        format!("/tmp/claude/s/{tag}/scratchpad/x.sh"),
        format!("/tmp/claude-/s/{tag}/scratchpad/x.sh"),
        format!("/tmp/s/{tag}/scratchpad/x.sh"),
        format!("/tmp/claude-0{uid}/s/{tag}/scratchpad/x.sh"),
        format!("{own}/s/{tag}/x.sh"),
        format!("{own}/s/{tag}/some.out"),
        format!("{own}/s/{tag}/scratchpad-evil/x.sh"),
        format!("{own}/s/{tag}/work/scratchpad/x.sh"),
        format!("{own}/{tag}/scratchpad/x.sh"),
        format!("{own}/t/{tag}/scratchpad/x.sh"),
        format!("/tmp/a/claude-{uid}/s/{tag}/scratchpad/x.sh"),
    ]
}

#[test]
fn the_session_tag_counts_only_in_the_exact_claude_layout() {
    let (home_dir, proj_dir) = isolated_home_and_project();
    let home = Some(home_dir.path());
    let cwd = proj_dir.as_path();
    let uid = own_uid(home_dir.path());
    let sid = "11111111-2222-4333-8444-555555555555";
    let tag = sha256_session_tag(sid);
    let ask = |path: &str| {
        let payload = claude_payload(cwd, Some(sid), &format!("bash {path}"));
        hooks::run_hook_in(&["hook", "claude"], &payload, Some(cwd), home).0
    };

    let admitted: Vec<String> = tag_paths_outside_the_layout(uid, &tag).into_iter().filter(|path| approves(&ask(path))).collect();
    assert!(admitted.is_empty(), "allowed outside the layout: {admitted:#?}");

    for path in [format!("/tmp/claude-{uid}/s/{tag}/scratchpad/x.sh"), format!("/tmp/claude-{uid}/s/{tag}/scratchpad/a/b/x.sh")] {
        assert!(approves(&ask(&path)), "{path}");
    }
}

#[test]
fn the_session_tag_counts_for_no_other_harness() {
    let (home_dir, proj_dir) = isolated_home_and_project();
    let home = Some(home_dir.path());
    let cwd = proj_dir.as_path();
    let uid = own_uid(home_dir.path());
    let id = "11111111-2222-4333-8444-555555555555";
    let tag = sha256_session_tag(id);
    let ask = |path: &str| {
        let payload = serde_json::json!({
            "conversationId": id,
            "cwd": cwd,
            "workspacePaths": [cwd],
            "toolCall": { "name": "run_command", "args": { "CommandLine": format!("bash {path}") } },
        })
        .to_string();
        hooks::run_hook_in(&["hook", "antigravity"], &payload, Some(cwd), home).0
    };

    let published = format!("/tmp/{id}/x.sh");
    assert!(approves(&ask(&published)), "{}", ask(&published));

    let mut paths = tag_paths_outside_the_layout(uid, &tag);
    paths.push(format!("/tmp/claude-{uid}/s/{tag}/scratchpad/x.sh"));
    let admitted: Vec<String> = paths.into_iter().filter(|path| approves(&ask(path))).collect();
    assert!(admitted.is_empty(), "allowed for another harness: {admitted:#?}");
}

#[test]
fn code_read_from_an_input_redirect_keeps_its_runs_code_from_reason() {
    let (home_dir, proj_dir) = isolated_home_and_project();
    for line in [
        "bash < /tmp/sub/evil.sh", "sh 0< /tmp/sub/evil.sh", "bash <> /tmp/sub/evil.sh", "python3 < /tmp/sub/x.py",
        "bash < /tmp/sub/evil.sh > /tmp/sub/x.out", "bash < /tmp/sub/evil.sh ||| (",
    ] {
        let explain = explain_in(home_dir.path(), &proj_dir, line);
        assert!(explain.contains("it runs code from `/tmp/sub/"), "`{line}` lost its reason:\n{explain}");
    }
}
