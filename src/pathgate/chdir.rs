//! A global flag that moves the command into another directory before it reads anything
//! (`git -C DIR`). Every relative operand the command then names is relative to DIR, not to the
//! caller's cwd, so `git -C /etc diff shadow` reads `/etc/shadow` while its operand spells a
//! worktree file. Declared per command in `pathgates.toml`'s `[chdir]` table.
//!
//! The gate runs the command's ordinary path gates with the ambient cwd moved to DIR, the way
//! intra-line `cd` tracking does (`pathctx::enter_cwd`), so every role — flag values, positionals,
//! sub-scoped gates and handlers — resolves against the directory the tool will really be in. DIR
//! itself is gated as a READ first: git renders the content of the repository it is pointed at
//! (`git -C ~/.ssh log -p`), whatever the operands say. A read, not a tree: `git -C /other/repo
//! status` is judged as `cd /other/repo && git status` is, and git's handler refuses both, since
//! the repository there carries configuration that names programs git runs.

use std::collections::HashSet;

use serde::Deserialize;

use super::{Role, gate};
use crate::parse::Token;

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct Chdir {
    /// The directory-changing global flag.
    flag: String,
    /// The command's OTHER global flags that take a value, so the scan steps over their values
    /// instead of mistaking one for the subcommand and stopping early.
    #[serde(default)]
    valued: HashSet<String>,
    #[serde(default)]
    anywhere: bool,
    #[serde(default = "default_true")]
    stacks: bool,
    #[serde(default = "default_read")]
    role: Role,
}

fn default_true() -> bool {
    true
}

fn default_read() -> Role {
    Role::Read
}

/// Every directory the global options name, in order. Stops at the first bare token unless
/// `anywhere` is set, and always stops at `--`.
fn dirs<'a>(spec: &Chdir, tokens: &'a [Token]) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut i = 1;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        if t == "--" {
            break;
        }
        if t == spec.flag {
            if !spec.anywhere || crate::policy::consumes_next_value(tokens.get(i + 1)) {
                out.extend(tokens.get(i + 1).map(Token::as_str));
                i += 2;
            } else {
                i += 1;
            }
        } else if let Some(v) = t.strip_prefix(spec.flag.as_str()).and_then(|r| r.strip_prefix('=')) {
            out.push(v);
            i += 1;
        } else if !spec.anywhere && spec.valued.contains(t) {
            i += 2;
        } else if spec.anywhere || t.starts_with('-') {
            i += 1;
        } else {
            break;
        }
    }
    out
}

/// The cwd after moving into `dir` from `cur`. A relative move from an unknown cwd stays unknown
/// (relative paths keep their worktree reading, as after a relative `cd`), except one that climbs:
/// nothing can say where `..` lands from nowhere, so it leaves the cwd unresolved.
fn moved(cur: Option<String>, dir: &str) -> Option<String> {
    crate::pathctx::join_cwd_chdir(cur.as_deref(), dir)
        .or_else(|| if dir.split('/').any(|seg| seg == "..") { Some(crate::pathctx::UNRESOLVED_CWD.to_string()) } else { cur })
}

/// Whether the command must be refused: a named directory is a sensitive tree, or `rest` (the
/// command's own gates) denies once judged from the directory the command will really run in.
pub(super) fn should_deny(spec: Option<&Chdir>, tokens: &[Token], rest: impl Fn() -> bool) -> bool {
    let Some(spec) = spec else { return rest() };
    let named: Vec<String> = dirs(spec, tokens).into_iter().filter(|d| !d.is_empty()).map(spelled).collect();
    if named.is_empty() {
        return rest();
    }
    let base = crate::pathctx::cwd();
    if !spec.stacks {
        for dir in &named {
            let _here = crate::pathctx::enter_cwd(base.clone());
            if gate(spec.role, dir) {
                return true;
            }
        }
        return named.iter().any(|dir| {
            let _there = crate::pathctx::enter_cwd(moved(base.clone(), dir));
            rest()
        });
    }
    let mut cwd = base;
    for dir in named {
        let _here = crate::pathctx::enter_cwd(cwd.clone());
        if gate(spec.role, &dir) {
            return true;
        }
        cwd = moved(cwd.clone(), &dir);
    }
    let _there = crate::pathctx::enter_cwd(cwd);
    rest()
}

/// The folder `cmd` runs in once its directory-changing global options (`git -C`) have moved it, or
/// the ambient one when none did.
pub(crate) fn landing(cmd: &str, tokens: &[Token]) -> Option<String> {
    let base = crate::pathctx::cwd();
    let Some(spec) = super::GATES.chdir.get(cmd) else {
        return base;
    };
    let mut named = dirs(spec, tokens).into_iter().filter(|d| !d.is_empty()).map(spelled);
    if !spec.stacks {
        return named.next_back().map_or(base.clone(), |dir| moved(base, &dir));
    }
    let mut cwd = base;
    for dir in named {
        cwd = moved(cwd, &dir);
    }
    cwd
}

