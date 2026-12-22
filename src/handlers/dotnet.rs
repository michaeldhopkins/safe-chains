//! Handler and MSBuild property validator for `dotnet`.
//!
//! All subcommand allowlists live in `commands/dotnet.toml`; this module gates
//! `-p:` / `--property:` / `/p:` property assignments on `build`, `test`,
//! `publish`, and `pack` against a closed set of names whose values cannot name
//! a file or program.

use std::borrow::Cow;

use crate::parse::Token;
use crate::policy::{consumes_next_value, takes_next_word};
use crate::registry;

const PROPERTY_SUBS: &[&str] = &["build", "test", "publish", "pack"];

const BOOL_PROPERTIES: &[&str] = &[
    "AllowUnsafeBlocks", "BuildInParallel", "ContinuousIntegrationBuild", "DebugSymbols", "Deterministic", "GenerateDocumentationFile",
    "IncludeSource", "IncludeSymbols", "InvariantGlobalization", "IsPackable", "IsPublishable", "Optimize", "PublishAot",
    "PublishReadyToRun", "PublishSingleFile", "PublishTrimmed", "RestoreLockedMode", "SelfContained", "TreatWarningsAsErrors",
];

const PLAIN_VALUE_PROPERTIES: &[&str] = &[
    "AssemblyVersion", "Configuration", "FileVersion", "InformationalVersion", "LangVersion", "PackageVersion", "Platform",
    "RuntimeIdentifier", "TargetFramework", "Version", "VersionPrefix", "VersionSuffix",
];

enum PropertySwitch<'a> {
    Inline(&'a str),
    Separate,
}

fn parse_property_switch(token: &str) -> Option<PropertySwitch<'_>> {
    for prefix in ["-p:", "-p=", "--property:", "--property=", "/p:", "/P:", "/property:", "/Property:", "-property:", "-property="] {
        if let Some(rest) = token.strip_prefix(prefix) {
            return Some(PropertySwitch::Inline(rest));
        }
    }
    if matches!(token, "-p" | "--property") {
        return Some(PropertySwitch::Separate);
    }
    None
}

fn is_plain_msbuild_value(value: &str) -> bool {
    let mut bytes = value.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    first.is_ascii_alphanumeric()
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-'))
        && !value.contains("..")
}

fn is_safe_msbuild_property(name: &str, value: &str) -> bool {
    if BOOL_PROPERTIES.iter().any(|k| k.eq_ignore_ascii_case(name)) {
        return value.eq_ignore_ascii_case("true") || value.eq_ignore_ascii_case("false");
    }
    if name.eq_ignore_ascii_case("DebugType") {
        return ["none", "portable", "embedded", "pdbonly", "full"].iter().any(|v| v.eq_ignore_ascii_case(value));
    }
    if name.eq_ignore_ascii_case("Nullable") {
        return ["enable", "disable", "warnings", "annotations"].iter().any(|v| v.eq_ignore_ascii_case(value));
    }
    if name.eq_ignore_ascii_case("ImplicitUsings") {
        return value.eq_ignore_ascii_case("enable") || value.eq_ignore_ascii_case("disable");
    }
    if name.eq_ignore_ascii_case("WarningLevel") {
        return !value.is_empty() && value.len() <= 5 && value.bytes().all(|b| b.is_ascii_digit());
    }
    if PLAIN_VALUE_PROPERTIES.iter().any(|k| k.eq_ignore_ascii_case(name)) {
        return is_plain_msbuild_value(value);
    }
    false
}

fn is_safe_msbuild_property_list(raw: &str) -> bool {
    !raw.is_empty()
        && raw
            .split(';')
            .all(|entry| entry.split_once('=').is_some_and(|(name, value)| is_safe_msbuild_property(name, value)))
}

