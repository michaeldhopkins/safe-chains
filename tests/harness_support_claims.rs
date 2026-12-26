//! Guards that every harness in `src/targets/` has a `Tested:` line in `HARNESS-BEHAVIORS.md`
//! and that `README.md` and `docs/src` only claim support for harnesses with a tested version.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
enum TestedStatus {
    Never,
    Version { version: String, date: String },
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn target_to_harness(target_name: &str) -> &str {
    match target_name {
        "antigravity" => "agy",
        other => other,
    }
}

fn harness_aliases() -> Vec<(String, Vec<String>)> {
    let mut map: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let base: &[(&str, &[&str])] = &[
        ("claude", &["claude code", "claude"]),
        ("codex", &["codex"]),
        ("agy", &["antigravity", "antigravity cli", "agy"]),
        ("cursor", &["cursor", "cursor cli", "cursor-agent"]),
        ("copilot", &["copilot", "github copilot", "github copilot cli"]),
        ("grok", &["grok", "grok cli"]),
        ("qwen", &["qwen", "qwen code"]),
        ("droid", &["factory droid", "droid"]),
        ("gemini", &["gemini", "gemini cli"]),
        ("opencode", &["opencode"]),
    ];
    for &(harness, terms) in base {
        let entry = map.entry(harness.to_string()).or_default();
        for term in terms {
            entry.insert((*term).to_string());
        }
    }
    for target in safe_chains::targets::registry() {
        let harness = target_to_harness(target.name()).to_string();
        let entry = map.entry(harness).or_default();
        entry.insert(target.name().to_ascii_lowercase());
        entry.insert(target.display_name().to_ascii_lowercase());
    }
    map.into_iter().map(|(h, terms)| (h, terms.into_iter().collect())).collect()
}

fn is_version(s: &str) -> bool {
    s.strip_prefix('v').unwrap_or(s).starts_with(|c: char| c.is_ascii_digit())
}

fn is_iso_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let digits_ok = b.iter().enumerate().all(|(i, c)| matches!(i, 4 | 7) || c.is_ascii_digit());
    if !digits_ok {
        return false;
    }
    let month: u32 = s[5..7].parse().unwrap_or(0);
    let day: u32 = s[8..10].parse().unwrap_or(0);
    (1..=12).contains(&month) && (1..=31).contains(&day)
}

fn parse_harness_behaviors(text: &str) -> (BTreeMap<String, TestedStatus>, Vec<String>) {
    let mut tested = BTreeMap::new();
    let mut errors = Vec::new();
    for (idx, raw) in text.lines().enumerate() {
        let line = raw.trim();
        let line_no = idx + 1;
        if let Some(rest) = line.strip_prefix("Tested:") {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            match parts.as_slice() {
                [harness, "never"] => {
                    if tested.insert((*harness).to_string(), TestedStatus::Never).is_some() {
                        errors.push(format!("HARNESS-BEHAVIORS.md:{line_no}: duplicate Tested line for `{harness}`"));
                    }
                }
                [harness, version, date] if is_version(version) && is_iso_date(date) => {
                    let status = TestedStatus::Version { version: (*version).to_string(), date: (*date).to_string() };
                    if tested.insert((*harness).to_string(), status).is_some() {
                        errors.push(format!("HARNESS-BEHAVIORS.md:{line_no}: duplicate Tested line for `{harness}`"));
                    }
                }
                _ => errors.push(format!("HARNESS-BEHAVIORS.md:{line_no}: malformed Tested line `{line}`")),
            }
        }
    }
    (tested, errors)
}

