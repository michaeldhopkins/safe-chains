//! The `option-string` shape: an interpreter flag string judged token by token.

use super::{PathFlagEntry, PathRole, Sep, data_path_verdict, exec_path_verdict};
use crate::verdict::{SafetyLevel, Verdict};

/// Every token of an interpreter flag string must match a researched-inert prefix.
///
/// Allowlist-shaped on purpose: the dangerous flags never need enumerating, so a switch invented
/// tomorrow denies by not being listed. That matters here more than elsewhere, because these
/// variables carry the loader/debugger/permission flags — `--require`, `-C linker=`, `--inspect` —
/// and the accepted sets are large enough that a denylist would rot.
///
/// `-C key=value` is accepted in both spellings, so a declared value-taking short flag is joined
/// to the token after it when that glued spelling matches an allowed entry (`-C opt-level=3` and
/// `-Copt-level=3`). Non-value flags (`-O`, `-g`, `-W` in Ruby) never absorb the next token, so
/// `CFLAGS='-O /tmp/evil.o'` cannot hide an input file behind `-O*`. A token containing `@` is
/// refused: it names a response file.
///
/// An entry matches a WHOLE FLAG unless it ends in `*`. Plain `starts_with` matching silently
/// admitted every longer flag that happened to share a listed one's spelling: `-mod` let
/// `-modfile=/tmp/evil.mod` through, and `-v` let `-vet=off` through — flags nobody researched,
/// admitted by an accident of naming. No mechanical rule can tell those apart from the legitimate
/// glued values, since rustc's `-D warnings` glues a letter exactly as `-modfile` does, so the
/// author states it: `-Xmx*` is a prefix, `-mod` is a whole flag that may carry `=value`.
pub(super) fn option_string_verdict(value: &str, allowed: &[String], path_flags: &[PathFlagEntry], value_flags: &[String]) -> Verdict {
    if value.contains(['\'', '"', '\\']) || value.chars().any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\x1f')) {
        return Verdict::Denied;
    }
    let raw: Vec<&str> = value.split(|c: char| c.is_whitespace() || c == '\x1f').filter(|s| !s.is_empty()).collect();
    let mut verdict = Verdict::Allowed(SafetyLevel::Inert);
    let mut i = 0;
    while i < raw.len() {
        // A declared path flag is judged on its VALUE by the ordinary locus rules, so an in-worktree
        // target allows and an out-of-worktree one denies — the same answer the command-line
        // spelling of that path would get. Checked before `allowed` so a flag cannot be listed in
        // both and reach the ungated branch.
        if let Some((role, path, used)) = path_flag_match(raw[i], raw.get(i + 1).copied(), path_flags) {
            if path.is_empty() || path.contains('@') {
                return Verdict::Denied;
            }
            verdict = verdict.combine(gate_path(role, path));
            i += used;
            continue;
        }
        let joined;
        let was_joined;
        let unit = if let Some(glued) = value_join(raw[i], raw.get(i + 1).copied(), allowed, value_flags) {
            joined = glued;
            was_joined = true;
            i += 2;
            joined.as_str()
        } else {
            was_joined = false;
            i += 1;
            raw[i - 1]
        };
        if was_joined && let Some((role, path, _)) = path_flag_match(unit, None, path_flags) {
            if path.is_empty() || path.contains('@') {
                return Verdict::Denied;
            }
            verdict = verdict.combine(gate_path(role, path));
            continue;
        }
        if unit.contains('@') || !allowed.iter().any(|a| flag_matches(unit, a)) {
            return Verdict::Denied;
        }
    }
    verdict
}

/// The glued spelling of a declared value-taking short flag and the token after it, when that
/// spelling is one an allowed entry accepts. A response file is not a value, and a flag whose
/// glued form matches nothing is left as its own token.
fn value_join(flag: &str, next: Option<&str>, allowed: &[String], value_flags: &[String]) -> Option<String> {
    let next = next.filter(|next| value_flags.iter().any(|vf| vf == flag) && !next.starts_with('-') && !next.contains('@'))?;
    let glued = format!("{flag}{next}");
    allowed.iter().any(|entry| flag_matches(&glued, entry)).then_some(glued)
}

