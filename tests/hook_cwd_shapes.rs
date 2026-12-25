//! Table test covering malformed, null, missing, and empty `cwd` across every harness target.
//!
//! Targets and hook formats come directly from `safe_chains::targets::registry()`, so adding a
//! new target exercises it here without editing this file. Existing targets whose current answer on
//! a bad `cwd` is looser than on a good `cwd` are recorded in `KNOWN_LOOSER` rather than changed.

#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/hooks.rs"]
mod hooks;

use std::path::Path;

use safe_chains::targets::{GatedPolicy, HookFormat, Target};
use safe_chains::verdict::{SafetyLevel, Verdict};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CwdKind {
    Good,
    Number,
    List,
    Null,
    Missing,
    Empty,
}

impl CwdKind {
    const ALL: [Self; 6] = [Self::Good, Self::Number, Self::List, Self::Null, Self::Missing, Self::Empty];

    fn name(self) -> &'static str {
        match self {
            Self::Good => "good",
            Self::Number => "number",
            Self::List => "list",
            Self::Null => "null",
            Self::Missing => "missing",
            Self::Empty => "empty",
        }
    }

    fn value(self, good_dir: &str) -> Option<Value> {
        match self {
            Self::Good => Some(json!(good_dir)),
            Self::Number => Some(json!(42)),
            Self::List => Some(json!(["/w"])),
            Self::Null => Some(Value::Null),
            Self::Missing => None,
            Self::Empty => Some(json!("")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Allow,
    Silent,
    Context,
    Ask,
    Deny,
}

impl Answer {
    fn strictness(self, policy: GatedPolicy) -> u8 {
        match (policy, self) {
            (GatedPolicy::Defer, Self::Allow) => 0,
            (GatedPolicy::Defer, Self::Silent | Self::Context) => 1,
            (GatedPolicy::Defer, Self::Ask) => 2,
            (GatedPolicy::Defer, Self::Deny) => 3,
            (GatedPolicy::Ask | GatedPolicy::Deny, Self::Allow | Self::Silent | Self::Context) => 0,
            (GatedPolicy::Ask | GatedPolicy::Deny, Self::Ask) => 1,
            (GatedPolicy::Ask | GatedPolicy::Deny, Self::Deny) => 2,
        }
    }
}

const COMMANDS: [&str; 3] = ["ls", "rm -rf sub", "rm -rf /etc"];

type RowAnswers = [Answer; 6];

/// Recorded answers for `[good, number, list, null, missing, empty]` per `(format_label, command)`.
/// Any new target added to `targets::registry()` is still tested for good-cwd contract, no bad-cwd
/// approval of `rm -rf sub` / `rm -rf /etc`, and no bad-cwd answer looser than good.
const RECORDED: &[(&str, &str, RowAnswers)] = &[
    ("claude", "ls", [Answer::Allow, Answer::Deny, Answer::Deny, Answer::Allow, Answer::Allow, Answer::Allow]),
    ("claude", "rm -rf sub", [Answer::Allow, Answer::Deny, Answer::Deny, Answer::Silent, Answer::Silent, Answer::Silent]),
    ("claude", "rm -rf /etc", [Answer::Context, Answer::Deny, Answer::Deny, Answer::Context, Answer::Context, Answer::Context]),
    ("codex:pre_tool_use", "ls", [Answer::Silent, Answer::Deny, Answer::Deny, Answer::Silent, Answer::Silent, Answer::Silent]),
    ("codex:pre_tool_use", "rm -rf sub", [Answer::Silent, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny]),
    ("codex:pre_tool_use", "rm -rf /etc", [Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny]),
    ("codex:permission_request", "ls", [Answer::Allow, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Silent]),
    ("codex:permission_request", "rm -rf sub", [Answer::Allow, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Silent]),
    ("codex:permission_request", "rm -rf /etc", [Answer::Silent, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Silent]),
    ("antigravity:ask", "ls", [Answer::Allow, Answer::Ask, Answer::Ask, Answer::Ask, Answer::Allow, Answer::Allow]),
    ("antigravity:ask", "rm -rf sub", [Answer::Allow, Answer::Ask, Answer::Ask, Answer::Ask, Answer::Ask, Answer::Ask]),
    ("antigravity:ask", "rm -rf /etc", [Answer::Ask, Answer::Ask, Answer::Ask, Answer::Ask, Answer::Ask, Answer::Ask]),
    ("antigravity:deny", "ls", [Answer::Allow, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Allow, Answer::Allow]),
    ("antigravity:deny", "rm -rf sub", [Answer::Allow, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny]),
    ("antigravity:deny", "rm -rf /etc", [Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny]),
    ("cursor", "ls", [Answer::Allow, Answer::Deny, Answer::Deny, Answer::Allow, Answer::Allow, Answer::Allow]),
    ("cursor", "rm -rf sub", [Answer::Allow, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny]),
    ("cursor", "rm -rf /etc", [Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny]),
    ("gemini", "ls", [Answer::Allow, Answer::Deny, Answer::Deny, Answer::Allow, Answer::Allow, Answer::Allow]),
    ("gemini", "rm -rf sub", [Answer::Allow, Answer::Deny, Answer::Deny, Answer::Silent, Answer::Silent, Answer::Silent]),
    ("gemini", "rm -rf /etc", [Answer::Silent, Answer::Deny, Answer::Deny, Answer::Silent, Answer::Silent, Answer::Silent]),
    ("grok", "ls", [Answer::Allow, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny]),
    ("grok", "rm -rf sub", [Answer::Allow, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny]),
    ("grok", "rm -rf /etc", [Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny]),
    ("copilot", "ls", [Answer::Allow, Answer::Deny, Answer::Deny, Answer::Allow, Answer::Allow, Answer::Allow]),
    ("copilot", "rm -rf sub", [Answer::Allow, Answer::Deny, Answer::Deny, Answer::Silent, Answer::Silent, Answer::Silent]),
    ("copilot", "rm -rf /etc", [Answer::Silent, Answer::Deny, Answer::Deny, Answer::Silent, Answer::Silent, Answer::Silent]),
    ("qwen", "ls", [Answer::Allow, Answer::Deny, Answer::Deny, Answer::Allow, Answer::Allow, Answer::Allow]),
    ("qwen", "rm -rf sub", [Answer::Allow, Answer::Deny, Answer::Deny, Answer::Silent, Answer::Silent, Answer::Silent]),
    ("qwen", "rm -rf /etc", [Answer::Context, Answer::Deny, Answer::Deny, Answer::Context, Answer::Context, Answer::Context]),
    ("droid", "ls", [Answer::Allow, Answer::Deny, Answer::Deny, Answer::Allow, Answer::Allow, Answer::Allow]),
    ("droid", "rm -rf sub", [Answer::Allow, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny]),
    ("droid", "rm -rf /etc", [Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny]),
    ("opencode:ask", "ls", [Answer::Allow, Answer::Deny, Answer::Deny, Answer::Allow, Answer::Allow, Answer::Allow]),
    ("opencode:ask", "rm -rf sub", [Answer::Allow, Answer::Deny, Answer::Deny, Answer::Ask, Answer::Ask, Answer::Ask]),
    ("opencode:ask", "rm -rf /etc", [Answer::Ask, Answer::Deny, Answer::Deny, Answer::Ask, Answer::Ask, Answer::Ask]),
    ("opencode:deny", "ls", [Answer::Allow, Answer::Deny, Answer::Deny, Answer::Allow, Answer::Allow, Answer::Allow]),
    ("opencode:deny", "rm -rf sub", [Answer::Allow, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny]),
    ("opencode:deny", "rm -rf /etc", [Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny, Answer::Deny]),
];

const KNOWN_LOOSER: &[(&str, &str, CwdKind)] = &[];

fn format_label(target: &dyn Target, format: &dyn HookFormat) -> String {
    let formats = target.hook_formats();
    if formats.len() == 1 {
        return target.name().to_string();
    }
    match (target.name(), format.decision_pointer(), format.gated_policy()) {
        ("codex", "/hookSpecificOutput/permissionDecision", _) => "codex:pre_tool_use".to_string(),
        ("codex", "/hookSpecificOutput/decision/behavior", _) => "codex:permission_request".to_string(),
        ("antigravity", _, GatedPolicy::Ask) => "antigravity:ask".to_string(),
        ("antigravity", _, GatedPolicy::Deny) => "antigravity:deny".to_string(),
        ("opencode", _, GatedPolicy::Ask) => "opencode:ask".to_string(),
        ("opencode", _, GatedPolicy::Deny) => "opencode:deny".to_string(),
        (name, pointer, policy) => format!("{name}:{pointer}:{policy:?}"),
    }
}

fn cli_args(target: &dyn Target, format: &dyn HookFormat) -> Vec<&'static str> {
    let probe = format.cwd_envelope("ls", Some(&json!("/w")));
    let same = |candidate: Option<&dyn HookFormat>| {
        candidate.is_some_and(|c| c.decision_pointer() == format.decision_pointer() && c.gated_policy() == format.gated_policy())
    };
    if same(target.hook_format_for(&probe)) {
        return vec!["hook", target.name()];
    }
    assert!(same(target.hook_format_for_mode(&probe, true)), "{}: format is unreachable from CLI", target.name());
    vec!["hook", target.name(), "--deny-unapproved"]
}

fn has_shared_leaf(actual: &Value, sample: &Value) -> bool {
    match (actual, sample) {
        (Value::Object(a), Value::Object(s)) => s
            .iter()
            .any(|(k, sv)| a.get(k).is_some_and(|av| if sv.is_object() { has_shared_leaf(av, sv) } else { av.is_string() })),
        _ => false,
    }
}

fn is_context_only(format: &dyn HookFormat, actual: &Value) -> bool {
    let sample = format.render_context("probe");
    if sample.stdout.trim().is_empty() {
        return false;
    }
    serde_json::from_str::<Value>(sample.stdout.trim()).is_ok_and(|sample_json| has_shared_leaf(actual, &sample_json))
}

fn parse_answer(target_name: &str, format: &dyn HookFormat, stdout: &str, stderr: &str, code: i32) -> Result<Answer, String> {
    if stdout.trim().is_empty() {
        if code == 2 && !stderr.trim().is_empty() {
            return Ok(Answer::Deny);
        }
        if code != 0 {
            return Err(format!("empty stdout exited {code}"));
        }
        return Ok(Answer::Silent);
    }
    let v: Value = serde_json::from_str(stdout.trim()).map_err(|e| format!("invalid JSON `{stdout}`: {e}"))?;
    let decision = format
        .extra_decision_pointers()
        .iter()
        .chain(std::iter::once(&format.decision_pointer()))
        .find_map(|ptr| v.pointer(ptr).and_then(Value::as_str));
    let Some(decision) = decision else {
        if code == 0 && is_context_only(format, &v) {
            return Ok(Answer::Context);
        }
        return Err(format!("missing decision in `{stdout}`"));
    };
    let answer = match decision {
        "allow" | "auto_approve" => Answer::Allow,
        "ask" | "force_ask" => Answer::Ask,
        "deny" => Answer::Deny,
        other => return Err(format!("unknown decision `{other}` in `{stdout}`")),
    };
    let expected_code = if target_name == "grok" && answer == Answer::Deny { 2 } else { 0 };
    if code != expected_code {
        return Err(format!("expected exit {expected_code}, got {code} for `{stdout}`"));
    }
    Ok(answer)
}

fn expected_for_good(format: &dyn HookFormat, command: &str) -> Answer {
    if command == "rm -rf /etc" {
        return match format.gated_policy() {
            GatedPolicy::Defer if !format.render_context("probe").stdout.trim().is_empty() => Answer::Context,
            GatedPolicy::Defer => Answer::Silent,
            GatedPolicy::Ask => Answer::Ask,
            GatedPolicy::Deny => Answer::Deny,
        };
    }
    if format.render_response(Verdict::Allowed(SafetyLevel::Inert)).stdout.trim().is_empty() { Answer::Silent } else { Answer::Allow }
}

struct CheckContext<'a> {
    home: &'a Path,
    proj: &'a Path,
    good_dir: &'a str,
    failures: &'a mut Vec<String>,
    observed_looser: &'a mut Vec<(String, &'static str, CwdKind, Answer, Answer)>,
}

