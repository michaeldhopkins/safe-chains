use std::cell::RefCell;

use crate::cst::Word;
use crate::parse::Token;
use crate::verdict::{SafetyLevel, Verdict};

const PATH_SEARCH_COMMANDS: &[&str] = &[
    "bash", "sh", "zsh", "dash", "ksh", "env", "xargs", "timeout", "nice", "ionice", "nohup", "time", "hyperfine", "dotenv",
    "command", "git", "jj", "make", "just", "cargo", "rustup", "mise", "bundle", "rake", "rails", "rspec",
    "parallel_test", "cucumber", "npm", "npx", "pnpm", "yarn", "corepack", "bun", "go", "swift", "xcodebuild", "xcrun", "python",
    "python3", "ruby", "node", "perl", "php", "pytest", "kubectl", "helm", "gh", "glab", "pip", "uv", "composer", "brew",
];

thread_local! {
    static CLEARED_ENV: RefCell<Vec<Vec<String>>> = const { RefCell::new(Vec::new()) };
}

pub(crate) struct ClearedEnvGuard;

impl Drop for ClearedEnvGuard {
    fn drop(&mut self) {
        CLEARED_ENV.with(|stack| {
            stack.borrow_mut().pop();
        });
    }
}

fn canonical_var_key(name: &str) -> String {
    let base = name.strip_suffix('+').unwrap_or(name);
    if base.len() >= 11 && base[..11].eq_ignore_ascii_case("npm_config_") {
        base.to_ascii_lowercase().replace('-', "_")
    } else if base == "path" {
        "PATH".to_string()
    } else {
        base.to_string()
    }
}

#[must_use]
pub(crate) fn enter_cleared_env(restated: &[(&str, &str)]) -> ClearedEnvGuard {
    let kept: Vec<String> = restated
        .iter()
        .filter(|(_, value)| !value.is_empty())
        .map(|(name, _)| canonical_var_key(name))
        .collect();
    CLEARED_ENV.with(|stack| stack.borrow_mut().push(kept));
    ClearedEnvGuard
}

fn protects_invocation(target: &str, cmd: &str, tokens: &[Token], verdict: Verdict) -> bool {
    match target {
        "path-search" => PATH_SEARCH_COMMANDS.contains(&cmd),
        "git-network" => cmd == "git" && !is_reading_git_invocation(tokens, verdict),
        other => other == cmd,
    }
}

pub(crate) fn cleared_env_refuses(cmd: &str, tokens: &[Token], verdict: Verdict) -> bool {
    CLEARED_ENV.with(|stack| {
        let frames = stack.borrow();
        if frames.is_empty() {
            return false;
        }
        super::table::TABLE.exact.iter().any(|(name, rule)| {
            if rule.unset != super::Unset::Refused && rule.shape != super::Shape::CommandSearch {
                return false;
            }
            let key = canonical_var_key(name);
            let dropped = frames.iter().any(|kept| !kept.iter().any(|k| k == &key));
            dropped && rule.protects.iter().any(|target| protects_invocation(target, cmd, tokens, verdict))
        })
    })
}

pub(crate) fn is_git_config_disable(name: &str, value: &str) -> bool {
    matches!((name, value), ("GIT_CONFIG_GLOBAL" | "GIT_CONFIG_SYSTEM", "/dev/null") | ("GIT_CONFIG_NOSYSTEM", "1"))
}

pub(crate) fn prefix_assignment_verdict(name: &str, value: &str, reading_git: bool) -> Verdict {
    if reading_git && is_git_config_disable(name, value) {
        return Verdict::Allowed(SafetyLevel::Inert);
    }
    super::assignment_verdict(name, value)
}

pub(crate) fn is_plain_var_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && !crate::cst::check::is_opaque_value(name)
        && !name.contains("__SAFE_CHAINS_")
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

pub(crate) fn is_plain_assignment_name(name: &str) -> bool {
    is_plain_var_name(name.strip_suffix('+').unwrap_or(name))
}

pub(crate) fn unset_verdict(name: &str) -> Verdict {
    if !is_plain_var_name(name) {
        return Verdict::Denied;
    }
    if super::rule_of(name).is_some_and(|rule| rule.unset == super::Unset::Refused || rule.shape == super::Shape::CommandSearch) {
        return Verdict::Denied;
    }
    Verdict::Allowed(SafetyLevel::Inert)
}

pub(crate) fn eager_env(env: &[(String, Word)], lasting: bool) -> Verdict {
    env.iter()
        .map(|(name, value)| {
            let evaluated = value.eval();
            if !lasting && is_git_config_disable(name, &evaluated) {
                Verdict::Allowed(SafetyLevel::Inert)
            } else {
                super::statement_assignment_verdict(name, &evaluated, lasting)
            }
        })
        .fold(Verdict::Allowed(SafetyLevel::Inert), Verdict::combine)
}

