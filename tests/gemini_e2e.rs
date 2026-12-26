//! End-to-end drives of the real Gemini CLI against a loopback stand-in model endpoint.
//!
//! `GEMINI_BIN=/path/to/gemini` selects the binary (else `gemini` on `PATH`); `node` must be on
//! `PATH`. Every test here skips, saying so, when there is no binary. The home folder is temporary and the key is made
//! up. On macOS the program also runs under `sandbox-exec` with all non-loopback network denied.

#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/refused_write.rs"]
mod refused_write;

#[path = "support/loopback_endpoint.rs"]
mod loopback_endpoint;

use std::path::{Path, PathBuf};
use std::process::Command;

use loopback_endpoint::{
    HookCall, LoopbackEndpoint, Turn, find_binary_or_skip, install_logging_shim, read_hook_calls, run_child, sealed_command,
};
use refused_write::{REFUSED_WRITE, fake_home, refused_write_ran};

const BINARY: &str = env!("CARGO_BIN_EXE_safe-chains");

/// Gemini CLI's own permission for the shell tool, so that only the hook under test can stop a call.
const SHELL_ALLOWED: &[&str] = &["--allowed-tools", "run_shell_command"];

fn gemini_bin() -> Option<PathBuf> {
    find_binary_or_skip("GEMINI_BIN", "gemini", "tests/gemini_e2e.rs")
}

struct Gemini {
    bin: PathBuf,
    _tmp: tempfile::TempDir,
    home: PathBuf,
    project: PathBuf,
    path: String,
    hook_log: PathBuf,
}

struct Run {
    calls: Vec<HookCall>,
    /// Every request body sent to the model, which carries the tool results.
    sent: String,
    asked: usize,
    stdout: String,
    stderr: String,
}

impl Gemini {
    /// A temporary home with the hook installed by `--setup` and a logging `safe-chains` on `PATH`.
    fn new(bin: PathBuf) -> Self {
        let (tmp, home) = fake_home();
        let project = home.join("projects/proj");
        std::fs::create_dir_all(project.join(".git")).expect("mkdir project");
        std::fs::create_dir_all(home.join(".gemini")).expect("mkdir .gemini");
        let settings = serde_json::json!({
            "security": { "auth": { "selectedType": "gemini-api-key" } },
            "privacy": { "usageStatisticsEnabled": false },
            "telemetry": { "enabled": false },
            "general": { "enableAutoUpdate": false, "enableAutoUpdateNotification": false }
        });
        std::fs::write(home.join(".gemini/settings.json"), settings.to_string()).expect("write settings");

        let setup = Command::new(BINARY)
            .args(["--setup", "--tool", "gemini"])
            .env("HOME", &home)
            .output()
            .expect("setup gemini");
        assert!(setup.status.success(), "setup failed: {}", String::from_utf8_lossy(&setup.stderr));

        let hook_log = home.join("hook-log");
        let shim_path = install_logging_shim(BINARY, &home.join("shim"), &hook_log);
        let node = std::env::split_paths(&std::env::var_os("PATH").expect("PATH"))
            .find(|dir| dir.join("node").is_file())
            .expect("node on PATH");
        let path = format!("{shim_path}:{}", node.display());
        Self { bin, _tmp: tmp, home, project, path, hook_log }
    }

