//! A folder compared with the home or with a root goes through `regions::Spelled`, which reads
//! every spelling of it alike. Each line in `src/` that reads the home, compares something named
//! for the home or a root, or respells a path by hand is counted here. A new one fails this test
//! until it moves onto `Spelled` or is listed with the reason its answer cannot depend on the
//! spelling.
//!
//! The first scan reads names and the second case-folding calls, so an exact-case comparison between
//! two variables named for neither the home nor a root, on values some other line produced, is not
//! seen.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// `(file, home reads, comparisons, hand respellings, why none of them depends on a spelling)`.
const LISTED: &[(&str, usize, usize, usize, &str)] = &[
    ("allowlist.rs", 2, 2, 0, "`~/` is rewritten in an allow rule and a command alike; another spelling can only miss the rule"),
    ("cst/known_word.rs", 0, 1, 0, "a `~/` prefix in command text"),
    ("decisionlog.rs", 1, 0, 0, "where the log file goes"),
    ("engine/resolve.rs", 1, 7, 0, "builds a path from `~/` and matches fixed install layouts; `below_home` is `Spelled`"),
    ("engine/resolve/frozen_walk.rs", 0, 9, 0, "link targets against the canonical tree; a miss reports the link"),
    ("engine/resolve/frozen_walk/sandbox.rs", 0, 1, 0, "a link target against the canonical root; a miss reports the link"),
    ("engine/resolve/regions.rs", 1, 0, 0, "where the grants are loaded from; they load in both spellings"),
    (
        "engine/resolve/regions/peers.rs",
        1,
        6,
        0,
        "`peer_kind` admits on `~` forms, as written; `may_be_a_peer` only refuses, through `AnyCase`",
    ),
    ("envvars/config_dir.rs", 1, 2, 0, "admits a value only as written below the home or the root, so another spelling is refused"),
    ("engine/resolve/regions/folder_spelling.rs", 1, 0, 1, "the type itself"),
    ("engine/resolve/regions/glob_protection.rs", 1, 8, 0, "refusal-only glob overlap against home and frozen roots"),
    ("engine/resolve/regions/home_spelling.rs", 1, 0, 0, "reads the user name out of the home"),
    ("engine/resolve/regions/metadata.rs", 0, 2, 0, "one folder name against another, not a path"),
    (
        "engine/resolve/regions/opencode_places.rs",
        1,
        0,
        1,
        "gathers home to build protected OpenCode config paths; a path is matched as written and in its system spelling",
    ),
    (
        "engine/resolve/regions/protection.rs",
        2,
        6,
        0,
        "`comparable` folds every spelling `Spelled` does, and letter case; the rest compare a path with its own other spelling",
    ),
    ("engine/resolve/regions/root_places.rs", 0, 3, 0, "`comparable` folds both sides, the root and each protected place"),
    ("engine/resolve/regions/workspace_roots.rs", 1, 6, 0, "both sides are made `Spelled` before the prefix is taken"),
    ("envvars/apple_dev.rs", 0, 1, 0, "a depth, not a path"),
    ("explain_fix.rs", 0, 1, 0, "checks the unknown-folder sentinel before passing a project root"),
    (
        "explain_fix/gate/command_text.rs",
        2,
        7,
        0,
        "`Spelled` where home is compared; the link walk compares names as the disk has them, against the root held the same way",
    ),
    ("handlers/ancestor_code.rs", 1, 1, 0, "canonicalized disk paths against canonical root; reads HOME for default cargo home"),
    ("handlers/cargo_runs_this.rs", 0, 1, 0, "whether a manifest pattern is absolute"),
    ("handlers/followed_read.rs", 0, 1, 0, "a verdict of the tree, not a path"),
    ("handlers/followed_read/ackrc.rs", 1, 1, 0, "a variable's name"),
    ("handlers/interpreter.rs", 1, 1, 0, "builds a path, which is judged afterwards"),
    ("hook_cli.rs", 0, 1, 0, "an enum value"),
    ("main.rs", 1, 0, 0, "setup finds the settings folders"),
    ("mcp/tools.rs", 1, 1, 0, "`~` expansion before the binary judges the folder"),
    ("outside_dir.rs", 1, 5, 0, "picks a scratch folder for tests; no command is judged by it"),
    ("pathctx.rs", 0, 2, 0, "absolute-or-not"),
    ("pathctx/folder.rs", 0, 2, 0, "checks absolute root and calls trust-root helper"),
    ("pathctx/home.rs", 0, 2, 0, "absolute-or-not; the root comparison is `express_relative_to_root`"),
    ("pathctx/lexical.rs", 4, 6, 0, "the home's source; the root prefix is `Spelled`; the listing guard is test only"),
    ("pathctx/place.rs", 1, 3, 1, "absolute-or-not; `resolve_physical` applies `system_spelling` when no link was followed"),
    ("pathctx/place/physical.rs", 0, 1, 2, "the spelling `Spelled` uses, applied to resolved paths; test helper checks macOS root links"),
    ("pathctx/root.rs", 0, 1, 0, "the unknown-folder sentinel"),
    ("pathctx/temp_root.rs", 0, 3, 0, "temporary roots, which list their own spellings; neither home nor project"),
    ("pathgate/handlers/jj.rs", 0, 2, 0, "both sides are `Spelled`"),
    ("process_home.rs", 2, 1, 0, "the home's source"),
    ("reach.rs", 4, 1, 0, "wording of an explanation"),
    ("registry/custom.rs", 1, 1, 0, "finds the user's config folder"),
    ("registry/custom_pins.rs", 0, 1, 0, "stops a walk up at canonical project root"),
    ("registry/entry_name.rs", 0, 3, 0, "canonicalized disk paths against canonical project root"),
    ("registry/hard_limits.rs", 0, 2, 0, "expands `$HOME/` prefix before placing path for refusal"),
    ("registry/project_scan.rs", 1, 0, 0, "canonicalizes home to reject pinning the home folder"),
    ("targets/codex.rs", 0, 1, 0, "`is_the_root` compares `Spelled` values"),
    ("targets/declared.rs", 0, 3, 0, "`Spelled` through `holds`; the rest compare canonical paths"),
    ("targets/opencode.rs", 0, 1, 0, "checks whether the envelope's folder is absolute"),
    ("userconfig/guard.rs", 4, 2, 0, "`normalize_path` writes `~` from `Spelled` values; the refusals compare through `AnyCase`"),
    ("userconfig/list.rs", 1, 2, 0, "display only: writes `~` for the home in a listing"),
    ("userconfig/mod.rs", 3, 0, 0, "where the config file is"),
];

