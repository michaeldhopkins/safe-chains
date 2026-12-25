use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;

use super::Shape;

/// The role a path-flag's value plays, spelled as [`crate::pathgate::Role`] spells it: read is
/// gated by the read locus, write by the write locus, exec by the executor locus.
///
/// NOT `registry::types::PathRole`, which this comment used to name — that enum has only
/// `Read`/`Write`, so the claim sent a reader looking for an `Exec` variant that is not there. The
/// three-role enum `[command.path_gate]` deserializes into is `pathgate::Role`.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum PathRole {
    Read,
    Write,
    /// The value supplies CODE — gated at the executor locus, exactly as the `exec-path` shape is,
    /// so `-cp ./lib` and `CLASSPATH=./lib` give the same answer.
    Exec,
}

/// How a flag is joined to its value. Measured per flag, because a tool generally accepts only one
/// spelling each: `--module-path=<path>` takes equals and rejects a space, `-cp <path>` the reverse.
///
/// Colon-joined flags (`-Xbootclasspath/a:<path>`) exist but no entry declares one, so that variant
/// is deliberately absent rather than written ahead of a use — an unexercised branch in a classifier
/// is a branch nothing has ever checked. Adding a colon flag means adding the variant with it.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Sep {
    #[default]
    Equals,
    Space,
}

/// An option-string flag whose VALUE is a path, gated by locus instead of being refused outright.
/// The analogue of `[[command.sub.flag]]`'s `path_flags` for a flag that lives inside an environment
/// variable's option string rather than on the command line.
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct PathFlagEntry {
    pub(super) flag: String,
    pub(super) role: PathRole,
    #[serde(default)]
    pub(super) sep: Sep,
}

// `deny_unknown_fields` as `registry::types` does it: a typo'd key must fail at parse time, not be
// silently dropped. Every typo available today happens to fail CLOSED (a missing `allowed` denies
// everything, a missing `path_flags` denies the flag), but that is luck rather than design — a
// future field that RESTRICTS would fail open under the same silence.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub(super) enum OptionSyntax {
    #[default]
    Standard,
    Ruby,
    Perl,
    Pytest,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    shape: Shape,
    /// For `option-string`: token prefixes that are inert. A token matching none of these denies.
    #[serde(default)]
    allowed: Vec<String>,
    /// For `option-string`: flags whose `=value` is a PATH, judged by the ordinary locus rules.
    #[serde(default)]
    path_flags: Vec<PathFlagEntry>,
    /// For `option-string`: short flags that accept a space-separated value token.
    #[serde(default)]
    value_flags: Vec<String>,
    #[serde(default)]
    syntax: OptionSyntax,
    #[allow(dead_code)] // authored rationale, carried for the docs and for review
    because: String,
    #[allow(dead_code)] // false = enumerated from docs, not probed on a live toolchain
    #[serde(default)]
    measured: Option<bool>,
    /// The FLAG spelling of the same thing, as an invocation template with `{v}` for the value —
    /// e.g. `rsync -e {v} ./src/ ./dst/` for `RSYNC_RSH`.
    ///
    /// Gating one spelling and not the other is not a partial fix: the ungated spelling is a
    /// complete bypass, and the gated one reads as closed while it is not. Every executor flag
    /// gated in the registry was bypassable through its env twin until these were paired.
    /// This variable holds ONE value, not a colon-separated list — a command like `BORG_RSH`,
    /// not a search path like `PYTHONPATH`. Splitting such a value makes the env gate disagree
    /// with the flag gate that judges the very same string. Opt-OUT because the reverse mistake
    /// (a real list judged whole) is a fail-open.
    #[serde(default)]
    single_value: bool,
    #[allow(dead_code)] // read by the twin-pairing guard (cfg(test))
    #[serde(default)]
    twin_flag: Option<String>,
    /// The command the variable prefixes, for building the env spelling of the same invocation —
    /// e.g. `rsync ./src/ ./dst/`. Required with `twin_flag`.
    #[allow(dead_code)] // read by the twin-pairing guard (cfg(test))
    #[serde(default)]
    twin_base: Option<String>,
    /// The build crates (`cc`, `pkg-config`, `cmake`) look the name up under four more spellings
    /// first: `NAME_<target>`, `NAME_<target_with_underscores>`, then `HOST_NAME` or `TARGET_NAME`.
    /// Each gets this entry's rule, except a `NAME_<target>` form a catch-all pattern already owns
    /// (`LD_*`). That pattern refuses every value, and a second glob with the same prefix would
    /// disagree with it. `HOST_NAME` and `TARGET_NAME` are exact names and still take the rule.
    #[serde(default)]
    pub(super) target_spellings: bool,
    /// `judged` when the program acts on the variable being set at all, so an empty value is judged
    /// like any other: git turns certificate checks off for `GIT_SSL_NO_VERIFY=` as for
    /// `GIT_SSL_NO_VERIFY=1`.
    #[serde(default)]
    empty: Empty,
    #[serde(default)]
    unset: Unset,
    #[serde(default)]
    protects: Vec<String>,
    /// On `command`: a value that names a path is judged as a file the project runs, and a bare
    /// name is judged as a command.
    #[serde(default)]
    project_path: ProjectPath,
    /// On `command`: the names of the tool the variable already stands for, which change nothing.
    #[serde(default)]
    usual: Vec<String>,
}