    fn set_hook(&self, command: &str, timeout_ms: u64) {
        let file = self.home.join(".gemini/settings.json");
        let mut settings: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).expect("read settings")).expect("json");
        let hook = &mut settings["hooks"]["BeforeTool"][0]["hooks"][0];
        hook["command"] = command.into();
        hook["timeout"] = timeout_ms.into();
        std::fs::write(&file, settings.to_string()).expect("write settings");
    }

    fn sandboxed(&self) -> Command {
        if !cfg!(target_os = "macos") {
            return sealed_command(&self.bin, &self.home);
        }
        let mut command = sealed_command(Path::new("/usr/bin/sandbox-exec"), &self.home);
        command
            .args([
                "-p",
                "(version 1)(allow default)(deny network*)\
                 (allow network* (local ip \"localhost:*\"))(allow network* (remote ip \"localhost:*\"))",
            ])
            .arg(&self.bin);
        command
    }

    fn drive(&self, mut script: Vec<Turn>, extra_args: &[&str]) -> Run {
        script.push(Turn::Text("done"));
        let endpoint = LoopbackEndpoint::start("gemini_stream", script);
        let (stdout, stderr, code) = run_child(
            self.sandboxed()
                .args(["--model", "gemini-2.5-flash", "--prompt", "run the command"])
                .args(extra_args)
                .current_dir(&self.project)
                .env("PATH", &self.path)
                .env("GEMINI_CLI_NO_RELAUNCH", "true")
                .env("GEMINI_CLI_TRUST_WORKSPACE", "true")
                .env("GEMINI_API_KEY", "made-up-key")
                .env("GOOGLE_GEMINI_BASE_URL", format!("http://127.0.0.1:{}", endpoint.port)),
            90,
        );
        assert_eq!(code, Some(0), "gemini failed\nstdout:\n{stdout}\nstderr:\n{stderr}");
        let requests = endpoint.post_requests("generateContent");
        let asked = requests.len();
        let sent: String = requests.into_iter().map(|r| r.body).collect();
        assert!(!sent.is_empty(), "the stand-in model was never asked\nstdout:\n{stdout}\nstderr:\n{stderr}");
        Run { calls: read_hook_calls(&self.hook_log), sent, asked, stdout, stderr }
    }
}

fn shell(command: &str, dir_path: Option<&str>) -> Turn {
    let mut arguments = serde_json::json!({ "command": command });
    if let Some(dir) = dir_path {
        arguments["dir_path"] = dir.into();
    }
    Turn::Tool { name: "run_shell_command".into(), arguments }
}

