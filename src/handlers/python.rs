//! Handler and ini-override validator for `pytest`.
//!
//! All base flags live in `commands/python/pytest.toml`; this module gates
//! `-o` / `--override-ini` options against documented built-in pytest options
//! whose values are plain booleans, log levels, integers, or closed enums.

use crate::parse::Token;
use crate::policy::{consumes_next_value, takes_next_word};
use crate::registry;
use crate::verdict::Verdict;

const BOOL_OPTIONS: &[&str] = &["junit_log_passing_tests", "log_cli", "strict_markers", "strict_xfail", "xfail_strict"];

const LOG_LEVELS: &[&str] = &["NOTSET", "DEBUG", "INFO", "WARNING", "WARN", "ERROR", "FATAL", "CRITICAL"];

enum OverrideSwitch<'a> {
    Inline(&'a str),
    Separate,
}

fn parse_override_switch(token: &str) -> Option<OverrideSwitch<'_>> {
    if let Some(rest) = token.strip_prefix("--override-ini=") {
        return Some(OverrideSwitch::Inline(rest));
    }
    if let Some(rest) = token.strip_prefix("-o=") {
        return Some(OverrideSwitch::Inline(rest));
    }
    if token.starts_with("-o") && !token.starts_with("--") && token.len() > 2 {
        return Some(OverrideSwitch::Inline(&token[2..]));
    }
    if matches!(token, "-o" | "--override-ini") {
        return Some(OverrideSwitch::Separate);
    }
    None
}

fn is_bool_text(value: &str) -> bool {
    matches!(value.to_ascii_lowercase().as_str(), "true" | "false" | "1" | "0")
}

fn is_log_level(value: &str) -> bool {
    LOG_LEVELS.iter().any(|lvl| lvl.eq_ignore_ascii_case(value))
        || (!value.is_empty() && value.len() <= 3 && value.bytes().all(|b| b.is_ascii_digit()))
}

fn is_safe_pytest_override(raw: &str) -> bool {
    let Some((name, value)) = raw.split_once('=') else {
        return false;
    };
    if BOOL_OPTIONS.contains(&name) {
        return is_bool_text(value);
    }
    match name {
        "console_output_style" => {
            matches!(value, "classic" | "progress" | "count" | "times" | "progress-even-when-capture-no")
        }
        "junit_family" => matches!(value, "legacy" | "xunit1" | "xunit2"),
        "junit_logging" => matches!(value, "no" | "log" | "system-out" | "system-err" | "out-err" | "all"),
        "junit_duration_report" => matches!(value, "total" | "call"),
        "empty_parameter_set_mark" => matches!(value, "skip" | "xfail" | "fail_at_collect"),
        "tmp_path_retention_policy" => matches!(value, "all" | "failed" | "none"),
        "log_cli_level" | "log_level" => is_log_level(value),
        "verbosity_assertions" | "verbosity_test_cases" => {
            value == "auto" || (!value.is_empty() && value.len() <= 3 && value.bytes().all(|b| b.is_ascii_digit()))
        }
        _ => false,
    }
}

fn strip_safe_overrides(tokens: &[Token]) -> Option<Vec<Token>> {
    let (standalone, valued) = registry::fallback_flag_sets("pytest").unwrap_or((&[], &[]));
    let mut out = Vec::with_capacity(tokens.len());
    out.push(tokens[0].clone());
    let mut i = 1;
    while i < tokens.len() {
        let word = tokens[i].as_str();
        if word == "--" {
            out.extend_from_slice(&tokens[i..]);
            break;
        }
        if let Some(switch) = parse_override_switch(word) {
            match switch {
                OverrideSwitch::Inline(raw) => {
                    if !is_safe_pytest_override(raw) {
                        return None;
                    }
                    i += 1;
                }
                OverrideSwitch::Separate => {
                    let next = tokens.get(i + 1)?;
                    if !is_safe_pytest_override(next.as_str()) {
                        return None;
                    }
                    i += 2;
                }
            }
            continue;
        }
        out.push(tokens[i].clone());
        if takes_next_word(standalone, valued, word) && consumes_next_value(tokens.get(i + 1)) {
            out.push(tokens[i + 1].clone());
            i += 2;
        } else {
            i += 1;
        }
    }
    Some(out)
}

pub(crate) fn strip_safe_overrides_for_gate(tokens: &[Token]) -> std::borrow::Cow<'_, [Token]> {
    match strip_safe_overrides(tokens) {
        Some(filtered) => std::borrow::Cow::Owned(filtered),
        None => std::borrow::Cow::Borrowed(tokens),
    }
}

/// Classifies `pytest` invocations, allowing only plain documented `-o`/`--override-ini`
/// options before delegating to the TOML fallback grammar.
pub fn check_pytest(tokens: &[Token]) -> Verdict {
    let Some(filtered) = strip_safe_overrides(tokens) else {
        return Verdict::Denied;
    };
    registry::try_fallback_grammar("pytest", &filtered).unwrap_or(Verdict::Denied)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn plain_pytest_overrides_are_approved_and_unsafe_ones_ask() {
        for cmd in [
            "pytest -o log_cli=true",
            "pytest -o=log_cli=false",
            "pytest -olog_cli=1",
            "pytest --override-ini log_cli_level=DEBUG",
            "pytest --override-ini=xfail_strict=true",
            "pytest -o strict_markers=true -o console_output_style=classic tests",
            "pytest -o junit_family=xunit2 -o junit_duration_report=total",
            "pytest -o empty_parameter_set_mark=skip -o tmp_path_retention_policy=none",
            "pytest -o verbosity_assertions=2 -o verbosity_test_cases=auto",
        ] {
            assert!(crate::is_safe_command(cmd), "must allow `{cmd}`");
        }
        for cmd in [
            "pytest -o", "pytest --override-ini", "pytest -o pythonpath=/tmp/y", "pytest -o addopts=-s", "pytest -o cache_dir=/tmp/cache",
            "pytest -o log_cli=yes", "pytest -o console_output_style=/tmp/x", "pytest -o unknown_opt=true",
            "pytest -o log_cli=true /tmp/evil",
        ] {
            assert!(!crate::is_safe_command(cmd), "must ask `{cmd}`");
        }
    }

    proptest! {
        #[test]
        fn every_safe_pytest_override_spelling_is_approved(
            prefix in proptest::sample::select(vec!["-o ", "-o=", "-o", "--override-ini ", "--override-ini="]),
            opt in proptest::sample::select(BOOL_OPTIONS.to_vec()),
            val in proptest::sample::select(vec!["true", "false", "1", "0"]),
        ) {
            let cmd = format!("pytest {prefix}{opt}={val} tests");
            prop_assert!(crate::is_safe_command(&cmd), "{}", cmd);
        }

        #[test]
        fn unsafe_or_unknown_pytest_override_always_asks(
            prefix in proptest::sample::select(vec!["-o ", "-o=", "--override-ini ", "--override-ini="]),
            opt in "(pythonpath|addopts|cache_dir|required_plugins|filterwarnings|unknown_opt)[a-z]{0,4}",
            val in "(/tmp/y|evil|true)",
        ) {
            let cmd = format!("pytest {prefix}{opt}={val}");
            prop_assert!(!crate::is_safe_command(&cmd), "{}", cmd);
        }
    }
}
