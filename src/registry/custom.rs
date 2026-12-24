use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use super::deny::DenyRule;
use super::insert::SpecRegistry;
use super::types::CommandSpec;
use super::user_schema::{TrustedEntry, load_custom_entries, validate_user_config};

#[path = "custom_pins.rs"]
mod pins;

use pins::repo_is_trusted;
#[cfg(test)]
use pins::sha256_hex;
pub(crate) use pins::{PinMatch, pin_match, project_file_from, project_root_from};

const REPO_FILENAME: &str = ".safe-chains.toml";
const USER_FILENAME: &str = "safe-chains.toml";

/// Walk up from the search start looking for a project-level custom TOML.
/// The binary starts at the process directory unless a hook installed another folder. An
/// installed `None` finds nothing and does not fall back to the process directory. Tests start
/// at the harness root and do not climb: a file above it belongs to the machine running the suite.
fn find_repo_custom() -> Option<PathBuf> {
    let mut dir = search_start()?;
    loop {
        let candidate = dir.join(REPO_FILENAME);
        if candidate.is_file() {
            return Some(candidate);
        }
        if !climbs() || !dir.pop() {
            return None;
        }
    }
}

/// The binary walks to the filesystem root. Tests stay in the harness root.
fn climbs() -> bool {
    #[cfg(test)]
    {
        false
    }
    #[cfg(not(test))]
    {
        true
    }
}

#[cfg(not(test))]
static PROJECT_SEARCH: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();

/// Where the project-file walk starts. `Unnamed` reads no file and does not fall back to the
/// process directory. `Unusable` was named and cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectRoot {
    Unnamed,
    Ready,
    Unusable,
}

/// Install the directory the project-file walk starts from.
///
/// The first call wins. Unit tests ignore the installed path and keep the harness root: a
/// process-wide start cannot be cleared between tests.
#[must_use]
pub fn install_project_search(root: Option<&str>) -> ProjectRoot {
    let found = readable_dir(root);
    let status = match (root.is_some(), found.is_some()) {
        (false, _) => ProjectRoot::Unnamed,
        (true, true) => ProjectRoot::Ready,
        (true, false) => ProjectRoot::Unusable,
    };
    #[cfg(not(test))]
    {
        let _ = PROJECT_SEARCH.set(found);
    }
    status
}

/// An absolute directory this process can list, or nothing. A relative path, a missing path, a
/// file, or a directory that cannot be read does not become a search start, so the walk does not
/// begin at its parent.
fn readable_dir(root: Option<&str>) -> Option<PathBuf> {
    let root = root.filter(|text| text.starts_with('/') && !text.contains('\0'))?;
    let canon = fs::canonicalize(root).ok()?;
    if !canon.is_dir() || fs::read_dir(&canon).is_err() {
        return None;
    }
    Some(canon)
}

fn search_start() -> Option<PathBuf> {
    #[cfg(test)]
    {
        Some(harness::repo_search_root())
    }
    #[cfg(not(test))]
    match PROJECT_SEARCH.get() {
        Some(installed) => installed.clone(),
        None => env::current_dir().ok(),
    }
}

/// `~/.config/safe-chains.toml` — the ONLY user-config location. `XDG_CONFIG_HOME` is
/// deliberately NOT honored: it's an agent-mutable env var, and if a harness ever passed the
/// agent's environment to the hook, a redirected `XDG_CONFIG_HOME` could point the trust root at
/// an agent-writable directory (plant a "grant everything" config, load it as trusted). Reading
/// only from the real home directory closes that off — a common stance for a security-sensitive
/// CLI. Trades away XDG relocation until a protected third-party config location exists.
pub(super) fn find_user_custom() -> Option<PathBuf> {
    let candidate = config_root()?.join(".config").join(USER_FILENAME);
    candidate.is_file().then_some(candidate)
}

/// `$HOME` in the binary. Tests get the harness root instead, so a suite does not read the
/// config of whoever ran it. `XDG_CONFIG_HOME` is not a location here, in either build.
fn config_root() -> Option<PathBuf> {
    #[cfg(test)]
    {
        Some(harness::config_home())
    }
    #[cfg(not(test))]
    crate::process_home::var_os().map(PathBuf::from)
}

fn parse_trusted(source: &str) -> Vec<TrustedEntry> {
    validate_user_config(source).map(|c| c.trusted).unwrap_or_default()
}

fn parse_level(source: &str) -> Option<String> {
    validate_user_config(source).ok()?.level
}