fn strip_safe_msbuild_properties(tokens: &[Token], sub_name: &str) -> Option<Vec<Token>> {
    let valued = registry::sub_valued_flags("dotnet", sub_name).unwrap_or(&[]);
    let mut out = Vec::with_capacity(tokens.len());
    out.push(tokens[0].clone());
    out.push(tokens[1].clone());
    let mut i = 2;
    while i < tokens.len() {
        let word = tokens[i].as_str();
        if word == "--" {
            out.extend_from_slice(&tokens[i..]);
            break;
        }
        if let Some(switch) = parse_property_switch(word) {
            match switch {
                PropertySwitch::Inline(raw) => {
                    if !is_safe_msbuild_property_list(raw) {
                        return None;
                    }
                    i += 1;
                }
                PropertySwitch::Separate => {
                    let next = tokens.get(i + 1)?;
                    if !is_safe_msbuild_property_list(next.as_str()) {
                        return None;
                    }
                    i += 2;
                }
            }
            continue;
        }
        out.push(tokens[i].clone());
        if takes_next_word(&[] as &[String], valued, word) && consumes_next_value(tokens.get(i + 1)) {
            out.push(tokens[i + 1].clone());
            i += 2;
        } else {
            i += 1;
        }
    }
    Some(out)
}

/// Strips verified-safe MSBuild property arguments on `build`/`test`/`publish`/`pack`
/// so `pathgate` does not mistake `/p:Configuration=Release` for an absolute path.
pub(crate) fn strip_safe_msbuild_properties_for_gate(tokens: &[Token]) -> Cow<'_, [Token]> {
    let Some(sub) = tokens.get(1).map(Token::as_str) else {
        return Cow::Borrowed(tokens);
    };
    if !PROPERTY_SUBS.contains(&sub) {
        return Cow::Borrowed(tokens);
    }
    match strip_safe_msbuild_properties(tokens, sub) {
        Some(filtered) => Cow::Owned(filtered),
        None => Cow::Borrowed(tokens),
    }
}

/// Validates MSBuild `-p`/`--property`/`/p` arguments on `dotnet build`, `test`, `publish`,
/// and `pack`, returning `None` when any property switch is invalid or unsafe.
pub(crate) fn prepare_tokens(tokens: &[Token]) -> Option<Cow<'_, [Token]>> {
    let Some(sub) = tokens.get(1).map(Token::as_str) else {
        return Some(Cow::Borrowed(tokens));
    };
    if !PROPERTY_SUBS.contains(&sub) {
        return Some(Cow::Borrowed(tokens));
    }
    strip_safe_msbuild_properties(tokens, sub).map(Cow::Owned)
}

