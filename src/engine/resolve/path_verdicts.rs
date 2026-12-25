//! The verdicts for one path put to one use (a redirect's read or write, a tree read, a rebind, a
//! list-valued flag), out of `resolve.rs`.

use super::capability::{executes, overwrites, reads_path_at, worst};
use super::frozen_reach;
use super::locus::{self, WordPosition, classify_locus, write_locus_at};
use crate::engine::facet::{ExecutionTrust, Profile, Scale};
use crate::verdict::Verdict;

/// The verdict for READING the content of `path` — used to gate an input-redirect source
/// (`cmd < path`) by its read locus, exactly as an operand read is gated, so `cat < /etc/shadow`
/// denies like `cat /etc/shadow`. `-` / stdin never reaches here (redirects always name a file).
pub(crate) fn read_content_verdict(path: &str) -> crate::verdict::Verdict {
    read_content_verdict_at(WordPosition::Local, path)
}

pub(crate) fn read_content_verdict_at(pos: WordPosition<'_>, path: &str) -> crate::verdict::Verdict {
    let cap = reads_path_at(pos, path, Scale::Single, "reads a redirect source");
    crate::engine::bridge::project(&Profile::of(vec![cap]))
}

/// The verdict for reading everything UNDER `path` — a recursive searcher or an archiver's source
/// tree, where the operand is the root of a sweep and not the file that gets read.
pub(crate) fn read_tree_verdict(path: &str) -> crate::verdict::Verdict {
    read_tree_verdict_at(WordPosition::Local, path)
}

pub(crate) fn read_tree_verdict_at(pos: WordPosition<'_>, path: &str) -> crate::verdict::Verdict {
    let cap = reads_path_at(pos, path, Scale::Unbounded, "reads a tree of files");
    crate::engine::bridge::project(&Profile::of(vec![cap]))
}

/// The verdict for WRITING/overwriting `path` — used to gate a legacy writer command's file
/// operand (`tee`/`shred`/`bzip2`) by its write locus, so `shred /etc/hosts` denies.
pub(crate) fn write_target_verdict(path: &str) -> crate::verdict::Verdict {
    write_target_verdict_at(WordPosition::Local, path)
}

pub(crate) fn write_target_verdict_at(pos: WordPosition<'_>, path: &str) -> crate::verdict::Verdict {
    let cap = overwrites(write_locus_at(pos, path), Scale::Single, false);
    crate::engine::bridge::project(&Profile::of(vec![cap]))
}

/// Whether REBINDING `path` (removing it, or pointing the name elsewhere) is refused where an
/// ordinary write is not. Only the trust-root directories answer true.
///
/// The nudge needs this, because its "does this reach outside" test reads the read and write faces
/// only. A grant on `~/.config` opens both, so `rm -rf ~/.config` looked entirely unremarkable to
/// the nudge while the engine refused it — a denial with no explanation at all, which is the worst
/// of the outcomes available.
pub(crate) fn rebind_is_stricter_than_write(path: &str) -> bool {
    let rebind = overwrites(locus::rebind_locus(path), Scale::Single, false);
    let refused = !crate::engine::bridge::project(&Profile::of(vec![rebind])).is_allowed();
    refused && write_target_verdict(path).is_allowed()
}

/// Judge a path value, taking the WORST element when it is a colon-separated LIST.
///
/// The one place the list rule lives, so the environment gate and the flag gate cannot drift apart.
/// They HAD drifted: the env gate always split on `:` while the flag gate never did, so
/// `BORG_RSH=x:/tmp/evil` denied and `borg --rsh x:/tmp/evil` — the same operation — was approved.
///
/// Splitting is opt-OUT rather than opt-in, because the two mistakes are not symmetric. Treating a
/// real list as one string is a FAIL-OPEN: `PYTHONPATH=/tmp/evil:/ok` read whole matches no locus
/// rule and sails through. Treating a single value as a list is merely stricter. So a value splits
/// unless its entry says it is a single value, and the entries that say so are commands
/// (`BORG_RSH`, `RSYNC_RSH`) rather than search paths.
///
/// A URL is never split: `https://example.com` is not `https` plus `//example.com`, and splitting
/// it denied every `curl` invocation in the suite.
pub(crate) fn worst_path_element(value: &str, judge: fn(&str) -> crate::verdict::Verdict, split_list: bool) -> crate::verdict::Verdict {
    let mut worst = judge(value);
    if split_list && value.contains(':') && !value.contains("://") {
        for element in value.split(':').filter(|s| !s.is_empty()) {
            worst = worst.combine(judge(element));
        }
    }
    worst
}