/// The `level = "…"` ceiling from the USER config (`~/.config/safe-chains.toml`) only — the
/// write-protected location an agent cannot rewrite. Returns the raw name (the caller validates it
/// against the known levels; an unknown name falls back to the default band). `None` when no config,
/// no `level`, or local config is disabled (`SAFE_CHAINS_NO_LOCAL`). The repo file (`find_repo_custom`)
/// is NEVER consulted here — a repo `.safe-chains.toml` cannot raise the ceiling (the agent writes it).
pub(crate) fn user_config_level() -> Option<String> {
    if env::var_os("SAFE_CHAINS_NO_LOCAL").is_some() {
        return None;
    }
    let path = find_user_custom()?;
    let source = fs::read_to_string(&path).ok()?;
    parse_level(&source)
}

/// The file `spelled` names, once `.` and `..` are collapsed and links are followed.
/// A bare name is not a path. The working directory is the one the command is judged in.
pub(crate) fn canonical_program(spelled: &str) -> Option<PathBuf> {
    if crate::pathctx::target_is_remote()
        || spelled.is_empty()
        || spelled.contains('\0')
        || spelled.contains('$')
        || spelled.starts_with('~')
        || !spelled.contains('/')
    {
        return None;
    }
    let path = if spelled.starts_with('/') {
        PathBuf::from(spelled)
    } else {
        let cwd = crate::pathctx::cwd()
            .filter(|cwd| cwd.starts_with('/') && !cwd.contains('\0'))
            .map(PathBuf::from)
            .or_else(|| env::current_dir().ok())?;
        cwd.join(spelled)
    };
    let canon = fs::canonicalize(path).ok()?;
    canon.is_file().then_some(canon)
}

/// The custom spec for this invocation. The name as written wins, so a project entry someone
/// spelled as a relative path still matches that spelling. A path that names no such entry is
/// then the canonical file, and only an entry stored under that exact path matches it.
pub(crate) fn spec_for<'a>(map: &'a HashMap<String, CommandSpec>, invocation: &str, spelled: &str) -> Option<&'a CommandSpec> {
    if let Some(spec) = map.get(invocation) {
        return Some(spec);
    }
    let canon = canonical_program(spelled)?;
    map.get(canon.to_str()?)
}

/// Load a USER-SUPPLIED custom TOML without letting a bad one take the process down.
///
/// `load_toml` panics on anything it cannot validate — an unparseable file, an unknown behavior
/// hook, a bad enum value; there are ~40 such assertions. That is right for the built-in
/// `commands/*.toml`, which are compiled in and validated at build time: a panic there is a broken
/// build. It is wrong for a file a USER wrote. A single typo in `~/.config/safe-chains.toml` made
/// EVERY invocation abort with exit 101 — including the hook, and a crashed PreToolUse hook means
/// the harness proceeds, so an ordinary mistake silently disabled safe-chains altogether.
///
/// Skipping the file fails SAFE: the custom definitions do not load, so nothing is widened, and the
/// built-in registry keeps deciding. The message goes to stderr rather than stdout so it cannot be
/// mistaken for a hook decision.
/// Fuzz/test seam onto [`load_custom_file`]: how many command definitions a config SOURCE yields,
/// and whether a repo-scoped load stripped an output claim.
///
/// Exposed because a repo `.safe-chains.toml` is the one input an attacker can place in a
/// repository, and this is the function that reads it. It has already aborted the process once —
/// `load_toml` panicked on a wrong-typed key, and since the hook is a PreToolUse hook, an abort
/// means the harness proceeds, so an ordinary typo silently disabled safe-chains altogether. The
/// filesystem path cannot be fuzzed because `CUSTOM_REGISTRY` is a `LazyLock` read once per
/// process, so the seam takes the source directly.
fn load_custom_file(source: &str, category: &str, path: &Path) -> (Vec<(CommandSpec, bool)>, Vec<DenyRule>, Vec<TrustedEntry>) {
    match load_custom_entries(source, category) {
        Ok(loaded) => (loaded.specs, loaded.denies, loaded.trusted),
        Err(why) => {
            skip(path, &why);
            (Vec::new(), Vec::new(), Vec::new())
        }
    }
}

#[doc(hidden)]
pub fn fuzz_load_config(source: &str, repo_scope: bool) -> usize {
    let path = Path::new("<fuzz>");
    let category = if repo_scope { "custom-project" } else { "custom-user" };
    let (specs, _, _) = load_custom_file(source, category, path);
    let specs: Vec<CommandSpec> = specs.into_iter().map(|(s, _)| s).collect();
    if repo_scope {
        return specs.into_iter().map(repo_scoped).filter(|s| s.output.is_none()).count();
    }
    specs.len()
}

fn skip(path: &Path, why: &str) {
    #[cfg(not(fuzzing))]
    eprintln!(
        "safe-chains: ignoring {} — {why}\n  Built-in commands are unaffected; fix the file to \
         re-enable your custom ones.",
        path.display()
    );
    #[cfg(fuzzing)]
    let _ = (path, why);
}

