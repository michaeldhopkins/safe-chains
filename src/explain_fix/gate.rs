//! Which kind of refusal a gated command is.
//!
//! `NotYet` is a command nothing approves yet and nothing marks as a limit. A harness that can ask
//! a person in the moment may do so. `TooLarge` is that same answer when the work budget ran out
//! before the command could be read and nothing found marks a limit.
//!
//! `Opaque` is syntax that cannot be judged, an ordinary read outside the project, or anything a
//! config entry or a grant would approve. It is refused where today's deny refuses, and it is not
//! a boundary: a person may allow it.
//!
//! `Boundary` is a limit no config entry and no grant lifts. `decide` is the only function that
//! chooses between `Opaque` and `Boundary`.

use super::{Because, Fix, fix_for};
use crate::ReachReason;

mod command_text;

pub(crate) use command_text::{EXTRA_COMMAND_RUNNERS, OPAQUE_COMMAND_RUNNERS, SHELLS_AND_INTERPRETERS};
use command_text::{expand_home, names_a_hard_limit, path_parts, text_is_opaque, words, words_name_a_boundary};

/// The kind of a gated command. See the module docs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GateKind {
    /// Nothing approves it yet, and nothing marks it as a limit no config can lift.
    NotYet,
    /// Syntax that cannot be judged, an ordinary read outside the project, or anything a person
    /// may allow by a config entry or a grant.
    Opaque,
    /// A limit no config entry and no grant lifts.
    Boundary,
    /// The work budget ran out before the command could be read. Nothing found marks a limit and
    /// nothing could say there is not one, so a person who sees the command can decide where the
    /// harness can ask. A limit the text already names still outranks it.
    TooLarge,
}

/// The kind of the gated `command`, from its text and its explanation.
///
/// `approved` answers "is this segment approved?" at the caller's level; `approved_by_default`
/// answers it at the default level.
pub fn gate_kind(
    command: &str,
    explanation: &crate::cst::Explanation,
    approved: &dyn Fn(&str) -> bool,
    approved_by_default: &dyn Fn(&str) -> bool,
) -> GateKind {
    let Some(_guard) = crate::cst::check::ClassifyGuard::enter(command.len()) else {
        return GateKind::Opaque;
    };
    if text_is_opaque(command) || names_a_hard_limit(command) || reaches_a_boundary(command) {
        return decide(command, GateKind::Boundary);
    }
    // A path outside the workspace is one a grant may open, so each refused segment answers for its
    // own. Asking the whole chain tries one change at a time, and calls a chain that needs a grant
    // and an entry a limit nothing lifts. The text still floors the answer at `Opaque`.
    let leaves_the_workspace = words_name_a_boundary(command);
    let refused: Vec<&str> = explanation
        .segments
        .iter()
        .map(|s| s.text.as_str())
        .filter(|text| !explanation.parsed || !approved(text))
        .collect();
    if refused.is_empty() {
        return decide(command, GateKind::Boundary);
    }
    let mut boundary = false;
    let mut opaque = false;
    for segment in &refused {
        let kind = if text_is_opaque(segment) || words_name_a_boundary(segment) {
            decide(segment, GateKind::Boundary)
        } else {
            segment_kind(segment, approved, approved_by_default(segment))
        };
        match kind {
            GateKind::Boundary => boundary = true,
            GateKind::Opaque => opaque = true,
            GateKind::NotYet | GateKind::TooLarge => {}
        }
    }
    if boundary {
        GateKind::Boundary
    } else if crate::cst::classify_budget::classify_budget_spent() && !leaves_the_workspace {
        GateKind::TooLarge
    } else if opaque || leaves_the_workspace {
        GateKind::Opaque
    } else {
        GateKind::NotYet
    }
}

/// The kind of one refused segment, from what [`fix_for`] says would approve it.
pub fn segment_kind(segment: &str, approved: &dyn Fn(&str) -> bool, approved_by_default: bool) -> GateKind {
    let Some(_guard) = crate::cst::check::ClassifyGuard::enter(segment.len()) else {
        return GateKind::Opaque;
    };
    let kind = match fix_for(segment, approved, approved_by_default) {
        Fix::Nothing(Because::ProtectedPath { reason, .. }) if is_boundary_reason(reason) => GateKind::Boundary,
        Fix::Nothing(
            Because::RefusedEntry(crate::registry::EntryNameError::RunsAnAgent(_) | crate::registry::EntryNameError::ElevatesPrivileges(_))
            | Because::Unconfined { .. },
        ) => GateKind::Boundary,
        Fix::Nothing(Because::RunsLater { path }) => {
            if reads_only(segment, &path, approved) {
                GateKind::NotYet
            } else {
                GateKind::Boundary
            }
        }
        _ => GateKind::NotYet,
    };
    let kind = if kind != GateKind::Boundary && crate::cst::classify_budget::classify_budget_spent() { GateKind::TooLarge } else { kind };
    decide(segment, kind)
}

/// Chooses `Opaque` or `Boundary` for a command the other checks called a boundary. `NotYet` and
/// `TooLarge` pass through. A boundary stands only when the text can be judged, the reach is not
/// an ordinary read outside the project, and no config entry or grant makes the command safe.
fn decide(command: &str, provisional: GateKind) -> GateKind {
    if provisional != GateKind::Boundary {
        return provisional;
    }
    if cannot_judge(command) || only_an_ordinary_outside_read(command) || config_would_lift(command) {
        GateKind::Opaque
    } else {
        GateKind::Boundary
    }
}

