//! The `[command.handler_policy]`, `[command.fallback]` and `[command.wrapper]` tables as written in
//! a command TOML, out of `types.rs`, and the whole-line checks (`LineChecks`) a command declares.

use serde::Deserialize;

use super::TomlLevel;
use crate::verdict::{SafetyLevel, Verdict};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::registry) enum ExecutorKind {
    File,
    Project,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::registry) struct TomlHandlerPolicy {
    #[serde(default)]
    pub standalone: Vec<String>,
    #[serde(default)]
    pub valued: Vec<String>,
    #[serde(default)]
    pub optional_valued: Vec<String>,
    #[serde(default)]
    pub optional_word: Vec<String>,
    #[serde(default)]
    pub bare: Option<bool>,
    #[serde(default)]
    pub max_positional: Option<usize>,
    #[serde(default)]
    pub tolerate_unknown_short: Option<bool>,
    #[serde(default)]
    pub tolerate_unknown_long: Option<bool>,
    #[serde(default)]
    pub numeric_dash: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::registry) struct TomlFallback {
    #[serde(default)]
    pub level: Option<TomlLevel>,
    #[serde(default)]
    pub bare: Option<bool>,
    #[serde(default)]
    pub max_positional: Option<usize>,
    #[serde(default)]
    pub standalone: Vec<String>,
    #[serde(default)]
    pub valued: Vec<String>,
    #[serde(default)]
    pub optional_valued: Vec<String>,
    #[serde(default)]
    pub optional_word: Vec<String>,
    #[serde(default)]
    pub tolerate_unknown_short: Option<bool>,
    #[serde(default)]
    pub tolerate_unknown_long: Option<bool>,
    #[serde(default)]
    pub numeric_dash: Option<bool>,
    /// Named predicate the handler applies to the first positional arg.
    /// Currently the only value is `"path"` — accepts a token shaped like
    /// a file path (contains `/`, `.`, or is `-` for stdin). Adding new
    /// shapes is a one-line `PositionalShape` enum addition plus a match
    /// arm in `policy::positional_matches_shape()`.
    #[serde(default)]
    pub positional_shape: Option<String>,
    /// `"file"` gates the first positional as an EXECUTOR through the execution-origin
    /// engine (worktree-local code allows, foreign denies) rather than the flat `level`.
    /// For interpreters run as `python3 ./s.py` / `ruby s.rb`. (`"project"` exists for subs
    /// but is not used on fallbacks.)
    #[serde(default)]
    pub executor: Option<String>,
    #[serde(default)]
    pub executor_redirect_flag: Option<String>,
    /// Tokens after the executor path are the SCRIPT's argv, not this command's arguments.
    /// Defaults to false, which is the enforcing answer — see `TomlSub::passes_argv`.
    #[serde(default)]
    pub passes_argv: Option<bool>,
    /// Generated-docs lines for flags a custom parser decides (so they are not in
    /// `standalone`/`valued`). Documentation only: the line decides nothing.
    #[serde(default)]
    pub doc_also_allowed: Vec<String>,
    /// As on a command: any of these present raises the level to `SafeWrite`.
    #[serde(default)]
    pub write_flags: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::registry) struct TomlWrapper {
    #[serde(default)]
    pub standalone: Vec<String>,
    #[serde(default)]
    pub valued: Vec<String>,
    #[serde(default)]
    pub positional_skip: Option<usize>,
    #[serde(default)]
    pub separator: Option<String>,
    #[serde(default)]
    pub bare_ok: Option<bool>,
    /// Accept one leading rustup toolchain selector (`cargo +nightly build`, `rustc +nightly
    /// --version`). A `+name` token is not a flag, so `standalone` cannot express it, and the name
    /// is variable, so it cannot be enumerated. On a branching command it is stripped before sub
    /// routing. On a flat flag policy (no subs, and a grammar of its own) it is stripped before
    /// that policy, so the selector never becomes a positional.
    #[serde(default)]
    pub toolchain_selector: Option<bool>,
}

impl TomlWrapper {
    /// The wrapper exists only to name the rustup selector, with no flags or skipped words of its own.
    pub(in crate::registry) fn only_selects_a_toolchain(&self) -> bool {
        self.toolchain_selector.unwrap_or(false)
            && self.standalone.is_empty()
            && self.valued.is_empty()
            && self.positional_skip.unwrap_or(0) == 0
            && self.separator.is_none()
            && !self.bare_ok.unwrap_or(false)
    }
}

