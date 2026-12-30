//! The last thing `--explain` says about a refused command: what would change the answer.
//!
//! There are three answers, and saying which one applies is the point. An agent told only "no
//! opinion" read safe-chains' source code for most of an hour to find out what it needed.
//!
//! - **Add an entry**: safe-chains has no entry for the command. `safe-chains config add` writes one.
//! - **Grant a path**: a known command reached a path outside the places approved by default, and a
//!   grant would change that. It is offered only after asking the classifier with the grant in place,
//!   so it is never advice that changes nothing.
//! - **Nothing in the config**: a built-in rule refused an option, a subcommand or a protected path.
//!   No entry or grant changes it, and a person has to approve the command when it runs.
//!
//! One more case is not a rule at all: the level in force is stricter than the default, and the
//! default approves the command. Saying "a built-in rule refused it" there would be false.

use std::path::{Path, PathBuf};

use crate::registry::{EntryName, EntryNameError, ProjectScope};
use crate::userconfig::{Access, Step, step};
use crate::{ReachReason, sanitize_display, suggest};

pub mod gate;

/// What would change the verdict on one refused command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fix {
    AddEntry {
        names: Vec<EntryName>,
        command: String,
    },
    Grant {
        path: String,
        access: Access,
    },
    /// Several places that each need their own grant: no one grant approves the command.
    Grants(Vec<(String, Access)>),
    RaiseLevel,
    Nothing(Because),
}

/// Why nothing in the config can change the verdict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Because {
    /// A known command, refused for an option, a subcommand or the way it is used.
    BuiltInRule {
        names: Vec<String>,
    },
    /// A path a built-in rule protects, with the reason `ReachReason` gives.
    ProtectedPath {
        path: String,
        reason: ReachReason,
    },
    /// A path built by an interpolation, which names nowhere in particular.
    Unconfined {
        path: String,
    },
    /// A path too wide to grant in one rule (`/`, the home folder), or one with a wildcard.
    TooWide {
        path: String,
    },
    /// A path that holds settings or programs that run later (agents' settings, startup files, PATH).
    RunsLater {
        path: String,
    },
    /// An entry name or shape that `EntryName` refuses.
    RefusedEntry(EntryNameError),
    Unparseable,
}

/// Runs `per_segment` on each segment of `command` (its index and text) with the scope the segments
/// before it leave in force: their `cd`, their `VAR=` bindings and their function definitions.
///
/// A segment's fix has to be worked out there. Alone, `git -C $M status` names no place, and every
/// grant asked about it fails, so `M=/elsewhere; git -C $M status` was told nothing in safe-chains'
/// config would help, though a grant on `/elsewhere` approves it. `None` when `command` does not
/// parse.
pub fn in_segment_scope<T>(command: &str, mut per_segment: impl FnMut(usize, &str) -> T) -> Option<Vec<T>> {
    let _guard = crate::cst::check::ClassifyGuard::enter(command.len())?;
    let script = crate::cst::parse(command)?;
    let mut seen = vec![false; script.0.len()];
    Some(
        crate::cst::check::walk_with_scope(
            &script,
            |stmt| {
                let index = script.0.iter().position(|s| std::ptr::eq(s, stmt)).unwrap_or_default();
                (!std::mem::replace(&mut seen[index], true)).then(|| per_segment(index, &stmt.pipeline.to_string()))
            },
            Option::or,
        )
        .into_iter()
        .flatten()
        .collect(),
    )
}