/// Running code a module directory supplies: `perl -I DIR -MMod` loads `DIR/Mod.pm` and runs it,
/// the same as running a script from DIR, so each directory is gated as that script would be.
pub(super) fn runs_modules_from(dirs: &[String]) -> impl Iterator<Item = super::Capability> + '_ {
    dirs.iter()
        .map(|dir| executes(classify_locus(dir), ExecutionTrust::CallerFile, "loads and runs modules from this directory"))
}

/// The verdict for EXECUTING the code in file `path` — used to gate an interpreter/runner's
/// script operand (`bash x.sh`, `python x.py`, `node x.js`, `go run pkg/`) and `exec`-role path
/// flags by their EXECUTOR locus.
pub(crate) fn execute_file_verdict(path: &str) -> Verdict {
    if path == "-" {
        return crate::engine::bridge::project(&worst("stdin executor — the code that would run is not a workspace file (§6)"));
    }
    let named = match path.split_once('=') {
        Some((name, "")) if !name.contains('/') => return crate::engine::bridge::project(&worst("named entry has no file")),
        Some((name, rhs)) if !name.contains('/') => match execute_file_verdict(rhs) {
            Verdict::Denied => return Verdict::Denied,
            verdict => Some(verdict),
        },
        _ => None,
    };
    if path.contains(['*', '?', '[']) || crate::cst::opaque::glob::is_active_extended_glob(path) {
        return crate::engine::bridge::project(&worst("glob executor — the code that would run is unknown (§6)"));
    }
    if path.contains(crate::cst::eval::PROCSUB_SENTINEL) {
        return crate::engine::bridge::project(&worst(
            "process-substitution executor — the code that would run is a command's output (§6)",
        ));
    }
    if path.contains("://") || locus::url::file_url_local(path).is_some() || frozen_reach::not_the_projects_own_code(path) {
        return crate::engine::bridge::project(&worst("URL, package, frozen or sibling executor — the code is not the project's own (§6)"));
    }
    if path.split_whitespace().count() > 1 {
        let mut worst_seen = None;
        for token in path.split_whitespace() {
            if token.starts_with('-') {
                return crate::engine::bridge::project(&worst(
                    "executor value is a command line, not a path — a non-path token means the \
                     code that would run is unknown",
                ));
            }
            let v = execute_file_verdict(token);
            worst_seen = Some(match worst_seen {
                None => v,
                Some(prev) => Verdict::combine(prev, v),
            });
        }
        let multi = worst_seen.unwrap_or_else(|| crate::engine::bridge::project(&worst("empty executor value")));
        return named.map_or(multi, |v| v.combine(multi));
    }
    let cap = executes(classify_locus(path), ExecutionTrust::CallerFile, "runs code from a named file");
    let whole = crate::engine::bridge::project(&Profile::of(vec![cap]));
    named.map_or(whole, |v| v.combine(whole))
}

/// Whether `path` names code of the project's own, whatever level the line is read at: the level
/// decides what the command may do, and this only where its source may come from.
pub(super) fn is_the_projects_own_code(path: &str) -> bool {
    let developer = crate::engine::authoring::default_levels().iter().find(|level| level.name == "developer");
    let _level = developer.map(crate::engine::bridge::enter_eval_level);
    execute_file_verdict(path) != Verdict::Denied
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::execute_file_verdict;
    use crate::verdict::Verdict;

    proptest! {
        #[test]
        fn named_entry_pointing_to_stdin_or_foreign_path_is_denied(
            prefix in "[a-zA-Z0-9_.-]{0,8}",
            target in prop::sample::select(vec!["-", "/tmp/evil.mk", "~/evil.mk", "../evil.mk"]),
        ) {
            let value = format!("{prefix}={target}");
            prop_assert_eq!(execute_file_verdict(&value), Verdict::Denied, "{}", value);
        }
    }
}

#[cfg(test)]
mod list_properties {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// A search path is as dangerous as its worst entry, wherever that entry sits in it.
        #[test]
        fn a_list_holding_a_refused_entry_is_refused(
            before in proptest::collection::vec("\\./[a-z]{1,6}", 0..3),
            after in proptest::collection::vec("\\./[a-z]{1,6}", 0..3),
        ) {
            let list = |entry: &str| [before.clone(), vec![entry.to_string()], after.clone()].concat().join(":");
            prop_assert!(!worst_path_element(&list("/etc/hosts"), write_target_verdict, true).is_allowed());
            prop_assert!(!worst_path_element(&list("~/.ssh/id_rsa"), read_content_verdict, true).is_allowed());
        }
    }
}
