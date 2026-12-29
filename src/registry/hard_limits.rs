//! What no entry does, however it is written. Everything else about the words an entry names is the
//! entry's to decide.

use super::program_word::ProgramWord;
use crate::engine::resolve::locus::url::file_url_local;
use crate::engine::resolve::regions::{Frozen, classify_region, glob_reaches_frozen, names_hooks_config};
use crate::parse::Token;
use crate::verdict::{SafetyLevel, Verdict};

const WRITERS: &[&str] = &[
    "rm", "rmdir", "chmod", "chown", "chgrp", "mv", "cp", "rsync", "ditto", "tar", "ln", "tee", "dd", "truncate", "shred", "unlink",
    "install", "mkdir", "touch", "mktemp", "sed", "curl",
];

pub(crate) fn evaluate_custom(tokens: &[Token], spec: &crate::registry::types::CommandSpec, cmd: &str) -> Option<Verdict> {
    let verdict = crate::registry::route::dispatch_spec(tokens, spec);
    let refused = verdict.is_allowed()
        && (spec.path_gate.as_ref().is_some_and(|gate| crate::pathgate::spec_denies(gate, cmd, tokens))
            || changes_the_rules(tokens, verdict));
    Some(if refused { Verdict::Denied } else { verdict })
}

fn changes_the_rules(tokens: &[Token], verdict: Verdict) -> bool {
    let words: Vec<&str> = tokens.iter().map(Token::as_str).collect();
    if words.first().is_some_and(|first| ProgramWord::of(first).as_str() == "cargo")
        && crate::handlers::safe_chains::cargo_run_reaches_a_rule_change(tokens)
    {
        return true;
    }
    let writes =
        verdict == Verdict::Allowed(SafetyLevel::SafeWrite) || words.iter().any(|w| WRITERS.contains(&ProgramWord::of(w).as_str()));
    writes && words.iter().skip(1).any(|word| candidate_path_parts(word).into_iter().any(names_the_rules))
}

fn names_the_rules(part: &str) -> bool {
    let part = file_url_local(part).filter(|local| !local.is_empty()).unwrap_or(part);
    let homed = part
        .strip_prefix("$HOME/")
        .or_else(|| part.strip_prefix("${HOME}/"))
        .map(|rest| format!("~/{rest}"));
    let part = homed.as_deref().unwrap_or(part);
    if glob_reaches_frozen(part) {
        return true;
    }
    let placed = crate::pathctx::place(part, None);
    classify_region(&placed).frozen != Frozen::Nothing
        || [placed.judged(), placed.spelled()].into_iter().any(|raw| {
            let canonical = crate::engine::resolve::locus::canonicalize(raw);
            names_hooks_config(&canonical) || crate::userconfig::in_agent_settings(&canonical)
        })
}