/// A flat command declares its own flag grammar, as opposed to a wrapper whose remaining words are
/// an inner command. `bare = false` counts: that is a decision about the grammar, not a default.
pub(in crate::registry) fn has_flat_flag_grammar(toml: &super::TomlCommand) -> bool {
    !toml.standalone.is_empty()
        || !toml.valued.is_empty()
        || !toml.optional_valued.is_empty()
        || !toml.optional_word.is_empty()
        || toml.bare.is_some()
        || toml.max_positional.is_some()
        || toml.tolerate_unknown_short.is_some()
        || toml.tolerate_unknown_long.is_some()
        || toml.numeric_dash.is_some()
        || toml.single_dash_words.is_some()
        || !toml.reads_commands_from.is_empty()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::registry) struct TomlPassthrough {
    #[serde(default)]
    pub level: Option<TomlLevel>,
    #[serde(default)]
    pub bare: Option<bool>,
    #[serde(default)]
    pub max_positional: Option<usize>,
    #[serde(default)]
    pub guard: Option<String>,
    #[serde(default)]
    pub guard_short: Option<String>,
    #[serde(default)]
    pub require_any: Vec<String>,
    #[serde(default)]
    pub standalone: Vec<String>,
    #[serde(default)]
    pub valued: Vec<String>,
    #[serde(default)]
    pub optional_valued: Vec<String>,
    #[serde(default)]
    pub optional_word: Vec<String>,
    #[serde(default)]
    pub tolerate_unknown_short: Option<bool>,
    #[serde(default)]
    pub tolerate_unknown_long: Option<bool>,
    #[serde(default)]
    pub numeric_dash: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct PassthroughSpec {
    pub policy: super::OwnedPolicy,
    pub require_any: Vec<String>,
    pub level: crate::verdict::SafetyLevel,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::registry) struct TomlMatrix {
    pub parents: Vec<String>,
    pub level: TomlLevel,
    pub actions: std::collections::HashMap<String, TomlMatrixAction>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(in crate::registry) enum TomlMatrixAction {
    Policy(String),
    Detailed(TomlMatrixActionDetailed),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::registry) struct TomlMatrixActionDetailed {
    pub policy: String,
    #[serde(default)]
    pub guard: Option<String>,
    #[serde(default)]
    pub guard_short: Option<String>,
}

#[derive(Debug, Clone)]
pub(in crate::registry) struct MatrixSpec {
    pub parents: Vec<String>,
    pub level: SafetyLevel,
    pub actions: std::collections::HashMap<String, MatrixAction>,
}

#[derive(Debug, Clone)]
pub(in crate::registry) struct MatrixAction {
    pub policy_key: String,
    pub guard: Option<String>,
    pub guard_short: Option<String>,
}

/// What `dispatch_spec` checks across the whole line, beside the command's own grammar. The
/// command-wide switches that act around dispatch (`env_assignment_positionals`, `ghc_rts`) are
/// `SpecHooks`.
#[derive(Debug, Clone, Default)]
pub(in crate::registry) struct LineChecks {
    /// `flag_value_shapes = { "--toolchain" = "toolchain-name" }`: each named long flag's VALUE,
    /// as `--flag value` or `--flag=value`, must match its shape wherever it appears on the line.
    /// The whole line is scanned, inner commands included: a false refusal there only asks, where
    /// stopping early could miss the flag.
    pub flag_value_shapes: Vec<(String, crate::policy::PositionalShape)>,
    pub refused_first_word: Vec<String>,
}

impl LineChecks {
    pub(in crate::registry) fn lower(
        command: &str,
        flag_value_shapes: &std::collections::BTreeMap<String, String>,
        refused_first_word: &[String],
    ) -> Result<Self, String> {
        let mut shapes = Vec::new();
        for (flag, name) in flag_value_shapes {
            let Some(shape) = crate::policy::PositionalShape::from_name(name) else {
                return Err(format!("command '{command}': unknown flag_value_shapes shape `{name}` for `{flag}`"));
            };
            if !flag.starts_with("--") {
                return Err(format!("command '{command}': flag_value_shapes names `{flag}`; only long flags are checked"));
            }
            shapes.push((flag.clone(), shape));
        }
        Ok(Self { flag_value_shapes: shapes, refused_first_word: refused_first_word.to_vec() })
    }

    pub(in crate::registry) fn judge(&self, tokens: &[crate::parse::Token], grammar: impl FnOnce() -> Verdict) -> Verdict {
        let refused = tokens.get(1).is_some_and(|word| self.refused_first_word.iter().any(|r| word.as_str() == r));
        if refused || !self.flag_values_match(tokens) {
            return Verdict::Denied;
        }
        grammar()
    }

    fn flag_values_match(&self, tokens: &[crate::parse::Token]) -> bool {
        self.flag_value_shapes.iter().all(|(flag, shape)| {
            tokens.iter().enumerate().skip(1).all(|(i, t)| {
                let t = t.as_str();
                if t == flag {
                    return tokens.get(i + 1).is_some_and(|v| shape.matches(v.as_str()));
                }
                t.strip_prefix(flag.as_str())
                    .and_then(|rest| rest.strip_prefix('='))
                    .is_none_or(|v| shape.matches(v))
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::TomlCommand;
    use super::*;
    use proptest::prelude::*;

    fn empty_wrapper() -> TomlWrapper {
        TomlWrapper {
            standalone: Vec::new(),
            valued: Vec::new(),
            positional_skip: None,
            separator: None,
            bare_ok: None,
            toolchain_selector: Some(true),
        }
    }

    #[test]
    fn only_selects_a_toolchain_rejects_every_extra_wrapper_field() {
        assert!(empty_wrapper().only_selects_a_toolchain());
        let mut w = empty_wrapper();
        w.toolchain_selector = None;
        assert!(!w.only_selects_a_toolchain());
        let mut w = empty_wrapper();
        w.toolchain_selector = Some(false);
        assert!(!w.only_selects_a_toolchain());
        let mut w = empty_wrapper();
        w.standalone = vec!["-v".to_string()];
        assert!(!w.only_selects_a_toolchain());
        let mut w = empty_wrapper();
        w.valued = vec!["-s".to_string()];
        assert!(!w.only_selects_a_toolchain());
        let mut w = empty_wrapper();
        w.positional_skip = Some(1);
        assert!(!w.only_selects_a_toolchain());
        let mut w = empty_wrapper();
        w.separator = Some("--".to_string());
        assert!(!w.only_selects_a_toolchain());
        let mut w = empty_wrapper();
        w.bare_ok = Some(true);
        assert!(!w.only_selects_a_toolchain());
    }

    #[test]
    fn has_flat_flag_grammar_responds_to_each_field_individually() {
        let base: TomlCommand = toml::from_str("name = \"tool\"\n").expect("base command");
        assert!(!has_flat_flag_grammar(&base));
        for field in [
            "standalone = [\"-v\"]", "valued = [\"-o\"]", "optional_valued = [\"--color\"]", "optional_word = [\"-j\"]", "bare = false",
            "max_positional = 1", "tolerate_unknown_short = true", "tolerate_unknown_long = true", "numeric_dash = true",
            "single_dash_words = true", "reads_commands_from = [\"-f\"]",
        ] {
            let cmd: TomlCommand = toml::from_str(&format!("name = \"tool\"\n{field}\n")).expect("field command");
            assert!(has_flat_flag_grammar(&cmd), "{field} must count as a flat flag grammar");
        }
    }

    proptest! {
        #[test]
        fn only_selects_a_toolchain_matches_conjunction_of_all_six_fields(
            selector in prop::option::of(any::<bool>()),
            has_standalone in any::<bool>(),
            has_valued in any::<bool>(),
            positional_skip in prop::option::of(0usize..3),
            has_separator in any::<bool>(),
            bare_ok in prop::option::of(any::<bool>()),
        ) {
            let wrapper = TomlWrapper {
                standalone: if has_standalone { vec!["-v".to_string()] } else { Vec::new() },
                valued: if has_valued { vec!["-s".to_string()] } else { Vec::new() },
                positional_skip,
                separator: has_separator.then(|| "--".to_string()),
                bare_ok,
                toolchain_selector: selector,
            };
            let expected = selector == Some(true)
                && !has_standalone
                && !has_valued
                && positional_skip.unwrap_or(0) == 0
                && !has_separator
                && bare_ok != Some(true);
            prop_assert_eq!(wrapper.only_selects_a_toolchain(), expected);
        }

        #[test]
        fn has_flat_flag_grammar_is_true_iff_any_flat_field_is_declared(mask in 0u16..(1u16 << 11)) {
            let fields = [
                "standalone = [\"-v\"]",
                "valued = [\"-o\"]",
                "optional_valued = [\"--color\"]",
                "optional_word = [\"-j\"]",
                "bare = false",
                "max_positional = 1",
                "tolerate_unknown_short = true",
                "tolerate_unknown_long = true",
                "numeric_dash = true",
                "single_dash_words = true",
                "reads_commands_from = [\"-f\"]",
            ];
            let mut src = String::from("name = \"tool\"\n");
            for (bit, line) in fields.iter().enumerate() {
                if (mask & (1u16 << bit)) != 0 {
                    src.push_str(line);
                    src.push('\n');
                }
            }
            let cmd: TomlCommand = toml::from_str(&src).expect("valid toml");
            prop_assert_eq!(has_flat_flag_grammar(&cmd), mask != 0, "{}", src);
        }
    }
}
