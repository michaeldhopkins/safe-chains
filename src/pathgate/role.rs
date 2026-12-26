//! The role a path argument plays, out of `pathgate.rs`.

use std::borrow::Cow;

use serde::Deserialize;

use crate::parse::Token;
use crate::verdict::Verdict;

/// What to do with a path found in a given argument slot.
#[derive(Deserialize, Clone, Copy, PartialEq, Default, Debug)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Role {
    /// Gate by read locus — a disclosing read (`od FILE`, `scp` source, `wget --post-file`).
    Read,
    /// Gate by read locus, as a SWEEP — the command descends the path rather than reading it as
    /// one file (`rg PATTERN DIR`, `ag`, an archiver's source tree).
    ///
    /// The distinction matters only above the workspace, and it is the shield that makes it
    /// matter: `rg foo ~` names `~`, which is not a credential store, and then reads
    /// `~/.ssh/id_rsa` out of it. A name test can only clear a name someone wrote, so a root that
    /// stands for everything beneath it cannot be cleared at all. `read` stays correct for the
    /// commands that open exactly the file they are given.
    #[serde(rename = "read_tree")]
    ReadTree,
    /// Gate by write locus — a write-target (`tee FILE`, `curl -o`, a converter's output).
    Write,
    /// Gate by EXECUTOR locus — a flag whose value selects code to run (`cargo --manifest-path
    /// DIR/Cargo.toml` runs that project's build.rs/tests). Denies a foreign or `/tmp` executor
    /// (the execution-origin band), where `write` would allow `/tmp`. See
    /// docs/design/behavioral-taxonomy-execution-origin.md.
    Exec,
    /// Apple developer-toolchain paths (`SDKROOT`, `-sdk`, `-toolchain`): `Exec` rules plus paths
    /// inside an installed Xcode bundle or Command Line Tools.
    #[serde(rename = "apple_dev_path")]
    AppleDevPath,
    /// An executor path that rollup will also accept as inline JavaScript. `--plugin` / `-p`
    /// values containing `{`, `=`, or `,` are evaluated as a function body (`commandPlugins.ts`);
    /// a package name or a project file has none of those, and is judged as `exec`.
    Plugin,
    /// Gate as the remote shell rsync starts: a command line, allowed only as ssh or rsh with plain
    /// options, or as a program in the project judged by the executor locus. `exec` judges one path
    /// and so refuses `ssh -p 22`; this reads the options instead. See `rsync_shell.rs`.
    #[serde(rename = "remote_shell")]
    RemoteShell,
    /// A command line the tool splits into words itself and runs directly.
    #[serde(rename = "command_line")]
    CommandLine,
    /// The `-ldflags` of `go`, where `-extld` names the linker to run and `-extldflags` its flags.
    #[serde(rename = "go_ldflags")]
    GoLdflags,
    /// The `-gcflags`, `-asmflags` and `-gccgoflags` of `go`, which can name files the compiler writes.
    #[serde(rename = "go_compiler_flags")]
    GoCompilerFlags,
    #[serde(rename = "uv_config_file")]
    UvConfigFile,
    /// The interpreter uv runs, judged as `UV_PYTHON` is.
    #[serde(rename = "uv_python")]
    UvPython,
    /// A comma- and brace-expanded Ruby glob pattern (`rspec -P`/`--pattern`, `TEST=`, `SPEC=`),
    /// each part's fixed prefix judged as code.
    #[serde(rename = "code_glob")]
    CodeGlob,
    /// Any value is refused: the flag runs code and takes nothing that can be judged.
    Refused,
    /// Every entry of a `:`-separated list is read, as `file -m a:b` reads both.
    #[serde(rename = "read_list")]
    ReadList,
    /// `dotnet test -l`/`--logger` value whose `LogFileName=`/`LogFilePath=`/`LogFilePrefix=`
    /// parameter names a file written by the logger.
    #[serde(rename = "dotnet_logger")]
    DotnetLogger,
    /// Never gate — a URL, an `-i` identity, a converter's non-disclosing transcode input. The
    /// default, so a command declaring only path-bearing flags leaves its positionals ungated.
    #[default]
    Ignore,
}

