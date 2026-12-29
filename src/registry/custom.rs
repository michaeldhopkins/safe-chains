use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[path = "entry_name.rs"]
pub(crate) mod entry_name;
#[path = "hard_limits.rs"]
pub(crate) mod hard_limits;
#[path = "custom_pins.rs"]
mod pins;
#[path = "program_word.rs"]
pub(crate) mod program_word;
#[path = "project_policy.rs"]
pub(crate) mod project_policy;
#[path = "project_refusal.rs"]
mod project_refusal;
#[path = "project_scan.rs"]
pub(crate) mod project_scan;

#[cfg(test)]
use super::build::load_toml;
use super::deny::DenyRule;
use super::entries::Layer;
use super::salvage::{limits_of_an_invalid_file, parse_level};
use super::types::CommandSpec;
use super::user_schema::{CustomEntry, HANDLER_REFUSAL, RefusedEntry, TrustedEntry, load_custom_entries, validate_user_config};
use entry_name::EntrySource;

use pins::sha256_hex;
pub(crate) use pins::{PinMatch, pin_match, project_file_from, project_root_from};

const USER_FILENAME: &str = "safe-chains.toml";
const REPO_FILENAME: &str = project_scan::REPO_FILENAME;

static PROJECT_WARNINGS: OnceLock<Vec<project_scan::ProjectNotice>> = OnceLock::new();

/// Walk up from the search start looking for a project-level custom TOML.
/// The binary starts at the process directory unless a hook installed another folder. An
/// installed `None` finds nothing and does not fall back to the process directory. Tests start
/// at the harness root and do not climb: a file above it belongs to the machine running the suite.
#[cfg(test)]
fn find_repo_custom() -> Option<PathBuf> {
    let start = search_start()?;
    let trusted = find_user_custom()
        .and_then(|p| fs::read_to_string(p).ok())
        .map(|s| parse_trusted(&s))
        .unwrap_or_default();
    project_scan::scan_from_with_climb(&start, &trusted, climbs()).active.map(|(p, _)| p)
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

/// The `level = "…"` ceiling from the USER config (`~/.config/safe-chains.toml`) only — the
/// write-protected location an agent cannot rewrite. Returns the raw name (the caller validates it
/// against the known levels; an unknown name is the strictest level). `None` when no config,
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

/// A repo `.safe-chains.toml` is honored only when the user has pinned its
/// directory in the user config and the file's hash matches the pin. The
/// directory the agent works in is otherwise untrusted — it can write the file
/// freely, so reading it on sight would let an agent approve any command by
/// editing the file first. See `docs/design/trusted-customization.md`.
#[cfg(test)]
fn repo_is_trusted(repo_file: &Path, bytes: &[u8], trusted: &[TrustedEntry]) -> bool {
    project_scan::is_pinned_regular(repo_file, bytes, trusted)
}

/// Fuzz/test seam validating a config source (`repo_scope = true` enforces project rules).
#[doc(hidden)]
pub fn fuzz_load_config(source: &str, repo_scope: bool) -> usize {
    if repo_scope {
        return project_policy::load_project_entries(source, None).map_or(0, |loaded| loaded.entries.len());
    }
    let path = Path::new("<fuzz>");
    load_custom_file(source, "custom-user", path).0.len()
}

/// The entries that may approve, the deny rules, the pins, and whether the file was sound. An
/// unsound file approves nothing, and its pins only carry the project file's deny rules.
fn load_custom_file(source: &str, category: &str, path: &Path) -> (Vec<CustomEntry>, Vec<DenyRule>, Vec<TrustedEntry>, bool) {
    // Every way a definition can be invalid is reported, never a panic: a hook that aborts lets
    // the harness proceed.
    match load_custom_entries(source, category, EntrySource::Person, None) {
        Ok(loaded) => {
            for name in &loaded.refused_handlers {
                refuse_entry(path, &crate::sanitize_display(name));
            }
            (loaded.entries, loaded.denies, loaded.trusted, true)
        }
        Err(why) => {
            skip(path, &why);
            let (denies, pins) = limits_of_an_invalid_file(source);
            (Vec::new(), denies, pins, false)
        }
    }
}

/// One entry is left out and the rest of the file stands, so the person's `deny` rules still do.
fn refuse_entry(path: &Path, name: &str) {
    #[cfg(not(fuzzing))]
    eprintln!("safe-chains: ignoring the `{name}` entry in {}: {HANDLER_REFUSAL}.", path.display());
    #[cfg(fuzzing)]
    let _ = (path, name);
}

fn skip(path: &Path, why: &str) {
    // Silent under `cargo fuzz`. The message is for a person who mistyped their config, and the
    // `config_load` target feeds mostly-invalid TOML at thousands of inputs a second — two lines of
    // stderr each, twice per input. There is no human reading stderr in there.
    //
    // Measured locally: 9,488 exec/s with the message, 14,167 without. That 1.5x alone does not
    // explain the nightly failure, and the failure was not a crash — the job has
    // `timeout-minutes: 75` around 3600s of fuzzing, ran 80 minutes, and was killed. Its siblings
    // finished in ~61. Log ingestion on a runner is far slower than the local pipe this was
    // measured through, so the gap is consistent with the flooding without being proven by it.
    // Silencing removes the one difference between this target and the ones that finish.
    #[cfg(not(fuzzing))]
    eprintln!(
        "safe-chains: ignoring {} — {why}\n  Built-in commands are unaffected; fix the file to \
         re-enable your custom ones.",
        path.display()
    );
    #[cfg(fuzzing)]
    let _ = (path, why);
}

pub use project_scan::{TrustPlan, read_for_trust, read_to_extend as read_project_file_to_extend};

pub(crate) fn is_builtin_command(cmd: &str) -> bool {
    program_word::is_builtin_exact(program_word::ProgramWord::of(cmd).as_str())
}

pub fn project_warning_text() -> Option<String> {
    let _ = &*super::CUSTOM_REGISTRY;
    let warnings = active_project_warnings();
    if warnings.is_empty() {
        return None;
    }
    let lines: Vec<String> = warnings.iter().map(project_scan::ProjectNotice::format_warning).collect();
    Some(lines.join("\n"))
}

pub fn pinned_project_rejection(folder: &Path) -> Option<String> {
    let _ = &*super::CUSTOM_REGISTRY;
    let folder = fs::canonicalize(folder).ok()?;
    active_project_warnings()
        .iter()
        .filter(|notice| notice.dir == folder)
        .find_map(|notice| match &notice.kind {
            project_scan::ProjectNoticeKind::Rejected { reason } => Some(reason.clone()),
            _ => None,
        })
}

pub(crate) fn active_project_warnings() -> &'static [project_scan::ProjectNotice] {
    PROJECT_WARNINGS.get().map_or(&[], Vec::as_slice)
}