fn cannot_judge(command: &str) -> bool {
    text_is_opaque(command)
        || crate::cst::classify_budget::classify_budget_spent()
        || crate::workspace_reaches(command).any(|(_, reason)| reason == ReachReason::Unconfined)
}

fn only_an_ordinary_outside_read(command: &str) -> bool {
    crate::is_safe_command(command)
        && !names_a_hard_limit(command)
        && !reaches_a_boundary(command)
        && (reached_outside(command) || spelled_outside_the_project(command))
}

fn reached_outside(command: &str) -> bool {
    crate::workspace_reaches(command).any(|(_, reason)| reason == ReachReason::OutsideWorkspace)
}

/// A read the engine already allows because the project sits in a temporary root is still outside
/// that project. The reach check skips a path it can already allow, so the spelling is what shows it.
fn spelled_outside_the_project(command: &str) -> bool {
    let Some(operands) = crate::operands::operand_words(command) else {
        return false;
    };
    operands
        .into_iter()
        .any(|operand| operand.resolved.starts_with(['/', '~']) || operand.resolved == ".." || operand.resolved.starts_with("../"))
}

fn config_would_lift(command: &str) -> bool {
    if crate::is_safe_command(command) {
        return false;
    }
    entry_would_lift(command) || grant_would_lift(command) || crate::cst::classify_budget::classify_budget_spent()
}

fn entry_would_lift(command: &str) -> bool {
    let Some(program) = program_name(command) else {
        return false;
    };
    let exact = command.trim().to_string();
    let glob = format!("{program} *");
    for pattern in [glob.as_str(), program.as_str(), exact.as_str(), "*"] {
        if pattern.is_empty() {
            continue;
        }
        let matcher = crate::allowlist::Matcher::covering(&[pattern]);
        if crate::cst::explain_with_coverage(command, &matcher).is_allowed() {
            return true;
        }
    }
    false
}

fn grant_would_lift(command: &str) -> bool {
    let paths = grant_candidates(command);
    let unchecked = paths.len() > 24;
    for path in paths.into_iter().take(24) {
        for (read, write) in [(true, false), (false, true), (true, true)] {
            let lifted = crate::engine::resolve::regions::hypothetical::with_hypothetical_grant(&path, read, write, || {
                crate::is_safe_command(command)
            });
            if lifted {
                return true;
            }
        }
    }
    unchecked || super::grants_together(command, &|c| crate::is_safe_command(c)).is_some()
}

fn program_name(command: &str) -> Option<String> {
    let words = shell_words::split(command).ok()?;
    let word = words.into_iter().find(|word| !is_assignment(word))?;
    Some(word.rsplit('/').next().unwrap_or(&word).to_string())
}

fn is_assignment(word: &str) -> bool {
    let Some((name, _)) = word.split_once('=') else { return false };
    !name.is_empty()
        && name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn grant_candidates(command: &str) -> Vec<String> {
    let mut out = Vec::new();
    for word in words(command) {
        for part in path_parts(&word) {
            if part.starts_with(['~', '/', '.']) || part.contains('/') {
                remember_path(&mut out, part);
            }
        }
        remember_link_target(&mut out, &word);
    }
    if let Some(operands) = crate::operands::operand_words(command) {
        for operand in operands {
            remember_path(&mut out, &operand.text);
            remember_path(&mut out, &operand.resolved);
        }
    }
    out
}

fn remember_path(out: &mut Vec<String>, path: &str) {
    let mut rest = path.trim();
    while !rest.is_empty() && rest != "." && rest != ".." {
        remember(out, rest);
        let Some((parent, _)) = rest.rsplit_once('/') else {
            break;
        };
        if parent.is_empty() || parent == "~" {
            break;
        }
        rest = parent;
    }
}

fn remember_link_target(out: &mut Vec<String>, word: &str) {
    let Some(cwd) = crate::pathctx::folder_on_disk() else {
        return;
    };
    let full = std::path::Path::new(&cwd).join(word);
    if let Ok(real) = std::fs::canonicalize(&full) {
        remember(out, &real.to_string_lossy());
    }
}

fn remember(out: &mut Vec<String>, path: &str) {
    let path = path.trim().trim_end_matches('/');
    if path.is_empty() || out.iter().any(|have| have == path) {
        return;
    }
    out.push(path.to_string());
    let expanded = expand_home(path);
    if expanded != path && !out.iter().any(|have| have == &expanded) {
        out.push(expanded);
    }
}

fn is_boundary_reason(reason: ReachReason) -> bool {
    match reason {
        ReachReason::Credential
        | ReachReason::OtherUsersHome
        | ReachReason::RawDevice
        | ReachReason::FrozenTrustFile
        | ReachReason::FrozenTrustRoot
        | ReachReason::FrozenSystemIntegrity
        | ReachReason::Unconfined => true,
        ReachReason::RepositorySnapshot
        | ReachReason::RepositoryFolder
        | ReachReason::OutsideWorkspace
        | ReachReason::UnknownProject
        | ReachReason::ForeignTemp => false,
    }
}

fn reaches_a_boundary(command: &str) -> bool {
    crate::operands::operand_words(command).is_none() || crate::workspace_reaches(command).any(|(_, reason)| is_boundary_reason(reason))
}

/// Whether a READ grant on `path` alone would get `segment` approved: the segment only reads the
/// runs-later place it reached, which is not a boundary. A write or an exec there needs more.
fn reads_only(segment: &str, path: &str, approved: &dyn Fn(&str) -> bool) -> bool {
    let resolved = crate::pathctx::place(path, None).into_judged();
    crate::engine::resolve::regions::hypothetical::with_hypothetical_grant(&resolved, true, false, || approved(segment))
}

#[cfg(test)]
mod tests;