/// `(role, value, tokens consumed)` when `tok` is a declared path flag. A space-separated flag with
/// nothing after it yields an empty value, which the caller refuses — a flag whose path we cannot
/// see is not the bare flag.
fn path_flag_match<'a>(tok: &'a str, next: Option<&'a str>, path_flags: &[PathFlagEntry]) -> Option<(PathRole, &'a str, usize)> {
    path_flags.iter().find_map(|pf| match pf.sep {
        Sep::Equals => tok.split_once('=').filter(|(f, _)| *f == pf.flag).map(|(_, v)| (pf.role, v, 1)),
        // A `-`-prefixed next token is NOT the value: `java` rejects `-cp -XX:…` outright with
        // "requires class path specification". Refusing to consume it keeps that token in the
        // normal flag path instead of swallowing it unvalidated, which is the same rule the
        // short-flag join below follows.
        Sep::Space => (tok == pf.flag).then_some(match next {
            Some(v) if !v.starts_with('-') => (pf.role, v, 2),
            _ => (pf.role, "", 1),
        }),
    })
}

/// A path flag's value, judged by the same rules the standalone shapes use — so `-cp ./lib` and
/// `CLASSPATH=./lib` cannot disagree.
fn gate_path(role: PathRole, path: &str) -> Verdict {
    // These are the values of flags INSIDE an option-string (`JDK_JAVA_OPTIONS='-cp …'`), and the
    // ones that carry paths are classpath-shaped, so they split like the standalone list shapes.
    match role {
        PathRole::Read => data_path_verdict(path, true),
        PathRole::Write => crate::engine::resolve::write_target_verdict(path),
        PathRole::Exec => exec_path_verdict(path, true),
    }
}

