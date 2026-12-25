//! A folder compared with the home or with a root goes through `regions::Spelled`, which reads
//! every spelling of it alike. Each line in `src/` that reads the home, compares something named
//! for the home or a root, or respells a path by hand is counted here. A new one fails this test
//! until it moves onto `Spelled` or is listed with the reason its answer cannot depend on the
//! spelling.
//!
//! The scan reads names: a comparison between two variables named for neither the home nor a root,
//! on values some other line produced, is not seen.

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
    ("engine/resolve/frozen_walk.rs", 0, 10, 0, "link targets against the canonical tree; a miss reports the link"),
    ("engine/resolve/regions/folder_spelling.rs", 1, 0, 1, "the type itself"),
    ("engine/resolve/regions/home_spelling.rs", 1, 0, 0, "reads the user name out of the home"),
    ("engine/resolve/regions/metadata.rs", 0, 2, 0, "one folder name against another, not a path"),
    ("engine/resolve/regions/protection.rs", 2, 4, 0, "`comparable` folds every spelling `Spelled` does, and letter case"),
    ("engine/resolve/regions/workspace_roots.rs", 1, 6, 0, "both sides are made `Spelled` before the prefix is taken"),
    ("envvars/apple_dev.rs", 0, 1, 0, "a depth, not a path"),
    ("explain_fix/gate/command_text.rs", 2, 5, 0, "`Spelled` where home is compared; link crossings refuse on a miss"),
    ("handlers/cargo_runs_this.rs", 0, 1, 0, "whether a manifest pattern is absolute"),
    ("handlers/followed_read.rs", 0, 1, 0, "a verdict of the tree, not a path"),
    ("handlers/followed_read/ackrc.rs", 1, 1, 0, "a variable's name"),
    ("handlers/interpreter.rs", 1, 1, 0, "builds a path, which is judged afterwards"),
    ("handlers/wrappers.rs", 0, 2, 0, "a `$HOME/` prefix in command text"),
    ("hook_cli.rs", 0, 1, 0, "an enum value"),
    ("main.rs", 1, 0, 0, "setup finds the settings folders"),
    ("mcp/tools.rs", 1, 1, 0, "`~` expansion before the binary judges the folder"),
    ("outside_dir.rs", 1, 5, 0, "picks a scratch folder for tests; no command is judged by it"),
    ("pathctx.rs", 0, 3, 0, "absolute-or-not, and an id"),
    ("pathctx/home.rs", 0, 2, 0, "absolute-or-not; the root comparison is `express_relative_to_root`"),
    ("pathctx/lexical.rs", 4, 5, 0, "the home's source; the root prefix is `Spelled`; the listing guard is test only"),
    ("pathctx/place.rs", 1, 3, 0, "absolute-or-not"),
    ("pathctx/place/physical.rs", 0, 0, 3, "the spelling `Spelled` uses, applied to resolved paths"),
    ("pathctx/root.rs", 0, 1, 0, "the unknown-folder sentinel"),
    ("pathctx/temp_root.rs", 0, 3, 0, "temporary roots, which list their own spellings; neither home nor project"),
    ("pathgate/handlers/jj.rs", 0, 2, 0, "both sides are `Spelled`"),
    ("process_home.rs", 2, 1, 0, "the home's source"),
    ("reach.rs", 3, 1, 0, "wording of an explanation"),
    ("registry/custom.rs", 1, 1, 0, "finds the user's config folder"),
    ("suggest_cli.rs", 0, 1, 0, "stops a walk up for a config file"),
    ("targets/codex.rs", 0, 2, 0, "`is_the_root` compares `Spelled` values"),
    ("targets/declared.rs", 0, 3, 0, "`Spelled` through `holds`; the rest compare canonical paths"),
    ("userconfig/guard.rs", 3, 1, 0, "both sides are `Spelled`"),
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

fn count(source: &str) -> (usize, usize, usize) {
    let code = source.split("\n#[cfg(test)]\nmod ").next().unwrap_or(source);
    let lines = || code.lines().map(str::trim).filter(|line| !line.starts_with("//"));
    (
        lines().filter(|line| reads_the_home(line)).count(),
        lines().filter(|line| compares_a_home_or_a_root(line)).count(),
        lines().filter(|line| respells_by_hand(line)).count(),
    )
}

fn scan(dir: &Path, base: &Path, out: &mut BTreeMap<String, (usize, usize, usize)>) {
    for entry in fs::read_dir(dir).expect("source folder").flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if name != "tests" {
                scan(&path, base, out);
            }
        } else if name.ends_with(".rs") && name != "tests.rs" && !name.ends_with("_tests.rs") {
            let found = count(&fs::read_to_string(&path).expect("source file"));
            if found != (0, 0, 0) {
                let relative = path.strip_prefix(base).expect("under src").to_string_lossy().replace('\\', "/");
                out.insert(relative, found);
            }
        }
    }
}

#[test]
fn every_comparison_with_the_home_or_a_root_is_spelled_or_listed() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = BTreeMap::new();
    scan(&base, &base, &mut found);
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