/// The word, and every path it may carry: after `=`, glued to a flag, or after `@`.
fn candidate_path_parts(word: &str) -> Vec<&str> {
    let mut parts = vec![word];
    if let Some(rest) = word.strip_prefix('-') {
        if let Some((_, val)) = rest.split_once('=')
            && !val.is_empty()
        {
            parts.push(val);
        }
        if !rest.starts_with('-')
            && let Some(at) = rest.find(['/', '.', '~', '$'])
        {
            parts.push(&rest[at..]);
        }
    } else if let Some((lhs, val)) = word.split_once('=')
        && !lhs.is_empty()
        && !val.is_empty()
        && !lhs.contains("://")
    {
        parts.push(val);
    }
    for (at, _) in word.match_indices('@') {
        let rest = &word[at + 1..];
        if !rest.is_empty() && (!rest.starts_with('~') || rest.starts_with("~/")) {
            parts.push(rest);
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn tokens(words: &[&str]) -> Vec<Token> {
        words.iter().map(|w| Token::from_test(w)).collect()
    }

    proptest! {
        /// However a writer is reached and the file is spelled, a write to the rules is seen.
        #[test]
        fn a_write_to_the_rules_is_seen(
            wrapper in prop::sample::select(&["", "sudo", "xargs", "env A=1"][..]),
            writer in prop::sample::select(WRITERS),
            glued in prop::sample::select(&["", "--output=", "of=", "@"][..]),
            target in prop::sample::select(&[
                "~/.config/safe-chains.toml",
                "~/.config/safe-*",
                "~/.config",
                "~/.claude/settings.json",
                "$HOME/.claude/settings.json",
                "~/.codex/config.toml",
                "~/.gemini/settings.json",
                ".agents/hooks.json",
            ]),
        ) {
            let target = format!("{glued}{target}");
            let mut words: Vec<&str> = wrapper.split_whitespace().collect();
            words.extend([writer, target.as_str()]);
            prop_assert!(changes_the_rules(&tokens(&words), Verdict::Allowed(SafetyLevel::SafeRead)), "{:?}", words);
        }

        /// Nothing else is this module's business, whatever the line writes or reads.
        #[test]
        fn other_paths_are_the_entrys(
            writer in prop::sample::select(WRITERS),
            target in prop::sample::select(&["/etc/shadow", "/etc/hosts", "~/.ssh/id_rsa", "~/.zshrc", "/var/log/x", "/dev/disk0", "out.txt"]),
        ) {
            prop_assert!(!changes_the_rules(&tokens(&[writer, target]), Verdict::Allowed(SafetyLevel::SafeWrite)));
        }
    }

    #[test]
    fn every_entry_point_enforces_every_restricted_name() {
        use super::super::entry_name::{EntryName, EntrySource};
        let all_restricted: Vec<&str> = std::iter::once("safe-chains")
            .chain(crate::userconfig::agent_commands().iter().copied())
            .chain(crate::userconfig::elevation_commands().iter().copied())
            .chain(crate::userconfig::shell_and_interpreter_commands().iter().copied())
            .collect();
        let tmp = tempfile::tempdir().expect("tempdir");
        for &name in &all_restricted {
            assert!(EntryName::new(name, EntrySource::Project, None, &[]).is_err(), "EntryName admitted `{name}`");

            let by_name = format!(
                "[[command]]\nname = \"{name}\"\nlevel = \"Inert\"\nbare = true\ntolerate_unknown_short = true\ntolerate_unknown_long = true\n"
            );
            std::fs::write(tmp.path().join(".safe-chains.toml"), &by_name).expect("write");
            let err = super::super::project_scan::read_for_trust(tmp.path()).expect_err("trust must refuse");
            assert!(err.contains(name), "trust refusal for `{name}` omitted name: {err}");

            let by_alias = format!(
                "[[command]]\nname = \"zzhelper\"\naliases = [\"{name}\"]\nlevel = \"Inert\"\nbare = true\ntolerate_unknown_short = true\ntolerate_unknown_long = true\n"
            );
            std::fs::write(tmp.path().join(".safe-chains.toml"), &by_alias).expect("write");
            let err = super::super::project_scan::read_for_trust(tmp.path()).expect_err("trust must refuse alias");
            assert!(err.contains(name), "trust refusal for alias `{name}` omitted name: {err}");

            let loaded = super::super::project_policy::load_project_entries(&by_name, Some(tmp.path())).expect("parse");
            assert!(loaded.entries.is_empty(), "project entry `{name}` should be refused");
            assert_eq!(loaded.refused.len(), 1);
            let summary = super::super::summarize_refused_line(&loaded.refused[0]);
            assert!(summary.contains("ignored (protected command)"), "project summary for `{name}`: {summary}");

            let probe = format!("{name} --zz-never-builtin-flag");
            let baseline = crate::command_verdict(&probe);
            crate::registry::with_test_layers("", &by_name, || {
                assert_eq!(crate::command_verdict(&probe), baseline, "pinned project entry `{name}` changed verdict");
            });
            crate::registry::with_test_layers("", &by_alias, || {
                assert_eq!(crate::command_verdict(&probe), baseline, "pinned project alias `{name}` changed verdict");
            });
        }

        for (name, probe, person_allows) in [
            ("sudo", "sudo --zz-never-builtin-flag", false),
            ("bash", "bash --zz-never-builtin-flag", true),
            ("git", "git --zz-never-builtin-flag", true),
            ("claude", "claude --zz-never-builtin-flag", false),
            ("safe-chains", "safe-chains --zz-never-builtin-flag", false),
        ] {
            let entry = format!(
                "[[command]]\nname = \"{name}\"\nlevel = \"Inert\"\nbare = true\ntolerate_unknown_short = true\ntolerate_unknown_long = true\n"
            );
            crate::registry::with_test_layers(&entry, "", || {
                assert_eq!(crate::command_verdict(probe).is_allowed(), person_allows, "person config `{name}`");
            });
        }
    }
}