fn contains_word_ci(haystack_lower: &str, needle_lower: &str) -> bool {
    let h = haystack_lower.as_bytes();
    let n = needle_lower.as_bytes();
    if n.is_empty() || h.len() < n.len() {
        return false;
    }
    let mut pos = 0;
    while let Some(rel) = haystack_lower[pos..].find(needle_lower) {
        let start = pos + rel;
        let end = start + n.len();
        let left_ok = start == 0 || !h[start - 1].is_ascii_alphanumeric();
        let right_ok = end == h.len() || !h[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        pos = start + 1;
    }
    false
}

fn text_names_harness(text_lower: &str, aliases: &[String]) -> bool {
    aliases.iter().any(|alias| contains_word_ci(text_lower, alias))
}

/// A clause that says something is not supported, and does not also claim a hook: the marker word
/// in "a hook for X in place of the retired plugin" is not said of X.
fn is_non_support_line(lower: &str) -> bool {
    ["sunset", "retired", "not supported", "no runtime hook", "currently has no way", "not integrated"]
        .iter()
        .any(|marker| lower.contains(marker))
        && !["hook for", "runs as a hook", "supports "].iter().any(|claim| lower.contains(claim))
}

/// Markdown with its hard wraps undone: one entry per paragraph, list item, table row, heading or
/// line of a code block.
fn units(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut fenced = false;
    let mut open = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with("```") {
            fenced = !fenced;
            open = false;
            continue;
        }
        if line.is_empty() {
            open = false;
            continue;
        }
        let alone = fenced || line.starts_with('#') || line.starts_with('|');
        let number = line.trim_start_matches(|c: char| c.is_ascii_digit());
        let item = line.starts_with("- ") || line.starts_with("* ") || (number.len() < line.len() && number.starts_with(". "));
        match out.last_mut().filter(|_| open && !alone && !item) {
            Some(last) => {
                last.push(' ');
                last.push_str(line);
            }
            None => out.push(line.to_string()),
        }
        open = !alone;
    }
    out
}

/// Whether a clause that names no harness is said of the clause before it: it opens with a word
/// that points back there, after any conjunction.
fn refers_back(clause: &str) -> bool {
    let mut words = clause.split_whitespace().skip_while(|word| matches!(*word, "and" | "but" | "though" | "although"));
    matches!(words.next(), Some("it" | "which" | "they"))
}

/// Each sentence of `text` in lower case, without the clauses that say something is not supported.
/// A clause that says so of an "it" or a "which", naming no harness, is about the clause before it,
/// which goes too.
fn support_sentences(text: &str, aliases: &[(String, Vec<String>)]) -> Vec<String> {
    let mut out = Vec::new();
    for unit in units(text) {
        for sentence in unit.to_ascii_lowercase().split(". ") {
            let mut kept: Vec<&str> = Vec::new();
            for clause in sentence.split("; ").flat_map(|part| part.split(", ")) {
                if !is_non_support_line(clause) {
                    kept.push(clause);
                } else if refers_back(clause) && !aliases.iter().any(|(_, terms)| text_names_harness(clause, terms)) {
                    kept.pop();
                }
            }
            out.push(kept.join(", "));
        }
    }
    out
}

fn has_cli_claim(lower: &str, names: &[String]) -> bool {
    names.iter().any(|name| {
        contains_word_ci(lower, &format!("--tool={name}"))
            || contains_word_ci(lower, &format!("--tool {name}"))
            || contains_word_ci(lower, &format!("hook {name}"))
    })
}

fn cli_names_for(harness: &str, aliases: &[String]) -> Vec<String> {
    let mut names = vec![harness.to_string()];
    if harness == "agy" {
        names.push("antigravity".to_string());
    }
    for alias in aliases {
        if !alias.contains(' ') {
            names.push(alias.clone());
        }
    }
    names
}

fn claimed_in_readme(readme: &str, aliases: &[(String, Vec<String>)]) -> BTreeSet<String> {
    let mut claimed = BTreeSet::new();
    for sentence in support_sentences(readme, aliases) {
        for (harness, terms) in aliases {
            if text_names_harness(&sentence, terms) {
                claimed.insert(harness.clone());
            }
        }
    }
    claimed
}