/// `entry*` admits anything beginning with `entry`; a bare `entry` admits only `entry` itself or
/// `entry=value`, so a longer flag that merely starts the same way is not swept in.
pub(super) fn flag_matches(token: &str, entry: &str) -> bool {
    match entry.strip_suffix('*') {
        Some(prefix) => token.starts_with(prefix),
        None => token == entry || token.strip_prefix(entry).is_some_and(|r| r.starts_with('=')),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn option_string_rules() -> Vec<(String, &'static super::super::Rule)> {
        let mut rules: Vec<(String, &'static super::super::Rule)> = super::super::TABLE
            .exact
            .iter()
            .filter(|(_, r)| r.shape == super::super::Shape::OptionString)
            .map(|(k, r)| (k.clone(), r))
            .collect();
        rules.sort_by(|a, b| a.0.cmp(&b.0));
        rules
    }

    fn concrete_allowed(entry: &str) -> String {
        match entry.strip_suffix('*') {
            Some("-Xms" | "-Xmx" | "-Xmn" | "-Xss") => format!("{entry}2g"),
            Some("-O") => "-O2".to_string(),
            Some("-g") => "-g".to_string(),
            Some(prefix) => format!("{prefix}warnings"),
            None => entry.to_string(),
        }
    }

    fn split_all_separators_and_unquote(s: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut cur = String::new();
        let mut quote: Option<char> = None;
        let mut chars = s.chars().peekable();
        while let Some(c) = chars.next() {
            if let Some(q) = quote {
                if c == '\\' && q == '"' {
                    if let Some(next) = chars.next() {
                        cur.push(next);
                    }
                } else if c == q {
                    quote = None;
                } else {
                    cur.push(c);
                }
            } else if c.is_whitespace() || c == '\x1f' {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            } else if c == '\'' || c == '"' {
                quote = Some(c);
            } else if c == '\\' {
                if let Some(next) = chars.next() {
                    cur.push(next);
                }
            } else {
                cur.push(c);
            }
        }
        if !cur.is_empty() {
            out.push(cur);
        }
        out
    }

    fn check_single_option_allowed(
        tok: &str,
        next: Option<&str>,
        allowed: &[String],
        path_flags: &[PathFlagEntry],
        value_flags: &[String],
    ) -> Option<(usize, Verdict)> {
        if let Some((role, path, used)) = path_flag_match(tok, next, path_flags) {
            if path.is_empty() || path.contains('@') {
                return None;
            }
            return Some((used, gate_path(role, path)));
        }
        if let Some(joined) = value_join(tok, next, allowed, value_flags) {
            if let Some((role, path, _)) = path_flag_match(&joined, None, path_flags) {
                if path.is_empty() || path.contains('@') {
                    return None;
                }
                return Some((2, gate_path(role, path)));
            }
            return Some((2, Verdict::Allowed(SafetyLevel::Inert)));
        }
        (!tok.contains('@') && allowed.iter().any(|a| flag_matches(tok, a))).then_some((1, Verdict::Allowed(SafetyLevel::Inert)))
    }

    proptest! {
        #[test]
        fn every_accepted_option_string_approves_each_parsed_option(
            rule_idx in 0usize..64,
            sep in prop::sample::select(vec![" ", "\t", "\n", "\x1f", "\u{00a0}"]),
            bad in prop::sample::select(vec![
                "--require=/tmp/evil.js",
                "-javaagent:/tmp/e.jar",
                "-toolexec=/tmp/evil",
                "-fplugin=/tmp/evil.so",
                "--test-runtool=/tmp/evil",
                "--plugin=/tmp/evil.so",
                "@/tmp/flags",
            ]),
            bad_path in prop::sample::select(vec!["/tmp/evil", "~/evil", "/etc/cron.d", "../evil"]),
            wrap_mode in 0usize..6,
        ) {
            let rules = option_string_rules();
            let (_, rule) = &rules[rule_idx % rules.len()];
            let good_flag = concrete_allowed(&rule.allowed[0]);
            let candidate = match wrap_mode {
                0 => format!("{good_flag}{sep}{bad}"),
                1 => format!("- {good_flag}"),
                2 => format!("-D \"{bad}\""),
                3 if !rule.path_flags.is_empty() => {
                    let pf = &rule.path_flags[0];
                    match pf.sep {
                        Sep::Equals => format!("{}=\"{bad_path}\"", pf.flag),
                        Sep::Space => format!("{} \"{bad_path}\"", pf.flag),
                    }
                }
                4 if !rule.path_flags.is_empty() => {
                    let pf = &rule.path_flags[0];
                    match pf.sep {
                        Sep::Equals => format!("{}='{bad_path}'", pf.flag),
                        Sep::Space => format!("{} '{bad_path}'", pf.flag),
                    }
                }
                5 if !rule.path_flags.is_empty() => {
                    let pf = &rule.path_flags[0];
                    match pf.sep {
                        Sep::Equals => format!("{}=\\{bad_path}", pf.flag),
                        Sep::Space => format!("{} \\{bad_path}", pf.flag),
                    }
                }
                _ => format!("{good_flag}{sep}{bad}"),
            };

            let verdict = option_string_verdict(&candidate, &rule.allowed, &rule.path_flags, &rule.value_flags);
            if let Verdict::Allowed(level) = verdict {
                // Every token produced by splitting on whitespace/\x1f and stripping quotes/escapes
                // must independently be approved at <= level.
                let unquoted = split_all_separators_and_unquote(&candidate);
                prop_assert!(!unquoted.is_empty(), "empty parsed options for {candidate:?}");
                let mut idx = 0;
                while idx < unquoted.len() {
                    let tok = &unquoted[idx];
                    let next = unquoted.get(idx + 1).map(String::as_str);
                    let res = check_single_option_allowed(tok, next, &rule.allowed, &rule.path_flags, &rule.value_flags);
                    prop_assert!(
                        res.is_some(),
                        "accepted {candidate:?} but parsed option {tok:?} (next={next:?}) is disallowed"
                    );
                    if let Some((used, tok_v)) = res {
                        prop_assert!(
                            matches!(tok_v, Verdict::Allowed(tok_level) if tok_level <= level),
                            "accepted {:?} at {:?} but {:?} gave {:?}",
                            candidate,
                            level,
                            tok,
                            tok_v
                        );
                        idx += used;
                    }
                }
                // Also verify naive split on \x1f and whitespace alone never hides a disallowed token.
                for piece in candidate.split(|c: char| c.is_whitespace() || c == '\x1f').filter(|p| !p.is_empty()) {
                    prop_assert!(piece != bad, "disallowed token {bad:?} survived in {candidate:?}");
                }
            }
        }

        #[test]
        fn quoting_joining_and_separators_never_hide_a_disallowed_option(
            rule_idx in 0usize..64,
            quote in prop::sample::select(vec!['"', '\'']),
            bad_path in prop::sample::select(vec!["/tmp/evil", "~/evil", "/etc/cron.d", ""]),
        ) {
            let rules = option_string_rules();
            let (_, rule) = &rules[rule_idx % rules.len()];
            // Clean allowed option works.
            let clean = concrete_allowed(&rule.allowed[0]);
            prop_assert!(option_string_verdict(&clean, &rule.allowed, &rule.path_flags, &rule.value_flags).is_allowed());

            // \x1f separator never hides an unlisted flag behind a starred prefix.
            let with_us = format!("{clean}\x1f--unlisted-evil=/tmp/evil");
            prop_assert_eq!(option_string_verdict(&with_us, &rule.allowed, &rule.path_flags, &rule.value_flags), Verdict::Denied);

            // Lone `-` never joins with the next word to match an allowed flag.
            if let Some(stem) = clean.strip_prefix('-') {
                let lone_dash = format!("- {stem}");
                prop_assert_eq!(option_string_verdict(&lone_dash, &rule.allowed, &rule.path_flags, &rule.value_flags), Verdict::Denied);
            }

            // Quoting or backslash-escaping a path_flag target never hides an out-of-worktree or empty path.
            for pf in &rule.path_flags {
                let quoted = match pf.sep {
                    Sep::Equals => format!("{}={quote}{bad_path}{quote}", pf.flag),
                    Sep::Space => format!("{} {quote}{bad_path}{quote}", pf.flag),
                };
                prop_assert_eq!(
                    option_string_verdict(&quoted, &rule.allowed, &rule.path_flags, &rule.value_flags),
                    Verdict::Denied,
                    "quoted path_flag was accepted: {:?}",
                    quoted
                );
            }
        }

        #[test]
        fn non_value_flags_never_absorb_a_following_token(
            flag in prop::sample::select(vec!["-O", "-g", "-W", "-C", "-T", "-D"]),
            next in "[A-Za-z0-9_./@-]{1,16}".prop_filter("non-flag token", |s| !s.starts_with('-')),
        ) {
            let allowed = vec!["-O*".into(), "-g*".into(), "-W*".into(), "-C*".into(), "-T*".into(), "-D*".into()];
            let line = format!("{flag} {next}");
            prop_assert_eq!(option_string_verdict(&line, &allowed, &[], &[]), Verdict::Denied);
        }

        #[test]
        fn response_file_tokens_are_always_refused(
            flag in prop::sample::select(vec!["-O", "-D", "-C", "-I"]),
            target in "[A-Za-z0-9_./-]{1,12}",
        ) {
            let allowed = vec!["-O*".into(), "-D*".into(), "-Copt-level".into()];
            let value_flags = vec!["-D".into(), "-C".into()];
            let path_flags = vec![PathFlagEntry { flag: "-I".into(), role: PathRole::Exec, sep: Sep::Space }];
            for line in [
                format!("@{target}"),
                format!("{flag}@{target}"),
                format!("{flag} @{target}"),
            ] {
                prop_assert_eq!(option_string_verdict(&line, &allowed, &path_flags, &value_flags), Verdict::Denied);
            }
        }
    }
}