pub fn fix_for(command: &str, approved: &dyn Fn(&str) -> bool, approved_by_default: bool) -> Fix {
    let Some(_guard) = crate::cst::check::ClassifyGuard::enter(command.len()) else {
        return Fix::Nothing(Because::BuiltInRule { names: Vec::new() });
    };
    let Some(script) = crate::cst::parse(command) else {
        return Fix::Nothing(Because::Unparseable);
    };
    if approved_by_default || crate::engine::bridge::selected_level_refuses_what_the_default_allows(command) {
        return Fix::RaiseLevel;
    }
    let stage = first_refused_stage(&script, approved);
    let subject = stage.as_deref().unwrap_or(command);
    let scope_dirs = current_project_dirs();
    let scope = scope_dirs.as_ref().map(|(root, cwd)| ProjectScope::in_dir(root, cwd));
    match suggest::analyze_in(subject, scope) {
        suggest::Outcome::Unparseable => return Fix::Nothing(Because::Unparseable),
        suggest::Outcome::Refused(err) => return Fix::Nothing(Because::RefusedEntry(err)),
        suggest::Outcome::Generated { entries, .. } => {
            let names: Vec<EntryName> = entries.into_iter().map(|e| e.name).collect();
            return Fix::AddEntry { names, command: subject.trim().to_string() };
        }
        suggest::Outcome::AlreadyAllowed | suggest::Outcome::RecognizedButDenied { .. } => {}
    }
    let names = command_names(subject);
    let Some((path, reason)) = crate::workspace_overreach(subject) else {
        return Fix::Nothing(Because::BuiltInRule { names });
    };
    let reason = reason.settled(command, approved);
    match reason {
        ReachReason::OutsideWorkspace | ReachReason::UnknownProject | ReachReason::ForeignTemp => {
            let resolved = crate::pathctx::place(&path, None).into_judged();
            let candidates = [folder_of(&resolved), Some(resolved.clone())];
            let grantable: Vec<String> = candidates
                .into_iter()
                .flatten()
                .filter_map(|p| crate::userconfig::grantable_path(&p).ok())
                .collect();
            if grantable.is_empty() {
                return match crate::userconfig::grantable_path(&resolved) {
                    Err(crate::userconfig::EditError::TooBroad(_) | crate::userconfig::EditError::Glob(_)) => {
                        Fix::Nothing(Because::TooWide { path })
                    }
                    Err(crate::userconfig::EditError::Protected(_, _)) => Fix::Nothing(Because::RunsLater { path }),
                    _ => Fix::Nothing(Because::BuiltInRule { names }),
                };
            }
            grantable
                .into_iter()
                .find_map(|p| grant_that_works(command, &p, approved).map(|access| Fix::Grant { path: p, access }))
                .or_else(|| grants_together(command, approved).map(Fix::Grants))
                .unwrap_or(Fix::Nothing(Because::BuiltInRule { names }))
        }
        ReachReason::Unconfined => Fix::Nothing(Because::Unconfined { path }),
        reason => Fix::Nothing(Because::ProtectedPath { path, reason }),
    }
}

const MOST_GRANTS_TOGETHER: usize = 24;

/// The grants on the places outside the project that get `command` approved when taken together,
/// without the ones it does not need and each as narrow as still approves it.
pub(crate) fn grants_together(command: &str, approved: &dyn Fn(&str) -> bool) -> Option<Vec<(String, Access)>> {
    let before = crate::pathctx::line_links::snapshot();
    let found = grants_on_a_clean_line(command, approved);
    crate::pathctx::line_links::restore(before);
    found
}

fn grants_on_a_clean_line(command: &str, approved: &dyn Fn(&str) -> bool) -> Option<Vec<(String, Access)>> {
    let mut grants: Vec<(String, Access)> = Vec::new();
    for (path, reason) in crate::workspace_reaches(command) {
        if !matches!(reason, ReachReason::OutsideWorkspace | ReachReason::UnknownProject | ReachReason::ForeignTemp) {
            continue;
        }
        crate::pathctx::line_links::clear();
        let resolved = crate::pathctx::place(&path, None).into_judged();
        let place = [folder_of(&resolved), Some(resolved)]
            .into_iter()
            .flatten()
            .find_map(|p| crate::userconfig::grantable_path(&p).ok())?;
        if !grants.iter().any(|(have, _)| *have == place) {
            grants.push((place, Access::ReadWrite));
        }
    }
    if !(2..=MOST_GRANTS_TOGETHER).contains(&grants.len()) || !approves_with(command, &grants, approved) {
        return None;
    }
    for index in (0..grants.len()).rev() {
        let mut without = grants.clone();
        without.remove(index);
        if approves_with(command, &without, approved) {
            grants = without;
        }
    }
    for index in 0..grants.len() {
        for narrower in [Access::Read, Access::Write] {
            let mut tried = grants.clone();
            if let Some(entry) = tried.get_mut(index) {
                entry.1 = narrower;
            }
            if approves_with(command, &tried, approved) {
                grants = tried;
                break;
            }
        }
    }
    Some(grants)
}

fn approves_with(command: &str, grants: &[(String, Access)], approved: &dyn Fn(&str) -> bool) -> bool {
    let entries: Vec<(&str, bool, bool)> = grants
        .iter()
        .map(|(path, access)| {
            let read = matches!(access, Access::Read | Access::ReadWrite);
            let write = matches!(access, Access::Write | Access::ReadWrite);
            (path.as_str(), read, write)
        })
        .collect();
    crate::pathctx::line_links::clear();
    crate::engine::resolve::regions::hypothetical::with_hypothetical_grants(&entries, || approved(command))
}