/// Every `.safe-chains.toml` inspected upward from the current search start, with status and errors.
pub(crate) fn inspect_project_config() -> Vec<project_scan::InspectedProjectFile> {
    let Some(start) = search_start() else {
        return Vec::new();
    };
    let trusted = find_user_custom()
        .and_then(|p| fs::read_to_string(p).ok())
        .map(|s| parse_trusted(&s))
        .unwrap_or_default();
    let mut scan = project_scan::scan_from_with_climb(&start, &trusted, climbs());
    // The summaries ask the registry what is built in, so the scan cannot write them: the scan is
    // also how the registry loads, and it would wait on itself for ever.
    if let Some((file, entries)) = &scan.active {
        for inspected in scan.inspected.iter_mut().filter(|i| &i.file == file) {
            if let project_scan::InspectedStatus::Pinned { summaries } = &mut inspected.status {
                *summaries = entries
                    .entries
                    .iter()
                    .map(|e| summarize_spec_line(&e.spec))
                    .chain(entries.refused.iter().map(summarize_refused_line))
                    .collect();
            }
        }
    }
    scan.inspected
}

pub(crate) fn summarize_refused_line(refused: &RefusedEntry) -> String {
    format!("  command {}: ignored ({})", crate::sanitize_display(&refused.name), refused.reason.list_label())
}

/// Formats one loaded `CommandSpec` rule line for `safe-chains config list`.
pub(crate) fn summarize_spec_line(spec: &CommandSpec) -> String {
    use super::types::DispatchKind;
    use crate::verdict::SafetyLevel;
    let name = crate::sanitize_display(&spec.name);
    let label = |lvl| match lvl {
        SafetyLevel::Inert => "Inert",
        SafetyLevel::SafeRead => "SafeRead",
        SafetyLevel::SafeWrite => "SafeWrite",
    };
    let subs: Vec<String> = match &spec.kind {
        DispatchKind::Branching { subs, .. } | DispatchKind::Custom { subs, .. } => {
            subs.iter().map(|s| crate::sanitize_display(&s.name)).collect()
        }
        _ => Vec::new(),
    };
    if !subs.is_empty() {
        return format!("  command {name}: subcommands {}", subs.join(", "));
    }
    let level = match &spec.kind {
        DispatchKind::Policy { level, .. }
        | DispatchKind::FirstArg { level, .. }
        | DispatchKind::RequireAny { level, .. }
        | DispatchKind::Executor { level, .. } => label(*level),
        DispatchKind::WriteFlagged { base_level, write_flags, .. } => {
            if write_flags.is_empty() {
                label(*base_level)
            } else {
                "SafeWrite"
            }
        }
        DispatchKind::VerbChain(v) => label(v.level),
        DispatchKind::Branching { first_arg_level, .. } => label(*first_arg_level),
        DispatchKind::DelegateAfterSeparator(_) | DispatchKind::DelegateSkip { .. } | DispatchKind::Wrapper { .. } => "SafeRead",
        DispatchKind::Custom { fallback, .. } => fallback.as_ref().map_or("SafeRead", |f| label(f.level)),
    };
    format!("  command {name}: {level}")
}

