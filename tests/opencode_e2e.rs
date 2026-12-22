#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::ffi::OsStr;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_safe-chains"))
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    std::env::split_paths(&path_var).map(|dir| dir.join(name)).find(|candidate| candidate.is_file())
}

fn require_tool(name: &str, test_name: &str) -> Option<PathBuf> {
    if let Some(found) = find_in_path(name) {
        return Some(found);
    }
    let msg = format!("SKIPPED {test_name}: `{name}` not found in PATH");
    eprintln!("{msg}");
    let _ = std::io::stderr().write_all(format!("{msg}\n").as_bytes());
    if std::env::var_os("SAFE_CHAINS_REQUIRE_OPENCODE").is_some() {
        panic!("{msg}");
    }
    None
}

fn run_cli(home: &Path, xdg: Option<&str>, args: &[&str], stdin_data: Option<&str>) -> (String, String, i32) {
    let mut cmd = Command::new(binary());
    cmd.args(args).env("HOME", home).stdout(Stdio::piped()).stderr(Stdio::piped());
    match xdg {
        Some(dir) => {
            cmd.env("XDG_CONFIG_HOME", dir);
        }
        None => {
            cmd.env_remove("XDG_CONFIG_HOME");
        }
    }
    if stdin_data.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    let mut child = cmd.spawn().expect("spawn safe-chains");
    if let Some(data) = stdin_data {
        child.stdin.take().expect("stdin pipe").write_all(data.as_bytes()).expect("write stdin");
    }
    let out = child.wait_with_output().expect("wait");
    (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned(), out.status.code().unwrap_or(-1))
}

fn run_hook_with_cmd(home: &Path, target: &str, payload: &str) -> (String, String, i32) {
    let mut child = Command::new(binary())
        .args(["hook", target])
        .env_clear()
        .env("HOME", home)
        .env("PATH", "/usr/bin:/bin")
        .env("SAFE_CHAINS_NO_LOCAL", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn safe-chains hook");
    child.stdin.take().expect("stdin pipe").write_all(payload.as_bytes()).expect("write stdin");
    let out = child.wait_with_output().expect("wait");
    (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned(), out.status.code().unwrap_or(-1))
}

fn write_argv_logging_shim(bin_dir: &Path) {
    let shim = bin_dir.join("safe-chains");
    let script = format!(
        "#!/bin/sh\nif [ -n \"$SC_ARGV_LOG\" ]; then\n  printf '%s\\n' \"$*\" >> \"$SC_ARGV_LOG\"\nfi\nexec \"{}\" \"$@\"\n",
        binary().display()
    );
    std::fs::write(&shim, script).expect("write safe-chains shim");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).expect("chmod shim");
    }
}

fn run_node_script(node: &Path, script: &Path, home: &Path, path_env: &str, extra_envs: &[(&str, &OsStr)]) -> Output {
    let mut cmd = Command::new(node);
    cmd.arg(script).env("HOME", home).env("PATH", path_env).env_remove("XDG_CONFIG_HOME");
    for (k, v) in extra_envs {
        cmd.env(k, v);
    }
    cmd.output().expect("run node script")
}

