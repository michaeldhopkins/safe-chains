//! The hook against envelopes in Codex's two payload shapes, under `tests/fixtures/codex/<version>/`.
//!
//! CLI 0.172.0 moved the folder the command runs in into `tool_input.cwd` and made the hook
//! input's `cwd` the turn's own folder; 0.164.0 and earlier omit the folder, and the command is
//! judged in the unknown folder. Each case holds the envelope, the reply the hook gives and its
//! exit code; the test replays each envelope through the built binary and requires the same
//! reply. The envelopes use the documented schema with `/Users/me` standing in for the test
//! home, replaced before replay so the folder resolution runs against real paths.

#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/hooks.rs"]
mod hooks;

use std::path::{Path, PathBuf};

const VERSIONS: &[&str] = &["0.164.0", "0.172.0"];

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codex")
}

fn replay(version: &str) -> usize {
    let dir = fixtures().join(version);
    let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir).expect("fixture dir").map(|e| e.expect("entry").path()).collect();
    entries.sort();
    let home = hooks::bare_home().to_string_lossy().into_owned();
    let mut cases = 0;
    for envelope_path in entries.iter().filter(|p| p.to_string_lossy().ends_with(".envelope.json")) {
        let stem = envelope_path.to_string_lossy().trim_end_matches(".envelope.json").to_string();
        let envelope = std::fs::read_to_string(envelope_path).expect("envelope");
        let (stdout, _stderr, code) = hooks::run_hook(&["hook", "codex"], &envelope.replace("/Users/me", &home));
        let want: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(format!("{stem}.reply.json")).expect("reply")).expect("reply json");
        let want_exit: i32 = std::fs::read_to_string(format!("{stem}.exit")).expect("exit").trim().parse().expect("exit code");
        assert_eq!(code, want_exit, "{stem}: exit code differs");
        let got: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_default();
        assert_eq!(got, want, "{stem}: reply differs");
        cases += 1;
    }
    cases
}

#[test]
fn codex_0_164_0() {
    assert_eq!(replay("0.164.0"), 2, "expected the folder-less safe and gated cases");
}

#[test]
fn codex_0_172_0() {
    assert_eq!(replay("0.172.0"), 2, "expected the folder-carrying safe case and the elsewhere refusal");
}

#[test]
fn every_fixture_version_has_a_test() {
    let mut found: Vec<String> = std::fs::read_dir(fixtures())
        .expect("fixtures/codex")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    found.sort();
    let mut listed: Vec<String> = VERSIONS.iter().map(|v| (*v).to_string()).collect();
    listed.sort();
    assert_eq!(found, listed, "each tests/fixtures/codex/<version> needs a named test and a VERSIONS entry");
}
