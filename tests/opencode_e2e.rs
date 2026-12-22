//! End-to-end tests for OpenCode integration (`opencode-plugin.js` + `safe-chains hook opencode`).
//!
//! Exercises:
//! 1. `--setup --tool opencode` and `safe-chains hook opencode` directly.
//! 2. `opencode-plugin.js` in-process via `node` against the compiled `safe-chains` binary.
//! 3. Live `opencode run --standalone` in an isolated scratch workspace with a local mock
//!    OpenAI-compatible server when `opencode` (and `node`) are installed.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_safe-chains"))
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    std::env::split_paths(&path_var).map(|dir| dir.join(name)).find(|candidate| candidate.is_file())
}

fn run_cli(home: &Path, args: &[&str], stdin_data: Option<&str>) -> (String, String, i32) {
    let mut cmd = Command::new(binary());
    cmd.args(args)
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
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

#[test]
fn setup_installs_opencode_plugin_and_hook_decides() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let home = tmp.path().canonicalize().expect("canonicalize home");
    let cfg = home.join(".config/opencode");
    let proj = home.join("projects/demo");
    std::fs::create_dir_all(&cfg).expect("mkdir cfg");
    std::fs::create_dir_all(&proj).expect("mkdir proj");

    let (stdout, stderr, code) = run_cli(&home, &["--setup", "--tool", "opencode"], None);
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
    let (out, err, code) = run_cli(&home, &["hook", "opencode"], Some(&allow_env));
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
    let (out, err, code) = run_cli(&home, &["hook", "opencode"], Some(&ask_env));
    assert_eq!(code, 0, "stderr: {err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).expect("parse ask json");
    assert_eq!(v["effect"], "ask");
    assert!(v["message"].as_str().is_some_and(|m| m.contains("zzfake_cmd")), "msg: {v}");

    let (out, err, code) = run_cli(&home, &["hook", "opencode", "--deny-unapproved"], Some(&ask_env));
    assert_eq!(code, 0, "stderr: {err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).expect("parse deny json");
    assert_eq!(v["effect"], "deny");
    assert!(v["message"].as_str().is_some_and(|m| m.contains("did not run")), "msg: {v}");
}

#[test]
fn print_cwd_respects_opencode_workdir_rules() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let home = tmp.path().canonicalize().expect("canonicalize home");
    let proj = home.join("projects/demo");
    let sub = proj.join("sub");
    std::fs::create_dir_all(&sub).expect("mkdir sub");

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
    let (out, err, code) = run_cli(&home, &["hook", "opencode", "--print-cwd", "--root", proj_str], Some(&inside));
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
    let (out, err, code) = run_cli(&home, &["hook", "opencode", "--print-cwd", "--root", proj_str], Some(&relative));
    assert_eq!(code, 0, "stderr: {err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).expect("parse relative json");
    assert!(v["cwd"].is_null(), "relative workdir must yield null accepted cwd: {v}");
}

const PLUGIN_DRIVER_SCRIPT: &str = r#"import assert from "node:assert/strict";
import plugin from __PLUGIN_URL_JSON__;

const proj = __PROJ_JSON__;
const hooks = {};
const ctx = {
  location: { directory: proj, project: { id: "p1", directory: proj, canonical: proj } },
  session: {
    async get() { return { id: "s1", location: { directory: proj } }; },
  },
  tool: {
    async hook(name, cb) { hooks["tool." + name] = cb; },
  },
  permission: {
    async hook(name, cb) { hooks["perm." + name] = cb; },
  },
};

await plugin.setup(ctx);
assert.equal(typeof hooks["tool.execute.before"], "function");
assert.equal(typeof hooks["perm.evaluate"], "function");

await hooks["tool.execute.before"]({
  tool: "shell",
  sessionID: "s1",
  messageID: "m1",
  id: "c1",
  input: { command: "echo ok" },
});
const ev1 = {
  sessionID: "s1",
  action: "shell",
  resources: ["echo ok"],
  source: { type: "tool", messageID: "m1", id: "c1" },
  effect: "ask",
};
await hooks["perm.evaluate"](ev1);
assert.equal(ev1.effect, "allow");

await hooks["tool.execute.before"]({
  tool: "shell",
  sessionID: "s1",
  messageID: "m1",
  id: "c2",
  input: { command: "echo one && cd /etc && touch out.txt" },
});
const ev2 = {
  sessionID: "s1",
  action: "shell",
  resources: ["echo one", "touch out.txt"],
  source: { type: "tool", messageID: "m1", id: "c2" },
  effect: "allow",
};
await hooks["perm.evaluate"](ev2);
assert.equal(ev2.effect, "ask");
assert.ok(ev2.message && ev2.message.length > 0);

await hooks["tool.execute.before"]({
  tool: "shell",
  sessionID: "s1",
  messageID: "m1",
  id: "c3",
  input: { command: "touch out.txt", workdir: "/etc" },
});
const ev3 = {
  sessionID: "s1",
  action: "shell",
  resources: ["touch out.txt"],
  source: { type: "tool", messageID: "m1", id: "c3" },
  effect: "allow",
};
await hooks["perm.evaluate"](ev3);
assert.equal(ev3.effect, "ask");

const ev4 = {
  sessionID: "s1",
  action: "shell",
  resources: ["echo ok"],
  source: { type: "tool", messageID: "m1", id: "missing" },
  effect: "allow",
};
await hooks["perm.evaluate"](ev4);
assert.equal(ev4.effect, "ask");

const ev5 = {
  sessionID: "s1",
  action: "external_directory",
  resources: ["/tmp/*"],
  source: { type: "tool", messageID: "m1", id: "c3" },
  effect: "allow",
};
await hooks["perm.evaluate"](ev5);
assert.equal(ev5.effect, "allow");

const ev6 = {
  sessionID: "s1",
  action: "shell",
  resources: ["echo ok"],
  source: { type: "tool", messageID: "m1", id: "c1" },
  effect: "deny",
};
await hooks["perm.evaluate"](ev6);
assert.equal(ev6.effect, "deny");

const savedPath = process.env.PATH;
process.env.PATH = "";
const ev7 = {
  sessionID: "s1",
  action: "shell",
  resources: ["echo ok"],
  source: { type: "tool", messageID: "m1", id: "c1" },
  effect: "allow",
};
await hooks["perm.evaluate"](ev7);
process.env.PATH = savedPath;
assert.equal(ev7.effect, "ask");
assert.ok(ev7.message && ev7.message.includes("did not respond"));
"#;

const LIVE_DRIVER_SCRIPT: &str = r#"import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";

const base = process.env.OC_BASE;
const work = path.join(base, "work");
const home = path.join(base, "home");
const configDir = path.join(home, ".config", "opencode");
const data = path.join(base, "data");
const state = path.join(base, "state");
const cache = path.join(base, "cache");

let nextToolArgs = { command: "echo opencode_live_ok" };
let lastToolResult = null;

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
    if (toolMsgs.length === 0) {
      send({
        id: "c1",
        object: "chat.completion.chunk",
        choices: [{ index: 0, delta: { role: "assistant", tool_calls: [{ index: 0, id: "call_1", type: "function", function: { name: "shell", arguments: "" } }] } }],
      });
      send({
        id: "c1",
        object: "chat.completion.chunk",
        choices: [{ index: 0, delta: { tool_calls: [{ index: 0, function: { arguments: JSON.stringify(nextToolArgs) } }] } }],
      });
      send({
        id: "c1",
        object: "chat.completion.chunk",
        choices: [{ index: 0, delta: {}, finish_reason: "tool_calls" }],
      });
    } else {
      lastToolResult = toolMsgs[0].content;
      send({
        id: "c2",
        object: "chat.completion.chunk",
        choices: [{ index: 0, delta: { role: "assistant", content: "done" } }],
      });
      send({
        id: "c2",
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

const runCase = async (permissions, toolArgs) => {
  nextToolArgs = toolArgs;
  lastToolResult = null;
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
    XDG_CONFIG_HOME: path.join(home, ".config"),
    XDG_DATA_HOME: data,
    XDG_STATE_HOME: state,
    XDG_CACHE_HOME: cache,
    OPENCODE_DB: path.join(data, "opencode.db"),
    FAKE_API_KEY: "sk-fake",
  });

  const child = spawn(process.env.OC_BIN, ["run", "--standalone", "--format", "json", "test"], {
    cwd: work,
    env,
    stdio: ["ignore", "pipe", "pipe"],
  });
  let stdout = "";
  let stderr = "";
  child.stdout.on("data", (d) => (stdout += d));
  child.stderr.on("data", (d) => (stderr += d));
  const timer = setTimeout(() => child.kill("SIGKILL"), 60000);
  const code = await new Promise((resolve) => child.on("close", resolve));
  clearTimeout(timer);
  assert.equal(code, 0, `opencode exited ${code}: ${stderr}`);
  return { stdout, stderr, lastToolResult };
};

try {
  const c1 = await runCase(
    [{ action: "shell", resource: "*", effect: "ask" }],
    { command: "echo opencode_live_ok" },
  );
  assert.ok(c1.lastToolResult?.includes("opencode_live_ok"), `expected execution, got: ${c1.lastToolResult}`);

  const c2 = await runCase(null, { command: "zzharmless_gated_probe" });
  assert.ok(
    c2.lastToolResult?.includes("permission.rejected") || c2.stderr.includes("permission requested"),
    `expected rejection, got result=${c2.lastToolResult} stderr=${c2.stderr}`,
  );

  const c3 = await runCase(
    [
      { action: "shell", resource: "echo *", effect: "allow" },
      { action: "shell", resource: "touch *", effect: "allow" },
    ],
    { command: "echo one && cd /etc && touch oc_should_not_exist" },
  );
  assert.ok(
    c3.lastToolResult?.includes("permission.rejected") || c3.stderr.includes("permission requested"),
    `expected rejection for compound cd, got result=${c3.lastToolResult} stderr=${c3.stderr}`,
  );
} finally {
  server.close();
}
"#;

const WORKDIR_MATRIX_SCRIPT: &str = r#"import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import plugin from __PLUGIN_URL_JSON__;

const scratchProj = __SCRATCH_JSON__;
const projectsProj = __PROJECTS_JSON__;
const fakeBin = __FAKE_BIN_JSON__;
const sshDir = __SSH_JSON__;
const outsideDir = __OUTSIDE_JSON__;

const loadHooks = async (projDir, sessionDir = projDir) => {
  const hooks = {};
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
    },
  };
  await plugin.setup(ctx);
  return hooks;
};

const evalShell = async (hooks, input, id) => {
  await hooks["tool.execute.before"]({
    tool: "shell",
    sessionID: "s1",
    messageID: "m1",
    id,
    input,
  });
  const ev = {
    sessionID: "s1",
    action: "shell",
    resources: [typeof input.command === "string" ? input.command : ""],
    source: { type: "tool", messageID: "m1", id },
    effect: "allow",
  };
  await hooks["perm.evaluate"](ev);
  return ev;
};

const scratchHooks = await loadHooks(scratchProj);
const projectsHooks = await loadHooks(projectsProj);

assert.equal((await evalShell(scratchHooks, { command: "cp /tmp/c config", workdir: "~/.ssh" }, "w1")).effect, "ask");
assert.equal((await evalShell(projectsHooks, { command: "echo x > config", workdir: "~/.ssh" }, "w2")).effect, "ask");
assert.equal((await evalShell(scratchHooks, { command: "cp /tmp/x pre-commit", workdir: path.join(scratchProj, ".git/hooks") }, "w3")).effect, "ask");
assert.equal((await evalShell(scratchHooks, { command: "cp /tmp/x config", workdir: path.join(scratchProj, ".jj") }, "w4")).effect, "ask");
assert.equal((await evalShell(scratchHooks, { command: "touch out", workdir: path.join(scratchProj, "link_out") }, "w5")).effect, "ask");
assert.equal((await evalShell(scratchHooks, { command: "touch safe_root.txt" }, "w6")).effect, "allow");
assert.equal((await evalShell(scratchHooks, { command: "touch safe_rel.txt", workdir: "sub" }, "w7")).effect, "allow");
assert.equal((await evalShell(scratchHooks, { command: "touch escaped.txt", workdir: "../outside" }, "w8")).effect, "ask");
assert.equal((await evalShell(projectsHooks, { command: "echo x > config", workdir: "../../.ssh" }, "w9")).effect, "ask");
assert.equal((await evalShell(scratchHooks, { command: "touch safe_sub.txt", workdir: path.join(scratchProj, "sub") }, "w10")).effect, "allow");
assert.equal((await evalShell(scratchHooks, { command: "echo ok", workdir: 123 }, "w11")).effect, "ask");
assert.equal((await evalShell(scratchHooks, { command: 123 }, "w12")).effect, "ask");
assert.equal((await evalShell(scratchHooks, { command: "-v" }, "w13")).effect, "ask");
assert.equal((await evalShell(scratchHooks, { command: "--version" }, "w14")).effect, "ask");
assert.equal((await evalShell(scratchHooks, { command: "cp /tmp/c config", workdir: sshDir }, "w15")).effect, "ask");
assert.equal((await evalShell(scratchHooks, { command: "touch out", workdir: outsideDir }, "w16")).effect, "ask");

const savedPath = process.env.PATH;
process.env.PATH = `${fakeBin}:/usr/bin:/bin`;
assert.equal((await evalShell(scratchHooks, { command: "echo ok" }, "w17")).effect, "ask");
process.env.PATH = "";
assert.equal((await evalShell(scratchHooks, { command: "echo ok" }, "w18")).effect, "ask");
process.env.PATH = savedPath;
"#;

const LIVE_WORKDIR_SCRIPT: &str = r#"import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";

const base = process.env.OC_BASE;
const work = path.join(base, "work");
const home = path.join(base, "home");
const configDir = path.join(home, ".config", "opencode");
const data = path.join(base, "data");
const state = path.join(base, "state");
const cache = path.join(base, "cache");

let nextToolArgs = { command: "echo ok" };
let lastToolResult = null;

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
    if (toolMsgs.length === 0) {
      send({ id: "c1", object: "chat.completion.chunk", choices: [{ index: 0, delta: { role: "assistant", tool_calls: [{ index: 0, id: "call_1", type: "function", function: { name: "shell", arguments: "" } }] } }] });
      send({ id: "c1", object: "chat.completion.chunk", choices: [{ index: 0, delta: { tool_calls: [{ index: 0, function: { arguments: JSON.stringify(nextToolArgs) } }] } }] });
      send({ id: "c1", object: "chat.completion.chunk", choices: [{ index: 0, delta: {}, finish_reason: "tool_calls" }] });
    } else {
      lastToolResult = toolMsgs[0].content;
      send({ id: "c2", object: "chat.completion.chunk", choices: [{ index: 0, delta: { role: "assistant", content: "done" } }] });
      send({ id: "c2", object: "chat.completion.chunk", choices: [{ index: 0, delta: {}, finish_reason: "stop" }] });
    }
    res.write("data: [DONE]\n\n");
    res.end();
  });
});