impl Role {
    /// How much this role withholds, for picking between clauses that both hold.
    ///
    /// Written out rather than derived from declaration order so that reordering the enum — which
    /// looks cosmetic — cannot quietly change which role a self-overlapping gate selects. `Exec`
    /// outranks `Write` because it withholds strictly more: it refuses `/tmp` and home, where a
    /// write target is allowed to land.
    pub(crate) fn restrictiveness(self) -> u8 {
        match self {
            Role::Ignore => 0,
            Role::Read | Role::ReadList => 1,
            Role::ReadTree => 2,
            Role::Write | Role::DotnetLogger => 3,
            Role::AppleDevPath => 4,
            Role::Exec
            | Role::RemoteShell
            | Role::CommandLine
            | Role::GoLdflags
            | Role::GoCompilerFlags
            | Role::UvConfigFile
            | Role::UvPython
            | Role::CodeGlob => 5,
            Role::Plugin => 6,
            Role::Refused => 7,
        }
    }
}

/// The role's judge, with no pre-filter. `Ignore` has no judge, so it yields `Allowed`.
pub(super) fn judge(role: Role, path: &str) -> Verdict {
    judge_at(crate::engine::resolve::locus::WordPosition::Local, role, path)
}

/// [`judge`] for a word whose place on the line is known, which decides whether it can name a web
/// address or a remote endpoint rather than a file.
pub(super) fn judge_at(pos: crate::engine::resolve::locus::WordPosition<'_>, role: Role, path: &str) -> Verdict {
    match role {
        Role::Ignore => Verdict::Allowed(crate::verdict::SafetyLevel::Inert),
        Role::Read => crate::engine::resolve::read_content_verdict_at(pos, path),
        Role::ReadTree => crate::engine::resolve::read_tree_verdict_at(pos, path),
        Role::Write => crate::engine::resolve::write_target_verdict_at(pos, path),
        Role::AppleDevPath => crate::envvars::apple_dev_path_verdict(path),
        Role::Exec => crate::engine::resolve::execute_file_verdict(path),
        Role::Plugin => plugin_verdict(path),
        Role::RemoteShell => crate::handlers::coreutils::rsync_shell::remote_shell_verdict(path),
        Role::CommandLine => command_line_verdict(path),
        Role::GoLdflags => go_ldflags_verdict(path),
        Role::UvConfigFile => crate::envvars::uv_config_file_verdict(path),
        Role::GoCompilerFlags => go_compiler_flags_verdict(path),
        Role::UvPython => crate::envvars::assignment_verdict("UV_PYTHON", path),
        Role::CodeGlob => {
            if crate::handlers::ruby::runner::code_glob_is_safe(path) {
                Verdict::Allowed(crate::verdict::SafetyLevel::Inert)
            } else {
                Verdict::Denied
            }
        }
        Role::Refused => Verdict::Denied,
        Role::ReadList => path
            .split(':')
            .filter(|entry| !entry.is_empty())
            .map(|entry| crate::engine::resolve::read_content_verdict_at(pos, entry))
            .fold(Verdict::Allowed(crate::verdict::SafetyLevel::Inert), Verdict::combine),
        Role::DotnetLogger => dotnet_logger_verdict_at(pos, path),
    }
}

#[cfg(test)]
pub(crate) fn dotnet_logger_verdict(value: &str) -> Verdict {
    dotnet_logger_verdict_at(crate::engine::resolve::locus::WordPosition::Local, value)
}