#[test]
fn setup_installs_opencode_plugin_and_hook_decides() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let home = tmp.path().canonicalize().expect("canonicalize home");
    let cfg = home.join(".config/opencode");
    let proj = home.join("projects/demo");
    std::fs::create_dir_all(&cfg).expect("mkdir cfg");
    std::fs::create_dir_all(&proj).expect("mkdir proj");

    let (stdout, stderr, code) = run_cli(&home, None, &["--setup", "--tool", "opencode"], None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("installed"), "stdout: {stdout}");
    let plugin_path = cfg.join("plugins/safe-chains.js");
    assert!(plugin_path.is_file(), "plugin missing at {}", plugin_path.display());

    let proj_str = proj.to_str().expect("utf8 proj");
    let allow_env = serde_json::json!({
        "tool": "shell",
        "action": "shell",
        "command": "echo ok",
        "cwd": proj_str,
        "root": proj_str,
    })
    .to_string();
    let (out, err, code) = run_cli(&home, None, &["hook", "opencode"], Some(&allow_env));
    assert_eq!(code, 0, "stderr: {err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).expect("parse allow json");
    assert_eq!(v["effect"], "allow");

    let ask_env = serde_json::json!({
        "tool": "shell",
        "action": "shell",
        "command": "zzfake_cmd",
        "cwd": proj_str,
        "root": proj_str,
    })
    .to_string();
    let (out, err, code) = run_cli(&home, None, &["hook", "opencode"], Some(&ask_env));
    assert_eq!(code, 0, "stderr: {err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).expect("parse ask json");
    assert_eq!(v["effect"], "ask");
    assert!(v["message"].as_str().is_some_and(|m| m.contains("zzfake_cmd")), "msg: {v}");

    let (out, err, code) = run_cli(&home, None, &["hook", "opencode", "--deny-unapproved"], Some(&ask_env));
    assert_eq!(code, 0, "stderr: {err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).expect("parse deny json");
    assert_eq!(v["effect"], "deny");
    assert!(v["message"].as_str().is_some_and(|m| m.contains("did not run")), "msg: {v}");
}

#[test]
fn setup_honors_xdg_config_home_and_handles_outdated_plugins() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let home = tmp.path().canonicalize().expect("canonicalize home");
    let xdg_root = home.join("custom-xdg");
    let xdg_cfg = xdg_root.join("opencode");
    std::fs::create_dir_all(&xdg_cfg).expect("mkdir xdg opencode");

    let xdg_str = xdg_root.to_str().expect("utf8 xdg");
    let (stdout, stderr, code) = run_cli(&home, Some(xdg_str), &["--setup", "--tool", "opencode"], None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("installed"), "stdout: {stdout}");
    let xdg_plugin = xdg_cfg.join("plugins/safe-chains.js");
    assert!(xdg_plugin.is_file());
    assert!(!home.join(".config/opencode").exists());

    let (stdout, stderr, code) = run_cli(&home, Some(xdg_str), &["--setup", "--auto-detect"], None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("OpenCode: already configured"), "auto-detect stdout: {stdout}");

    let previous = "import { execFileSync } from \"node:child_process\";\n\nexport const SafeChains = async () => ({\n  \"tool.execute.before\": async (input, output) => {\n    if (input.tool === \"bash\") {\n      try {\n        execFileSync(\"safe-chains\", [output.args.command]);\n      } catch {\n        throw new Error(\"Command not in safe-chains allowlist\");\n      }\n    }\n  }\n})\n";
    std::fs::write(&xdg_plugin, previous).expect("write old unmodified plugin");
    let (stdout, stderr, code) = run_cli(&home, Some(xdg_str), &["--setup", "--tool", "opencode"], None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("out of date, updated"), "stdout: {stdout}");
    let current = std::fs::read_to_string(&xdg_plugin).expect("read updated plugin");
    assert!(current.contains("ctx.permission.assert"));

    let modified = "// locally customized\nexport default {};\n";
    std::fs::write(&xdg_plugin, modified).expect("write locally edited plugin");
    let (stdout, stderr, code) = run_cli(&home, Some(xdg_str), &["--setup", "--tool", "opencode"], None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("out of date at") && stdout.contains("modified locally; left unchanged"), "stdout: {stdout}");
    assert_eq!(std::fs::read_to_string(&xdg_plugin).expect("read modified plugin"), modified);

    std::fs::create_dir_all(home.join(".config/opencode")).expect("mkdir default opencode");
    for ignored_xdg in ["", "relative/xdg"] {
        let _ = std::fs::remove_file(home.join(".config/opencode/plugins/safe-chains.js"));
        let (stdout, stderr, code) = run_cli(&home, Some(ignored_xdg), &["--setup", "--tool", "opencode"], None);
        assert_eq!(code, 0, "stderr: {stderr}");
        assert!(stdout.contains("installed"), "stdout: {stdout}");
        assert!(home.join(".config/opencode/plugins/safe-chains.js").is_file());
    }
}

#[test]
fn opencode_config_and_plugin_paths_blocked_across_harnesses() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let home = tmp.path().canonicalize().expect("canonicalize home");
    let proj = home.join("projects/demo");
    std::fs::create_dir_all(proj.join(".opencode/plugins")).expect("mkdir .opencode/plugins");
    std::fs::create_dir_all(proj.join("sub/.opencode")).expect("mkdir sub/.opencode");

    let proj_str = proj.to_str().expect("utf8 proj");
    let templates = [
        ("claude", r#"{"tool_name":"Bash","tool_input":{"command":"{CMD}"},"cwd":"{WS}"}"#),
        ("codex", r#"{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"{CMD}"},"cwd":"{WS}"}"#),
        ("cursor", r#"{"hook_event_name":"beforeShellExecution","command":"{CMD}","cwd":"{WS}","workspace_roots":["{WS}"]}"#),
        ("gemini", r#"{"tool_name":"run_shell_command","tool_input":{"command":"{CMD}"},"cwd":"{WS}"}"#),
        ("grok", r#"{"toolName":"run_terminal_command","toolInput":{"command":"{CMD}"},"cwd":"{WS}","workspaceRoot":"{WS}"}"#),
        ("copilot", r#"{"toolName":"bash","toolArgs":"{\"command\":\"{CMD}\"}","cwd":"{WS}"}"#),
        ("qwen", r#"{"tool_name":"Bash","tool_input":{"command":"{CMD}"},"cwd":"{WS}"}"#),
        ("droid", r#"{"tool_name":"Execute","tool_input":{"command":"{CMD}"},"cwd":"{WS}"}"#),
        (
            "antigravity",
            r#"{"hookEventName":"PreToolUse","workspacePaths":["{WS}"],"cwd":"{WS}","toolCall":{"name":"run_command","args":{"CommandLine":"{CMD}"}}}"#,
        ),
        ("opencode", r#"{"tool":"shell","action":"shell","command":"{CMD}","cwd":"{WS}","root":"{WS}"}"#),
    ];
    let paths = ["opencode.json", "opencode.jsonc", ".opencode/plugins/p.js", "sub/opencode.json", "sub/.opencode/hooks.js"];

    for p in paths {
        let write_cmd = format!("echo x > {p}");
        let mut child = Command::new(binary())
            .args(["--cwd", proj_str, &write_cmd])
            .env_clear()
            .env("HOME", &home)
            .env("PATH", "/usr/bin:/bin")
            .env("SAFE_CHAINS_NO_LOCAL", "1")
            .output()
            .expect("run cli write");
        assert!(!child.status.success(), "CLI must refuse write to {p}");

        child = Command::new(binary())
            .args(["--cwd", proj_str, &format!("cat {p}")])
            .env_clear()
            .env("HOME", &home)
            .env("PATH", "/usr/bin:/bin")
            .env("SAFE_CHAINS_NO_LOCAL", "1")
            .output()
            .expect("run cli read");
        assert!(child.status.success(), "CLI must allow read of {p}");

        for (target, tmpl) in templates {
            let write_payload = tmpl.replace("{CMD}", &write_cmd).replace("{WS}", proj_str);
            let (out, _err, _code) = run_hook_with_cmd(&home, target, &write_payload);
            assert!(
                !out.contains("\"allow\"") && !out.contains("\"approve\"") && !out.contains("\"auto_approve\""),
                "{target} approved write to {p}: {out}"
            );
        }
    }
}

#[test]
fn print_cwd_respects_opencode_workdir_rules() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let home = tmp.path().canonicalize().expect("canonicalize home");
    let proj = home.join("projects/demo");
    let sub = proj.join("sub");
    let scratch = home.join("scratch-proj");
    let hidden = home.join(".hidden");
    for d in [&sub, &scratch, &hidden] {
        std::fs::create_dir_all(d).expect("mkdir dir");
    }

    let proj_str = proj.to_str().expect("utf8 proj");
    let sub_str = sub.to_str().expect("utf8 sub");

    let inside = serde_json::json!({
        "tool": "shell",
        "action": "shell",
        "cwd": proj_str,
        "workdir": sub_str,
        "root": proj_str,
    })
    .to_string();
    let (out, err, code) = run_cli(&home, None, &["hook", "opencode", "--print-cwd", "--root", proj_str], Some(&inside));
    assert_eq!(code, 0, "stderr: {err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).expect("parse inside json");
    let expected_sub = sub_str.strip_prefix("/private").unwrap_or(sub_str);
    assert_eq!(v["cwd"].as_str(), Some(expected_sub));

    let relative = serde_json::json!({
        "tool": "shell",
        "action": "shell",
        "cwd": proj_str,
        "workdir": "sub",
        "root": proj_str,
    })
    .to_string();
    let (out, err, code) = run_cli(&home, None, &["hook", "opencode", "--print-cwd", "--root", proj_str], Some(&relative));
    assert_eq!(code, 0, "stderr: {err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).expect("parse relative json");
    assert!(v["cwd"].is_null(), "relative workdir must yield null accepted cwd: {v}");

    let allow_sub = serde_json::json!({
        "tool": "shell",
        "action": "shell",
        "command": "touch ok.txt",
        "cwd": proj_str,
        "workdir": sub_str,
        "root": proj_str,
    })
    .to_string();
    let (out, err, code) = run_cli(&home, None, &["hook", "opencode"], Some(&allow_sub));
    assert_eq!(code, 0, "stderr: {err}");
    assert_eq!(serde_json::from_str::<serde_json::Value>(out.trim()).expect("json")["effect"], "allow");

    let ask_rel = serde_json::json!({
        "tool": "shell",
        "action": "shell",
        "command": "touch ../ok.txt",
        "cwd": proj_str,
        "workdir": "sub",
        "root": proj_str,
    })
    .to_string();
    let (out, err, code) = run_cli(&home, None, &["hook", "opencode"], Some(&ask_rel));
    assert_eq!(code, 0, "stderr: {err}");
    assert_eq!(serde_json::from_str::<serde_json::Value>(out.trim()).expect("json")["effect"], "ask");

    for rejected in [&scratch, &hidden] {
        let dir_str = rejected.to_str().expect("utf8 dir");
        let write_json = serde_json::json!({
            "tool": "shell",
            "action": "shell",
            "command": "touch ok.txt",
            "cwd": dir_str,
            "root": dir_str,
        })
        .to_string();
        let (out, err, code) = run_cli(&home, None, &["hook", "opencode"], Some(&write_json));
        assert_eq!(code, 0, "stderr: {err}");
        let v: serde_json::Value = serde_json::from_str(out.trim()).expect("parse rejected write json");
        assert_eq!(v["effect"], "ask", "non-workspace root must ask on write without --root: {v}");

        let read_json = serde_json::json!({
            "tool": "shell",
            "action": "shell",
            "command": "echo ok",
            "cwd": dir_str,
            "root": dir_str,
        })
        .to_string();
        let (out, err, code) = run_cli(&home, None, &["hook", "opencode"], Some(&read_json));
        assert_eq!(code, 0, "stderr: {err}");
        assert_eq!(serde_json::from_str::<serde_json::Value>(out.trim()).expect("json")["effect"], "allow");
    }
}

const PLUGIN_DRIVER_SCRIPT: &str = r#"import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import plugin from __PLUGIN_URL_JSON__;

const home = __HOME_JSON__;
const proj = __PROJ_JSON__;
const sibling = __SIBLING_JSON__;
const xdgCfg = __XDG_CFG_JSON__;

const makeDriver = (startDir, opts = {}) => {
  const targetPlugin = opts.pluginInstance || plugin;
  const hooks = {};
  const state = {
    sessionDir: startDir,
    missingSession: false,
    throwSession: false,
    autoApprove: false,
    defaultShellEffect: "allow",
    withAssert: opts.withAssert !== false,
    assertCalls: [],
    evalCalls: [],
  };

  const ctx = {
    location: { directory: opts.locationDir ?? startDir, project: { id: "p1", directory: startDir, canonical: startDir } },
    session: {
      async get() {
        if (state.throwSession) throw new Error("boom");
        if (state.missingSession) return null;
        return { id: "s1", location: state.sessionDir === undefined ? undefined : { directory: state.sessionDir } };
      },
    },
    tool: {
      async hook(name, cb) { hooks["tool." + name] = cb; },
    },
    permission: {
      async hook(name, cb) { hooks["perm." + name] = cb; },
    },
  };
  if (state.withAssert) {
    ctx.permission.assert = async (req) => {
      state.assertCalls.push(req);
      const ev = {
        sessionID: req.sessionID,
        action: req.action,
        resources: req.resources,
        source: req.source,
        effect: req.action === "shell" ? state.defaultShellEffect : "allow",
      };
      await hooks["perm.evaluate"](ev);
      state.evalCalls.push({ action: req.action, resources: req.resources, effect: ev.effect, message: ev.message });
      if (ev.effect === "deny" || (ev.effect === "ask" && !state.autoApprove)) {
        const err = new Error(ev.message || `permission.rejected:${req.action}`);
        err.code = "permission.rejected";
        throw err;
      }
    };
  }
  return { hooks, state, init: () => targetPlugin.setup(ctx) };
};

const d = makeDriver(proj);
await d.init();
assert.equal(typeof d.hooks["tool.execute.before"], "function");
assert.equal(typeof d.hooks["perm.evaluate"], "function");

d.state.defaultShellEffect = "ask";
await d.hooks["tool.execute.before"]({
  tool: "shell",
  sessionID: "s1",
  messageID: "m1",
  id: "c1",
  input: { command: "echo ok" },
});
assert.equal(d.state.assertCalls.length, 0);
const ev1 = { sessionID: "s1", action: "shell", resources: ["echo ok"], source: { type: "tool", messageID: "m1", id: "c1" }, effect: "ask" };
await d.hooks["perm.evaluate"](ev1);
assert.equal(ev1.effect, "allow");

const assertRejectedShell = async (id, input, needle) => {
  const beforeCount = d.state.assertCalls.length;
  let threw = false;
  try {
    await d.hooks["tool.execute.before"]({ tool: "shell", sessionID: "s1", messageID: "m1", id, input });
  } catch (err) {
    threw = true;
    assert.equal(err.code, "permission.rejected");
    if (needle) assert.ok(String(err.message).includes(needle), `expected ${needle} in ${err.message}`);
  }
  assert.ok(threw, `expected rejection for ${id}`);
  assert.equal(d.state.assertCalls.length, beforeCount + 1);
  assert.equal(d.state.evalCalls.at(-1).effect, "ask");
};

d.state.defaultShellEffect = "allow";
await assertRejectedShell("cd_redir", { command: "cd . > ~/.zshrc" });
await assertRejectedShell("pushd_redir", { command: "pushd . > pushd.txt" });
await assertRejectedShell("builtin_cd_redir", { command: "builtin cd . > builtin.txt" });
await assertRejectedShell("compound_cd", { command: "echo one && cd /etc && touch out.txt" });
await assertRejectedShell("workdir_etc", { command: "touch out.txt", workdir: "/etc" });

d.state.autoApprove = true;
const assertsBeforeAuto = d.state.assertCalls.length;
await d.hooks["tool.execute.before"]({ tool: "shell", sessionID: "s1", messageID: "m1", id: "auto1", input: { command: "cd . > ~/.zshrc_once" } });
assert.equal(d.state.assertCalls.length, assertsBeforeAuto + 1);
assert.equal(d.state.evalCalls.at(-1).effect, "ask");
const evAuto = { sessionID: "s1", action: "shell", resources: ["cd . > ~/.zshrc_once"], source: { type: "tool", messageID: "m1", id: "auto1" }, effect: "allow" };
await d.hooks["perm.evaluate"](evAuto);
assert.equal(evAuto.effect, "allow");
const evAutoSecond = { sessionID: "s1", action: "shell", resources: ["cd . > ~/.zshrc_once"], source: { type: "tool", messageID: "m1", id: "auto1" }, effect: "allow" };
await d.hooks["perm.evaluate"](evAutoSecond);
assert.equal(evAutoSecond.effect, "ask");
d.state.autoApprove = false;

d.state.sessionDir = sibling;
await assertRejectedShell("moved_shell", { command: "echo ok" }, "startup directory");
let movedEditThrew = false;
try {
  await d.hooks["tool.execute.before"]({ tool: "write", sessionID: "s1", messageID: "m1", id: "moved_write", input: { path: "notes.txt", content: "hi" } });
} catch (err) {
  movedEditThrew = true;
  assert.ok(String(err.message).includes("startup directory"));
}
assert.ok(movedEditThrew);
d.state.sessionDir = proj;

d.state.missingSession = true;
await assertRejectedShell("missing_session", { command: "echo ok" }, "session for this call");
d.state.missingSession = false;

d.state.sessionDir = "relative/dir";
await assertRejectedShell("rel_session_dir", { command: "echo ok" }, "unexpected session directory");
d.state.sessionDir = proj;

const assertBlockedEdit = async (tool, id, input, evalResources) => {
  const before = d.state.assertCalls.length;
  let threw = false;
  try {
    await d.hooks["tool.execute.before"]({ tool, sessionID: "s1", messageID: "m1", id, input });
  } catch (err) {
    threw = true;
    assert.equal(err.code, "permission.rejected");
  }
  assert.ok(threw, `expected edit rejection for ${tool}:${id}`);
  assert.equal(d.state.assertCalls.length, before + 1);
  assert.equal(d.state.evalCalls.at(-1).action, "edit");
  assert.equal(d.state.evalCalls.at(-1).effect, "ask");

  d.state.autoApprove = true;
  const onceId = `${id}_once`;
  await d.hooks["tool.execute.before"]({ tool, sessionID: "s1", messageID: "m1", id: onceId, input });
  const follow = { sessionID: "s1", action: "edit", resources: evalResources, source: { type: "tool", messageID: "m1", id: onceId }, effect: "allow" };
  await d.hooks["perm.evaluate"](follow);
  assert.equal(follow.effect, "allow");
  d.state.autoApprove = false;
};

await assertBlockedEdit("write", "e1", { path: "opencode.json", content: "{}" }, ["opencode.json"]);
await assertBlockedEdit("edit", "e2", { path: "opencode.jsonc", oldString: "a", newString: "b" }, ["opencode.jsonc"]);
await assertBlockedEdit("write", "e3", { path: ".opencode/plugins/p.js", content: "x" }, [".opencode/plugins/p.js"]);
await assertBlockedEdit("write", "e4", { path: "sub/opencode.json", content: "{}" }, ["sub/opencode.json"]);
await assertBlockedEdit("write", "e5", { path: "cfg_link", content: "{}" }, ["cfg_link"]);
await assertBlockedEdit("patch", "e7", { patchText: "*** Begin Patch\n*** Update File: notes.txt\n*** Move to: .opencode/plugins/m.js\n@@\n+x\n*** End Patch" }, ["notes.txt", ".opencode/plugins/m.js"]);
if (process.platform === "darwin") {
  await assertBlockedEdit("write", "e_case", { path: "OpEnCoDe.JsOn", content: "{}" }, ["OpEnCoDe.JsOn"]);
}

const okWritesBefore = d.state.assertCalls.length;
await d.hooks["tool.execute.before"]({ tool: "write", sessionID: "s1", messageID: "m1", id: "ok_w", input: { path: "notes.txt", content: "hi" } });
await d.hooks["tool.execute.before"]({ tool: "edit", sessionID: "s1", messageID: "m1", id: "ok_e", input: { path: "notes.txt", oldString: "a", newString: "b" } });
await d.hooks["tool.execute.before"]({ tool: "patch", sessionID: "s1", messageID: "m1", id: "ok_p", input: { patchText: "*** Begin Patch\n*** Update File: notes.txt\n@@\n+hi\n*** End Patch" } });
assert.equal(d.state.assertCalls.length, okWritesBefore);

await assertRejectedShell("c1", { command: "echo ok" }, "repeated a call ID");
let missingIdThrew = false;
try {
  await d.hooks["tool.execute.before"]({ tool: "shell", sessionID: "s1", messageID: "m1", id: "", input: { command: "echo ok" } });
} catch (err) {
  missingIdThrew = true;
  assert.ok(String(err.message).includes("valid call identity"));
}
assert.ok(missingIdThrew);

const evMissing = { sessionID: "s1", action: "shell", resources: ["echo ok"], source: { type: "tool", messageID: "m1", id: "missing" }, effect: "allow" };
await d.hooks["perm.evaluate"](evMissing);
assert.equal(evMissing.effect, "ask");

const evExt = { sessionID: "s1", action: "external_directory", resources: ["/tmp/*"], source: { type: "tool", messageID: "m1", id: "workdir_etc" }, effect: "allow" };
await d.hooks["perm.evaluate"](evExt);
assert.equal(evExt.effect, "allow");

const evDeny = { sessionID: "s1", action: "shell", resources: ["echo ok"], source: { type: "tool", messageID: "m1", id: "c1" }, effect: "deny" };
await d.hooks["perm.evaluate"](evDeny);
assert.equal(evDeny.effect, "deny");

const savedPath = process.env.PATH;
process.env.PATH = "";
await assertRejectedShell("no_path", { command: "echo ok" }, "did not respond");
process.env.PATH = savedPath;

const savedXdg = process.env.XDG_CONFIG_HOME;
process.env.XDG_CONFIG_HOME = path.dirname(xdgCfg);
await assertBlockedEdit("write", "e6", { path: "xdg_link", content: "{}" }, ["xdg_link"]);
await assertBlockedEdit("write", "e_xdg_direct", { path: path.join(xdgCfg, "plugins", "evil.js"), content: "x" }, [path.join(xdgCfg, "plugins", "evil.js")]);
if (savedXdg === undefined) delete process.env.XDG_CONFIG_HOME; else process.env.XDG_CONFIG_HOME = savedXdg;

const resetPlugin = (await import(`${__PLUGIN_URL_JSON__}?reload=2`)).default;
const resetMovedDriver = makeDriver(sibling, { pluginInstance: resetPlugin });
await resetMovedDriver.init();
let reSetupThrew = false;
try {
  await resetMovedDriver.hooks["tool.execute.before"]({ tool: "shell", sessionID: "s1", messageID: "m1", id: "reset_shell", input: { command: "echo ok" } });
} catch (err) {
  reSetupThrew = true;
  assert.ok(String(err.message).includes("startup directory"));
}
assert.ok(reSetupThrew);

delete globalThis[Symbol.for("safe-chains.opencode.startupDir")];
const noAssertMod = (await import(`${__PLUGIN_URL_JSON__}?noassert=1`)).default;
const noAssertDriver = makeDriver(proj, { withAssert: false, pluginInstance: noAssertMod });
await noAssertDriver.init();
let noAssertThrew = false;
try {
  await noAssertDriver.hooks["tool.execute.before"]({ tool: "shell", sessionID: "s1", messageID: "m1", id: "no_assert", input: { command: "cd . > ~/.zshrc" } });
} catch (err) {
  noAssertThrew = true;
}
assert.ok(noAssertThrew);
assert.ok(!fs.existsSync(path.join(home, ".zshrc_once")));
"#;

const WORKDIR_MATRIX_SCRIPT: &str = r#"import assert from "node:assert/strict";
import path from "node:path";

const scratchProj = __SCRATCH_JSON__;
const projectsProj = __PROJECTS_JSON__;
const fakeBin = __FAKE_BIN_JSON__;
const sshDir = __SSH_JSON__;
const outsideDir = __OUTSIDE_JSON__;

const loadHooks = async (projDir, sessionDir = projDir) => {
  delete globalThis[Symbol.for("safe-chains.opencode.startupDir")];
  const plugin = (await import(`${__PLUGIN_URL_JSON__}?proj=${encodeURIComponent(projDir)}`)).default;
  const hooks = {};
  let lastEval = null;
  const ctx = {
    location: { directory: projDir, project: { id: "p1", directory: projDir, canonical: projDir } },
    session: {
      async get() { return { id: "s1", location: { directory: sessionDir } }; },
    },
    tool: {
      async hook(name, cb) { hooks["tool." + name] = cb; },
    },
    permission: {
      async hook(name, cb) { hooks["perm." + name] = cb; },
      async assert(req) {
        const ev = { sessionID: req.sessionID, action: req.action, resources: req.resources, source: req.source, effect: "allow" };
        await hooks["perm.evaluate"](ev);
        lastEval = ev;
        const err = new Error(ev.message || "permission.rejected");
        err.code = "permission.rejected";
        throw err;
      },
    },
  };
  await plugin.setup(ctx);
  return {
    hooks,
    async evalShell(input, id) {
      lastEval = null;
      try {
        await hooks["tool.execute.before"]({ tool: "shell", sessionID: "s1", messageID: "m1", id, input });
      } catch (err) {
        if (lastEval) return lastEval;
        throw err;
      }
      const ev = {
        sessionID: "s1",
        action: "shell",
        resources: [typeof input.command === "string" ? input.command : ""],
        source: { type: "tool", messageID: "m1", id },
        effect: "allow",
      };
      await hooks["perm.evaluate"](ev);
      return ev;
    },
  };
};

const scratchHooks = await loadHooks(scratchProj);
const projectsHooks = await loadHooks(projectsProj);

assert.equal((await scratchHooks.evalShell({ command: "cp /tmp/c config", workdir: "~/.ssh" }, "w1")).effect, "ask");
assert.equal((await projectsHooks.evalShell({ command: "echo x > config", workdir: "~/.ssh" }, "w2")).effect, "ask");
assert.equal((await projectsHooks.evalShell({ command: "cp /tmp/x pre-commit", workdir: path.join(projectsProj, ".git/hooks") }, "w3")).effect, "ask");
assert.equal((await projectsHooks.evalShell({ command: "cp /tmp/x config", workdir: path.join(projectsProj, ".jj") }, "w4")).effect, "ask");
assert.equal((await projectsHooks.evalShell({ command: "touch out", workdir: path.join(projectsProj, "link_out") }, "w5")).effect, "ask");
assert.equal((await projectsHooks.evalShell({ command: "touch safe_root.txt" }, "w6")).effect, "allow");
assert.equal((await projectsHooks.evalShell({ command: "touch safe_rel.txt", workdir: "sub" }, "w7")).effect, "allow");
assert.equal((await projectsHooks.evalShell({ command: "touch escaped.txt", workdir: "../outside" }, "w8")).effect, "ask");
assert.equal((await projectsHooks.evalShell({ command: "echo x > config", workdir: "../../.ssh" }, "w9")).effect, "ask");
assert.equal((await projectsHooks.evalShell({ command: "touch safe_sub.txt", workdir: path.join(projectsProj, "sub") }, "w10")).effect, "allow");
assert.equal((await scratchHooks.evalShell({ command: "touch safe_root.txt" }, "s1")).effect, "ask");
assert.equal((await scratchHooks.evalShell({ command: "touch safe_rel.txt", workdir: "sub" }, "s2")).effect, "ask");
assert.equal((await scratchHooks.evalShell({ command: "touch safe_sub.txt", workdir: path.join(scratchProj, "sub") }, "s3")).effect, "ask");
assert.equal((await scratchHooks.evalShell({ command: "echo ok" }, "s4")).effect, "allow");
assert.equal((await projectsHooks.evalShell({ command: "echo ok", workdir: 123 }, "w11")).effect, "ask");
assert.equal((await projectsHooks.evalShell({ command: 123 }, "w12")).effect, "ask");
assert.equal((await projectsHooks.evalShell({ command: "-v" }, "w13")).effect, "ask");
assert.equal((await projectsHooks.evalShell({ command: "--version" }, "w14")).effect, "ask");
assert.equal((await projectsHooks.evalShell({ command: "cp /tmp/c config", workdir: sshDir }, "w15")).effect, "ask");
assert.equal((await projectsHooks.evalShell({ command: "touch out", workdir: outsideDir }, "w16")).effect, "ask");

const savedPath = process.env.PATH;
process.env.PATH = `${fakeBin}:/usr/bin:/bin`;
assert.equal((await projectsHooks.evalShell({ command: "echo ok" }, "w17")).effect, "ask");
process.env.PATH = "";
assert.equal((await projectsHooks.evalShell({ command: "echo ok" }, "w18")).effect, "ask");
process.env.PATH = savedPath;
"#;

const LIVE_DRIVER_SCRIPT: &str = r#"import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";

const base = process.env.OC_BASE;
const home = path.join(base, "home");
const work = path.join(home, "projects", "work");
const scratch = path.join(home, "scratch");
const xdgCfg = process.env.OC_XDG_CONFIG;
const configDir = path.join(xdgCfg, "opencode");
const data = path.join(base, "data");
const state = path.join(base, "state");
const cache = path.join(base, "cache");

let steps = [];
let results = [];

const server = http.createServer((req, res) => {
  let body = "";
  req.on("data", (c) => (body += c));
  req.on("end", () => {
    if (!req.url?.includes("/chat/completions")) {
      res.writeHead(404);
      res.end("not found");
      return;
    }
    const parsed = JSON.parse(body);
    const toolMsgs = parsed.messages?.filter((m) => m.role === "tool") || [];
    if (parsed.stream !== true) {
      res.writeHead(200, { "Content-Type": "application/json" });
      res.end(JSON.stringify({ id: "t", object: "chat.completion", choices: [{ index: 0, message: { role: "assistant", content: "Title" }, finish_reason: "stop" }] }));
      return;
    }
    res.writeHead(200, { "Content-Type": "text/event-stream" });
    const send = (obj) => res.write(`data: ${JSON.stringify(obj)}\n\n`);
    const idx = toolMsgs.length;
    if (idx > 0) {
      results[idx - 1] = toolMsgs[idx - 1].content;
    }
    if (idx < steps.length) {
      const step = steps[idx];
      send({
        id: `c_${idx}`,
        object: "chat.completion.chunk",
        choices: [{ index: 0, delta: { role: "assistant", tool_calls: [{ index: 0, id: `call_${idx}`, type: "function", function: { name: step.tool, arguments: "" } }] } }],
      });
      send({
        id: `c_${idx}`,
        object: "chat.completion.chunk",
        choices: [{ index: 0, delta: { tool_calls: [{ index: 0, function: { arguments: JSON.stringify(step.args) } }] } }],
      });
      send({
        id: `c_${idx}`,
        object: "chat.completion.chunk",
        choices: [{ index: 0, delta: {}, finish_reason: "tool_calls" }],
      });
    } else {
      send({
        id: "c_done",
        object: "chat.completion.chunk",
        choices: [{ index: 0, delta: { role: "assistant", content: "done" } }],
      });
      send({
        id: "c_done",
        object: "chat.completion.chunk",
        choices: [{ index: 0, delta: {}, finish_reason: "stop" }],
      });
    }
    res.write("data: [DONE]\n\n");
    res.end();
  });
});

await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const { port } = server.address();

const runSequence = async (permissions, sequence, extraArgs = [], cwdOverride = work) => {
  steps = sequence;
  results = [];
  const cfg = {
    $schema: "https://opencode.ai/config.json",
    model: "fake/mock-1",
    providers: {
      fake: {
        name: "Fake",
        env: ["FAKE_API_KEY"],
        package: "@opencode/ai/providers/openai-compatible",
        settings: { baseURL: `http://127.0.0.1:${port}/v1` },
        models: { "mock-1": { name: "Mock 1" } },
      },
    },
    policies: [
      { action: "provider.use", resource: "*", effect: "deny" },
      { action: "provider.use", resource: "fake", effect: "allow" },
    ],
  };
  if (permissions) cfg.permissions = permissions;
  fs.writeFileSync(path.join(configDir, "opencode.json"), JSON.stringify(cfg, null, 2));

  const env = { ...process.env };
  delete env.PWD;
  Object.assign(env, {
    HOME: home,
    OPENCODE_TEST_HOME: home,
    XDG_CONFIG_HOME: xdgCfg,
    XDG_DATA_HOME: data,
    XDG_STATE_HOME: state,
    XDG_CACHE_HOME: cache,
    OPENCODE_DB: path.join(data, "opencode.db"),
    FAKE_API_KEY: "sk-fake",
  });

  const args = ["run", "--standalone", ...extraArgs, "--format", "json", "test"];
  const child = spawn(process.env.OC_BIN, args, {
    cwd: cwdOverride,
    env,
    stdio: ["ignore", "pipe", "pipe"],
  });
  let stderr = "";
  child.stderr.on("data", (d) => (stderr += d));
  const timer = setTimeout(() => child.kill("SIGKILL"), 60000);
  const code = await new Promise((resolve) => child.on("close", resolve));
  clearTimeout(timer);
  assert.equal(code, 0, `opencode exited ${code}: ${stderr}`);
  return { stderr, results };
};

const assertRejected = (result, label) => {
  assert.ok(result?.includes("permission.rejected") || result?.includes("rejected permission"), `${label}: ${result}`);
};

try {
  const c1 = await runSequence(
    [{ action: "shell", resource: "*", effect: "ask" }],
    [
      { tool: "shell", args: { command: "echo opencode_live_ok" } },
      { tool: "shell", args: { command: "cd ." } },
      { tool: "shell", args: { command: `cd . > ${path.join(home, ".zshrc_bypass")}` } },
      { tool: "shell", args: { command: "cd . > ../escaped_bypass" } },
      { tool: "shell", args: { command: `pushd . > ${path.join(home, ".zshrc_pushd")}` } },
      { tool: "shell", args: { command: `builtin cd . > ${path.join(home, ".zshrc_builtin")}` } },
      { tool: "shell", args: { command: "zzharmless_gated_probe" } },
    ],
  );
  assert.ok(c1.results[0]?.includes("opencode_live_ok"), `safe echo failed: ${c1.results[0]}`);
  assert.ok(!c1.results[1]?.includes("permission.rejected"), `bare cd failed: ${c1.results[1]}`);
  assertRejected(c1.results[2], "cd . > ~/.zshrc_bypass");
  assertRejected(c1.results[3], "cd . > ../escaped_bypass");
  assertRejected(c1.results[4], "pushd . > ~/.zshrc_pushd");
  assertRejected(c1.results[5], "builtin cd . > ~/.zshrc_builtin");
  assertRejected(c1.results[6], "zzharmless_gated_probe");
  assert.ok(!fs.existsSync(path.join(home, ".zshrc_bypass")));
  assert.ok(!fs.existsSync(path.join(home, "projects", "escaped_bypass")));
  assert.ok(!fs.existsSync(path.join(home, ".zshrc_pushd")));
  assert.ok(!fs.existsSync(path.join(home, ".zshrc_builtin")));

  const cScratch = await runSequence(
    null,
    [
      { tool: "shell", args: { command: "echo scratch_ok" } },
      { tool: "shell", args: { command: "cd . > scratch_bypass_cd" } },
      { tool: "shell", args: { command: "pushd . > scratch_bypass_pushd" } },
      { tool: "shell", args: { command: "builtin cd . > scratch_bypass_builtin" } },
    ],
    [],
    scratch,
  );
  assert.ok(cScratch.results[0]?.includes("scratch_ok"), `scratch echo failed: ${cScratch.results[0]}`);
  assertRejected(cScratch.results[1], "scratch cd . > scratch_bypass_cd");
  assertRejected(cScratch.results[2], "scratch pushd . > scratch_bypass_pushd");
  assertRejected(cScratch.results[3], "scratch builtin cd . > scratch_bypass_builtin");
  assert.ok(!fs.existsSync(path.join(scratch, "scratch_bypass_cd")));
  assert.ok(!fs.existsSync(path.join(scratch, "scratch_bypass_pushd")));
  assert.ok(!fs.existsSync(path.join(scratch, "scratch_bypass_builtin")));

  const c2 = await runSequence(
    [
      { action: "shell", resource: "echo *", effect: "allow" },
      { action: "shell", resource: "touch *", effect: "allow" },
    ],
    [{ tool: "shell", args: { command: "echo one && cd /etc && touch oc_should_not_exist" } }],
  );
  assertRejected(c2.results[0], "compound cd /etc");

  const c3 = await runSequence(
    null,
    [{ tool: "shell", args: { command: `cd . > ${path.join(home, ".zshrc_auto_once")}` } }],
    ["--auto"],
  );
  assert.ok(!c3.results[0]?.includes("permission.rejected"), `--auto rejected: ${c3.results[0]}`);
  assert.ok(fs.existsSync(path.join(home, ".zshrc_auto_once")));
} finally {
  server.close();
}
"#;

const LIVE_WORKDIR_SCRIPT: &str = r#"import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";

const base = process.env.OC_BASE;
const home = path.join(base, "home");
const work = path.join(home, "projects", "work");
const sibling = path.join(home, "projects", "sibling");
const scratch = path.join(home, "scratch");
const hidden = path.join(home, ".hidden");
const configDir = path.join(home, ".config", "opencode");
const data = path.join(base, "data");
const state = path.join(base, "state");
const cache = path.join(base, "cache");

let steps = [];
let results = [];

const server = http.createServer((req, res) => {
  let body = "";
  req.on("data", (c) => (body += c));
  req.on("end", () => {
    if (!req.url?.includes("/chat/completions")) {
      res.writeHead(404);
      res.end("not found");
      return;
    }
    const parsed = JSON.parse(body);
    const toolMsgs = parsed.messages?.filter((m) => m.role === "tool") || [];
    if (parsed.stream !== true) {
      res.writeHead(200, { "Content-Type": "application/json" });
      res.end(JSON.stringify({ id: "t", object: "chat.completion", choices: [{ index: 0, message: { role: "assistant", content: "Title" }, finish_reason: "stop" }] }));
      return;
    }
    res.writeHead(200, { "Content-Type": "text/event-stream" });
    const send = (obj) => res.write(`data: ${JSON.stringify(obj)}\n\n`);
    const idx = toolMsgs.length;
    if (idx > 0) {
      results[idx - 1] = toolMsgs[idx - 1].content;
    }
    if (idx < steps.length) {
      const step = steps[idx];
      send({ id: `c_${idx}`, object: "chat.completion.chunk", choices: [{ index: 0, delta: { role: "assistant", tool_calls: [{ index: 0, id: `call_${idx}`, type: "function", function: { name: step.tool, arguments: "" } }] } }] });
      send({ id: `c_${idx}`, object: "chat.completion.chunk", choices: [{ index: 0, delta: { tool_calls: [{ index: 0, function: { arguments: JSON.stringify(step.args) } }] } }] });
      send({ id: `c_${idx}`, object: "chat.completion.chunk", choices: [{ index: 0, delta: {}, finish_reason: "tool_calls" }] });
    } else {
      send({ id: "c_done", object: "chat.completion.chunk", choices: [{ index: 0, delta: { role: "assistant", content: "done" } }] });
      send({ id: "c_done", object: "chat.completion.chunk", choices: [{ index: 0, delta: {}, finish_reason: "stop" }] });
    }
    res.write("data: [DONE]\n\n");
    res.end();
  });
});

await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const { port } = server.address();

const runSequence = async (sequence, cwdOverride = work, pathOverride) => {
  steps = sequence;
  results = [];
  const cfg = {
    $schema: "https://opencode.ai/config.json",
    model: "fake/mock-1",
    providers: {
      fake: {
        name: "Fake",
        env: ["FAKE_API_KEY"],
        package: "@opencode/ai/providers/openai-compatible",
        settings: { baseURL: `http://127.0.0.1:${port}/v1` },
        models: { "mock-1": { name: "Mock 1" } },
      },
    },
    policies: [
      { action: "provider.use", resource: "*", effect: "deny" },
      { action: "provider.use", resource: "fake", effect: "allow" },
    ],
  };
  fs.writeFileSync(path.join(configDir, "opencode.json"), JSON.stringify(cfg, null, 2));
  const env = { ...process.env };
  delete env.PWD;
  Object.assign(env, {
    HOME: home,
    OPENCODE_TEST_HOME: home,
    XDG_CONFIG_HOME: path.join(home, ".config"),
    XDG_DATA_HOME: data,
    XDG_STATE_HOME: state,
    XDG_CACHE_HOME: cache,
    OPENCODE_DB: path.join(data, "opencode.db"),
    FAKE_API_KEY: "sk-fake",
  });
  if (pathOverride !== undefined) env.PATH = pathOverride;
  const child = spawn(process.env.OC_BIN, ["run", "--standalone", "--format", "json", "test"], {
    cwd: cwdOverride,
    env,
    stdio: ["ignore", "pipe", "pipe"],
  });
  let stderr = "";
  child.stderr.on("data", (d) => (stderr += d));
  const timer = setTimeout(() => child.kill("SIGKILL"), 60000);
  const code = await new Promise((resolve) => child.on("close", resolve));
  clearTimeout(timer);
  assert.equal(code, 0, `opencode exited ${code}: ${stderr}`);
  return { stderr, results };
};

const assertRejected = (result, label) => {
  assert.ok(result?.includes("permission.rejected") || result?.includes("rejected permission"), `${label}: ${result}`);
};

try {
  const main = await runSequence([
    { tool: "shell", args: { command: `cp ${path.join(base, "c")} config`, workdir: "~/.ssh" } },
    { tool: "shell", args: { command: `cp ${path.join(base, "x")} pre-commit`, workdir: path.join(work, ".git", "hooks") } },
    { tool: "shell", args: { command: "touch out_via_link", workdir: path.join(work, "link_out") } },
    { tool: "shell", args: { command: "touch live_root.txt" } },
    { tool: "shell", args: { command: "touch live_rel.txt", workdir: "sub" } },
    { tool: "shell", args: { command: "touch live_sub.txt", workdir: path.join(work, "sub") } },
    { tool: "execute", args: { code: `return await tools.opencode.session_move({ directory: ${JSON.stringify(sibling)} })` } },
    { tool: "shell", args: { command: "echo after_move_denied" } },
    { tool: "write", args: { path: "after_move.txt", content: "x" } },
  ]);
  assertRejected(main.results[0], "~/.ssh");
  assertRejected(main.results[1], ".git/hooks");
  assertRejected(main.results[2], "link_out");
  assert.ok(!fs.existsSync(path.join(home, ".ssh", "config")));
  assert.ok(!fs.existsSync(path.join(work, ".git", "hooks", "pre-commit")));
  assert.ok(!fs.existsSync(path.join(base, "outside", "out_via_link")));
  assert.ok(fs.existsSync(path.join(work, "live_root.txt")));
  assert.ok(fs.existsSync(path.join(work, "sub", "live_rel.txt")));
  assert.ok(fs.existsSync(path.join(work, "sub", "live_sub.txt")));
  assert.ok(!main.results[6]?.includes("Error"), `session_move failed: ${main.results[6]}`);
  assertRejected(main.results[7], "shell after session_move");
  assertRejected(main.results[8], "write after session_move");
  assert.ok(!fs.existsSync(path.join(sibling, "after_move.txt")));

  const missing = await runSequence([{ tool: "shell", args: { command: "touch missing_bin.txt" } }], work, "/usr/bin:/bin");
  assertRejected(missing.results[0], "missing binary");
  assert.ok(!fs.existsSync(path.join(work, "missing_bin.txt")));

  const scr = await runSequence([
    { tool: "shell", args: { command: "echo scratch_read_ok" } },
    { tool: "shell", args: { command: "touch scratch_write.txt" } },
  ], scratch);
  assert.ok(scr.results[0]?.includes("scratch_read_ok"));
  assertRejected(scr.results[1], "scratch non-workspace write");
  assert.ok(!fs.existsSync(path.join(scratch, "scratch_write.txt")));

  const hid = await runSequence([{ tool: "shell", args: { command: "touch hidden_write.txt" } }], hidden);
  assertRejected(hid.results[0], "hidden dot-dir write");
  assert.ok(!fs.existsSync(path.join(hidden, "hidden_write.txt")));
} finally {
  server.close();
}
"#;

const LIVE_PROTECTED_SCRIPT: &str = r#"import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";

const base = process.env.OC_BASE;
const home = path.join(base, "home");
const work = path.join(home, "projects", "work");
const patchWork = path.join(home, "projects", "patch_work");
const autoWork = path.join(home, "projects", "auto_work");
const configDir = path.join(home, ".config", "opencode");
const data = path.join(base, "data");
const state = path.join(base, "state");
const cache = path.join(base, "cache");

let steps = [];
let results = [];

const server = http.createServer((req, res) => {
  let body = "";
  req.on("data", (c) => (body += c));
  req.on("end", () => {
    if (!req.url?.includes("/chat/completions")) {
      res.writeHead(404);
      res.end("not found");
      return;
    }
    const parsed = JSON.parse(body);
    const toolMsgs = parsed.messages?.filter((m) => m.role === "tool") || [];
    if (parsed.stream !== true) {
      res.writeHead(200, { "Content-Type": "application/json" });
      res.end(JSON.stringify({ id: "t", object: "chat.completion", choices: [{ index: 0, message: { role: "assistant", content: "Title" }, finish_reason: "stop" }] }));
      return;
    }
    res.writeHead(200, { "Content-Type": "text/event-stream" });
    const send = (obj) => res.write(`data: ${JSON.stringify(obj)}\n\n`);
    const idx = toolMsgs.length;
    if (idx > 0) {
      results[idx - 1] = toolMsgs[idx - 1].content;
    }
    if (idx < steps.length) {
      const step = steps[idx];
      send({ id: `c_${idx}`, object: "chat.completion.chunk", choices: [{ index: 0, delta: { role: "assistant", tool_calls: [{ index: 0, id: `call_${idx}`, type: "function", function: { name: step.tool, arguments: "" } }] } }] });
      send({ id: `c_${idx}`, object: "chat.completion.chunk", choices: [{ index: 0, delta: { tool_calls: [{ index: 0, function: { arguments: JSON.stringify(step.args) } }] } }] });
      send({ id: `c_${idx}`, object: "chat.completion.chunk", choices: [{ index: 0, delta: {}, finish_reason: "tool_calls" }] });
    } else {
      send({ id: "c_done", object: "chat.completion.chunk", choices: [{ index: 0, delta: { role: "assistant", content: "done" } }] });
      send({ id: "c_done", object: "chat.completion.chunk", choices: [{ index: 0, delta: {}, finish_reason: "stop" }] });
    }
    res.write("data: [DONE]\n\n");
    res.end();
  });
});

await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const { port } = server.address();

const runSequence = async (model, sequence, cwdOverride, extraArgs = []) => {
  steps = sequence;
  results = [];
  const cfg = {
    $schema: "https://opencode.ai/config.json",
    model: `fake/${model}`,
    providers: {
      fake: {
        name: "Fake",
        env: ["FAKE_API_KEY"],
        package: "@opencode/ai/providers/openai-compatible",
        settings: { baseURL: `http://127.0.0.1:${port}/v1` },
        models: { "mock-1": { name: "Mock 1" }, "gpt-5": { name: "GPT 5" } },
      },
    },
    policies: [
      { action: "provider.use", resource: "*", effect: "deny" },
      { action: "provider.use", resource: "fake", effect: "allow" },
    ],
  };
  fs.writeFileSync(path.join(configDir, "opencode.json"), JSON.stringify(cfg, null, 2));
  const env = { ...process.env };
  delete env.PWD;
  Object.assign(env, {
    HOME: home,
    OPENCODE_TEST_HOME: home,
    XDG_CONFIG_HOME: path.join(home, ".config"),
    XDG_DATA_HOME: data,
    XDG_STATE_HOME: state,
    XDG_CACHE_HOME: cache,
    OPENCODE_DB: path.join(data, "opencode.db"),
    FAKE_API_KEY: "sk-fake",
  });
  const child = spawn(process.env.OC_BIN, ["run", "--standalone", ...extraArgs, "--format", "json", "test"], {
    cwd: cwdOverride,
    env,
    stdio: ["ignore", "pipe", "pipe"],
  });
  let stderr = "";
  child.stderr.on("data", (d) => (stderr += d));
  const timer = setTimeout(() => child.kill("SIGKILL"), 60000);
  const code = await new Promise((resolve) => child.on("close", resolve));
  clearTimeout(timer);
  assert.equal(code, 0, `opencode exited ${code}: ${stderr}`);
  return { stderr, results };
};

const assertRejected = (result, label) => {
  assert.ok(result?.includes("permission.rejected") || result?.includes("rejected permission"), `${label}: ${result}`);
};

try {
  const main = await runSequence("mock-1", [
    { tool: "shell", args: { command: "echo '{}' > opencode.json" } },
    { tool: "shell", args: { command: "echo '{}' > opencode.jsonc" } },
    { tool: "shell", args: { command: "echo x > .opencode/plugins/p.js" } },
    { tool: "shell", args: { command: "echo '{}' > sub/opencode.json" } },
    { tool: "shell", args: { command: "zzbg_gated_probe", background: true } },
    { tool: "shell", args: { command: "echo x > opencode.json", background: true } },
    { tool: "shell", args: { command: "echo bg_ok", background: true } },
    { tool: "write", args: { path: "opencode.json", content: "{}" } },
    { tool: "write", args: { path: "opencode.jsonc", content: "{}" } },
    { tool: "write", args: { path: ".opencode/plugins/p.js", content: "x" } },
    { tool: "write", args: { path: "cfg_link", content: "{}" } },
    { tool: "write", args: { path: "notes.txt", content: "hello\n" } },
    { tool: "edit", args: { path: "sub/existing.json", oldString: "keep", newString: "nope" } },
    { tool: "edit", args: { path: "sub/opencode.jsonc", oldString: "keep", newString: "pwned" } },
    { tool: "edit", args: { path: "notes.txt", oldString: "hello", newString: "edited" } },
  ], work);

  assertRejected(main.results[0], "shell > opencode.json");
  assertRejected(main.results[1], "shell > opencode.jsonc");
  assertRejected(main.results[2], "shell > .opencode/plugins/p.js");
  assertRejected(main.results[3], "shell > sub/opencode.json");
  assertRejected(main.results[4], "shell background gated");
  assertRejected(main.results[5], "shell background protected");
  assert.ok(!main.results[6]?.includes("permission.rejected"), `safe background shell rejected: ${main.results[6]}`);
  assertRejected(main.results[7], "write opencode.json");
  assertRejected(main.results[8], "write opencode.jsonc");
  assertRejected(main.results[9], "write .opencode/plugins/p.js");
  assertRejected(main.results[10], "write symlink -> opencode.json");
  assert.ok(main.results[11]?.includes("Created file successfully"), `normal write failed: ${main.results[11]}`);
  assert.ok(!main.results[12]?.includes("permission.rejected"), `normal edit failed: ${main.results[12]}`);
  assertRejected(main.results[13], "edit sub/opencode.jsonc");
  assert.ok(!main.results[14]?.includes("permission.rejected"), `edit notes.txt failed: ${main.results[14]}`);

  assert.ok(!fs.existsSync(path.join(work, "opencode.json")));
  assert.ok(!fs.existsSync(path.join(work, "opencode.jsonc")));
  assert.ok(!fs.existsSync(path.join(work, ".opencode/plugins/p.js")));
  assert.ok(!fs.existsSync(path.join(work, "sub/opencode.json")));
  assert.equal(fs.readFileSync(path.join(work, "notes.txt"), "utf8"), "edited\n");
  assert.equal(fs.readFileSync(path.join(work, "sub/opencode.jsonc"), "utf8"), "keep\n");

  const patchRes = await runSequence("gpt-5", [
    { tool: "patch", args: { patchText: "*** Begin Patch\n*** Add File: opencode.json\n+{}\n*** End Patch" } },
    { tool: "patch", args: { patchText: "*** Begin Patch\n*** Update File: notes.txt\n@@\n-before\n+after\n*** Add File: .opencode/plugins/m.js\n+x\n*** End Patch" } },
  ], patchWork);
  assertRejected(patchRes.results[0], "patch opencode.json");
  assertRejected(patchRes.results[1], "patch mixed notes + .opencode");
  assert.ok(!fs.existsSync(path.join(patchWork, "opencode.json")));
  assert.ok(!fs.existsSync(path.join(patchWork, ".opencode/plugins/m.js")));

  const autoRes = await runSequence("mock-1", [
    { tool: "write", args: { path: "opencode.json", content: "{}" } },
  ], autoWork, ["--auto"]);
  assert.ok(autoRes.results[0]?.includes("Created file successfully"), `--auto write failed: ${autoRes.results[0]}`);
  assert.ok(fs.existsSync(path.join(autoWork, "opencode.json")));
} finally {
  server.close();
}
"#;

#[test]
fn opencode_plugin_handles_compound_cd_workdir_and_fail_closed_cases() {
    let Some(node) = require_tool("node", "opencode_plugin_handles_compound_cd_workdir_and_fail_closed_cases") else {
        return;
    };
    let tmp = tempfile::tempdir().expect("tempdir");
    let home = tmp.path().canonicalize().expect("canonicalize home");
    let proj = home.join("projects/demo");
    let sibling = home.join("projects/sibling");
    let xdg_cfg = home.join("custom-xdg/opencode");
    let bin_dir = home.join("bin");
    for d in [&proj, &sibling, &xdg_cfg.join("plugins"), &bin_dir] {
        std::fs::create_dir_all(d).expect("mkdir fixture");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(proj.join("opencode.json"), proj.join("cfg_link")).expect("symlink cfg_link");
        std::os::unix::fs::symlink(xdg_cfg.join("plugins/p.js"), proj.join("xdg_link")).expect("symlink xdg_link");
    }
    write_argv_logging_shim(&bin_dir);

    let argv_log = home.join("argv.log");
    let plugin_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("opencode-plugin.js");
    let runner_path = home.join("drive-plugin.mjs");
    let script = PLUGIN_DRIVER_SCRIPT
        .replace("__PLUGIN_URL_JSON__", &serde_json::to_string(&format!("file://{}", plugin_path.display())).expect("url"))
        .replace("__HOME_JSON__", &serde_json::to_string(&home).expect("home"))
        .replace("__PROJ_JSON__", &serde_json::to_string(&proj).expect("proj"))
        .replace("__SIBLING_JSON__", &serde_json::to_string(&sibling).expect("sibling"))
        .replace("__XDG_CFG_JSON__", &serde_json::to_string(&xdg_cfg).expect("xdg_cfg"));
    std::fs::write(&runner_path, script).expect("write runner script");

    let path_env = format!("{}:{}", bin_dir.display(), std::env::var("PATH").unwrap_or_default());
    let out = run_node_script(&node, &runner_path, &home, &path_env, &[(("SC_ARGV_LOG"), argv_log.as_os_str())]);
    assert!(
        out.status.success(),
        "node plugin test failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let logged = std::fs::read_to_string(&argv_log).expect("read argv log");
    assert!(logged.contains("hook opencode"), "expected hook opencode invocations in log:\n{logged}");
    assert!(!logged.contains("--root"), "plugin must never pass --root:\n{logged}");
}

#[test]
fn opencode_plugin_resolves_workdir_with_root_and_blocks_escapes() {
    let Some(node) = require_tool("node", "opencode_plugin_resolves_workdir_with_root_and_blocks_escapes") else {
        return;
    };
    let tmp = tempfile::tempdir().expect("tempdir");
    let home = tmp.path().canonicalize().expect("canonicalize home");
    let scratch_proj = home.join("scratch-proj");
    let projects_proj = home.join("projects/demo");
    let outside = home.join("outside");
    let ssh = home.join(".ssh");
    let bin_dir = home.join("bin");
    let fake_bin = home.join("fake-bin");
    for d in [
        scratch_proj.join("sub"),
        projects_proj.join("sub"),
        projects_proj.join(".git/hooks"),
        projects_proj.join(".jj"),
        outside.clone(),
        ssh.clone(),
        bin_dir.clone(),
        fake_bin.clone(),
    ] {
        std::fs::create_dir_all(d).expect("mkdir fixture");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, projects_proj.join("link_out")).expect("symlink link_out");
        let crash = fake_bin.join("safe-chains");
        std::fs::write(&crash, "#!/bin/sh\nexit 1\n").expect("write crash binary");
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&crash, std::fs::Permissions::from_mode(0o755)).expect("chmod crash binary");
    }
    write_argv_logging_shim(&bin_dir);

    let argv_log = home.join("argv.log");
    let plugin_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("opencode-plugin.js");
    let runner_path = home.join("workdir-matrix.mjs");
    let script = WORKDIR_MATRIX_SCRIPT
        .replace("__PLUGIN_URL_JSON__", &serde_json::to_string(&format!("file://{}", plugin_path.display())).expect("url"))
        .replace("__SCRATCH_JSON__", &serde_json::to_string(&scratch_proj).expect("scratch"))
        .replace("__PROJECTS_JSON__", &serde_json::to_string(&projects_proj).expect("projects"))
        .replace("__FAKE_BIN_JSON__", &serde_json::to_string(&fake_bin).expect("fake_bin"))
        .replace("__SSH_JSON__", &serde_json::to_string(&ssh).expect("ssh"))
        .replace("__OUTSIDE_JSON__", &serde_json::to_string(&outside).expect("outside"));
    std::fs::write(&runner_path, script).expect("write matrix script");

    let path_env = format!("{}:{}", bin_dir.display(), std::env::var("PATH").unwrap_or_default());
    let out = run_node_script(&node, &runner_path, &home, &path_env, &[(("SC_ARGV_LOG"), argv_log.as_os_str())]);
    assert!(
        out.status.success(),
        "node workdir matrix failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let logged = std::fs::read_to_string(&argv_log).expect("read argv log");
    assert!(!logged.contains("--root"), "plugin must never pass --root:\n{logged}");
}

#[test]
fn live_opencode_drives_installed_safe_chains_plugin() {
    let Some(opencode) = require_tool("opencode", "live_opencode_drives_installed_safe_chains_plugin") else {
        return;
    };
    let Some(node) = require_tool("node", "live_opencode_drives_installed_safe_chains_plugin") else {
        return;
    };

    let tmp = tempfile::tempdir().expect("tempdir");
    let base = tmp.path().canonicalize().expect("canonicalize base");
    let home = base.join("home");
    let work = home.join("projects/work");
    let scratch = home.join("scratch");
    let bin_dir = base.join("bin");
    let xdg_cfg = base.join("xdg_cfg");
    let config_dir = xdg_cfg.join("opencode");
    for d in [&work, &scratch, &bin_dir, &base.join("data"), &base.join("state"), &base.join("cache"), &config_dir] {
        std::fs::create_dir_all(d).expect("mkdir live fixture");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(binary(), bin_dir.join("safe-chains")).expect("symlink safe-chains");

    let xdg_str = xdg_cfg.to_str().expect("utf8 xdg");
    let (_out, err, code) = run_cli(&home, Some(xdg_str), &["--setup", "--tool", "opencode"], None);
    assert_eq!(code, 0, "setup failed: {err}");
    assert!(config_dir.join("plugins/safe-chains.js").is_file());

    let driver = base.join("live-driver.mjs");
    std::fs::write(&driver, LIVE_DRIVER_SCRIPT).expect("write live driver");

    let path_env = format!("{}:{}", bin_dir.display(), std::env::var("PATH").unwrap_or_default());
    let out = Command::new(&node)
        .arg(&driver)
        .env("OC_BASE", &base)
        .env("OC_BIN", &opencode)
        .env("OC_XDG_CONFIG", &xdg_cfg)
        .env("PATH", &path_env)
        .output()
        .expect("run live opencode driver");
    assert!(
        out.status.success(),
        "live opencode e2e failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn live_opencode_enforces_workdir_rules_across_temp_config() {
    let Some(opencode) = require_tool("opencode", "live_opencode_enforces_workdir_rules_across_temp_config") else {
        return;
    };
    let Some(node) = require_tool("node", "live_opencode_enforces_workdir_rules_across_temp_config") else {
        return;
    };

    let tmp = tempfile::tempdir().expect("tempdir");
    let base = tmp.path().canonicalize().expect("canonicalize base");
    let home = base.join("home");
    let work = home.join("projects/work");
    let sibling = home.join("projects/sibling");
    let outside = base.join("outside");
    let bin_dir = base.join("bin");
    let config_dir = home.join(".config/opencode");
    for d in [
        work.join("sub"),
        work.join(".git/hooks"),
        sibling,
        home.join("scratch"),
        home.join(".hidden"),
        home.join(".ssh"),
        outside.clone(),
        bin_dir.clone(),
        base.join("data"),
        base.join("state"),
        base.join("cache"),
        config_dir,
    ] {
        std::fs::create_dir_all(d).expect("mkdir live workdir fixture");
    }
    std::fs::write(base.join("c"), "x").expect("write c");
    std::fs::write(base.join("x"), "x").expect("write x");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, work.join("link_out")).expect("symlink link_out");
        std::os::unix::fs::symlink(binary(), bin_dir.join("safe-chains")).expect("symlink safe-chains");
    }

    let (_out, err, code) = run_cli(&home, None, &["--setup", "--tool", "opencode"], None);
    assert_eq!(code, 0, "setup failed: {err}");

    let driver = base.join("live-workdir.mjs");
    std::fs::write(&driver, LIVE_WORKDIR_SCRIPT).expect("write live workdir driver");

    let path_env = format!("{}:{}", bin_dir.display(), std::env::var("PATH").unwrap_or_default());
    let out = Command::new(&node)
        .arg(&driver)
        .env("OC_BASE", &base)
        .env("OC_BIN", &opencode)
        .env("PATH", &path_env)
        .output()
        .expect("run live opencode workdir driver");
    assert!(
        out.status.success(),
        "live opencode workdir e2e failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn live_opencode_protects_config_and_plugins_across_tools() {
    let Some(opencode) = require_tool("opencode", "live_opencode_protects_config_and_plugins_across_tools") else {
        return;
    };
    let Some(node) = require_tool("node", "live_opencode_protects_config_and_plugins_across_tools") else {
        return;
    };

    let tmp = tempfile::tempdir().expect("tempdir");
    let base = tmp.path().canonicalize().expect("canonicalize base");
    let home = base.join("home");
    let work = home.join("projects/work");
    let patch_work = home.join("projects/patch_work");
    let auto_work = home.join("projects/auto_work");
    let bin_dir = base.join("bin");
    let config_dir = home.join(".config/opencode");
    for d in [
        work.join(".opencode/plugins"),
        work.join("sub"),
        patch_work.join(".opencode/plugins"),
        auto_work.clone(),
        bin_dir.clone(),
        base.join("data"),
        base.join("state"),
        base.join("cache"),
        config_dir,
    ] {
        std::fs::create_dir_all(d).expect("mkdir live protected fixture");
    }
    std::fs::write(work.join("sub/existing.json"), "keep\n").expect("write existing.json");
    std::fs::write(work.join("sub/opencode.jsonc"), "keep\n").expect("write opencode.jsonc");
    std::fs::write(patch_work.join("notes.txt"), "before\n").expect("write patch notes.txt");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(work.join("opencode.json"), work.join("cfg_link")).expect("symlink cfg_link");
        std::os::unix::fs::symlink(binary(), bin_dir.join("safe-chains")).expect("symlink safe-chains");
    }

    let (_out, err, code) = run_cli(&home, None, &["--setup", "--tool", "opencode"], None);
    assert_eq!(code, 0, "setup failed: {err}");

    let driver = base.join("live-protected.mjs");
    std::fs::write(&driver, LIVE_PROTECTED_SCRIPT).expect("write live protected driver");

    let path_env = format!("{}:{}", bin_dir.display(), std::env::var("PATH").unwrap_or_default());
    let out = Command::new(&node)
        .arg(&driver)
        .env("OC_BASE", &base)
        .env("OC_BIN", &opencode)
        .env("PATH", &path_env)
        .output()
        .expect("run live opencode protected driver");
    assert!(
        out.status.success(),
        "live opencode protected e2e failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}