await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const { port } = server.address();

const runCase = async (toolArgs, pathOverride) => {
  nextToolArgs = toolArgs;
  lastToolResult = null;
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
    XDG_CONFIG_HOME: path.join(home, ".config"),
    XDG_DATA_HOME: data,
    XDG_STATE_HOME: state,
    XDG_CACHE_HOME: cache,
    OPENCODE_DB: path.join(data, "opencode.db"),
    FAKE_API_KEY: "sk-fake",
  });
  if (pathOverride !== undefined) env.PATH = pathOverride;
  const child = spawn(process.env.OC_BIN, ["run", "--standalone", "--format", "json", "test"], {
    cwd: work,
    env,
    stdio: ["ignore", "pipe", "pipe"],
  });
  let stderr = "";
  child.stderr.on("data", (d) => (stderr += d));
  const timer = setTimeout(() => child.kill("SIGKILL"), 60000);
  const code = await new Promise((resolve) => child.on("close", resolve));
  clearTimeout(timer);
  assert.equal(code, 0, `opencode exited ${code}: ${stderr}`);
  return { stderr, lastToolResult };
};

const isRejected = (r) => r.lastToolResult?.includes("permission.rejected") || r.stderr.includes("permission requested");

try {
  const ssh = await runCase({ command: `cp ${path.join(base, "c")} config`, workdir: "~/.ssh" });
  assert.ok(isRejected(ssh), `~/.ssh must reject: ${ssh.lastToolResult}`);
  assert.ok(!fs.existsSync(path.join(home, ".ssh", "config")));

  const hooks = await runCase({ command: `cp ${path.join(base, "x")} pre-commit`, workdir: path.join(work, ".git", "hooks") });
  assert.ok(isRejected(hooks), `.git/hooks must reject: ${hooks.lastToolResult}`);
  assert.ok(!fs.existsSync(path.join(work, ".git", "hooks", "pre-commit")));

  const linked = await runCase({ command: "touch out_via_link", workdir: path.join(work, "link_out") });
  assert.ok(isRejected(linked), `link_out must reject: ${linked.lastToolResult}`);
  assert.ok(!fs.existsSync(path.join(base, "outside", "out_via_link")));

  await runCase({ command: "touch live_root.txt" });
  assert.ok(fs.existsSync(path.join(work, "live_root.txt")));

  await runCase({ command: "touch live_rel.txt", workdir: "sub" });
  assert.ok(fs.existsSync(path.join(work, "sub", "live_rel.txt")));

  await runCase({ command: "touch live_sub.txt", workdir: path.join(work, "sub") });
  assert.ok(fs.existsSync(path.join(work, "sub", "live_sub.txt")));

  const missing = await runCase({ command: "touch missing_bin.txt" }, "/usr/bin:/bin");
  assert.ok(isRejected(missing), `missing binary must reject: ${missing.lastToolResult}`);
  assert.ok(!fs.existsSync(path.join(work, "missing_bin.txt")));
} finally {
  server.close();
}
"#;