/// The project `.safe-chains.toml` this directory would use, and whether the user config trusts it
/// as it stands. For `safe-chains config list`, which has to say why a project's rules are ignored.
#[cfg(test)]
pub(crate) fn project_config() -> Option<(PathBuf, bool)> {
    inspect_project_config()
        .into_iter()
        .next()
        .map(|entry| (entry.file, matches!(entry.status, project_scan::InspectedStatus::Pinned { .. })))
}

/// The person's entries, then those of the pinned project file, and the deny rules of both.
pub(super) fn apply_custom() -> ([Layer; 2], Vec<DenyRule>) {
    // Filled once per process. A fixture on the thread that first loads it must not stick.
    #[cfg(test)]
    let _isolate = harness::ForceEmpty::install();
    if env::var_os("SAFE_CHAINS_NO_LOCAL").is_some() {
        return ([Layer::new(EntrySource::Person, None, Vec::new()), Layer::new(EntrySource::Project, None, Vec::new())], Vec::new());
    }

    let (mut person, mut project) = (Vec::new(), Vec::new());
    let mut project_root = None;
    let mut denies = Vec::new();
    let mut trusted = Vec::new();
    let mut sound = true;
    if let Some(path) = find_user_custom()
        && let Ok(source) = fs::read_to_string(&path)
    {
        (person, denies, trusted, sound) = load_custom_file(&source, "custom-user", &path);
    }

    let warnings = if let Some(start) = search_start() {
        let scan = project_scan::scan_from_with_climb(&start, &trusted, climbs());
        if let Some((file, entries)) = scan.active {
            if sound {
                project = entries.entries;
                project_root = file.parent().and_then(|dir| fs::canonicalize(dir).ok());
            }
            denies.extend(entries.denies);
        }
        scan.warnings
    } else {
        Vec::new()
    };
    let _ = PROJECT_WARNINGS.set(warnings);
    ([Layer::new(EntrySource::Person, None, person), Layer::new(EntrySource::Project, project_root, project)], denies)
}

/// Whether a `deny` rule of either file names these words themselves.
pub(crate) fn denied_as_spelled(tokens: &[crate::parse::Token]) -> bool {
    #[cfg(test)]
    if super::entries::test_denied(tokens) {
        return true;
    }
    super::deny::is_custom_denied_in(&super::CUSTOM_STATE.1, tokens)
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

pub(crate) struct ListedCommand {
    pub name: String,
    pub entries: Vec<String>,
}

pub(crate) fn listed_command(name: &str) -> Option<ListedCommand> {
    super::entries::entry_for(name).map(listed_from)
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

    #[test]
    fn an_invalid_custom_config_is_skipped_not_fatal() {
        let path = Path::new("/tmp/does-not-matter.toml");
        // Bad SYNTAX — caught before any panic, so the message carries line/column.
        let (specs, ..) = load_custom_file("this is not valid toml [[[", "custom-user", path);
        assert!(specs.is_empty(), "an unparseable file must contribute no commands");

        // Valid syntax, invalid CONTENT — reaches `load_toml`'s assertions and is caught there.
        let bogus = "[[command]]\nname = \"zz\"\nlevel = \"Inert\"\n\n\
                     [command.behavior]\noperation = \"observe\"\npositionals = \"read\"\n\
                     hook = \"bogus\"\n";
        let (specs, ..) = load_custom_file(bogus, "custom-user", path);
        assert!(specs.is_empty(), "an unvalidatable file must contribute no commands");

        // Non-vacuity: a GOOD file still loads, so "always returns empty" cannot pass this.
        let good = "[[command]]\nname = \"frobnicate\"\nlevel = \"Inert\"\nbare = true\n";
        let (entries, ..) = load_custom_file(good, "custom-user", path);
        assert_eq!(entries.len(), 1, "a valid custom file must still load");
        assert_eq!(entries[0].name.as_str(), "frobnicate");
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
        let user: Vec<_> = load_toml(source, "custom-user").expect("valid test definition").into_iter().collect();
        assert!(
            user.iter().any(|s| s.output.is_some()),
            "the user config must still be able to declare an output locus, or this guard is \
             testing the parser rather than the restriction",
        );

        // Calls the REAL project validator `apply_custom` uses, rejecting `[command.output]` wholesale.
        assert!(
            project_policy::load_project_entries(source, None).is_err(),
            "a repo-level custom TOML must not be able to declare `[command.output]`",
        );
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
            load_toml("[[trusted]]\npath = \"/a\"\nsha256 = \"x\"\n", "custom-user")
                .expect("a trusted-only config is valid, just empty")
                .is_empty()
        );
        // command alongside trusted: command parsed, trusted ignored here.
        let specs = load_toml("[[command]]\nname = \"myco\"\nbare = true\n\n[[trusted]]\npath = \"/a\"\nsha256 = \"x\"\n", "custom-user")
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