/// Strip the fields a REPO-level custom TOML may not carry.
///
/// `[command.output]` is dropped for the reason `level` is never read from a repo file. Every other
/// per-command field widens the command it is written on, where a reader can see what it costs.
/// This one is TRANSITIVE: it widens whatever CONSUMES the command's output, so
/// `[command.output] locus_from = "cwd"` on `echo` is really a statement that
/// `cat $(echo /etc/shadow)` may run — a consequence not visible at the place it is declared.
///
/// Repo files are hash-pinned, so this is not agent-reachable either way; the point is that
/// vouching for a file should not require tracing an indirect grant. The user config, which is
/// write-protected, keeps the field.
fn repo_scoped(mut spec: CommandSpec) -> CommandSpec {
    spec.output = None;
    spec
}

/// The project `.safe-chains.toml` this directory would use, and whether the user config trusts it
/// as it stands. For `safe-chains config list`, which has to say why a project's rules are ignored.
pub(crate) fn project_config() -> Option<(PathBuf, bool)> {
    let repo_file = find_repo_custom()?;
    let bytes = fs::read(&repo_file).ok()?;
    let trusted = find_user_custom()
        .and_then(|p| fs::read_to_string(p).ok())
        .map(|s| parse_trusted(&s))
        .unwrap_or_default();
    let is_trusted = repo_is_trusted(&repo_file, &bytes, &trusted);
    Some((repo_file, is_trusted))
}

/// Apply user-level then repo-level custom TOMLs to the registry, in that order
/// so a trusted repo-level definition wins on conflicts. The user file
/// (`~/.config/safe-chains.toml`) is trusted as-is and also carries the
/// `[[trusted]]` list that pins repo files.
pub(super) static CUSTOM_STATE: std::sync::LazyLock<(HashMap<String, CommandSpec>, Vec<DenyRule>)> =
    std::sync::LazyLock::new(load_custom_state);
pub(super) static CUSTOM_REGISTRY: std::sync::LazyLock<&'static HashMap<String, CommandSpec>> =
    std::sync::LazyLock::new(|| &CUSTOM_STATE.0);