/// The folder a command lands in from `cur` once it moves into `dir`, as a `-C` flag moves git.
pub(crate) fn moved_into(cur: Option<String>, dir: &str) -> Option<String> {
    moved(cur, &spelled(dir))
}

/// The two variables a shell always sets to a directory, spelled the way the gate already reads:
/// `git -C "$PWD"` stays where it is and `git -C "$HOME/x"` is `~/x`. Any other variable stays
/// unresolved, and the read gate refuses it.
fn spelled(dir: &str) -> String {
    for (var, as_path) in [("$PWD", "."), ("${PWD}", "."), ("$HOME", "~"), ("${HOME}", "~")] {
        if let Some(rest) = dir.strip_prefix(var)
            && (rest.is_empty() || rest.starts_with('/'))
        {
            return format!("{as_path}{rest}");
        }
    }
    dir.to_string()
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{Chdir, dirs};
    use crate::parse::Token;
    use crate::pathctx::PathCtx;

    const ROOT: &str = "/work/projects/app";

    fn toks(words: &[&str]) -> Vec<Token> {
        words.iter().map(|w| Token::from_raw((*w).to_string())).collect()
    }

    fn git() -> Chdir {
        Chdir { flag: "-C".into(), valued: ["-c".to_string()].into(), anywhere: false, stacks: true, role: super::Role::Read }
    }

    fn denied(cmd: &str) -> bool {
        let ctx = PathCtx::new(Some(ROOT.into()), crate::pathctx::Root::Known(ROOT.into()), None);
        !crate::command_verdict_in(cmd, ctx).is_allowed()
    }

    #[test]
    fn the_scan_collects_every_global_directory_and_stops_at_the_subcommand() {
        let t = toks(&["git", "-c", "-C", "-C", "a", "-C=b", "grep", "-C", "3", "x"]);
        assert_eq!(dirs(&git(), &t), vec!["a", "b"]);
        assert!(dirs(&git(), &toks(&["git", "grep", "-C", "/etc", "x"])).is_empty());
    }

    #[test]
    fn a_relative_operand_is_judged_where_the_command_moved_to() {
        for cmd in [
            "git -C /etc diff shadow", "git -C /etc diff --no-index shadow /dev/null", "git -C / diff etc/shadow",
            "git -C /etc -C . diff shadow", "git -C / -C etc diff shadow", "git -C ~ diff --no-index .ssh/id_rsa /dev/null",
            "git -C /etc diff -O shadow", "git -C /etc grep -f shadow x", "git -C sub diff ../../../../etc/shadow",
        ] {
            assert!(denied(cmd), "{cmd}");
        }
    }

    #[test]
    fn the_directory_itself_is_gated_as_a_read() {
        for cmd in ["git -C ~/.ssh log", "git -C ~/.aws status", "git -C $DIR log -p", "git -C ~/.gnupg log -p"] {
            assert!(denied(cmd), "{cmd}");
        }
        for cmd in ["git -C $HOME/.ssh log -p", "git -C ${HOME}/.aws status", "git -C $PWD/../../../etc diff shadow"] {
            assert!(denied(cmd), "{cmd}");
        }
        for cmd in ["git -C /some/repo status", "git -C ~/projects/other log -p", "git -C $HOME status"] {
            assert!(denied(cmd), "{cmd}: a repository outside the project carries its own configuration");
        }
        assert!(!denied("git -C \"$PWD\" log --oneline"));
    }

    #[test]
    fn ordinary_moves_inside_the_workspace_still_approve() {
        for cmd in ["git -C sub diff src/x.rs", "git -C . log --oneline", "git -C sub/dir status", "git -C sub grep -n pat"] {
            assert!(!denied(cmd), "{cmd}");
        }
    }

    #[test]
    fn a_climb_from_an_unknown_cwd_is_left_unresolved() {
        assert_eq!(super::moved(None, "sub"), None);
        assert_eq!(super::moved(None, "../x").as_deref(), Some(crate::pathctx::UNRESOLVED_CWD));
        assert_eq!(super::moved(None, "/etc").as_deref(), Some("/etc"));
        assert_eq!(super::moved(Some(ROOT.into()), "sub").as_deref(), Some("/work/projects/app/sub"));
    }

    #[test]
    fn uv_options_gate_foreign_code_under_a_looser_user_rule() {
        let looser_toml = r#"
[[command]]
name = "uv"
[command.wrapper]
valued = ["--directory", "--project", "--config-file"]
[[command.sub]]
name = "run"
level = "SafeRead"
tolerate_unknown_long = true
"#;
        let allow_all_toml = r#"
[[command]]
name = "uv"
[command.wrapper]
valued = ["--directory", "--project", "--config-file"]
[[command.sub]]
name = "run"
level = "SafeRead"
allow_all = true
"#;
        let foreign = [
            "uv run --directory /tmp/y pytest",
            "uv run --directory=/tmp/y pytest",
            "uv --directory /tmp/y run pytest",
            "uv --directory=/tmp/y run pytest",
            "uv run --directory . --directory /tmp/y pytest",
            "uv run --directory /tmp/y --directory . pytest",
            "uv --directory . run --directory /tmp/y pytest",
            "uv --directory /tmp/y run --directory . pytest",
            "uv run --project /tmp/y pytest",
            "uv run --project=/tmp/y pytest",
            "uv --project /tmp/y run pytest",
            "uv run --project . --project /tmp/y pytest",
            "uv run --project /tmp/y --project . pytest",
            "uv run --config-file /tmp/y/uv.toml pytest",
            "uv run --config-file=/tmp/y/uv.toml pytest",
            "uv --config-file /tmp/y/uv.toml run pytest",
            "uv run --config-file ./uv.toml --config-file /tmp/y/uv.toml pytest",
            "uv run --config-file /tmp/y/uv.toml --config-file ./uv.toml pytest",
            "uv run --unknown-flag --directory /tmp/y pytest",
            "uv run --directory --directory /tmp/y pytest",
            "uv run --directory --project /tmp/y pytest",
            "UV_WORKING_DIR=/tmp/y uv run pytest",
            "UV_WORKING_DIRECTORY=/tmp/y uv run pytest",
            "UV_PROJECT=/tmp/y uv run pytest",
            "UV_CONFIG_FILE=/tmp/y/uv.toml uv run pytest",
            "cd sub && uv run --directory .. --config-file ../uv.toml pytest",
            "cd sub && uv run --directory .. --project .. pytest",
        ];
        let local = [
            "uv run pytest", "uv run --directory . pytest", "uv run --directory=./sub pytest", "uv --directory ./sub run pytest",
            "uv run --project ./sub pytest", "uv run --config-file ./uv.toml pytest", "uv run -- pytest --directory /tmp/y",
        ];
        let flat_tolerant_toml = r#"
[[command]]
name = "uv"
level = "SafeRead"
tolerate_unknown_long = true
"#;
        for rules in [looser_toml, allow_all_toml, flat_tolerant_toml] {
            crate::registry::with_test_commands(rules, || {
                for cmd in &foreign {
                    assert!(denied(cmd), "custom TOML approved {cmd}");
                }
                for cmd in &local {
                    assert!(!denied(cmd), "custom TOML denied {cmd}");
                }
            });
        }
        let matcher = crate::allowlist::Matcher::from_allow_patterns(&["uv run:*", "uv:*"]);
        let _ctx = crate::pathctx::enter(PathCtx::new(Some(ROOT.into()), crate::pathctx::Root::Known(ROOT.into()), None));
        for cmd in &foreign {
            assert!(!crate::cst::explain_with_coverage(cmd, &matcher).is_allowed(), "allowlist approved {cmd}");
        }
        for cmd in &local {
            assert!(crate::cst::explain_with_coverage(cmd, &matcher).is_allowed(), "allowlist denied {cmd}");
        }
    }

    proptest! {
        /// Moving into a directory and naming a file there is the same read as naming the joined
        /// path from where we started: a `-C` can never launder an operand into the worktree.
        #[test]
        fn a_move_and_an_operand_judge_as_their_join(
            dir in prop::sample::select(vec!["/etc", "/", "~", "~/.ssh", "sub", "..", "../..", "/tmp", "/work/projects"]),
            file in prop::sample::select(vec!["shadow", "etc/shadow", ".ssh/id_rsa", "id_rsa", "x.rs", "../etc/passwd", "hosts"]),
        ) {
            let moved = format!("git -C {dir} diff --no-index {file} /dev/null");
            let joined = format!("git diff --no-index {dir}/{file} /dev/null");
            prop_assert!(denied(&moved) || !denied(&joined), "{moved} approved while {joined} denies");
        }

        #[test]
        fn uv_directory_project_and_config_options_gate_in_every_position_and_spelling(
            flag in prop::sample::select(vec!["--directory", "--project", "--config-file"]),
            joined in proptest::bool::ANY,
            position in 0usize..3,
            target in prop::sample::select(vec!["/tmp/y", "/private/tmp/y", "~/other", "../outside", "./sub", "sub"]),
        ) {
            let opt = if joined { format!("{flag}={target}") } else { format!("{flag} {target}") };
            let cmd = match position {
                0 => format!("uv {opt} pip list"),
                1 => format!("uv pip {opt} list"),
                _ => format!("uv pip list {opt}"),
            };
            let foreign = flag == "--config-file" || (!target.starts_with("./") && target != "sub");
            prop_assert_eq!(denied(&cmd), foreign, "{}", cmd);
        }
    }
}