/// Whether a `command` value that names a path is judged as a file in the project. The table
/// writes this as `project_path = true`.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(from = "bool")]
pub(super) enum ProjectPath {
    #[default]
    Off,
    On,
}

impl From<bool> for ProjectPath {
    fn from(on: bool) -> Self {
        if on { Self::On } else { Self::Off }
    }
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
enum Empty {
    #[default]
    Inert,
    Judged,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Unset {
    #[default]
    Inert,
    Refused,
}

/// Declared (env-name, flag-template, base-command) triples, for the pairing guard. Re-parses the
/// embedded TOML because the compiled table keeps only what classification needs.
#[cfg(test)]
pub(crate) fn declared_twins() -> Vec<(String, String, String)> {
    let parsed: Table = toml::from_str(include_str!("../../envvars.toml")).expect("embedded envvars.toml must parse");
    let mut out: Vec<(String, String, String)> =
        parsed.env.into_iter().filter_map(|(name, e)| Some((name, e.twin_flag?, e.twin_base?))).collect();
    out.sort();
    out
}

#[derive(Deserialize, Debug)]
pub(super) struct Table {
    pub(super) env: HashMap<String, Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Rule {
    pub(crate) shape: Shape,
    pub(crate) single_value: bool,
    pub(super) allowed: Vec<String>,
    pub(super) path_flags: Vec<PathFlagEntry>,
    pub(super) value_flags: Vec<String>,
    pub(super) syntax: OptionSyntax,
    pub(super) presence: bool,
    pub(crate) unset: Unset,
    pub(crate) protects: Vec<String>,
    pub(super) project_path: ProjectPath,
    pub(super) usual: Vec<String>,
}

pub(super) struct Compiled {
    pub(super) exact: HashMap<String, Rule>,
    /// `(prefix, suffix, shape)` from a name containing a single `*`. Needed because some variables
    /// carry a variable segment: cargo spells its per-target keys `CARGO_TARGET_<TRIPLE>_RUNNER`,
    /// and git numbers its config pairs `GIT_CONFIG_KEY_0`, `_1`, …
    pub(super) globs: Vec<(String, String, Rule)>,
}

const NPM_CONFIG: &str = "npm_config_";

pub(super) static TABLE: LazyLock<Compiled> = LazyLock::new(|| {
    let src = include_str!("../../envvars.toml");
    let parsed: Table = toml::from_str(src).expect("embedded envvars.toml must parse");
    let mut exact = HashMap::new();
    let mut globs = Vec::new();
    let mut spelled = Vec::new();
    for (name, entry) in parsed.env {
        let rule = Rule {
            shape: entry.shape,
            single_value: entry.single_value,
            allowed: entry.allowed,
            path_flags: entry.path_flags,
            value_flags: entry.value_flags,
            syntax: entry.syntax,
            presence: entry.empty == Empty::Judged,
            unset: entry.unset,
            protects: entry.protects,
            project_path: entry.project_path,
            usual: entry.usual,
        };
        match name.split_once('*') {
            Some((pre, suf)) => {
                assert!(!suf.contains('*'), "envvars.toml: `{name}` has more than one `*`");
                assert!(!entry.target_spellings, "envvars.toml: `{name}` is a pattern and cannot take target_spellings");
                globs.push((pre.to_string(), suf.to_string(), rule));
            }
            None => {
                if entry.target_spellings {
                    spelled.push((name.clone(), rule.clone()));
                }
                exact.insert(name, rule);
            }
        }
    }
    for (name, rule) in spelled {
        for kind in ["HOST", "TARGET"] {
            let alias = format!("{kind}_{name}");
            assert!(!exact.contains_key(&alias), "envvars.toml: `{alias}` is listed and also spelled from `{name}`");
            exact.insert(alias, rule.clone());
        }
        // A catch-all with this prefix and an empty suffix already owns `NAME_<target>` (`LD_*`).
        // A second glob would disagree with it, and winning would judge `LD_DEBUG` as a linker path.
        let prefix = format!("{name}_");
        let owned = globs.iter().any(|(pre, suf, _)| pre == &prefix && suf.is_empty());
        if !owned {
            globs.push((prefix, String::new(), rule));
        }
    }
    Compiled { exact, globs }
});

pub(super) fn rule_of(name: &str) -> Option<&'static Rule> {
    if let Some(r) = TABLE.exact.get(name) {
        return Some(r);
    }
    // npm matches `npm_config_` in any letter case and reads the rest as a lowercase key in which `_` and `-` are the same.
    if name.get(..NPM_CONFIG.len()).is_some_and(|p| p.eq_ignore_ascii_case(NPM_CONFIG)) {
        return TABLE.exact.get(&name.to_ascii_lowercase().replace('-', "_"));
    }
    if let Some(rule) = TABLE.globs.iter().find_map(|(pre, suf, rule)| {
        // `len()` guard so a single `*` cannot match the empty middle twice over — `A_*_B` must not
        // match `A__B` by letting prefix and suffix overlap.
        (name.len() >= pre.len() + suf.len() && name.starts_with(pre.as_str()) && name.ends_with(suf.as_str())).then_some(rule)
    }) {
        return Some(rule);
    }
    for base in ["OPENSSL_DIR", "OPENSSL_LIB_DIR", "OPENSSL_INCLUDE_DIR"] {
        if name.len() > base.len() + 1 && name.ends_with(base) && name.as_bytes()[name.len() - base.len() - 1] == b'_' {
            return TABLE.exact.get(base);
        }
    }
    None
}
