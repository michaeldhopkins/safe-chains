//! The config an in-process test reads.
//!
//! Classification looks up `~/.config/safe-chains.toml` and a project `.safe-chains.toml`. Under
//! `cfg(test)` those lookups come here, so a suite does not measure the config of whoever ran it.
//! The default root is a directory in the build tree, created once and reused. A
//! `tempfile::TempDir` kept in a static is never dropped, so every test process used to leave an
//! empty `.tmp*` directory in `$TMPDIR`. A test that is about config passes its own files through
//! [`with_user_config`] or [`with_project_config`].

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

thread_local! {
    static FIXTURE: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    static FORCE_EMPTY: Cell<usize> = const { Cell::new(0) };
}

static EMPTY: OnceLock<PathBuf> = OnceLock::new();

/// The cargo target directory: `CARGO_TARGET_DIR` when the build set one, otherwise
/// `<manifest>/target`.
pub(crate) fn build_dir() -> PathBuf {
    let dir = match std::env::var_os("CARGO_TARGET_DIR") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target"),
    };
    if dir.is_absolute() { dir } else { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(dir) }
}

fn empty_root() -> PathBuf {
    EMPTY.get_or_init(prepare_empty_root).clone()
}

fn prepare_empty_root() -> PathBuf {
    let path = build_dir().join("sc-harness-empty");
    std::fs::create_dir_all(&path).expect("empty config root");
    for stale in [path.join(".safe-chains.toml"), path.join(".config").join("safe-chains.toml"), path.join(".claude").join("settings.json")]
    {
        discard_stale(&stale);
    }
    path
}

fn discard_stale(path: &Path) {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => panic!("remove {}: {err}", path.display()),
    }
}

/// The directory the loader treats as `$HOME` when it looks for a config file.
pub(crate) fn config_home() -> PathBuf {
    if FORCE_EMPTY.with(Cell::get) > 0 {
        return empty_root();
    }
    FIXTURE.with(|slot| slot.borrow().clone()).unwrap_or_else(empty_root)
}

/// Where a project `.safe-chains.toml` search starts. Never the process's current directory.
pub(crate) fn repo_search_root() -> PathBuf {
    config_home()
}

/// Holds the one-time registry load on the empty root, even when the initializing thread has a
/// fixture installed.
pub(crate) struct ForceEmpty;

impl ForceEmpty {
    pub(crate) fn install() -> Self {
        FORCE_EMPTY.with(|flag| flag.set(flag.get().saturating_add(1)));
        Self
    }
}

impl Drop for ForceEmpty {
    fn drop(&mut self) {
        FORCE_EMPTY.with(|flag| flag.set(flag.get().saturating_sub(1)));
    }
}

struct FixtureGuard {
    previous: Option<PathBuf>,
    _dir: Option<tempfile::TempDir>,
}

impl FixtureGuard {
    fn install(root: PathBuf, dir: Option<tempfile::TempDir>) -> Self {
        let previous = FIXTURE.with(|slot| slot.replace(Some(root)));
        Self { previous, _dir: dir }
    }
}

impl Drop for FixtureGuard {
    fn drop(&mut self) {
        let previous = self.previous.take();
        FIXTURE.with(|slot| *slot.borrow_mut() = previous);
    }
}

/// Run `body` with `root` as the config home. The caller keeps `root` alive. No command overlay:
/// this is how a search is pointed at a directory the test already filled in.
pub(crate) fn with_root<R>(root: &Path, body: impl FnOnce() -> R) -> R {
    let guard = FixtureGuard::install(root.to_path_buf(), None);
    let result = body();
    drop(guard);
    result
}

/// Run `body` with `user_toml` as the user config. Command specs reach the classifier through the
/// test overlay, which is dropped when `body` returns. A source that does not load contributes no
/// commands and still stands as the file the level and folder readers open.
pub(crate) fn with_user_config<R>(user_toml: &str, body: impl FnOnce() -> R) -> R {
    let dir = tempfile::tempdir().expect("config fixture");
    write_user(dir.path(), user_toml);
    run_with(dir, user_toml, None, body)
}

/// Run `body` with a project `.safe-chains.toml` of `project_toml`. `user_toml` receives that
/// file's canonical directory and its sha256, and its return value is the user config. The
/// project's commands apply only when that user config's `[[trusted]]` pin matches the file.
pub(crate) fn with_project_config<R>(project_toml: &str, user_toml: impl FnOnce(&Path, &str) -> String, body: impl FnOnce() -> R) -> R {
    let dir = tempfile::tempdir().expect("config fixture");
    let root = dir.path().to_path_buf();
    let project_path = root.join(super::REPO_FILENAME);
    std::fs::write(&project_path, project_toml).expect("write project config");
    let canon = std::fs::canonicalize(&root).unwrap_or(root);
    let hash = super::sha256_hex(project_toml.as_bytes());
    let user = user_toml(&canon, &hash);
    write_user(dir.path(), &user);
    run_with(dir, &user, Some(project_path), body)
}

fn write_user(root: &Path, user_toml: &str) {
    let config_dir = root.join(".config");
    std::fs::create_dir_all(&config_dir).expect("config dir");
    std::fs::write(config_dir.join(super::USER_FILENAME), user_toml).expect("write user config");
}

fn run_with<R>(dir: tempfile::TempDir, user: &str, project: Option<PathBuf>, body: impl FnOnce() -> R) -> R {
    let root = dir.path().to_path_buf();
    let project_root = project.as_deref().and_then(Path::parent).map(Path::to_path_buf);
    let guard = FixtureGuard::install(root, Some(dir));
    let sources = overlay_sources(user, project.as_deref());
    let result = if sources.is_empty() {
        body()
    } else {
        let refs: Vec<(&str, &str)> = sources.iter().map(|(s, c)| (s.as_str(), *c)).collect();
        crate::registry::with_test_custom(&refs, project_root.as_deref(), body)
    };
    drop(guard);
    result
}

fn overlay_sources(user: &str, project: Option<&Path>) -> Vec<(String, &'static str)> {
    let mut parts = Vec::new();
    let mut trusted = Vec::new();
    if let Ok(loaded) = super::super::user_schema::validate_user_config(user) {
        trusted = loaded.trusted;
        if !loaded.command.is_empty() {
            parts.push((user.to_string(), "custom-user"));
        }
    }
    if let Some(path) = project
        && let Ok(bytes) = std::fs::read(path)
        && super::repo_is_trusted(path, &bytes, &trusted)
        && let Ok(text) = std::str::from_utf8(&bytes)
        && let Some(dir) = path.parent()
        && super::super::user_schema::load_custom_entries(
            text,
            "custom-project",
            super::entry_name::EntrySource::Project,
            Some(super::entry_name::ProjectScope::at(dir)),
        )
        .is_ok_and(|l| !l.entries.is_empty())
    {
        parts.push((text.to_string(), "custom-project"));
    }
    parts
}