/// The folder holding `path`, when `path` looks like a file (its last part has an extension). A
/// grant is offered on the folder first, so writing a second file there needs no second grant.
fn folder_of(path: &str) -> Option<String> {
    let (folder, last) = path.trim_end_matches('/').rsplit_once('/')?;
    let looks_like_a_file = last.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && !ext.is_empty());
    (looks_like_a_file && !folder.is_empty()).then(|| folder.to_string())
}

/// The narrowest grant on `path` that would get `command` approved, if any would.
fn grant_that_works(command: &str, path: &str, approved: &dyn Fn(&str) -> bool) -> Option<Access> {
    [Access::Read, Access::Write, Access::ReadWrite].into_iter().find(|access| {
        let (read, write) = (matches!(access, Access::Read | Access::ReadWrite), matches!(access, Access::Write | Access::ReadWrite));
        crate::engine::resolve::regions::hypothetical::with_hypothetical_grant(path, read, write, || approved(command))
    })
}

fn first_refused_stage(script: &crate::cst::Script, approved: &dyn Fn(&str) -> bool) -> Option<String> {
    if script.0.len() == 1 && script.0[0].pipeline.commands.len() == 1 {
        return None;
    }
    crate::cst::check::walk_with_scope(
        script,
        |stmt| {
            stmt.pipeline
                .commands
                .iter()
                .find_map(|cmd| {
                    let text = cmd.to_string();
                    (!approved(&text)).then_some(text)
                })
                .or_else(|| crate::cst::first_denied_stage(&stmt.pipeline).map(ToString::to_string))
        },
        Option::or,
    )
    .into_iter()
    .flatten()
    .next()
}

fn current_project_dirs() -> Option<(PathBuf, PathBuf)> {
    let cwd = crate::pathctx::folder_on_disk().map(PathBuf::from).or_else(|| std::env::current_dir().ok())?;
    let root = match crate::pathctx::root() {
        crate::pathctx::Root::Known(r) if r != crate::pathctx::UNRESOLVED_CWD && Path::new(&r).is_dir() => PathBuf::from(r),
        _ => crate::userconfig::project_root_from(&cwd)?,
    };
    Some((root, cwd))
}

fn command_names(command: &str) -> Vec<String> {
    let mut names: Vec<String> = crate::cst::explain(command).segments.iter().filter_map(|s| s.culprit.clone()).collect();
    if names.is_empty()
        && let suggest::Outcome::RecognizedButDenied { names: known } = suggest::analyze(command)
    {
        names = known;
    }
    names
}

const PERSON_APPROVES: &str = "safe-chains never approves a change to its own config, so a person approves that step.";

impl Fix {
    /// The fix as `--explain` prints it. Command-derived text is neutralized, since this is read by
    /// the agent that wrote the command.
    pub fn render(&self) -> String {
        match self {
            Fix::AddEntry { names, command } => format!(
                "Fix: add an entry for {}:\n  {}\nThe entry approves the command used the way it is \
                 here, with the same subcommand and flags. {PERSON_APPROVES}\n",
                code_list(names.iter().map(EntryName::as_str)),
                step(Step::Add(command))
            ),
            Fix::Grant { path, access } => format!(
                "Fix: grant {} access to `{}`:\n  {}\n{PERSON_APPROVES}\n",
                access.faces(),
                sanitize_display(path),
                step(Step::Grant(path, *access))
            ),
            Fix::Grants(grants) => grants
                .iter()
                .map(|(path, access)| Fix::Grant { path: path.clone(), access: *access }.render())
                .collect(),
            Fix::RaiseLevel => "Fix: none in the rules. safe-chains approves this at its default level, and the \
                                level in force is stricter. The `level` setting in ~/.config/safe-chains.toml, or \
                                the --level you passed, decides that.\n"
                .to_string(),
            Fix::Nothing(because @ Because::BuiltInRule { .. }) => {
                format!("Fix: none from safe-chains config. {}\n", because.render())
            }
            Fix::Nothing(because) => {
                let by_hand = matches!(
                    because,
                    Because::ProtectedPath { reason: ReachReason::Credential | ReachReason::OtherUsersHome | ReachReason::RawDevice, .. }
                        | Because::RunsLater { .. }
                );
                let rewrite = matches!(because, Because::ProtectedPath { reason: ReachReason::RepositorySnapshot, .. });
                let (lead, close) = if rewrite {
                    ("Fix:", "Otherwise a person approves the command each time it runs.")
                } else if by_hand {
                    ("Fix: none that safe-chains will make.", "Otherwise a person approves the command each time it runs.")
                } else {
                    ("Fix: none in safe-chains' config.", "A person approves the command each time it runs.")
                };
                format!("{lead} {} {close}\n", because.render())
            }
        }
    }
}