/// Validates `dotnet` tokens when `name == "dotnet"` and passes prepared tokens to `next`.
pub(crate) fn dispatch_prepared(
    name: &str,
    tokens: &[Token],
    next: impl FnOnce(&[Token]) -> crate::verdict::Verdict,
) -> crate::verdict::Verdict {
    if name == "dotnet" {
        match prepare_tokens(tokens) {
            Some(prepared) => next(prepared.as_ref()),
            None => crate::verdict::Verdict::Denied,
        }
    } else {
        next(tokens)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn property_switch_spellings_work_across_allowed_subs() {
        for sub in PROPERTY_SUBS {
            for flag in [
                "-p:Configuration=Release",
                "-p=Configuration=Release",
                "-p Configuration=Release",
                "--property:Configuration=Release",
                "--property=Configuration=Release",
                "--property Configuration=Release",
                "/p:Configuration=Release",
                "/P:Configuration=Release",
                "/property:Configuration=Release",
                "'-p:Version=1.2.3;VersionPrefix=1.2.3;VersionSuffix=rc.1+4;TreatWarningsAsErrors=true'",
            ] {
                let cmd = format!("dotnet {sub} {flag}");
                assert!(crate::is_safe_command(&cmd), "must allow `{cmd}`");
            }
        }
    }

    #[test]
    fn properties_on_other_subs_and_unsafe_properties_ask() {
        for cmd in [
            "dotnet restore -p:Configuration=Release",
            "dotnet clean -p:Configuration=Release",
            "dotnet list -p:Configuration=Release",
            "dotnet build -p",
            "dotnet build --property",
            "dotnet build -p:",
            "dotnet build /p:Configuration",
            "dotnet build -p:CustomBeforeMicrosoftCommonTargets=/tmp/x.targets",
            "dotnet build /p:OutputPath=/tmp/out",
            "dotnet build '-p:Configuration=Release;OutputPath=/tmp/out'",
            "dotnet build '-p:Configuration=Release;'",
            "dotnet build '-p:;Configuration=Release'",
            "dotnet build -p:WarningLevel=abc",
            "dotnet build -p:Nullable=/tmp/x",
            "dotnet build -p:DebugType=evil",
            "dotnet build -p:ImplicitUsings=evil",
            "dotnet build -o /p:Configuration=Release",
            "dotnet build -- -p:CustomBeforeMicrosoftCommonTargets=/tmp/x.targets",
            "dotnet build -- /p:Configuration=Release",
        ] {
            assert!(!crate::is_safe_command(cmd), "must ask `{cmd}`");
        }
    }

    proptest! {
        #[test]
        fn every_safe_property_spelling_is_approved_only_on_build_test_publish_pack(
            sub in proptest::sample::select(PROPERTY_SUBS.to_vec()),
            other_sub in proptest::sample::select(vec!["restore", "clean", "list", "format"]),
            prefix in proptest::sample::select(vec![
                "-p:", "-p=", "-p ", "--property:", "--property=", "--property ", "/p:", "/property:",
            ]),
            bool_name in proptest::sample::select(BOOL_PROPERTIES.to_vec()),
            bool_val in proptest::sample::select(vec!["true", "false", "True", "False"]),
            plain_name in proptest::sample::select(PLAIN_VALUE_PROPERTIES.to_vec()),
            plain_val in "[A-Za-z0-9][A-Za-z0-9_+-]{0,12}",
        ) {
            let single = format!("dotnet {sub} {prefix}{bool_name}={bool_val}");
            let combined = if prefix.ends_with(' ') {
                format!("dotnet {sub} {prefix}'{bool_name}={bool_val};{plain_name}={plain_val}'")
            } else {
                format!("dotnet {sub} '{prefix}{bool_name}={bool_val};{plain_name}={plain_val}'")
            };
            prop_assert!(crate::is_safe_command(&single), "{}", single);
            prop_assert!(crate::is_safe_command(&combined), "{}", combined);
            let disallowed_sub = format!("dotnet {other_sub} {prefix}{plain_name}={plain_val}");
            prop_assert!(!crate::is_safe_command(&disallowed_sub), "{}", disallowed_sub);
        }

        #[test]
        fn unsafe_property_names_or_non_plain_values_always_ask(
            sub in proptest::sample::select(PROPERTY_SUBS.to_vec()),
            prefix in proptest::sample::select(vec![
                "-p:", "-p=", "-p ", "--property:", "--property=", "--property ", "/p:",
            ]),
            bad_name in "(CustomTargets|OutDir|OutputPath|ToolExe|UnknownProp)[A-Za-z]{0,5}",
            bad_val in proptest::sample::select(vec!["'/tmp/x'", "'../evil'", "'$HOME/x'", "'~/x'", r"'a\b'"]),
            plain_val in "[A-Za-z0-9]{1,8}",
        ) {
            let bad_prop = format!("dotnet {sub} {prefix}{bad_name}={plain_val}");
            let bad_value = format!("dotnet {sub} {prefix}Configuration={bad_val}");
            let bad_second = if prefix.ends_with(' ') {
                format!("dotnet {sub} {prefix}'Configuration={plain_val};{bad_name}={plain_val}'")
            } else {
                format!("dotnet {sub} '{prefix}Configuration={plain_val};{bad_name}={plain_val}'")
            };
            prop_assert!(!crate::is_safe_command(&bad_prop), "{}", bad_prop);
            prop_assert!(!crate::is_safe_command(&bad_value), "{}", bad_value);
            prop_assert!(!crate::is_safe_command(&bad_second), "{}", bad_second);
        }
    }
}