fn claimed_in_configuration(config_md: &str, aliases: &[(String, Vec<String>)]) -> BTreeSet<String> {
    let mut claimed = BTreeSet::new();
    let mut current_heading = String::new();
    let mut current_body = String::new();
    let mut sections: Vec<(String, String)> = Vec::new();
    for line in config_md.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            if !current_heading.is_empty() {
                sections.push((current_heading, std::mem::take(&mut current_body)));
            }
            current_heading = heading.to_string();
        } else {
            current_body.push_str(line);
            current_body.push('\n');
        }
    }
    if !current_heading.is_empty() {
        sections.push((current_heading, current_body));
    }
    for (heading, body) in sections {
        let heading_lower = heading.to_ascii_lowercase();
        let body_lower = units(&body).join("\n").to_ascii_lowercase();
        let has_setup = body_lower.contains("safe-chains --setup") || body_lower.contains("safe-chains hook ");
        for (harness, terms) in aliases {
            let cli_names = cli_names_for(harness, terms);
            let heading_claims = text_names_harness(&heading_lower, terms) && (!is_non_support_line(&body_lower) || has_setup);
            if has_cli_claim(&body_lower, &cli_names) || heading_claims {
                claimed.insert(harness.clone());
            }
        }
    }
    claimed
}

fn claimed_in_other_docs(docs: &[(String, String)], aliases: &[(String, Vec<String>)]) -> BTreeSet<String> {
    let mut claimed = BTreeSet::new();
    for (rel, content) in docs {
        if rel == "docs/src/configuration.md" {
            continue;
        }
        let joined = units(content).join("\n").to_ascii_lowercase();
        for (harness, terms) in aliases {
            if has_cli_claim(&joined, &cli_names_for(harness, terms)) {
                claimed.insert(harness.clone());
            }
        }
        for sentence in support_sentences(content, aliases) {
            let support_context = ["hook for", "runs as a hook", "supports ", "run safe-chains under", "--setup"]
                .iter()
                .any(|marker| sentence.contains(marker));
            for (harness, terms) in aliases {
                if support_context && text_names_harness(&sentence, terms) {
                    claimed.insert(harness.clone());
                }
            }
        }
    }
    claimed
}

fn collect_docs_src(root: &Path) -> Vec<(String, String)> {
    let mut files = Vec::new();
    collect_md_recursive(&root.join("docs/src"), root, &mut files);
    files.sort();
    files
}

fn collect_md_recursive(dir: &Path, root: &Path, out: &mut Vec<(String, String)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if matches!(name, "commands" | "includes") {
                continue;
            }
            collect_md_recursive(&path, root, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("md") {
            let rel = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            if let Ok(text) = fs::read_to_string(&path) {
                out.push((rel, text));
            }
        }
    }
}

fn target_module_files(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(root.join("src/targets")) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if !matches!(stem, "mod" | "declared" | "parse_error" | "install" | "opencode_config" | "opencode_edit" | "warnings") {
            out.push(stem.to_string());
        }
    }
    out.sort();
    out
}

fn check_harness_support(behaviors_md: &str, readme_md: &str, docs: &[(String, String)], targets: &[String]) -> Vec<String> {
    let (tested, mut errors) = parse_harness_behaviors(behaviors_md);
    for target in targets {
        if !tested.contains_key(target) {
            errors.push(format!("target `{target}` in src/targets has no `Tested:` line in HARNESS-BEHAVIORS.md"));
        }
    }

    let aliases = harness_aliases();
    let mut claimed = claimed_in_readme(readme_md, &aliases);
    if let Some((_, cfg)) = docs.iter().find(|(p, _)| p == "docs/src/configuration.md") {
        claimed.extend(claimed_in_configuration(cfg, &aliases));
    }
    claimed.extend(claimed_in_other_docs(docs, &aliases));

    for harness in &claimed {
        if !matches!(tested.get(harness), Some(TestedStatus::Version { .. })) {
            errors.push(format!(
                "`{harness}` is named as supported in README.md or docs/src without a `Tested:` version in HARNESS-BEHAVIORS.md"
            ));
        }
    }
    errors
}