impl Because {
    fn render(&self) -> String {
        match self {
            Because::BuiltInRule { names } if names.is_empty() => {
                "Built-in rules didn't approve all of the commands or subcommands used here.".to_string()
            }
            Because::BuiltInRule { names } => {
                let (verb, rules) = if names.len() == 1 { ("is", "its") } else { ("are", "their") };
                format!(
                    "{} {verb} built in, and {rules} rules don't approve this option or subcommand so it goes to the user \
                     for approval.",
                    code_list(names.iter().map(String::as_str))
                )
            }
            Because::ProtectedPath { path, reason } => {
                let shown = sanitize_display(path);
                match reason {
                    ReachReason::Credential => format!(
                        "`{shown}` holds credentials, so neither `safe-chains config` nor its MCP tools will grant it. \
                         A grant you write into ~/.config/safe-chains.toml by hand would. That is the user's decision, not an agent's."
                    ),
                    ReachReason::OtherUsersHome => format!(
                        "`{shown}` is in another user's home folder, so neither `safe-chains config` nor its MCP tools will grant it. \
                         A grant you write into ~/.config/safe-chains.toml by hand would. That is the user's decision, not an agent's."
                    ),
                    ReachReason::RawDevice => format!(
                        "`{shown}` is a raw device, so neither `safe-chains config` nor its MCP tools will grant it. \
                         A read grant you write into ~/.config/safe-chains.toml by hand would allow reading it. That is the user's decision, not an agent's."
                    ),
                    ReachReason::RepositorySnapshot => format!("add --ignore-working-copy after `jj`. No grant covers `{shown}`."),
                    _ => format!("A built-in rule protects `{shown}`, and no grant can cover it."),
                }
            }
            Because::Unconfined { path } => format!(
                "The path `{}` is built by an interpolation, so it could name anywhere, and a grant cannot cover anywhere.",
                sanitize_display(path)
            ),
            Because::RunsLater { path } => format!(
                "`{}` holds settings or programs that run later without anyone asking, so neither `safe-chains \
                 config` nor its MCP tools will grant it. A grant you write into ~/.config/safe-chains.toml by hand \
                 would. That is the user's decision, not an agent's.",
                sanitize_display(path)
            ),
            Because::TooWide { path } => format!(
                "The command reaches `{}`, which is too wide to grant in one rule, and a narrower grant would not \
                 cover it.",
                sanitize_display(path)
            ),
            Because::RefusedEntry(err) => err.sentence(),
            Because::Unparseable => "safe-chains could not parse the command, so no entry or grant applies. Check its quoting.".to_string(),
        }
    }
}

/// The fix lines for the refused segments of `command`, in chain order.
///
/// One refused segment is the fix alone, so `--explain` does not head it. Several are each headed
/// `For \`segment\`:`, and a repeated segment is listed again: a later copy can see shell state the
/// earlier one set.
pub fn fixes_for(
    command: &str,
    explanation: &crate::cst::Explanation,
    engine_level: Option<&'static crate::engine::level::Level>,
) -> String {
    let approved = |segment: &str| crate::explain_with_coverage_at_level(segment, engine_level).is_allowed();
    let fix = |segment: &str| {
        let by_default = engine_level.is_some() && crate::explain_with_coverage_at_level(segment, None).is_allowed();
        fix_for(segment, &approved, by_default).render()
    };
    let refused = |index: usize| explanation.segments.get(index).is_some_and(|segment| !segment.verdict.is_allowed());
    let in_scope = explanation
        .parsed
        .then(|| in_segment_scope(command, |index, text| refused(index).then(|| (text.to_string(), fix(text)))))
        .flatten()
        .filter(|found| found.len() == explanation.segments.len());
    let fixes: Vec<(String, String)> = match in_scope {
        Some(found) => found.into_iter().flatten().collect(),
        None => explanation
            .segments
            .iter()
            .filter(|segment| !segment.verdict.is_allowed())
            .map(|segment| (segment.text.clone(), fix(&segment.text)))
            .collect(),
    };
    let many = fixes.len() > 1;
    let mut out = String::new();
    for (segment, fix) in fixes {
        if many {
            out.push_str(&format!("For `{}`:\n", crate::sanitize_display(&segment)));
        }
        out.push_str(&fix);
    }
    out
}

fn code_list<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    let shown: Vec<String> = names.into_iter().map(|n| format!("`{}`", sanitize_display(n))).collect();
    match shown.as_slice() {
        [] => "the command".to_string(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests;