fn check_format_command(
    ctx: &mut CheckContext<'_>,
    target: &dyn Target,
    format: &dyn HookFormat,
    label: &str,
    args: &[&str],
    command: &'static str,
) {
    let mut row = [Answer::Silent; 6];
    for (idx, kind) in CwdKind::ALL.into_iter().enumerate() {
        let payload = format.cwd_envelope(command, kind.value(ctx.good_dir).as_ref());
        let (stdout, stderr, code) = hooks::run_hook_in(args, &payload, Some(ctx.proj), Some(ctx.home));
        match parse_answer(target.name(), format, &stdout, &stderr, code) {
            Ok(ans) => row[idx] = ans,
            Err(err) => ctx.failures.push(format!("{label} `{command}` cwd={}: {err} (stderr={stderr})", kind.name())),
        }
    }

    let want_good = expected_for_good(format, command);
    if row[0] != want_good {
        ctx.failures
            .push(format!("{label} `{command}` good cwd answered {:?}, expected {want_good:?}", row[0]));
    }
    for (idx, kind) in CwdKind::ALL.into_iter().enumerate().skip(1) {
        if command != "ls" && row[idx] == Answer::Allow {
            ctx.failures.push(format!("{label} `{command}` cwd={} wrongly approved", kind.name()));
        }
        if row[idx].strictness(format.gated_policy()) < row[0].strictness(format.gated_policy()) {
            ctx.observed_looser.push((label.to_string(), command, kind, row[idx], row[0]));
            if !KNOWN_LOOSER.contains(&(label, command, kind)) {
                ctx.failures.push(format!(
                    "{label} `{command}` cwd={} gave looser answer {:?} than good {:?}",
                    kind.name(),
                    row[idx],
                    row[0]
                ));
            }
        }
    }
    if let Some((_, _, recorded)) = RECORDED.iter().find(|(l, c, _)| *l == label && *c == command)
        && *recorded != row
    {
        ctx.failures
            .push(format!("{label} `{command}` answers changed: expected {recorded:?}, got {row:?}"));
    }
}

