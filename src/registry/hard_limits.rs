//! What no entry does, however it is written. Everything else about the words an entry names is the
//! entry's to decide.

use crate::engine::resolve::locus::url::file_url_local;
use crate::engine::resolve::regions::{Frozen, classify_region, glob_reaches_frozen, names_hooks_config};
use crate::parse::Token;
use crate::verdict::{SafetyLevel, Verdict};

/// Commands that write files they are handed, wherever they stand on the line.
const WRITERS: &[&str] = &[
    "rm", "rmdir", "chmod", "chown", "chgrp", "mv", "cp", "rsync", "ditto", "tar", "ln", "tee", "dd", "truncate", "shred", "unlink",
    "install", "mkdir", "touch", "mktemp", "sed", "curl",
];

fn program(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

/// Words that user or project `[[command]]` entries may never speak for.
pub(crate) fn blocks_custom_override(word: &str) -> bool {
    let lower = program(word).to_ascii_lowercase();
    lower == "safe-chains" || crate::userconfig::runs_an_agent(&lower)
}

/// The verdict of an entry for a line it names, or `None` when no entry may speak for the word.
pub(crate) fn evaluate_custom(tokens: &[Token], spec: &crate::registry::types::CommandSpec, cmd: &str) -> Option<Verdict> {
    if blocks_custom_override(cmd) || blocks_custom_override(&spec.name) {
        return None;
    }
    let verdict = crate::registry::route::dispatch_spec(tokens, spec);
    let refused = verdict.is_allowed()
        && (spec.path_gate.as_ref().is_some_and(|gate| crate::pathgate::spec_denies(gate, cmd, tokens))
            || changes_the_rules(tokens, verdict));
    Some(if refused { Verdict::Denied } else { verdict })
}

/// Whether the line writes safe-chains' own config or a coding agent's settings.
fn changes_the_rules(tokens: &[Token], verdict: Verdict) -> bool {
    let words: Vec<&str> = tokens.iter().map(Token::as_str).collect();
    if words.first().is_some_and(|first| program(first) == "cargo") && crate::handlers::safe_chains::cargo_run_reaches_a_rule_change(tokens)
    {
        return true;
    }
    let writes = verdict == Verdict::Allowed(SafetyLevel::SafeWrite) || words.iter().any(|w| WRITERS.contains(&program(w)));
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
        #[test]
        fn blocks_custom_override_refuses_safe_chains_and_every_agent(
            agent in prop::sample::select(crate::userconfig::agent_commands()),
            folder in prop::sample::select(&["", "/tmp/x/", "./target/debug/"][..]),
        ) {
            let [rules, other, plain] = ["safe-chains", agent, "cat"].map(|name| folder.to_string() + name);
            prop_assert!(blocks_custom_override(&rules));
            prop_assert!(blocks_custom_override(&other));
            prop_assert!(!blocks_custom_override(&plain));
        }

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
}
