//! `--suggest` writes a config, and WHICH file it writes is a trust question.
//!
//! Its output asks the reader for a trust decision — "add this pin to ~/.config/safe-chains.toml" —
//! so the file it offers has to be one the reader can predict from the command they typed. Two ways
//! that went wrong, one fixed here and one already fixed but ungarded:
//!
//! 1. The search for an existing `.safe-chains.toml` walked to the filesystem root, so a config in
//!    any ancestor captured the write. With a `~/.safe-chains.toml` present, every `--suggest` run
//!    anywhere beneath `$HOME` rewrote that file instead of a project one.
//! 2. Merging into a file that is not valid TOML produces a file that is still not valid TOML, which
//!    safe-chains can never load — so reporting success and handing over a pin for it sends the
//!    reader off to approve something that cannot work.
//!
//! Integration rather than unit tests because both are about what the PROCESS does to the
//! filesystem, and (1) is decided from the real `current_dir`.
#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::process::Command;

/// A command no registry entry can match, so `--suggest` reaches its generating path.
const UNKNOWN: &str = "frobnicatezzz --wibble";

fn suggest_in(dir: &std::path::Path) -> std::process::Output {
    let home = tempfile::tempdir().expect("tempdir");
    Command::new(env!("CARGO_BIN_EXE_safe-chains"))
        .arg("--suggest")
        .arg(UNKNOWN)
        .current_dir(dir)
        .env("HOME", home.path())
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .expect("spawn safe-chains")
}

/// An ancestor config outside the project must be left alone: the write belongs to the project whose
/// commands were analysed, not to whatever `.safe-chains.toml` happens to sit above it.
#[test]
fn suggest_never_writes_a_config_above_the_project_root() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let outside = tmp.path().join("outside.toml.marker");
    let ancestor_cfg = tmp.path().join(".safe-chains.toml");
    std::fs::write(&ancestor_cfg, "# ancestor, must not be touched\n").expect("write ancestor");
    std::fs::write(&outside, "x").expect("marker");

    let proj = tmp.path().join("proj");
    let sub = proj.join("a").join("b");
    std::fs::create_dir_all(&sub).expect("mkdir");
    std::fs::create_dir_all(proj.join(".git")).expect("mkdir .git");

    let before = std::fs::read(&ancestor_cfg).expect("read ancestor");
    let out = suggest_in(&sub);
    let after = std::fs::read(&ancestor_cfg).expect("read ancestor after");

    assert_eq!(
        before,
        after,
        "--suggest rewrote a config ABOVE the project root; stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    // `--suggest` is informational and creates nothing, so what has to be checked is the path it
    // OFFERS: the project root, never the ancestor. That is the property this test was always
    // about — the write was just how it used to be observable.
    let stdout = String::from_utf8_lossy(&out.stdout);
    let offered = proj.join(".safe-chains.toml");
    assert!(stdout.contains(&offered.to_string_lossy().to_string()), "expected the project-root path to be offered; stdout={stdout}");
    assert!(
        !stdout.contains(&ancestor_cfg.to_string_lossy().to_string()),
        "--suggest offered a config ABOVE the project root; stdout={stdout}"
    );
    assert!(!offered.exists(), "--suggest created a file; it is informational and must write nothing");
}

/// A project config that is not valid TOML must be refused and left byte-identical — never merged
/// into and never pinned.
#[test]
fn suggest_leaves_an_unparseable_config_byte_identical() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let proj = tmp.path().join("proj");
    std::fs::create_dir_all(proj.join(".git")).expect("mkdir .git");
    let cfg = proj.join(".safe-chains.toml");
    const MALFORMED: &[u8] = b"[[custom]\nname = \"unclosed\n";
    std::fs::write(&cfg, MALFORMED).expect("write malformed");

    let out = suggest_in(&proj);

    assert_eq!(std::fs::read(&cfg).expect("read back"), MALFORMED, "--suggest modified a config it could not parse");
    assert!(
        !out.status.success(),
        "--suggest reported success over an unparseable config; stdout={}",
        String::from_utf8_lossy(&out.stdout)
    );
}