fn reads_the_home(line: &str) -> bool {
    ["home_dir()", "process_home::var", "env::var(\"HOME\")", "var_os(\"HOME\")"]
        .iter()
        .any(|read| line.contains(read))
}

fn compares_a_home_or_a_root(line: &str) -> bool {
    let compares = ["strip_prefix(", "starts_with(", " == ", " != ", "eq_ignore_ascii_case("]
        .iter()
        .any(|op| line.contains(op));
    compares
        && line
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| matches!(word.to_ascii_lowercase().as_str(), "home" | "root" | "roots"))
}

fn respells_by_hand(line: &str) -> bool {
    line.contains("system_spelling(") && !line.contains("fn system_spelling(")
}

/// The lines of `source` that are neither comments nor inside a test module written in it. Code
/// after such a module is still code.
fn code_lines(source: &str) -> impl Iterator<Item = &str> {
    let (mut marked, mut inside) = (false, false);
    source
        .lines()
        .filter(move |line| {
            if inside {
                inside = *line != "}";
                return false;
            }
            inside = marked && line.starts_with("mod ") && line.ends_with('{');
            marked = *line == "#[cfg(test)]";
            !inside
        })
        .map(str::trim)
        .filter(|line| !line.starts_with("//"))
}

fn count(source: &str) -> (usize, usize, usize) {
    let lines = || code_lines(source);
    (
        lines().filter(|line| reads_the_home(line)).count(),
        lines().filter(|line| compares_a_home_or_a_root(line)).count(),
        lines().filter(|line| respells_by_hand(line)).count(),
    )
}

fn sources(dir: &Path, base: &Path, each: &mut dyn FnMut(&str, &str)) {
    for entry in fs::read_dir(dir).expect("source folder").flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if name != "tests" {
                sources(&path, base, each);
            }
        } else if name.ends_with(".rs") && name != "tests.rs" && !name.ends_with("_tests.rs") {
            let relative = path.strip_prefix(base).expect("under src").to_string_lossy().replace('\\', "/");
            each(&relative, &fs::read_to_string(&path).expect("source file"));
        }
    }
}

#[test]
fn every_comparison_with_the_home_or_a_root_is_spelled_or_listed() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = BTreeMap::new();
    sources(&base, &base, &mut |file, source| {
        let counts = count(source);
        if counts != (0, 0, 0) {
            found.insert(file.to_string(), counts);
        }
    });
    let listed: BTreeMap<String, (usize, usize, usize)> = LISTED
        .iter()
        .map(|&(file, reads, compares, respells, _)| (file.to_string(), (reads, compares, respells)))
        .collect();
    let files: std::collections::BTreeSet<&String> = found.keys().chain(listed.keys()).collect();
    let changed: Vec<String> = files
        .into_iter()
        .filter(|file| found.get(*file) != listed.get(*file))
        .map(|file| format!("{file}: found {:?}, listed {:?}", found.get(file), listed.get(file)))
        .collect();
    assert!(
        changed.is_empty(),
        "(home reads, comparisons, hand respellings) moved. Compare folders through `regions::Spelled`, or list the line with its reason:\n{}",
        changed.join("\n")
    );
    assert!(LISTED.iter().all(|entry| !entry.4.is_empty()), "every entry says why");
}