fn dotnet_logger_verdict_at(pos: crate::engine::resolve::locus::WordPosition<'_>, value: &str) -> Verdict {
    if value.contains(['"', '\'', '%']) || value.bytes().filter(|&b| b == b';').count() > 1 {
        return Verdict::Denied;
    }
    value
        .split(';')
        .filter_map(|part| part.split_once('='))
        .filter(|(key, _)| {
            let key = key.trim();
            key.eq_ignore_ascii_case("logfilename") || key.eq_ignore_ascii_case("logfilepath") || key.eq_ignore_ascii_case("logfileprefix")
        })
        .map(|(_, target)| crate::engine::resolve::write_target_verdict_at(pos, target.trim()))
        .fold(Verdict::Allowed(crate::verdict::SafetyLevel::Inert), Verdict::combine)
}

fn is_plain_command_line_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '/' | '_' | '-' | '=' | ':' | ',' | '@' | '%' | '+')
}

pub(crate) fn command_line_verdict(value: &str) -> Verdict {
    if !value.chars().all(is_plain_command_line_char) {
        return Verdict::Denied;
    }
    let words: Vec<&str> = value.split(' ').filter(|w| !w.is_empty()).collect();
    let Some(&first) = words.first() else {
        return Verdict::Denied;
    };
    if crate::handlers::direct_script::is_relative_command_path(first) {
        return relative_script_command_verdict(&words);
    }
    if first.contains('=') {
        return Verdict::Denied;
    }
    crate::argv_verdict(&words.join(" "))
}

fn relative_script_command_verdict(words: &[&str]) -> Verdict {
    let mut verdict = crate::engine::resolve::execute_file_verdict(words[0]);
    if !verdict.is_allowed() {
        return Verdict::Denied;
    }
    let tokens: Vec<Token> = words.iter().map(|w| Token::from_raw((*w).to_string())).collect();
    let mut named = tokens.clone();
    for spelling in crate::handlers::direct_script::spellings(tokens[0].command_name()) {
        named[0] = Token::from_raw(spelling);
        if crate::handlers::names_a_command(&named) {
            let line: Vec<&str> = named.iter().map(Token::as_str).collect();
            verdict = verdict.combine(crate::argv_verdict(&line.join(" ")));
            if !verdict.is_allowed() {
                return Verdict::Denied;
            }
        }
    }
    for &arg in &words[1..] {
        if arg.starts_with('-') {
            return Verdict::Denied;
        }
        verdict = verdict.combine(crate::engine::resolve::execute_file_verdict(arg));
        if !verdict.is_allowed() {
            return Verdict::Denied;
        }
    }
    verdict
}

/// Rollup evaluates a plugin value that contains `{`, `=`, or `,` as JavaScript. Those characters
/// are what separate an inline expression from a package name or a file, so the check stays on this
/// role rather than on every executor path (`webpack --entry name=src/index.js` is a file).
pub(crate) fn plugin_verdict(path: &str) -> Verdict {
    if path.contains(['{', '=', ',']) { Verdict::Denied } else { crate::engine::resolve::execute_file_verdict(path) }
}

pub(crate) fn go_ldflags_verdict(value: &str) -> Verdict {
    let hidden = value.contains("__SAFE_CHAINS_") || value.contains(['$', '`']);
    if !hidden && go_flag_list(value).is_some_and(|words| only_inert_linker_words(&words)) {
        Verdict::Allowed(crate::verdict::SafetyLevel::Inert)
    } else {
        Verdict::Denied
    }
}

/// A value may name the packages it applies to first, as `all=-N -l` does.
pub(crate) fn go_compiler_flags_verdict(value: &str) -> Verdict {
    let hidden = value.contains("__SAFE_CHAINS_") || value.contains(['$', '`']);
    let value = value.trim_start_matches(is_go_space);
    let flags = if value.is_empty() || value.starts_with('-') {
        Some(value)
    } else {
        value
            .split_once('=')
            .filter(|(pattern, _)| !pattern.is_empty() && !pattern.starts_with(['\'', '"', '~', '/']))
            .map(|(_, flags)| flags)
    };
    let inert = flags
        .and_then(go_flag_list)
        .is_some_and(|words| words.iter().all(|word| matches!(*word, "-N" | "-l" | "-m" | "-S")));
    if !hidden && inert { Verdict::Allowed(crate::verdict::SafetyLevel::Inert) } else { Verdict::Denied }
}