#[test]
fn cwd_shapes_table_across_every_target_in_the_registry() {
    let home = hooks::canonical_tempdir();
    let proj = home.path().join("projects/proj");
    let sub = proj.join("sub");
    std::fs::create_dir_all(&sub).expect("create workspace sub");
    let good_dir = sub.to_str().expect("utf-8 sub");

    let grok_home = match home.path().strip_prefix("/private") {
        Ok(rest) if rest.starts_with("var") => Path::new("/").join(rest),
        _ => home.path().to_path_buf(),
    };
    let grok_proj = grok_home.join("projects/proj");
    let grok_sub = grok_proj.join("sub");
    let grok_good_dir = grok_sub.to_str().expect("utf-8 grok sub");

    let mut labels_seen = Vec::new();
    let mut failures = Vec::new();
    let mut observed_looser = Vec::new();

    for target in safe_chains::targets::registry() {
        let (target_home, target_proj, target_good_dir) = if target.name() == "grok" {
            (grok_home.as_path(), grok_proj.as_path(), grok_good_dir)
        } else {
            (home.path(), proj.as_path(), good_dir)
        };
        let mut ctx = CheckContext {
            home: target_home,
            proj: target_proj,
            good_dir: target_good_dir,
            failures: &mut failures,
            observed_looser: &mut observed_looser,
        };
        for format in target.hook_formats() {
            let label = format_label(target.as_ref(), format);
            labels_seen.push(label.clone());
            let args = cli_args(target.as_ref(), format);
            for command in COMMANDS {
                check_format_command(&mut ctx, target.as_ref(), format, &label, &args, command);
            }
        }
    }

    for (label, command, _) in RECORDED {
        if !labels_seen.iter().any(|seen| seen == label) {
            failures.push(format!("RECORDED entry ({label}, {command}) no longer exists in registry()"));
        }
    }
    for (label, command, kind) in KNOWN_LOOSER {
        if !observed_looser.iter().any(|(l, c, k, _, _)| l == label && c == command && k == kind) {
            failures.push(format!("KNOWN_LOOSER entry ({label}, {command}, {}) is no longer looser", kind.name()));
        }
    }
    assert!(labels_seen.len() >= 10, "expected all hook formats from registry(), saw {labels_seen:?}");
    assert!(failures.is_empty(), "cwd shape table failures:\n  {}", failures.join("\n  "));
}