#[test]
fn the_scan_sees_a_new_comparison() {
    let after_a_test_module = "#[cfg(test)]\nmod early {\n    fn f() {}\n}\nfn g() {\n    if path.starts_with(&home) {}\n}\n";
    assert_eq!(count(after_a_test_module), (0, 1, 0));
    for line in [
        "if path.starts_with(&home) {",
        "match abs.strip_prefix(root) {",
        "let same = folder == project_root;",
        "let Some(home) = crate::pathctx::home_dir() else {",
        "let path = crate::pathctx::system_spelling(path);",
    ] {
        assert_ne!(count(line), (0, 0, 0), "{line}");
    }
    assert_eq!(count("if Spelled::of(path).after(&folder).is_some() {"), (0, 0, 0));
}

/// `(file, lines, what they match)`: every line that ignores letter case to match a value nobody
/// wrote down here. This is found by the function, whatever the variables are called: a folder
/// matched that way goes through `regions::AnyCase`, which also drops the prefixes macOS adds.
const FOLDED: &[(&str, usize, &str)] = &[
    ("engine/resolve/locus_url.rs", 2, "URL schemes"),
    ("engine/resolve/regions.rs", 3, "region rules against a path already in one spelling; only refusals fold"),
    ("engine/resolve/regions/glob_protection.rs", 1, "refusal-only home prefix match on macOS"),
    ("engine/resolve/regions/home_spelling.rs", 1, "one component of a home, to refuse it"),
    ("engine/resolve/regions/metadata.rs", 2, "one folder name, not a path"),
    ("engine/resolve/regions/path_text.rs", 1, "the case-folded prefix the region rules use"),
    (
        "engine/resolve/regions/unicode_spelling.rs",
        4,
        "one file name; `may_be_one_name` and `fits_segment`, which `AnyCase` and shields use",
    ),
    ("envvars/apple_dev.rs", 1, "one path component against a name written at the call"),
    ("handlers/dotnet.rs", 4, "MSBuild property names and closed enum values"),
    ("handlers/forges/gh.rs", 1, "an HTTP header name"),
    ("handlers/network.rs", 2, "HTTP methods and headers"),
    ("handlers/python.rs", 1, "pytest log level names"),
    ("handlers/system/tmux_keys.rs", 1, "key names"),
    ("pathctx/anchor.rs", 3, "path components against names the rules carry"),
    ("pathctx/macos_links.rs", 1, "the /private prefix, for the credential shield"),
    ("pathctx/place/physical.rs", 1, "test-only macOS root-link check under simulated non-macOS"),
    ("pathgate/handlers/url_download.rs", 1, "URL scheme prefix match"),
    ("pathgate/handlers/url_download/extract.rs", 1, "URL scheme match"),
    ("pathgate/handlers/url_download/extract_http.rs", 2, "HTTP methods and headers"),
    ("registry/custom_pins.rs", 1, "a hash"),
    ("registry/deny.rs", 4, "command and subcommand names for refusal"),
    ("registry/project_scan.rs", 1, "a SHA-256 hash"),
    ("registry/route/credential_args.rs", 2, "argument names"),
];

fn ignores_case_against_a_variable(line: &str) -> bool {
    let called = |name: &str| line.match_indices(name).map(|(at, _)| &line[at + name.len()..]).collect::<Vec<_>>();
    let written_here = |argument: &str| {
        let argument = argument.trim_start_matches('&');
        let name: String = argument.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        argument.starts_with('"') || argument.starts_with("b\"") || (!name.is_empty() && !name.contains(|c: char| c.is_ascii_lowercase()))
    };
    called("eq_ignore_ascii_case(").iter().any(|argument| !written_here(argument))
        || (!line.contains("fn ci_starts_with(") && !called("ci_starts_with(").is_empty())
}

#[test]
fn every_case_folded_match_against_a_variable_is_listed() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = BTreeMap::new();
    sources(&base, &base, &mut |file, code| {
        let lines = code_lines(code).filter(|line| ignores_case_against_a_variable(line)).count();
        if lines > 0 {
            found.insert(file.to_string(), lines);
        }
    });
    let listed: BTreeMap<String, usize> = FOLDED.iter().map(|&(file, lines, _)| (file.to_string(), lines)).collect();
    assert_eq!(found, listed, "match a folder through `regions::AnyCase`, or list the line with what it matches");
}

#[test]
fn the_scan_sees_a_case_folded_match_whatever_it_is_called() {
    for line in ["(head.eq_ignore_ascii_case(parent) && below)", "if ci_starts_with(a, b) {", "x.eq_ignore_ascii_case(&other)"] {
        assert!(ignores_case_against_a_variable(line), "{line}");
    }
    for line in ["a.eq_ignore_ascii_case(\"none\")", "head.eq_ignore_ascii_case(PREFIX)", "fn ci_starts_with(a: &str) -> bool {"] {
        assert!(!ignores_case_against_a_variable(line), "{line}");
    }
}
