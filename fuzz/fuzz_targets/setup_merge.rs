#![no_main]

//! SETUP target: `--setup` merging into a settings file it did not write.
//!
//! `install` edits a file the user owns, and the shapes it meets are whatever a hand-edit or an
//! unknown schema version left behind. A wrong-typed key panicked cursor's installer, and under
//! `--auto-detect` that aborted the whole run — the user saw "Claude Code: installed" and every
//! tool after cursor was silently left UNPROTECTED, on a machine they now believed was covered.
//!
//! This generalizes `no_target_install_panics_or_clobbers_an_unreadable_config` from a table of
//! hand-written shapes to a search. Three properties:
//!
//! 1. No panic, whatever the existing file contains.
//! 2. On REFUSAL, the file is byte-identical. An unreadable file is usually a hand-edit or a schema
//!    we do not know, and rewriting config we did not understand is not ours to do.
//! 3. On SUCCESS, the result still parses as JSON. A merge that leaves the file unloadable is the
//!    same silent disabling by another route — the harness reads it, not us.
//!
//! Filesystem-driven because the property is about `install`, not about a parser. The homes and the
//! config path per target are discovered ONCE and reused, so an iteration is a write plus a call
//! rather than a directory tree. The directory is `$TMPDIR/sc-fuzz-setup-<pid>-<suffix>`. `setup_root`
//! registers `atexit` cleanup for normal and error exits and `prepare` wraps the panic hook so
//! aborts clean up too; the lock file inside it lets a later run sweep any directory left by SIGKILL.

use libfuzzer_sys::fuzz_target;
use setup_sweep::{SetupRoot, cleanup_registered, remove_dead_setup_dirs, setup_root};
use std::path::PathBuf;
use std::sync::OnceLock;

struct Bed {
    name: &'static str,
    home: PathBuf,
    config: PathBuf,
    is_json: bool,
    initial: Vec<u8>,
}

struct Prepared {
    // Held for the process lifetime. `atexit` and the panic-hook wrapper remove the directory on
    // normal, error, and abort exits; the open lock fd lets a later run sweep SIGKILLed runs.
    _root: SetupRoot,
    beds: Vec<Bed>,
}

/// One home per target, plus the config path that target actually writes — learned by letting it
/// install once into a clean tree rather than hardcoding filenames that would drift.
fn beds() -> &'static Vec<Bed> {
    static BEDS: OnceLock<Prepared> = OnceLock::new();
    &BEDS.get_or_init(prepare).beds
}

fn prepare() -> Prepared {
    // OpenCode honors these variables ahead of `home/.config/opencode`; clear them before setup
    // so the fuzzer stays inside its scratch root regardless of the host environment.
    for var in ["OPENCODE_CONFIG_DIR", "XDG_CONFIG_HOME", "OPENCODE_CONFIG", "OPENCODE_CONFIG_CONTENT"] {
        std::env::remove_var(var);
    }
    let tmp = std::env::temp_dir();
    // Sweep any directory left by a prior SIGKILLed run.
    remove_dead_setup_dirs(&tmp);
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        cleanup_registered();
        prev_hook(info);
    }));
    let root = setup_root(&tmp).expect("setup directory");
    let mut beds = Vec::new();
    for target in safe_chains::targets::registry() {
        let home = root.path().join(target.name());
        let _ = std::fs::create_dir_all(&home);
        for dir in target.detect_paths(&home) {
            let _ = std::fs::create_dir_all(&dir);
        }
        if let Ok(safe_chains::targets::InstallOutcome::Installed { path }) = target.install(&home) {
            assert!(path.starts_with(&home), "{}: installed outside scratch home: {}", target.name(), path.display());
            let is_json = path.extension().and_then(|e| e.to_str()) == Some("json");
            let initial = std::fs::read(&path).unwrap_or_default();
            beds.push(Bed { name: target.name(), home, config: path, is_json, initial });
        }
    }
    Prepared { _root: root, beds }
}

fuzz_target!(|data: &[u8]| {
    // Self-guard against vacuity: if discovery found no target that installs, every iteration below
    // would be a no-op and the run would report clean while asserting nothing.
    assert!(!beds().is_empty(), "no target produced an installed config; setup_merge would be testing nothing");
    for bed in beds() {
        let Some(target) = safe_chains::targets::find(bed.name) else {
            continue;
        };
        if std::fs::write(&bed.config, data).is_err() {
            continue;
        }
        let before = std::fs::read(&bed.config).unwrap_or_default();

        // Property 1 is that this line does not abort the process.
        let outcome = target.install(&bed.home);

        let after = std::fs::read(&bed.config).unwrap_or_default();
        match outcome {
            // `OutOfDate` (e.g. OpenCode seeing local edits in `safe-chains.js`) and `Skipped`
            // deliberately leave the user's file untouched, just like `Err`.
            Err(_) | Ok(safe_chains::targets::InstallOutcome::OutOfDate { .. } | safe_chains::targets::InstallOutcome::Skipped { .. }) => {
                assert!(before == after, "{}: refused or left the file alone but still rewrote it", bed.name);
            }
            // JSON targets must leave a parseable JSON document; non-JSON plugin targets (OpenCode's
            // `safe-chains.js`) are not JSON and must match the installed plugin bytes.
            Ok(
                safe_chains::targets::InstallOutcome::Installed { .. }
                | safe_chains::targets::InstallOutcome::Updated { .. }
                | safe_chains::targets::InstallOutcome::AlreadyConfigured { .. }
                | safe_chains::targets::InstallOutcome::NeedsAttention { .. },
            ) if bed.is_json => assert!(
                serde_json::from_slice::<serde_json::Value>(&after).is_ok(),
                "{}: merge produced a file the harness cannot parse:\n{}",
                bed.name,
                String::from_utf8_lossy(&after)
            ),
            Ok(
                safe_chains::targets::InstallOutcome::Installed { .. }
                | safe_chains::targets::InstallOutcome::Updated { .. }
                | safe_chains::targets::InstallOutcome::AlreadyConfigured { .. }
                | safe_chains::targets::InstallOutcome::NeedsAttention { .. },
            ) => assert!(after == bed.initial, "{}: plugin install left unexpected bytes", bed.name),
        }
    }
});