fn live_targets() -> Vec<String> {
    let root = root();
    let mut all: BTreeSet<String> = target_module_files(&root).into_iter().collect();
    for target in safe_chains::targets::registry() {
        all.insert(target_to_harness(target.name()).to_string());
    }
    all.into_iter().collect()
}

#[test]
fn readme_and_docs_only_claim_tested_harnesses_and_every_target_has_a_tested_line() {
    let root = root();
    let behaviors = fs::read_to_string(root.join("HARNESS-BEHAVIORS.md")).expect("HARNESS-BEHAVIORS.md");
    let readme = fs::read_to_string(root.join("README.md")).expect("README.md");
    let docs = collect_docs_src(&root);
    let targets = live_targets();
    let errors = check_harness_support(&behaviors, &readme, &docs, &targets);
    assert!(errors.is_empty(), "harness support ratchet failed:\n  {}", errors.join("\n  "));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_behaviors() -> &'static str {
        "\
Tested: claude 2.1.346 2026-12-18
Tested: codex 0.178.0 2026-12-22
Tested: opencode never
Tested: gemini never
Tested: qwen never
"
    }

    fn sample_targets() -> Vec<String> {
        ["claude", "codex", "opencode", "gemini", "qwen"].into_iter().map(str::to_string).collect()
    }

    #[test]
    fn clean_tree_passes() {
        let readme = "It runs as a hook for Claude Code and Codex.\n";
        let docs = vec![(
            "docs/src/configuration.md".to_string(),
            "## Claude Code\nRun `safe-chains --setup`.\n## OpenCode\nWe'd love to support OpenCode, but it currently has no way to run this kind of hook.\n"
                .to_string(),
        ), (
            "docs/src/mcp.md".to_string(),
            "Refuses a Gemini CLI server entry with `trust: true`.\n".to_string(),
        )];
        let errors = check_harness_support(sample_behaviors(), readme, &docs, &sample_targets());
        assert!(errors.is_empty(), "unexpected failures: {errors:?}");
    }

    #[test]
    fn catches_past_mistake_of_claiming_untested_qwen_and_droid() {
        let readme = "It runs as a hook for Claude Code, Qwen Code and Factory Droid.\n";
        let behaviors = format!("{}\nTested: droid never\n", sample_behaviors());
        let mut targets = sample_targets();
        targets.push("droid".to_string());
        let errors = check_harness_support(&behaviors, readme, &[], &targets);
        assert!(errors.iter().any(|e| e.contains("`qwen` is named as supported")), "{errors:?}");
        assert!(errors.iter().any(|e| e.contains("`droid` is named as supported")), "{errors:?}");
    }

    #[test]
    fn catches_docs_claiming_untested_harness_and_missing_target_line() {
        let docs = vec![("docs/src/configuration.md".to_string(), "## Gemini CLI\nRun `safe-chains --setup --tool=gemini`.\n".to_string())];
        let mut targets = sample_targets();
        targets.push("cursor".to_string());
        let errors = check_harness_support(sample_behaviors(), "", &docs, &targets);
        assert!(errors.iter().any(|e| e.contains("`gemini` is named as supported")), "{errors:?}");
        assert!(errors.iter().any(|e| e.contains("target `cursor` in src/targets has no `Tested:` line")), "{errors:?}");
    }

    #[test]
    fn catches_a_tested_line_without_a_full_date() {
        let behaviors = sample_behaviors().replace("Tested: codex 0.178.0 2026-12-22", "Tested: codex 0.144.3 2026-07");
        let errors = check_harness_support(&behaviors, "Hooks for Claude Code.\n", &[], &sample_targets());
        assert!(errors.iter().any(|e| e.contains("malformed Tested line")), "{errors:?}");
    }

    fn unclaimed(errors: &[String], harness: &str) -> bool {
        errors.iter().any(|e| e.contains(&format!("`{harness}` is named as supported")))
    }

    #[test]
    fn a_marker_exempts_the_harness_it_is_said_of_and_no_other_on_the_line() {
        for readme in [
            "Gemini CLI is retired, and it runs as a hook for Qwen Code.\n",
            "It runs as a hook for Qwen Code; Gemini CLI is sunset.\n",
            "Gemini CLI is not supported. It runs as a hook for Qwen Code.\n",
        ] {
            let errors = check_harness_support(sample_behaviors(), readme, &[], &sample_targets());
            assert!(unclaimed(&errors, "qwen"), "{readme}: {errors:?}");
            assert!(!unclaimed(&errors, "gemini"), "{readme}: {errors:?}");
        }
        let readme = "We'd love to support OpenCode, but it currently has no way to run this kind of hook.\n";
        let errors = check_harness_support(sample_behaviors(), readme, &[], &sample_targets());
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn a_later_clause_about_something_else_does_not_cancel_a_claim() {
        for readme in [
            "It runs as a hook for Qwen Code; the older plugin path was retired.\n",
            "It runs as a hook for Qwen Code, and a status line is not supported.\n",
        ] {
            let errors = check_harness_support(sample_behaviors(), readme, &[], &sample_targets());
            assert!(unclaimed(&errors, "qwen"), "{readme}: {errors:?}");
        }
        let readme = "It could run as a hook for Qwen Code, which has no runtime hook.\n";
        let errors = check_harness_support(sample_behaviors(), readme, &[], &sample_targets());
        assert!(!unclaimed(&errors, "qwen"), "{readme}: {errors:?}");
    }

    #[test]
    fn a_marker_in_a_clause_that_claims_a_hook_does_not_exempt_it() {
        for readme in [
            "It runs as a hook for Qwen Code in place of the retired plugin.\n",
            "safe-chains supports Qwen Code although its sandbox is not supported.\n",
        ] {
            let errors = check_harness_support(sample_behaviors(), readme, &[], &sample_targets());
            assert!(unclaimed(&errors, "qwen"), "{readme}: {errors:?}");
        }
    }

    #[test]
    fn a_claim_wrapped_over_two_lines_is_seen() {
        let readme = "It runs as a hook for Factory\nDroid.\n";
        let behaviors = format!("{}\nTested: droid never\n", sample_behaviors());
        let errors = check_harness_support(&behaviors, readme, &[], &sample_targets());
        assert!(unclaimed(&errors, "droid"), "{errors:?}");
        for page in ["safe-chains runs as a hook for\nQwen Code.\n", "Run `safe-chains hook\nqwen` to start.\n"] {
            let docs = vec![("docs/src/how.md".to_string(), page.to_string())];
            let errors = check_harness_support(sample_behaviors(), "", &docs, &sample_targets());
            assert!(unclaimed(&errors, "qwen"), "{page}: {errors:?}");
        }
    }

    #[test]
    fn a_word_in_place_of_a_version_is_not_a_tested_line() {
        for word in ["untested", "no", "unknown"] {
            let behaviors = sample_behaviors().replace("Tested: codex 0.178.0 2026-12-22", &format!("Tested: codex {word} 2026-12-22"));
            let errors = check_harness_support(&behaviors, "Hooks for Codex.\n", &[], &sample_targets());
            assert!(errors.iter().any(|e| e.contains("malformed Tested line")), "{word}: {errors:?}");
            assert!(unclaimed(&errors, "codex"), "{word}: {errors:?}");
        }
    }

    #[test]
    fn word_boundary_ignores_android_for_droid() {
        let docs = vec![("docs/src/SUMMARY.md".to_string(), "- [Android](commands/android.md)\n".to_string())];
        let errors = check_harness_support(sample_behaviors(), "Hooks for Claude Code.\n", &docs, &sample_targets());
        assert!(errors.is_empty(), "Android must not match droid: {errors:?}");
    }
}