const fn is_go_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

fn go_flag_list(value: &str) -> Option<Vec<&str>> {
    let mut rest = value.trim_start_matches(is_go_space);
    if !rest.is_empty() && !rest.starts_with('-') {
        return None;
    }
    let mut words = Vec::new();
    while !rest.is_empty() {
        let (word, tail) = match rest.chars().next() {
            Some(quote @ ('\'' | '"')) => rest[1..].split_once(quote)?,
            _ => rest.split_at(rest.find(is_go_space).unwrap_or(rest.len())),
        };
        words.push(word);
        rest = tail.trim_start_matches(is_go_space);
    }
    Some(words)
}

fn only_inert_linker_words(words: &[&str]) -> bool {
    let mut words = words.iter();
    while let Some(&word) = words.next() {
        let inert = match word {
            "-s" | "-w" => true,
            "-X" => words.next().is_some_and(|definition| is_string_definition(definition)),
            _ => false,
        };
        if !inert {
            return false;
        }
    }
    true
}

fn is_string_definition(word: &str) -> bool {
    let Some((symbol, _)) = word.split_once('=') else {
        return false;
    };
    let Some((import_path, name)) = symbol.rsplit_once('.') else {
        return false;
    };
    import_path.starts_with(|c: char| c.is_ascii_alphanumeric())
        && import_path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '~' | '+' | '/'))
        && name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// How many leading positionals are the pattern rather than a path. A search given no path searches
/// the folder it runs in, as `rg pattern` does, so that folder is added as the path it reads.
pub(super) fn skip_first_adding_its_folder(
    spec: &super::RoleSpec,
    role: Role,
    tokens: &[crate::parse::Token],
    positionals: &mut Vec<&str>,
) -> usize {
    let skip = if spec.shape == super::Shape::SkipFirst { crate::handlers::pattern_flags::leading_pattern_words(tokens) } else { 0 };
    if spec.shape == super::Shape::SkipFirst && role == Role::ReadTree && positionals.len() <= skip {
        positionals.resize(skip, crate::engine::resolve::locus::UNKNOWABLE_ITEM);
        positionals.push(".");
    }
    skip
}

/// `--script-shell` names the shell scripts run with. Its value is a program, the same rule as
/// `npm_config_script_shell`, in the separate spelling and the joined one.
pub(super) fn flag_value_denied(pos: crate::engine::resolve::locus::WordPosition<'_>, token: &str, role: Role, value: &str) -> bool {
    if token == "--script-shell" || token.starts_with("--script-shell=") {
        return !crate::envvars::program_with_unknown_args_verdict(value).is_allowed();
    }
    judge_at(pos, role, value) == crate::verdict::Verdict::Denied
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct WhenClause {
    #[serde(default)]
    pub(super) flag: Vec<String>,
    #[serde(default)]
    pub(super) value: Vec<String>,
    #[serde(default)]
    pub(super) positional: Option<Role>,
    #[serde(default)]
    pub(super) flags: std::collections::HashMap<String, Role>,
}

fn is_just_override(word: &str) -> bool {
    let Some((name, _)) = word.split_once('=') else {
        return false;
    };
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
}

fn strip_just_overrides_for_gate(tokens: &[Token]) -> Cow<'_, [Token]> {
    if !tokens[1..].iter().any(|t| is_just_override(t.as_str())) {
        return Cow::Borrowed(tokens);
    }
    let mut out = Vec::with_capacity(tokens.len());
    out.push(tokens[0].clone());
    let mut i = 1;
    let mut after_sep = false;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        if !after_sep && t == "--" {
            after_sep = true;
            out.push(tokens[i].clone());
            i += 1;
            continue;
        }
        if !after_sep
            && t.starts_with('-')
            && matches!(
                crate::registry::policy::flag_next_words("just", t, tokens.get(i + 1)),
                Some(crate::value_rules::NextWords::One)
            )
        {
            out.push(tokens[i].clone());
            if let Some(val) = tokens.get(i + 1) {
                out.push(val.clone());
            }
            i += 2;
            continue;
        }
        if after_sep || !is_just_override(t) {
            out.push(tokens[i].clone());
        }
        i += 1;
    }
    Cow::Owned(out)
}