const INVENTED: &str = "invented-token-5d1e";

fn printed(out: &std::process::Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
}

fn project(tmp: &std::path::Path) -> std::path::PathBuf {
    let proj = tmp.join("proj");
    std::fs::create_dir_all(proj.join(".git")).expect("mkdir .git");
    proj
}

/// The error for a broken file names where and why, and never the text of the line.
#[test]
fn suggest_never_prints_the_text_of_a_config_it_cannot_parse() {
    let cases = [
        (format!("token {INVENTED}\n"), 1),
        (format!("# ok\ntoken = {INVENTED}\n"), 2),
        (format!("a = 1\na = \"{INVENTED}\"\n"), 2),
        (format!("# one\n\n# three\ntoken = {INVENTED}\n"), 4),
    ];
    for (broken, line) in cases {
        let tmp = tempfile::tempdir().expect("tempdir");
        let proj = project(tmp.path());
        std::fs::write(proj.join(".safe-chains.toml"), &broken).expect("write");

        let out = suggest_in(&proj);

        let said = printed(&out);
        assert!(!out.status.success(), "{broken:?}: {said}");
        assert!(!said.contains(INVENTED), "{broken:?} was quoted: {said}");
        assert!(said.contains(&format!("isn't valid TOML (line {line}: ")), "{broken:?}: {said}");
    }
}

/// A project file that leads out of its folder, or is not a regular file, is not read.
#[cfg(unix)]
#[test]
fn suggest_does_not_read_a_link_out_of_the_folder() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let elsewhere = tmp.path().join("credentials");
    std::fs::write(&elsewhere, format!("token = \"{INVENTED}\"\n")).expect("write");
    for target in [elsewhere.clone(), std::path::PathBuf::from("../credentials"), tmp.path().join("missing")] {
        let case = tempfile::tempdir_in(tmp.path()).expect("tempdir");
        let proj = case.path().join("proj");
        std::fs::create_dir_all(proj.join(".git")).expect("mkdir .git");
        let link_target = if target.is_relative() { std::path::PathBuf::from("../../credentials") } else { target };
        std::os::unix::fs::symlink(&link_target, proj.join(".safe-chains.toml")).expect("symlink");

        let out = suggest_in(&proj);

        let said = printed(&out);
        assert!(!out.status.success(), "{link_target:?}: {said}");
        assert!(said.contains("skipped"), "{link_target:?}: {said}");
        assert!(said.contains("Fix or remove it"), "{link_target:?}: {said}");
        assert!(!said.contains("Replace it with a plain file"), "{link_target:?}: {said}");
        assert!(!said.contains("so safe-chains will not read it"), "{link_target:?}: {said}");
        assert!(!said.contains("sha256"), "{link_target:?} was pinned: {said}");
    }

    let proj = project(tmp.path());
    std::fs::create_dir(proj.join(".safe-chains.toml")).expect("mkdir");
    let out = suggest_in(&proj);
    let said = printed(&out);
    assert!(said.contains("skipped"), "{said}");
    assert!(said.contains("Fix or remove it"), "{said}");
    assert!(!said.contains("Replace it with a plain file"), "{said}");
    assert!(!said.contains("so safe-chains will not read it"), "{said}");
}

#[test]
fn suggest_does_not_tell_you_to_replace_an_oversized_file_with_a_plain_file() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let proj = project(tmp.path());
    std::fs::write(proj.join(".safe-chains.toml"), vec![b'\n'; 1024 * 1024 + 1]).expect("write");
    let out = suggest_in(&proj);
    let said = printed(&out);
    assert!(!out.status.success(), "{said}");
    assert!(said.contains("skipped"), "{said}");
    assert!(said.contains("Fix or remove it"), "{said}");
    assert!(said.contains("1 MiB"), "{said}");
    assert!(!said.contains("Replace it with a plain file"), "{said}");
    assert!(!said.contains("so safe-chains will not read it"), "{said}");
}