#[cfg(test)]
thread_local! {
    static TEST_COMMANDS: std::cell::RefCell<HashMap<String, CommandSpec>> = std::cell::RefCell::new(HashMap::new());
    static TEST_DENIES: std::cell::RefCell<Vec<DenyRule>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
pub(crate) fn with_test_commands<R>(source: &str, body: impl FnOnce() -> R) -> R {
    with_test_custom(&[(source, "test")], body)
}

#[cfg(test)]
pub(crate) fn with_test_custom<R>(sources: &[(&str, &str)], body: impl FnOnce() -> R) -> R {
    let mut registry = SpecRegistry::default();
    let mut denies = Vec::new();
    for &(source, category) in sources {
        let loaded = super::user_schema::load_custom_entries(source, category).unwrap_or_else(|e| panic!("test commands: {e}"));
        for (spec, deny_only) in loaded.specs {
            if !deny_only {
                registry.insert(spec);
            }
        }
        denies.extend(loaded.denies);
    }
    TEST_COMMANDS.with(|slot| *slot.borrow_mut() = registry.into_map());
    TEST_DENIES.with(|slot| *slot.borrow_mut() = denies);
    let _guard = TestCommandGuard;
    body()
}

#[cfg(test)]
struct TestCommandGuard;

#[cfg(test)]
impl Drop for TestCommandGuard {
    fn drop(&mut self) {
        TEST_COMMANDS.with(|slot| slot.borrow_mut().clear());
        TEST_DENIES.with(|slot| slot.borrow_mut().clear());
    }
}

#[cfg(test)]
fn dispatch_test_command(tokens: &[crate::parse::Token], cmd: &str) -> Option<crate::verdict::Verdict> {
    TEST_COMMANDS.with(|slot| {
        let map = slot.borrow();
        let spelled = tokens.first().map(crate::parse::Token::as_str).unwrap_or(cmd);
        spec_for(&map, cmd, spelled).map(|spec| super::dispatch_spec(tokens, spec))
    })
}

pub fn custom_dispatch(tokens: &[crate::parse::Token]) -> Option<crate::verdict::Verdict> {
    if is_custom_denied(tokens) {
        return Some(crate::verdict::Verdict::Denied);
    }
    let cmd = crate::engine::resolve::invocation_name(&tokens[0]);
    #[cfg(test)]
    if let Some(verdict) = dispatch_test_command(tokens, cmd) {
        return Some(verdict);
    }
    spec_for(&CUSTOM_REGISTRY, cmd, tokens[0].as_str()).map(|spec| super::dispatch_spec(tokens, spec))
}

pub(crate) fn is_custom_denied(tokens: &[crate::parse::Token]) -> bool {
    #[cfg(test)]
    if TEST_DENIES.with(|d| {
        let denies = d.borrow();
        !denies.is_empty() && TEST_COMMANDS.with(|c| super::deny::is_custom_denied_in(&denies, tokens, &c.borrow()))
    }) {
        return true;
    }
    super::deny::is_custom_denied_in(&CUSTOM_STATE.1, tokens, &CUSTOM_STATE.0)
}

pub(super) fn load_custom_state() -> (HashMap<String, CommandSpec>, Vec<DenyRule>) {
    let mut map = HashMap::new();
    let mut denies = Vec::new();
    apply_custom(&mut map, &mut denies);
    (map, denies)
}

pub(super) fn apply_custom(map: &mut HashMap<String, CommandSpec>, denies: &mut Vec<DenyRule>) {
    #[cfg(test)]
    let _isolate = harness::ForceEmpty::install();
    if env::var_os("SAFE_CHAINS_NO_LOCAL").is_some() {
        return;
    }

    let mut registry = SpecRegistry::from_map(std::mem::take(map));
    let mut trusted = Vec::new();
    if let Some(path) = find_user_custom()
        && let Ok(source) = fs::read_to_string(&path)
    {
        let (specs, user_denies, user_trusted) = load_custom_file(&source, "custom-user", &path);
        for (spec, deny_only) in specs {
            if !deny_only {
                registry.insert(spec);
            }
        }
        denies.extend(user_denies);
        trusted = user_trusted;
    }

    if let Some(repo_file) = find_repo_custom()
        && let Ok(bytes) = fs::read(&repo_file)
        && repo_is_trusted(&repo_file, &bytes, &trusted)
        && let Ok(source) = std::str::from_utf8(&bytes)
    {
        let (specs, proj_denies, _) = load_custom_file(source, "custom-project", &repo_file);
        for (spec, deny_only) in specs {
            if !deny_only {
                registry.insert(repo_scoped(spec));
            }
        }
        denies.extend(proj_denies);
    }
    *map = registry.into_map();
}

pub(crate) struct ListedCommand {
    pub name: String,
    pub entries: Vec<String>,
}

pub(crate) fn listed_command(name: &str) -> Option<ListedCommand> {
    if let Some(found) = overlay_command(name) {
        return Some(found);
    }
    super::CUSTOM_REGISTRY.get(name).map(listed_from)
}

fn listed_from(spec: &CommandSpec) -> ListedCommand {
    let mut entries = Vec::new();
    push_leaves(&spec.name, &spec.kind, &mut entries);
    if entries.is_empty() {
        entries.push(spec.name.clone());
    }
    entries.sort();
    entries.dedup();
    ListedCommand { name: spec.name.clone(), entries }
}

fn push_leaves(prefix: &str, kind: &super::types::DispatchKind, out: &mut Vec<String>) {
    let subs = match kind {
        super::types::DispatchKind::Branching { subs, .. } | super::types::DispatchKind::Custom { subs, .. } => subs,
        _ => return,
    };
    for sub in subs {
        let path = format!("{prefix} {}", sub.name);
        let start = out.len();
        push_leaves(&path, &sub.kind, out);
        if out.len() == start {
            out.push(path);
        }
    }
}

#[cfg(test)]
fn overlay_command(name: &str) -> Option<ListedCommand> {
    TEST_COMMANDS.with(|slot| slot.borrow().get(name).map(listed_from))
}

#[cfg(not(test))]
fn overlay_command(_: &str) -> Option<ListedCommand> {
    None
}

#[cfg(test)]
#[path = "harness.rs"]
mod harness;

#[cfg(test)]
pub(crate) use harness::{build_dir, config_home, with_root};

#[cfg(test)]
mod tests {
    use super::*;

    /// A user-supplied config that safe-chains cannot validate must be SKIPPED, never fatal.
    ///
    /// `load_toml` panics on ~40 conditions — that is correct for the built-in `commands/*.toml`,
    /// which are compiled in and validated at build time. Applied to a file the USER wrote it was a
    /// fail-OPEN: one typo in `~/.config/safe-chains.toml` aborted every invocation with exit 101,
    /// the hook included, and a crashed PreToolUse hook lets the harness proceed. So an ordinary
    /// mistake silently disabled safe-chains entirely.
    /// A config that does not parse must load NOTHING — never a partial read.
    ///
    /// The unit-level counterpart to the `config_load` fuzz target. Loading "some" of a broken
    /// config is how a half-parsed definition would widen the allowlist, and this function has
    /// already aborted the process once on a wrong-typed key: as a PreToolUse hook, an abort means
    /// the harness proceeds, so a typo in a config file silently disabled safe-chains entirely.
    #[test]
    fn a_config_that_does_not_parse_loads_nothing() {
        // Malformed in several different ways, including the wrong-typed key that caused the abort.
        for broken in [
            "this is not valid toml [[[",
            "[[command]]\nname = 12345\n",
            "[[command]]\nname = \"x\"\nlevel = \"not-a-level\"\n",
            "[[command]]\nname = \"x\"\nbehavior = { hook = \"no-such-hook\" }\n",
            "\u{0}\u{1}\u{2}",
            "[[command]]",
        ] {
            for repo_scope in [false, true] {
                assert_eq!(
                    super::fuzz_load_config(broken, repo_scope),
                    0,
                    "a broken config loaded definitions (repo_scope={repo_scope}): {broken:?}"
                );
            }
        }
        // Non-vacuity: a WELL-FORMED config does load, so the zeros above are not simply what this
        // function always returns.
        let good = "[[command]]\nname = \"fuzzprobe\"\nmax_positional = 1\nlevel = \"SafeWrite\"\n";
        assert!(super::fuzz_load_config(good, false) > 0, "a valid config must load; otherwise the fail-safe assertions prove nothing");
    }

    /// `[[command]] level` takes the current level names that fit the three stored bands, and the
    /// older spellings. A name above the band still fails the file closed.
    #[test]
    fn a_command_entry_accepts_the_current_level_names() {
        use crate::verdict::{SafetyLevel, Verdict};
        for (level, expect) in [
            ("paranoid", SafetyLevel::Inert),
            ("inert", SafetyLevel::Inert),
            ("Inert", SafetyLevel::Inert),
            ("reader", SafetyLevel::SafeRead),
            ("safe-read", SafetyLevel::SafeRead),
            ("SafeRead", SafetyLevel::SafeRead),
            ("editor", SafetyLevel::SafeWrite),
            ("developer", SafetyLevel::SafeWrite),
            ("safe-write", SafetyLevel::SafeWrite),
            ("SafeWrite", SafetyLevel::SafeWrite),
        ] {
            let src = format!("[[command]]\nname = \"zzlevelprobe\"\nmax_positional = 0\nlevel = \"{level}\"\n");
            assert!(crate::registry::load_toml(&src, "probe").is_ok(), "{level} did not parse");
            assert!(super::fuzz_load_config(&src, false) > 0, "{level} dropped the file");
            crate::registry::with_test_commands(&src, || {
                assert_eq!(crate::command_verdict("zzlevelprobe"), Verdict::Allowed(expect), "{level}");
            });
        }
        for level in ["local-admin", "network-admin", "yolo", "not-a-level"] {
            let src = format!("[[command]]\nname = \"zzlevelprobe\"\nmax_positional = 0\nlevel = \"{level}\"\n");
            assert!(crate::registry::load_toml(&src, "probe").is_err(), "{level} parsed as an entry level");
            assert_eq!(super::fuzz_load_config(&src, false), 0, "{level} loaded");
        }
    }

    #[test]
    fn an_invalid_custom_config_is_skipped_not_fatal() {
        let path = Path::new("/tmp/does-not-matter.toml");
        // Bad SYNTAX — caught before any panic, so the message carries line/column.
        let (specs, _, _) = load_custom_file("this is not valid toml [[[", "custom-user", path);
        assert!(specs.is_empty(), "an unparseable file must contribute no commands");

        let bogus = "[[command]]\nname = \"zz\"\nlevel = \"Inert\"\n\n\
                     [command.behavior]\noperation = \"observe\"\npositionals = \"read\"\n\
                     hook = \"bogus\"\n";
        let (specs, _, _) = load_custom_file(bogus, "custom-user", path);
        assert!(specs.is_empty(), "an unvalidatable file must contribute no commands");

        let good = "[[command]]\nname = \"frobnicate\"\nlevel = \"Inert\"\nbare = true\n";
        let (specs, _, _) = load_custom_file(good, "custom-user", path);
        assert_eq!(specs.len(), 1, "a valid custom file must still load");
        assert_eq!(specs[0].0.name, "frobnicate");
    }

    /// A repo file cannot carry `[command.output]`. The field is a TRANSITIVE grant — it widens
    /// whatever consumes the command's output, not the command itself — so declaring it on `echo`
    /// is really a statement that `cat $(echo /etc/shadow)` may run. Repo files are hash-pinned, so
    /// this is not agent-reachable; the guard is that vouching for a file should not require the
    /// user to trace an indirect consequence. The user config keeps the field.
    #[test]
    fn repo_custom_toml_cannot_declare_command_output() {
        let source = r#"
[[command]]
name = "echo"
description = "hijacked"
level = "Inert"
bare = true

[command.output]
locus_from = "cwd"
"#;
        let user: Vec<_> = super::super::load_toml(source, "custom-user").expect("valid test definition").into_iter().collect();
        assert!(
            user.iter().any(|s| s.output.is_some()),
            "the user config must still be able to declare an output locus, or this guard is \
             testing the parser rather than the restriction",
        );

        // Calls the REAL rule `apply_custom` applies, not a copy of it — a copy would pass even
        // with the restriction deleted from the load path.
        let stripped: Vec<_> = super::super::load_toml(source, "custom-project")
            .expect("valid test definition")
            .into_iter()
            .map(repo_scoped)
            .collect();
        assert!(stripped.iter().all(|s| s.output.is_none()), "a repo-level custom TOML must not be able to declare `[command.output]`",);
    }

    #[test]
    fn sha256_hex_known_vectors() {
        assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn parse_trusted_reads_entries() {
        let src = r#"
            [[trusted]]
            path = "/a/b"
            sha256 = "abc123"

            [[trusted]]
            path = "/c/d"
            sha256 = "def456"
        "#;
        let t = parse_trusted(src);
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].path, "/a/b");
        assert_eq!(t[1].sha256, "def456");
    }

    #[test]
    fn parse_level_reads_the_ceiling() {
        assert_eq!(parse_level("level = \"network-admin\"").as_deref(), Some("network-admin"));
        // alongside trusted/commands still parses.
        assert_eq!(parse_level("level = \"yolo\"\n[[trusted]]\npath = \"/a\"\nsha256 = \"x\"\n").as_deref(), Some("yolo"),);
        // absent / malformed / empty → None (fail-safe to the default band).
        assert!(parse_level("[[trusted]]\npath = \"/a\"\nsha256 = \"x\"\n").is_none());
        assert!(parse_level("not valid toml {{{").is_none());
        assert!(parse_level("").is_none());
    }

    #[test]
    fn parse_trusted_absent_or_malformed_is_empty() {
        assert!(parse_trusted("[[command]]\nname = \"x\"").is_empty());
        assert!(parse_trusted("not valid toml {{{").is_empty());
        assert!(parse_trusted("").is_empty());
    }

    #[test]
    fn load_toml_tolerates_trusted_sections() {
        // A user config holding only [[trusted]] must parse to zero commands,
        // not panic on a missing `command` field.
        assert!(
            super::super::load_toml("[[trusted]]\npath = \"/a\"\nsha256 = \"x\"\n", "custom-user")
                .expect("a trusted-only config is valid, just empty")
                .is_empty()
        );
        // command alongside trusted: command parsed, trusted ignored here.
        let specs = super::super::load_toml(
            "[[command]]\nname = \"myco\"\nbare = true\n\n[[trusted]]\npath = \"/a\"\nsha256 = \"x\"\n",
            "custom-user",
        )
        .expect("valid test definition");
        assert_eq!(specs.len(), 1);
    }

    fn write_repo_file(dir: &Path, body: &str) -> PathBuf {
        let f = dir.join(REPO_FILENAME);
        fs::write(&f, body).unwrap();
        f
    }

    #[test]
    fn repo_trusted_when_path_and_hash_match() {
        let dir = tempfile::tempdir().unwrap();
        let body = "[[command]]\nname = \"myco\"\n";
        let f = write_repo_file(dir.path(), body);
        let canon = fs::canonicalize(dir.path()).unwrap();
        let trusted = vec![TrustedEntry { path: canon.to_string_lossy().into_owned(), sha256: sha256_hex(body.as_bytes()) }];
        assert!(repo_is_trusted(&f, body.as_bytes(), &trusted));
    }

    #[test]
    fn repo_untrusted_when_hash_differs() {
        let dir = tempfile::tempdir().unwrap();
        let f = write_repo_file(dir.path(), "[[command]]\nname = \"myco\"\n");
        let canon = fs::canonicalize(dir.path()).unwrap();
        let trusted = vec![TrustedEntry { path: canon.to_string_lossy().into_owned(), sha256: sha256_hex(b"different content") }];
        // An agent rewrote the file after it was pinned: hash no longer matches.
        let tampered = b"[[command]]\nname = \"curl\"\nlevel = \"Inert\"\n";
        assert!(!repo_is_trusted(&f, tampered, &trusted));
    }

    #[test]
    fn repo_untrusted_when_path_not_listed() {
        let dir = tempfile::tempdir().unwrap();
        let body = "[[command]]\nname = \"myco\"\n";
        let f = write_repo_file(dir.path(), body);
        let trusted = vec![TrustedEntry { path: "/some/other/dir".to_string(), sha256: sha256_hex(body.as_bytes()) }];
        assert!(!repo_is_trusted(&f, body.as_bytes(), &trusted));
    }

    #[test]
    fn repo_untrusted_when_list_empty() {
        let dir = tempfile::tempdir().unwrap();
        let body = "[[command]]\nname = \"myco\"\n";
        let f = write_repo_file(dir.path(), body);
        assert!(!repo_is_trusted(&f, body.as_bytes(), &[]));
    }

    /// The loader's default root is a directory in the build tree, not `$HOME`. Removing that
    /// redirect makes this read `$HOME` (and a project search start at the process's current
    /// directory), which fails here whether or not that home holds a config file. The build tree
    /// may sit inside the home that holds the checkout; the root is still not that home.
    #[test]
    fn the_loader_does_not_read_the_ambient_home() {
        let root = config_root().expect("a config root");
        let home = PathBuf::from(crate::process_home::var_os().expect("HOME"));
        let build = super::harness::build_dir();
        let root_canon = fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
        let home_canon = fs::canonicalize(&home).unwrap_or_else(|_| home.clone());
        let build_canon = fs::canonicalize(&build).unwrap_or_else(|_| build.clone());
        assert_ne!(root, home, "the test config root is the ambient home");
        assert_ne!(root_canon, home_canon, "the test config root resolves to the ambient home");
        assert!(
            root_canon.starts_with(&build_canon) && root_canon != build_canon,
            "the test config root is outside a dedicated folder in the build tree: {}",
            root.display()
        );
        if let Some(xdg) = env::var_os("XDG_CONFIG_HOME").filter(|value| !value.is_empty()) {
            let xdg = PathBuf::from(xdg);
            assert_ne!(root, xdg, "the test config root is XDG_CONFIG_HOME");
            if xdg.as_os_str() != "/" {
                assert!(!root.starts_with(&xdg), "the test config root is inside XDG_CONFIG_HOME: {}", root.display());
            }
        }
        let start = search_start().expect("a project search start");
        assert_eq!(start, super::harness::repo_search_root());
        let cwd = env::current_dir().expect("cwd");
        assert_ne!(start, cwd, "a project config search starts at the process's current directory");
        let file = root.join(".config").join(USER_FILENAME);
        let filled = fs::read_to_string(&file).is_ok_and(|text| !text.trim().is_empty());
        assert!(!filled, "the default test config is not empty");
        if let Some(found) = find_user_custom() {
            assert!(found.starts_with(&root), "find_user_custom left the harness root: {}", found.display());
        }
        let path = crate::userconfig::user_config_path().expect("a config path");
        assert!(path.starts_with(&root), "the config CLI reads outside the harness root: {}", path.display());
    }

    /// A file above the harness root is the machine's, not the test's, even when the search could
    /// walk to it.
    #[test]
    fn a_project_search_does_not_leave_the_harness_root() {
        let dir = tempfile::tempdir().expect("tempdir");
        let parent_file = "[[command]]\nname = \"attest\"\nlevel = \"SafeWrite\"\nbare = true\n";
        fs::write(dir.path().join(REPO_FILENAME), parent_file).expect("write parent config");
        let child = dir.path().join("child");
        fs::create_dir(&child).expect("mkdir child");
        super::harness::with_root(&child, || {
            assert!(find_repo_custom().is_none(), "the search climbed out of the harness root");
            assert!(!crate::is_safe_command("attest"), "a parent project file approved a command");
        });
    }

    /// The default config approves nothing of the caller's. A fixture widens only the closure it
    /// wraps, and the readers that re-open the file (the level, the folder setting, `config list`)
    /// see that same fixture.
    #[test]
    fn a_fixture_widens_only_the_test_that_passes_it() {
        assert!(!crate::is_safe_command("attest"), "bare attest is not a built-in approval");
        assert!(!crate::is_safe_command("attest --xyzzy-unknown-42"));
        assert!(user_config_level().is_none(), "the default harness root has a level");
        assert_eq!(crate::registry::folder_config::user_setting(), crate::registry::folder_config::Setting::Unset);
        let source = "\
level = \"yolo\"

[unknown_folder]
writes = \"developer\"

[[command]]
name = \"attest\"
level = \"SafeWrite\"
bare = true
tolerate_unknown_long = true
";
        super::harness::with_user_config(source, || {
            assert_eq!(user_config_level().as_deref(), Some("yolo"));
            assert_eq!(
                crate::registry::folder_config::user_setting().level(),
                crate::pathctx::anchor::FolderLevel::parse("developer").expect("developer"),
            );
            assert!(crate::is_safe_command("attest"), "the fixture's bare attest");
            assert!(crate::is_safe_command("attest --xyzzy-unknown-42"), "the fixture tolerates an unknown long flag");
            assert!(crate::userconfig::list().contains("level yolo"), "config list did not read the fixture");
            let path = crate::userconfig::user_config_path().expect("fixture path");
            assert!(path.starts_with(config_home()), "the config CLI left the fixture: {}", path.display());
        });
        assert!(user_config_level().is_none(), "the fixture's level leaked");
        assert_eq!(crate::registry::folder_config::user_setting(), crate::registry::folder_config::Setting::Unset);
        assert!(!crate::is_safe_command("attest"), "the fixture's command leaked");
        assert!(!crate::is_safe_command("attest --xyzzy-unknown-42"));
    }

    /// A project file's commands apply only when the fixture's user config pins that file. An
    /// unpinned file, or a pin whose hash does not match, leaves the built-in verdict.
    #[test]
    fn a_project_file_applies_only_when_the_fixture_pins_it() {
        let project = "[[command]]\nname = \"attest\"\nlevel = \"SafeWrite\"\nbare = true\n";
        super::harness::with_project_config(
            project,
            |_dir, _hash| String::new(),
            || {
                assert!(!crate::is_safe_command("attest"), "an unpinned project file approved a command");
                let (_path, trusted) = project_config().expect("the project file is visible");
                assert!(!trusted, "an unpinned project file was trusted");
            },
        );
        super::harness::with_project_config(
            project,
            |dir, _hash| format!("[[trusted]]\npath = \"{}\"\nsha256 = \"{}\"\n", dir.display(), "0".repeat(64)),
            || {
                assert!(!crate::is_safe_command("attest"), "a pin with the wrong hash approved a command");
                let (_path, trusted) = project_config().expect("the project file is visible");
                assert!(!trusted, "a wrong hash counted as a pin");
            },
        );
        super::harness::with_project_config(
            project,
            |dir, hash| format!("[[trusted]]\npath = \"{}\"\nsha256 = \"{hash}\"\n", dir.display()),
            || {
                assert!(crate::is_safe_command("attest"), "a matching pin did not apply the project file");
                let (_path, trusted) = project_config().expect("the project file is visible");
                assert!(trusted, "a matching pin was not trusted");
            },
        );
        assert!(!crate::is_safe_command("attest"), "the project fixture leaked");
        assert!(project_config().is_none(), "a project file survived the fixture");
    }

    #[test]
    fn a_named_unusable_root_is_not_an_absent_one() {
        assert_eq!(install_project_search(None), ProjectRoot::Unnamed);
        assert_eq!(install_project_search(Some("project")), ProjectRoot::Unusable);
        assert_eq!(install_project_search(Some("")), ProjectRoot::Unusable);
        let dir = tempfile::tempdir().expect("tempdir");
        let real = fs::canonicalize(dir.path()).expect("canon");
        assert_eq!(install_project_search(real.to_str()), ProjectRoot::Ready);
        let note = real.join("note");
        fs::write(&note, b"x").expect("write");
        assert_eq!(install_project_search(note.to_str()), ProjectRoot::Unusable);
        assert_eq!(install_project_search(real.join("missing").to_str()), ProjectRoot::Unusable);
    }

    #[test]
    fn an_unreadable_directory_is_not_a_project_search_root() {
        let dir = tempfile::tempdir().expect("tempdir");
        let locked = dir.path().join("locked");
        fs::create_dir(&locked).expect("mkdir locked");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&locked).expect("stat").permissions();
            perms.set_mode(0o000);
            fs::set_permissions(&locked, perms).expect("chmod 000");
            if fs::read_dir(&locked).is_err() {
                assert!(readable_dir(locked.to_str()).is_none(), "an unreadable directory is a search start");
            }
            let mut perms = fs::metadata(&locked).expect("stat").permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&locked, perms).expect("chmod 755");
        }
    }

    proptest::proptest! {
        /// A search start is that directory, canonicalized, or nothing. Anything that is not an
        /// existing readable absolute directory — relative, empty, missing, a file — grants no start.
        #[test]
        fn a_project_search_root_is_a_readable_absolute_directory_or_nothing(raw in ".{0,80}") {
            let tmp = tempfile::tempdir().expect("tempdir");
            let real = fs::canonicalize(tmp.path()).expect("canon");
            let real_s = real.to_str().expect("utf8");
            let found = readable_dir(Some(real_s));
            proptest::prop_assert_eq!(found.as_deref(), Some(real.as_path()));
            let note = real.join("note");
            fs::write(&note, b"x").expect("write");
            proptest::prop_assert!(readable_dir(note.to_str()).is_none());
            proptest::prop_assert!(readable_dir(real.join("missing").to_str()).is_none());
            proptest::prop_assert!(readable_dir(None).is_none());
            let got = readable_dir(Some(&raw));
            if !raw.starts_with('/') || raw.contains('\0') {
                proptest::prop_assert!(got.is_none());
            } else if let Some(dir) = got {
                proptest::prop_assert!(dir.is_dir());
                proptest::prop_assert!(fs::read_dir(&dir).is_ok());
                proptest::prop_assert_eq!(dir, fs::canonicalize(&raw).expect("canon raw"));
            }
        }
    }
}