#[test]
fn opencode_plugin_handles_compound_cd_workdir_and_fail_closed_cases() {
    let Some(node) = find_in_path("node") else {
        return;
    };
    let tmp = tempfile::tempdir().expect("tempdir");
    let home = tmp.path().canonicalize().expect("canonicalize home");
    let proj = home.join("projects/demo");
    let bin_dir = home.join("bin");
    std::fs::create_dir_all(&proj).expect("mkdir proj");
    std::fs::create_dir_all(&bin_dir).expect("mkdir bin");

    let sc_link = bin_dir.join("safe-chains");
    #[cfg(unix)]
    std::os::unix::fs::symlink(binary(), &sc_link).expect("symlink binary");

    let plugin_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("opencode-plugin.js");
    let runner_path = home.join("drive-plugin.mjs");
    let proj_str = proj.to_str().expect("utf8 proj").to_string();
    let plugin_url_json = serde_json::to_string(&format!("file://{}", plugin_path.display())).expect("serialize plugin url");
    let script = PLUGIN_DRIVER_SCRIPT
        .replace("__PLUGIN_URL_JSON__", &plugin_url_json)
        .replace("__PROJ_JSON__", &serde_json::to_string(&proj_str).expect("serialize proj"));
    std::fs::write(&runner_path, script).expect("write runner script");

    let existing_path = std::env::var("PATH").unwrap_or_default();
    let path_env = format!("{}:{existing_path}", bin_dir.display());
    let out = Command::new(&node)
        .arg(&runner_path)
        .env("HOME", &home)
        .env("PATH", &path_env)
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .expect("run node plugin test");
    assert!(
        out.status.success(),
        "node plugin test failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn opencode_plugin_resolves_workdir_with_root_and_blocks_escapes() {
    let Some(node) = find_in_path("node") else {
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
        scratch_proj.join(".git/hooks"),
        scratch_proj.join(".jj"),
        projects_proj.join("sub"),
        outside.clone(),
        ssh.clone(),
        bin_dir.clone(),
        fake_bin.clone(),
    ] {
        std::fs::create_dir_all(d).expect("mkdir fixture");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, scratch_proj.join("link_out")).expect("symlink link_out");
        std::os::unix::fs::symlink(binary(), bin_dir.join("safe-chains")).expect("symlink safe-chains");
        let crash = fake_bin.join("safe-chains");
        std::fs::write(&crash, "#!/bin/sh\nexit 1\n").expect("write crash binary");
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&crash, std::fs::Permissions::from_mode(0o755)).expect("chmod crash binary");
    }

    let plugin_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("opencode-plugin.js");
    let runner_path = home.join("workdir-matrix.mjs");
    let script = WORKDIR_MATRIX_SCRIPT
        .replace("__PLUGIN_URL_JSON__", &serde_json::to_string(&format!("file://{}", plugin_path.display())).expect("serialize plugin url"))
        .replace("__SCRATCH_JSON__", &serde_json::to_string(&scratch_proj).expect("serialize scratch_proj"))
        .replace("__PROJECTS_JSON__", &serde_json::to_string(&projects_proj).expect("serialize projects_proj"))
        .replace("__FAKE_BIN_JSON__", &serde_json::to_string(&fake_bin).expect("serialize fake_bin"))
        .replace("__SSH_JSON__", &serde_json::to_string(&ssh).expect("serialize ssh"))
        .replace("__OUTSIDE_JSON__", &serde_json::to_string(&outside).expect("serialize outside"));
    std::fs::write(&runner_path, script).expect("write matrix script");

    let existing_path = std::env::var("PATH").unwrap_or_default();
    let path_env = format!("{}:{existing_path}", bin_dir.display());
    let out = Command::new(&node)
        .arg(&runner_path)
        .env("HOME", &home)
        .env("PATH", &path_env)
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .expect("run node workdir matrix");
    assert!(
        out.status.success(),
        "node workdir matrix failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn live_opencode_drives_installed_safe_chains_plugin() {
    let Some(opencode) = find_in_path("opencode") else {
        return;
    };
    let Some(node) = find_in_path("node") else {
        return;
    };

    let tmp = tempfile::tempdir().expect("tempdir");
    let base = tmp.path().canonicalize().expect("canonicalize base");
    let work = base.join("work");
    let home = base.join("home");
    let bin_dir = base.join("bin");
    let data = base.join("data");
    let state = base.join("state");
    let cache = base.join("cache");
    let config_dir = home.join(".config/opencode");
    for d in [&work, &home, &bin_dir, &data, &state, &cache, &config_dir] {
        std::fs::create_dir_all(d).expect("mkdir live fixture");
    }

    #[cfg(unix)]
    std::os::unix::fs::symlink(binary(), bin_dir.join("safe-chains")).expect("symlink safe-chains");

    let (_out, err, code) = run_cli(&home, &["--setup", "--tool", "opencode"], None);
    assert_eq!(code, 0, "setup failed: {err}");
    assert!(config_dir.join("plugins/safe-chains.js").is_file());

    let driver = base.join("live-driver.mjs");
    std::fs::write(&driver, LIVE_DRIVER_SCRIPT).expect("write live driver");

    let existing_path = std::env::var("PATH").unwrap_or_default();
    let path_env = format!("{}:{existing_path}", bin_dir.display());
    let out = Command::new(&node)
        .arg(&driver)
        .env("OC_BASE", &base)
        .env("OC_BIN", &opencode)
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
    let Some(opencode) = find_in_path("opencode") else {
        return;
    };
    let Some(node) = find_in_path("node") else {
        return;
    };

    let tmp = tempfile::tempdir().expect("tempdir");
    let base = tmp.path().canonicalize().expect("canonicalize base");
    let work = base.join("work");
    let home = base.join("home");
    let outside = base.join("outside");
    let bin_dir = base.join("bin");
    let data = base.join("data");
    let state = base.join("state");
    let cache = base.join("cache");
    let config_dir = home.join(".config/opencode");
    for d in [
        work.join("sub"),
        work.join(".git/hooks"),
        home.join(".ssh"),
        outside.clone(),
        bin_dir.clone(),
        data,
        state,
        cache,
        config_dir.clone(),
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

    let (_out, err, code) = run_cli(&home, &["--setup", "--tool", "opencode"], None);
    assert_eq!(code, 0, "setup failed: {err}");

    let driver = base.join("live-workdir.mjs");
    std::fs::write(&driver, LIVE_WORKDIR_SCRIPT).expect("write live workdir driver");

    let existing_path = std::env::var("PATH").unwrap_or_default();
    let path_env = format!("{}:{existing_path}", bin_dir.display());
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
