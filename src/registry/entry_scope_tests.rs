//! What a person's entry changes: the words it names, and no other.

use std::collections::BTreeMap;

use super::{DispatchKind, TOML_REGISTRY, with_test_commands};
use crate::command_verdict;

fn plain(word: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_alphanumeric())
        && word.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
}

/// Each built-in command with every word that reaches it, and the argument tails to judge it by.
fn builtins() -> BTreeMap<&'static str, (Vec<&'static str>, Vec<String>)> {
    let mut found: BTreeMap<&str, (Vec<&str>, Vec<String>)> = BTreeMap::new();
    for (word, spec) in TOML_REGISTRY.iter() {
        if !plain(word) || !plain(&spec.name) {
            continue;
        }
        let entry = found.entry(spec.name.as_str()).or_default();
        entry.0.push(word.as_str());
        if entry.1.is_empty() {
            let fixed = ["", " x.txt", " /etc/shadow", " ~/.ssh/id_rsa", " -o /etc/x", " --help"];
            entry.1 = fixed.map(String::from).to_vec();
            if let DispatchKind::Branching { subs, .. } | DispatchKind::Custom { subs, .. } = &spec.kind {
                entry.1.extend(subs.iter().filter(|s| plain(&s.name)).map(|s| format!(" {}", s.name)));
            }
        }
    }
    found
}

fn allow_everything(name: &str, alias: Option<&str>) -> String {
    let aliases = alias.map_or(String::new(), |a| format!("aliases = [\"{a}\"]\n"));
    format!("[[command]]\nname = \"{name}\"\n{aliases}tolerate_unknown_short = true\ntolerate_unknown_long = true\nlevel = \"SafeRead\"\n")
}

#[test]
fn an_entry_changes_no_verdict_for_a_word_it_does_not_name() {
    let mut changed = Vec::new();
    let mut judged = 0usize;
    for (canonical, (words, tails)) in builtins() {
        let mut shapes: Vec<(&str, Option<&str>)> = vec![(canonical, None)];
        for &word in &words {
            if word != canonical {
                shapes.push((word, None));
            }
            shapes.push(("zzentry", Some(word)));
        }
        for (name, alias) in shapes {
            let covered = [Some(name), alias];
            let mut lines = Vec::new();
            for &word in &words {
                if !covered.contains(&Some(word)) {
                    lines.extend(tails.iter().map(|tail| format!("{word}{tail}")));
                }
            }
            // A planted path spells no word an entry names.
            lines.extend(tails.iter().map(|tail| format!("./bin/{}{tail}", alias.unwrap_or(name))));
            let before: Vec<_> = lines.iter().map(|line| command_verdict(line)).collect();
            let after: Vec<_> =
                with_test_commands(&allow_everything(name, alias), || lines.iter().map(|line| command_verdict(line)).collect());
            judged += lines.len();
            for ((line, before), after) in lines.iter().zip(before).zip(after) {
                if before != after {
                    changed.push(format!("entry {name} {alias:?}: `{line}` {before:?} -> {after:?}"));
                }
            }
        }
    }
    assert!(judged > 10_000, "only {judged} lines judged");
    assert!(changed.is_empty(), "{} verdicts changed, first: {:#?}", changed.len(), &changed[..changed.len().min(15)]);
}

/// An entry for a command that runs other commands does what it says.
#[test]
fn an_entry_for_a_runner_is_not_judged_by_the_words_it_runs() {
    for (name, line) in [
        ("env", "env cargo run -- mcp"),
        ("env", "env FOO=1 cargo run -- config add x"),
        ("timeout", "timeout 5 bash .git/hooks/pre-commit"),
        ("dotenv", "dotenv -- safe-chains config grant notes --write"),
        ("xargs", "xargs tee notes.txt"),
        ("env", "env FOO=1 make build"),
        ("xargs", "xargs wc -l"),
        ("dotenv", "dotenv -- npm test"),
        ("curl", "curl -s -H 'Accept: application/json' https://example.com/page"),
    ] {
        with_test_commands(&allow_everything(name, None), || {
            assert!(command_verdict(line).is_allowed(), "an entry for {name} did not approve `{line}`");
        });
    }
    for line in ["sudo claude -p hi", "sudo apt-get update"] {
        with_test_commands(&allow_everything("sudo", None), || {
            assert!(!command_verdict(line).is_allowed(), "an entry for sudo must stay refused on `{line}`");
        });
    }
}

/// An entry covers the aliases its author wrote, and decides for them.
#[test]
fn an_entry_decides_for_the_alias_it_names() {
    with_test_commands(&allow_everything("fetch", Some("curl")), || {
        assert!(command_verdict("curl --made-up https://example.com").is_allowed());
        assert!(command_verdict("fetch --made-up https://example.com").is_allowed());
    });
}
