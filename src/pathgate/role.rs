//! The role a path argument plays, out of `pathgate.rs`.

use serde::Deserialize;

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
    /// The `-ldflags` of `go`, where `-extld` names the linker to run and `-extldflags` its flags.
    #[serde(rename = "go_ldflags")]
    GoLdflags,
    /// Any value is refused: the flag runs code and takes nothing that can be judged.
    Refused,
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
            Role::Read => 1,
            Role::ReadTree => 2,
            Role::Write => 3,
            Role::AppleDevPath => 4,
            Role::Exec | Role::RemoteShell | Role::GoLdflags => 5,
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
        Role::GoLdflags => go_ldflags_verdict(path),
        Role::Refused => Verdict::Denied,
    }
}

/// Rollup evaluates a plugin value that contains `{`, `=`, or `,` as JavaScript. Those characters
/// are what separate an inline expression from a package name or a file, so the check stays on this
/// role rather than on every executor path (`webpack --entry name=src/index.js` is a file).
pub(crate) fn plugin_verdict(path: &str) -> Verdict {
    if path.contains(['{', '=', ',']) { Verdict::Denied } else { crate::engine::resolve::execute_file_verdict(path) }
}

pub(crate) fn go_ldflags_verdict(value: &str) -> Verdict {
    if value.contains("-extld") || value.contains("__SAFE_CHAINS_") {
        Verdict::Denied
    } else {
        Verdict::Allowed(crate::verdict::SafetyLevel::Inert)
    }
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

#[cfg(test)]
mod tests {
    use super::Role;
    use proptest::prelude::*;

    const ALL: [(Role, &str); 10] = [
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
    ];

    /// The rung of each entry of `ALL`: the two executor roles share one, and plugin sits above them.
    fn rung(index: usize) -> usize {
        match index {
            8 => 7,
            9 => 6,
            i => i.min(5),
        }
    }

    proptest! {
        /// Every role parses from the name the TOML uses, and a role later on the ladder ignore,
        /// read, read_tree, write, apple_dev_path, the executor roles, plugin, then refused never
        /// withholds less.
        #[test]
        fn roles_parse_by_name_and_rank_along_the_ladder(a in 0usize..10, b in 0usize..10) {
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