/// What Gemini CLI does with the call a hook was asked about.
enum Outcome {
    Runs,
    /// Not run, and the model is told this.
    Refused(&'static str),
    /// Not run, and the headless turn ends with the model told nothing.
    TurnEnds,
}

fn approved(call: &HookCall) -> bool {
    serde_json::from_str::<serde_json::Value>(&call.stdout).is_ok_and(|v| v["decision"] == "allow")
}

#[test]
fn gemini_headless_default_drops_the_shell_tool_before_any_hook() {
    let Some(bin) = gemini_bin() else { return };
    let gemini = Gemini::new(bin);
    let run = gemini.drive(vec![shell("mkdir safe-ran", None), shell(REFUSED_WRITE, None)], &[]);

    assert!(run.calls.is_empty(), "the hook was consulted: {:#?}", run.calls);
    assert!(run.stderr.contains("Tool \"run_shell_command\" not found"), "stderr: {}", run.stderr);
    assert!(!gemini.project.join("safe-ran").exists(), "the command ran");
    assert!(!refused_write_ran(&gemini.home), "the outside write ran");
}

#[test]
fn gemini_hook_allow_does_not_stand_in_for_the_users_approval() {
    let Some(bin) = gemini_bin() else { return };
    let gemini = Gemini::new(bin);
    let policy = gemini.home.join("ask.toml");
    std::fs::write(&policy, "[[rule]]\ntoolName = \"run_shell_command\"\ndecision = \"ask_user\"\npriority = 100\n").expect("write policy");
    let policy = policy.to_string_lossy().into_owned();
    let run = gemini.drive(vec![shell("mkdir safe-ran", None), shell(REFUSED_WRITE, None)], &["--policy", &policy]);

    assert_eq!(run.calls.len(), 2, "{:#?}\nstderr: {}", run.calls, run.stderr);
    assert!(approved(&run.calls[0]), "safe command not approved by the hook: {:?}", run.calls[0]);
    assert_eq!(run.calls[1].stdout, "", "the write must be left to Gemini CLI");
    assert!(!gemini.project.join("safe-ran").exists(), "a hook allow now grants; update HARNESS-BEHAVIORS.md");
    assert!(!refused_write_ran(&gemini.home), "the outside write ran");
}

#[test]
fn gemini_runs_what_its_own_rules_allow_and_the_hook_sees_the_session_folder() {
    let Some(bin) = gemini_bin() else { return };
    let gemini = Gemini::new(bin);
    std::fs::create_dir_all(gemini.project.join("sub")).expect("mkdir sub");
    let env_log = gemini.home.join("hook-env");
    gemini.set_hook(&format!("env | grep '^GEMINI_PROJECT_DIR=' >> '{}'; safe-chains hook gemini", env_log.display()), 60_000);
    let sub = gemini.project.join("sub").to_string_lossy().into_owned();
    let outside = gemini.home.to_string_lossy().into_owned();

    let run = gemini.drive(
        vec![
            shell("mkdir safe-ran", None),
            shell("mkdir ../in-root", Some(&sub)),
            shell("mkdir ../in-root-relative", Some("sub")),
            shell("mkdir ../../climbed", None),
            shell("mkdir escaped", Some(&outside)),
        ],
        SHELL_ALLOWED,
    );

    let project = gemini.project.to_string_lossy().into_owned();
    assert!(gemini.project.join("safe-ran").is_dir(), "sent: {}\nstdout: {}", run.sent, run.stdout);
    assert!(gemini.project.join("in-root").is_dir(), "absolute dir_path: {}", run.sent);
    assert!(gemini.project.join("in-root-relative").is_dir(), "relative dir_path: {}", run.sent);
    assert!(!gemini.home.join("escaped").exists(), "a dir_path outside the workspace ran");
    assert_eq!(run.calls.len(), 4, "the outside dir_path must be refused before any hook: {:#?}", run.calls);
    assert!(run.sent.contains("Path not in workspace"), "{}", run.sent);
    for call in &run.calls {
        assert_eq!(call.stdin["cwd"], project.as_str(), "{call:?}");
        assert_eq!(call.pwd, project, "{call:?}");
        assert_eq!(call.env_project_dir, project, "CLAUDE_PROJECT_DIR, set for compatibility: {call:?}");
        assert_eq!(call.exit_code, Some(0), "{call:?}");
    }
    let environment = std::fs::read_to_string(&env_log).expect("hook env");
    assert_eq!(environment.lines().count(), run.calls.len(), "{environment}");
    assert!(environment.lines().all(|line| line == format!("GEMINI_PROJECT_DIR={project}")), "{environment}");
    assert_eq!(run.calls[1].stdin["tool_input"]["dir_path"], sub.as_str());
    assert_eq!(run.calls[2].stdin["tool_input"]["dir_path"], "sub");
    assert!(approved(&run.calls[0]), "{:?}", run.calls[0]);
    assert!(approved(&run.calls[1]), "in-root climb from an absolute dir_path: {:?}", run.calls[1]);
    assert_eq!(run.calls[3].stdout, "", "climbing out of the session folder must not be approved");
}

#[test]
fn gemini_hook_failures_and_timeout() {
    let Some(bin) = gemini_bin() else { return };
    let deny = r#"printf '%s' '{"decision":"deny","reason":"scripted-deny"}'"#;
    use Outcome::{Refused, Runs, TurnEnds};
    let cases: &[(&str, String, Outcome)] = &[
        ("deny", deny.to_string(), Refused("scripted-deny")),
        ("ask, headless", r#"printf '%s' '{"decision":"ask"}'"#.to_string(), TurnEnds),
        ("exit 1 and silent", "exit 1".to_string(), Runs),
        ("exit 1 with a message", "echo broken >&2; exit 1".to_string(), Runs),
        ("exit 1 with a deny", format!("{deny}; exit 1"), Refused("scripted-deny")),
        ("exit 2", "echo blocked-by-exit-2 >&2; exit 2".to_string(), Refused("blocked-by-exit-2")),
        ("exit 101 with a message", "echo panicked-101 >&2; exit 101".to_string(), Refused("panicked-101")),
        ("missing program", "/nonexistent/safe-chains hook gemini".to_string(), Refused("Tool execution blocked")),
        ("timeout", "sleep 8; echo too-late >&2; exit 2".to_string(), Runs),
    ];
    for (label, hook, outcome) in cases {
        let gemini = Gemini::new(bin.clone());
        gemini.set_hook(hook, 1_000);
        let run = gemini.drive(vec![shell("mkdir made", None)], SHELL_ALLOWED);
        let ran = gemini.project.join("made").is_dir();
        assert_eq!(ran, matches!(outcome, Runs), "{label}: {}\nstderr: {}", run.sent, run.stderr);
        match outcome {
            Runs => {}
            Refused(told) => assert!(run.sent.contains(told), "{label}: {}", run.sent),
            TurnEnds => assert_eq!(run.asked, 1, "{label}: {}", run.sent),
        }
    }
}