/// Normalizes command tokens before the central path gate walks them (stripping verified-safe
/// MSBuild property arguments on `dotnet`, and `NAME=value` variable overrides on `just`).
pub(super) fn gate_tokens<'a>(cmd: &str, tokens: &'a [Token]) -> Cow<'a, [Token]> {
    match cmd {
        "dotnet" => crate::handlers::dotnet::strip_safe_msbuild_properties_for_gate(tokens),
        "just" => strip_just_overrides_for_gate(tokens),
        "pytest" => crate::handlers::python::strip_safe_overrides_for_gate(tokens),
        _ => Cow::Borrowed(tokens),
    }
}

/// Exclusive upper bound on token indices eligible to select a sub-scoped gate.
/// When `tokens[1]` already names a subcommand (does not begin with `-` or `+`),
/// scanning past `tokens[1]` would mistake nested subcommands (`dotnet tool list`)
/// or operands (`dotnet new sln`) for a different top-level subcommand.
pub(super) fn sub_scoped_end(tokens: &[Token]) -> usize {
    match tokens.get(1) {
        Some(first) if !first.as_str().starts_with(['-', '+']) => 2,
        _ => tokens.len(),
    }
}
#[cfg(test)]
mod tests {
    use super::Role;
    use proptest::prelude::*;

    const ALL: [(Role, &str); 17] = [
        (Role::Ignore, "ignore"),
        (Role::Read, "read"),
        (Role::ReadTree, "read_tree"),
        (Role::Write, "write"),
        (Role::AppleDevPath, "apple_dev_path"),
        (Role::Exec, "exec"),
        (Role::RemoteShell, "remote_shell"),
        (Role::GoLdflags, "go_ldflags"),
        (Role::Refused, "refused"),
        (Role::Plugin, "plugin"),
        (Role::UvConfigFile, "uv_config_file"),
        (Role::GoCompilerFlags, "go_compiler_flags"),
        (Role::UvPython, "uv_python"),
        (Role::CodeGlob, "code_glob"),
        (Role::ReadList, "read_list"),
        (Role::CommandLine, "command_line"),
        (Role::DotnetLogger, "dotnet_logger"),
    ];

    /// The rung of each entry of `ALL`: the two executor roles share one, and plugin sits above them.
    fn rung(index: usize) -> usize {
        match index {
            8 => 7,
            9 => 6,
            10..=13 | 15 => 5,
            14 => 1,
            16 => 3,
            i => i.min(5),
        }
    }

    proptest! {
        /// Every role parses from the name the TOML uses, and a role later on the ladder ignore,
        /// read, read_tree, write, apple_dev_path, the executor roles, plugin, then refused never
        /// withholds less.
        #[test]
        fn roles_parse_by_name_and_rank_along_the_ladder(a in 0usize..17, b in 0usize..17) {
            let ((role_a, name_a), (role_b, _)) = (ALL[a], ALL[b]);
            #[derive(serde::Deserialize)]
            struct Holder {
                role: Role,
            }
            let parsed: Holder = toml::from_str(&format!("role = \"{name_a}\"")).expect("a role name parses");
            prop_assert_eq!(parsed.role, role_a);
            if rung(a) < rung(b) {
                prop_assert!(role_a.restrictiveness() < role_b.restrictiveness());
            } else if rung(a) == rung(b) {
                prop_assert_eq!(role_a.restrictiveness(), role_b.restrictiveness());
            }
        }
    }
}