const READING_GIT_SUBS: &[&str] = &[
    "blame", "branch", "cat-file", "check-ignore", "config", "count-objects", "describe", "diff", "diff-tree", "for-each-ref", "grep",
    "help", "log", "ls-files", "ls-tree", "merge-base", "merge-tree", "name-rev", "notes", "reflog", "rev-parse", "shortlog", "show",
    "stash", "status", "symbolic-ref", "tag", "worktree",
];

fn tag_verifies(arg: &str) -> bool {
    arg == "--verify" || arg == "-v" || (arg.starts_with('-') && !arg.starts_with("--") && arg[1..].contains('v'))
}

pub(crate) fn is_reading_git_invocation(tokens: &[Token], verdict: Verdict) -> bool {
    if !matches!(verdict, Verdict::Allowed(level) if level <= SafetyLevel::SafeRead) {
        return false;
    }
    let Some(first) = tokens.first() else {
        return false;
    };
    if first.command_name() != "git"
        || (first.as_str().contains('/') && !crate::handlers::direct_script::trusted_command_path(first.as_str()))
    {
        return false;
    }
    let mut i = 1;
    let mut bare_info = false;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        if t == "-C" || t == "-c" {
            if i + 1 >= tokens.len() {
                return false;
            }
            i += 2;
        } else if t.starts_with("-C") && t.len() > 2 {
            i += 1;
        } else if matches!(t, "--version" | "--help" | "-V" | "-h") {
            bare_info = true;
            i += 1;
        } else if t.starts_with('-') {
            return false;
        } else {
            let rest = &tokens[i + 1..];
            if !READING_GIT_SUBS.contains(&t) {
                return false;
            }
            if t == "merge-tree" && rest.iter().any(|a| a == "--write-tree") {
                return false;
            }
            if t == "tag" && rest.iter().any(|a| tag_verifies(a.as_str())) {
                return false;
            }
            return true;
        }
    }
    bare_info
}

pub(crate) fn deferred_env(env: &[(String, Word)], words: Option<&[Vec<Token>]>, cmd_v: Verdict) -> Verdict {
    if !env.iter().any(|(name, value)| is_git_config_disable(name, &value.eval())) {
        return Verdict::Allowed(SafetyLevel::Inert);
    }
    let reading_git = words.is_some_and(|words| {
        let flat: Vec<Token> = words.iter().flat_map(|w| w.iter().cloned()).collect();
        is_reading_git_invocation(&flat, cmd_v)
    });
    if reading_git { Verdict::Allowed(SafetyLevel::Inert) } else { Verdict::Denied }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn every_protective_envvar_declares_what_it_protects() {
        for (name, rule) in &super::super::table::TABLE.exact {
            if rule.unset == super::super::Unset::Refused || rule.shape == super::super::Shape::CommandSearch {
                assert!(!rule.protects.is_empty(), "protective envvar `{name}` must declare `protects` in envvars.toml");
            }
        }
    }

    proptest! {
        #[test]
        fn prefix_assignment_matches_assignment_unless_reading_git_disable(
            name in prop::sample::select(vec![
                "GIT_CONFIG_GLOBAL", "GIT_CONFIG_SYSTEM", "GIT_CONFIG_NOSYSTEM",
                "GIT_CONFIG_GLOBAL+", "GIT_PAGER", "LD_PRELOAD", "PATH", "MISE_PARANOID", "FOO",
            ]),
            value in prop::sample::select(vec!["", "/dev/null", "/dev/null/", "1", "0", "true", "/tmp/x", "cat", "/usr/bin"]),
            reading_git in any::<bool>(),
        ) {
            let got = prefix_assignment_verdict(name, value, reading_git);
            if reading_git && is_git_config_disable(name, value) {
                prop_assert_eq!(got, Verdict::Allowed(SafetyLevel::Inert));
            } else {
                prop_assert_eq!(got, super::super::assignment_verdict(name, value));
            }
        }

        #[test]
        fn unset_verdict_refuses_every_protective_variable_and_invalid_name(
            name in prop::sample::select(vec![
                "PATH", "path", "MISE_PARANOID", "npm_config_strict_ssl", "NPM_CONFIG_STRICT_SSL",
                "npm_config_strict-ssl", "CARGO_HTTP_CHECK_REVOKE", "CARGO_HTTP_SSL_VERSION",
                "CARGO_HTTP_SSL_VERSION_MIN", "GIT_SSL_VERSION", "GIT_SSL_CIPHER_LIST",
                "GIT_ALLOW_PROTOCOL", "KUBECTL_KUBERC", "", "-i", "$VAR", "__SAFE_CHAINS_CMDSUB__", "A=B",
            ]),
        ) {
            prop_assert_eq!(unset_verdict(name), Verdict::Denied);
        }
    }
}
