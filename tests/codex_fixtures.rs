//! The hook against envelopes in Codex's two payload shapes, under `tests/fixtures/codex/<version>/`.
//!
//! From CLI 0.166 the hook input's top-level `cwd` is the folder the command runs in (the model's
//! `workdir`); before, it was the turn's own folder and the `workdir` was left out. The hook runs
//! in the turn folder, which is the workspace root, so each case replays with that as the process's
//! working directory, `projects/proj` under the test home. Each case holds the envelope, the reply
//! the hook gives and its exit code; the test replays each envelope through the built binary and
//! requires the same reply. The envelopes use the documented schema with `/Users/me` standing in for the test
//! home, replaced before replay so the folder resolution runs against real paths.

#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/hooks.rs"]
mod hooks;

use std::path::{Path, PathBuf};

const VERSIONS: &[&str] = &["0.164.0", "0.172.0", "0.178.0"];

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codex")
}

/// These tests are about what the `developer` level approves; the default approves nothing that
/// needs the folder.
fn choose_developer(home: &std::path::Path) {
    std::fs::create_dir_all(home.join(".config")).expect("mkdir .config");
    std::fs::write(home.join(".config/safe-chains.toml"), "[unknown_folder]\nwrites = \"developer\"\n").expect("write config");
}

fn replay(version: &str) -> usize {
    let dir = fixtures().join(version);
    let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir).expect("fixture dir").map(|e| e.expect("entry").path()).collect();
    entries.sort();
    let home_dir = hooks::canonical_tempdir();
    let home = home_dir.path().to_string_lossy().into_owned();
    choose_developer(home_dir.path());
    let mut cases = 0;
    for envelope_path in entries.iter().filter(|p| p.to_string_lossy().ends_with(".envelope.json")) {
        let stem = envelope_path.to_string_lossy().trim_end_matches(".envelope.json").to_string();
        let envelope = std::fs::read_to_string(envelope_path).expect("envelope");
        let session = home_dir.path().join("projects/proj");
        std::fs::create_dir_all(&session).expect("mkdir");
        let (stdout, _stderr, code) =
            hooks::run_hook_in(&["hook", "codex"], &envelope.replace("/Users/me", &home), Some(&session), Some(home_dir.path()));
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
    assert_eq!(replay("0.172.0"), 2, "expected the safe case and the elsewhere refusal");
}

#[test]
fn codex_0_178_0() {
    assert_eq!(replay("0.178.0"), 4, "expected safe, review-safe, remote-delete, and remote-bundle cases");
}

/// With no level chosen, a command that reads the folder it was not told is left to Codex's prompt.
#[test]
fn with_no_level_chosen_a_folder_less_git_status_is_not_approved() {
    let home = hooks::canonical_tempdir();
    let session = home.path().join("projects/proj");
    std::fs::create_dir_all(&session).expect("mkdir");
    let envelope = std::fs::read_to_string(fixtures().join("0.164.0/permission-request-safe.envelope.json")).expect("envelope");
    let envelope = envelope.replace("/Users/me", &home.path().to_string_lossy());
    let (stdout, _stderr, code) = hooks::run_hook_in(&["hook", "codex"], &envelope, Some(&session), Some(home.path()));
    assert_eq!((stdout.as_str(), code), ("", 0));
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
