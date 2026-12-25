//! The unknown-folder mode of one evaluation: which folder level is in force, where each relative
//! path is placed, and which command leaves wrote without naming a path
//! (docs/design/unknown-folder-writes.md).
//!
//! Engaged only when a harness does not say which folder the command runs in, and the command
//! is classified at `targets::UNKNOWN_WORKDIR`. At `reads` nothing here changes a verdict. Above it:
//!
//! - a relative path is placed in the workspace when its anchor value and use are ones the level
//!   approves (`anchor::placement`), and left in the unknown folder otherwise, where no write lands
//!   inside anything;
//! - a command leaf whose verdict is a write is approved only when that write is accounted for: it
//!   wrote a path it named (and that path was placed or refused on its own), it declares what it
//!   writes in its folder (`writes_cwd`, `executor = "project"`), or a command nested in it was
//!   accounted for. Anything else is refused, so a writer nobody has labelled fails closed.

use std::cell::{Cell, RefCell};

use super::anchor::{self, Anchor, FolderLevel, Use};
use crate::parse::Token;
use crate::verdict::{SafetyLevel, Verdict};

/// What the mode decided about one path or one command, for `--explain`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Note {
    Path { path: String, anchor: Anchor, use_: Use, placed: bool },
    Leaf { command: String, anchor: Option<Anchor>, admitted: bool },
}

#[derive(Default)]
struct Frame {
    named_write: bool,
    nested_accounted: bool,
    declared: Option<Anchor>,
}

thread_local! {
    static LEVEL: Cell<Option<FolderLevel>> = const { Cell::new(None) };
    static FRAMES: RefCell<Vec<Frame>> = const { RefCell::new(Vec::new()) };
    static NOTES: RefCell<Vec<Note>> = const { RefCell::new(Vec::new()) };
}

/// Put `level` in force for the guard's lifetime and start a fresh record. Restored on drop.
#[must_use]
pub fn enter(level: FolderLevel) -> Guard {
    NOTES.with(|n| n.borrow_mut().clear());
    Guard(LEVEL.with(|l| l.replace(Some(level))))
}

#[must_use]
pub fn clear() -> Guard {
    Guard(LEVEL.with(|l| l.replace(None)))
}

pub struct Guard(Option<FolderLevel>);

impl Drop for Guard {
    fn drop(&mut self) {
        LEVEL.with(|l| l.set(self.0));
    }
}

/// The folder level in force, or `None` outside the mode.
pub fn level() -> Option<FolderLevel> {
    LEVEL.with(Cell::get)
}

/// Whether writes are being judged one by one: a level other than `reads` is in force. At `none`
/// that is what lets a write that names its own place through, and nothing else.
pub fn judges_writes() -> bool {
    level().is_some_and(|l| l != FolderLevel::Reads)
}

/// What this evaluation decided, in order, for `--explain`.
pub fn notes() -> Vec<Note> {
    NOTES.with(|n| n.borrow().clone())
}

/// Whether `cwd` is unknown and nothing is to be assumed about it: whatever a command takes from
/// the folder it runs in is then unjudged.
pub(crate) fn assumes_nothing_in(cwd: &str) -> bool {
    level() == Some(FolderLevel::None) && is_unknown(cwd)
}

/// Whether `cwd` is the unknown folder or a directory below it (`cd sub` from there).
pub fn is_unknown(cwd: &str) -> bool {
    let base = crate::targets::UNKNOWN_WORKDIR;
    cwd.strip_prefix(base).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The workspace-relative path to classify `path` as, when it is relative to an unknown `cwd` and
/// the level places it; `None` leaves it in the unknown folder.
///
/// A path that climbs out of the folder, or cannot be read, is placed NOWHERE at every level, even
/// for a read: joined onto the unknown folder it would name an ordinary directory, while the real
/// parent of an unknown folder can be anything, another user's home included.
fn has_workspace() -> bool {
    matches!(super::root(), super::Root::Known(root) if !root.is_empty())
}

pub(super) fn place(cwd: &str, path: &str, stated: Option<Use>) -> Option<String> {
    let use_ = stated.unwrap_or(Use::Read);
    let level = level()?;
    if path.starts_with('/') || path.starts_with('~') || !is_unknown(cwd) {
        return None;
    }
    // The folder could be `~/.ssh`, so a relative path names nothing that can be judged.
    if level == FolderLevel::None {
        return Some(NOWHERE.to_string());
    }
    if !use_.mutates() && super::reported_is_secret() {
        return Some(NOWHERE.to_string());
    }
    let below = cwd[crate::targets::UNKNOWN_WORKDIR.len()..].trim_start_matches('/');
    let relative = if below.is_empty() { path.to_string() } else { format!("{below}/{path}") };
    let anchor = anchor::of_path(&relative);
    let placed = anchor::placement(&relative, use_, level)
        .filter(|p| !use_.mutates() || (has_workspace() && (p != "." || declares_writes_in_its_folder()) && !items_in_scope()));
    if level > FolderLevel::Reads && stated.is_some_and(Use::mutates) {
        record(Note::Path { path: relative.clone(), anchor, use_, placed: placed.is_some() });
    }
    match placed {
        None if anchor == Anchor::RelativeUnplaced || use_ == Use::Read => Some(NOWHERE.to_string()),
        other => other,
    }
}

/// Whether the command leaf being judged says what it writes in its folder (`writes_cwd` source or
/// output). Only such a tool may write to the folder ITSELF (`gofmt -w .`): a copy or a sync into
/// `.` writes names it brings with it (`cp /tmp/.zshrc .`), and the folder could be `~`.
fn declares_writes_in_its_folder() -> bool {
    FRAMES.with(|f| {
        f.borrow()
            .last()
            .and_then(|t| t.declared)
            .is_some_and(|a| matches!(a, Anchor::ImplicitSource | Anchor::ImplicitOutput))
    })
}

/// Whether a write may be naming an item that arrives at run time: an `xargs` item on stdin, or a
/// loop variable (`while read f`, `for f in …`). The classifier sees a stand-in for it, an ordinary
/// name, while the real item can be `.zshrc` (`ls -A | xargs -I{} sh -c 'echo x >> {}'`).
fn items_in_scope() -> bool {
    super::stdin_item_repr().is_some() || super::vars::any_loop()
}

/// The command leaf being judged wrote to a path it named.
pub(super) fn note_named_write() {
    FRAMES.with(|f| {
        if let Some(top) = f.borrow_mut().last_mut() {
            top.named_write = true;
        }
    });
}

/// A leaf classifier that judges each leaf it classifies, for a caller that hands one on.
pub(crate) fn judging(with_env: bool, classify: fn(&[Token]) -> Verdict) -> impl Fn(&[Token]) -> Verdict {
    move |tokens| judge_leaf(tokens, with_env, || classify(tokens))
}

/// Judge one command leaf: run `classify`, and when its verdict is a write made in the unknown
/// folder that nothing accounts for, refuse it.
pub(crate) fn judge_leaf(tokens: &[Token], with_env: bool, classify: impl FnOnce() -> Verdict) -> Verdict {
    // A relative path is classified as `bash` of that path. Account for it as that command, so the
    // shell's `writes_cwd = "code"` covers the project's own script. The classifier rewrites too.
    let rewritten = crate::handlers::direct_script::as_interpreter(tokens);
    let tokens = rewritten.as_ref();
    let declared = crate::registry::cwd_writes(tokens);
    let frame = FrameGuard::push(declared);
    let verdict = classify();
    let frame = frame.pop();
    let verdict = if verdict.is_allowed() { verdict.combine(folder_code_verdict(declared)) } else { verdict };
    let writes = matches!(verdict, Verdict::Allowed(l) if l > SafetyLevel::SafeRead);
    if !writes {
        return verdict;
    }
    let here_unknown = super::cwd().is_some_and(|c| is_unknown(&c));
    let Some(level) = level().filter(|l| *l != FolderLevel::Reads && here_unknown) else {
        let verdict = verdict.combine(cwd_write_verdict(declared, frame.named_write || frame.nested_accounted));
        if verdict.is_allowed() {
            mark_parent_accounted();
        }
        return verdict;
    };
    let names_its_writes = declared == Some(Anchor::NamesItsWrites) && frame.named_write;
    let implicit = !with_env && has_workspace() && declared.is_some_and(|a| level.admits_implicit(a));
    let accounted = implicit || names_its_writes || frame.nested_accounted;
    let command = tokens.iter().take(4).map(Token::as_str).collect::<Vec<_>>().join(" ");
    record(Note::Leaf { command, anchor: declared, admitted: accounted });
    if accounted {
        mark_parent_accounted();
        verdict
    } else {
        Verdict::Denied
    }
}

/// Whether the command is running directly inside its own starting folder, and that folder is a
/// plain, non-frozen, non-credential location at or below a trust-root directory (`~/.claude`,
/// `~/.config`).
///
/// Both the spell and the physical landing must stay on that starting folder itself: moving into a
/// subdirectory (such as `~/.claude/hooks` via `--cwd` or `cd`), crossing a link, or sitting on a
/// write-frozen or credential-bearing tree returns `false`, so folder writes and folder code are
/// judged on their own merits.
pub(crate) fn in_sessions_trust_root() -> bool {
    if !super::cwd().is_some_and(|c| c.starts_with('/') && !is_unknown(&c) && c != super::UNRESOLVED_CWD) {
        return false;
    }
    let super::Root::Known(root) = super::root() else {
        return false;
    };
    if !root.starts_with('/') || crate::engine::resolve::frozen_reach::is_unreviewed_folder(".") {
        return false;
    }
    let placed = super::place(".", Some(Use::Write));
    if !crate::engine::resolve::regions::same_path(placed.spelled(), &root)
        || !crate::engine::resolve::regions::same_path(placed.judged(), &super::physical_directory(&root))
    {
        return false;
    }
    if has_unreviewed_component(placed.spelled()) || has_unreviewed_component(placed.judged()) {
        return false;
    }
    if crate::engine::resolve::names_credential_store(placed.spelled()) || crate::engine::resolve::names_credential_store(placed.judged()) {
        return false;
    }
    in_trust_root_dir(placed.spelled()) && in_trust_root_dir(placed.judged())
}

fn has_unreviewed_component(path: &str) -> bool {
    path.split('/')
        .any(|part| crate::engine::resolve::frozen_reach::is_frozen(part) || crate::engine::resolve::frozen_reach::is_packaged(part))
}

fn in_trust_root_dir(path: &str) -> bool {
    let mut current = path.trim_end_matches('/');
    if current.is_empty() {
        return false;
    }
    loop {
        match crate::engine::resolve::frozen_write_kind(current) {
            Some(crate::engine::resolve::FrozenWrite::TrustRootDir) => return true,
            Some(_) => return false,
            None => {}
        }
        let Some((parent, _)) = current.rsplit_once('/') else {
            return false;
        };
        if parent.is_empty() {
            return false;
        }
        current = parent;
    }
}

/// The verdict for the write a leaf makes in the folder it runs in without naming a path (`cargo
/// fmt`, `git commit`, `mise set`): that folder judged as a write target, so a `cd` earlier on the
/// line moves the write with it, and any protected or frozen folder refuses (inside a write-frozen
/// folder, a file inside it is also judged). The only exception is a plain starting folder inside
/// a trust-root directory while the command stays in that folder itself. An unknown or missing
/// folder is handled by the unknown-folder mode or left unjudged.
fn cwd_write_verdict(declared: Option<Anchor>, named_write: bool) -> Verdict {
    let in_folder = matches!(declared, Some(Anchor::ImplicitOutput | Anchor::ImplicitSource | Anchor::RunsFolderCode));
    let Some(cwd) = super::cwd().filter(|cwd| !is_unknown(cwd)) else {
        return Verdict::Allowed(SafetyLevel::Inert);
    };
    let frozen = crate::engine::resolve::frozen_reach::is_in_frozen_folder(&cwd);
    if declared == Some(Anchor::Free) || (named_write && !in_folder) || (!frozen && in_sessions_trust_root()) {
        return Verdict::Allowed(SafetyLevel::Inert);
    }
    let frame = FrameGuard::push(None);
    let mut verdict = crate::engine::resolve::write_target_verdict(".");
    if frozen {
        verdict = verdict.combine(crate::engine::resolve::write_target_verdict(A_FILE_IN_THE_FOLDER));
    }
    frame.pop();
    verdict
}

/// Stands for the files a tool writes without naming them, so a protected folder refuses them as
/// it refuses a named one.
const A_FILE_IN_THE_FOLDER: &str = "./written-file";

/// The verdict for the code a leaf runs from the folder it runs in (`cargo run`, a `rake` task) or
/// builds there (`cargo build` runs build scripts): once a `cd` has moved the line, that folder is
/// judged as the place code is loaded from, so a temporary folder asks as `/tmp/x.py` would, though
/// writing there would be approved.
fn folder_code_verdict(declared: Option<Anchor>) -> Verdict {
    let runs = matches!(declared, Some(Anchor::ImplicitOutput | Anchor::RunsFolderCode));
    if !runs {
        return Verdict::Allowed(SafetyLevel::Inert);
    }
    if matches!(super::root(), super::Root::Unknown) {
        return Verdict::Denied;
    }
    if super::cwd().is_none_or(|cwd| is_unknown(&cwd)) {
        return Verdict::Allowed(SafetyLevel::Inert);
    }
    if crate::engine::resolve::frozen_reach::is_unreviewed_folder(".") {
        return Verdict::Denied;
    }
    if in_sessions_trust_root() {
        return Verdict::Allowed(SafetyLevel::Inert);
    }
    let frame = FrameGuard::push(None);
    let trusted = crate::engine::resolve::execute_file_verdict(".").is_allowed();
    frame.pop();
    if trusted { Verdict::Allowed(SafetyLevel::Inert) } else { Verdict::Denied }
}

fn mark_parent_accounted() {
    FRAMES.with(|f| {
        if let Some(top) = f.borrow_mut().last_mut() {
            top.nested_accounted = true;
        }
    });
}

fn record(note: Note) {
    NOTES.with(|n| {
        let mut notes = n.borrow_mut();
        if notes.len() < MAX_NOTES && !notes.contains(&note) {
            notes.push(note);
        }
    });
}

/// What a path placed nowhere is classified as: a component the locus guard treats as unpinnable,
/// so a read of it is one the shield cannot clear and a write of it lands nowhere approvable.
const NOWHERE: &str = "__SAFE_CHAINS_CMDSUB__/outside-an-unknown-folder";

/// A long chain still explains its first writes; past this the record stops growing.
const MAX_NOTES: usize = 64;

/// Pops its frame even when the classification inside unwinds, so a later evaluation on the thread
/// does not inherit it.
struct FrameGuard(bool);

impl FrameGuard {
    fn push(declared: Option<Anchor>) -> FrameGuard {
        FRAMES.with(|f| f.borrow_mut().push(Frame { declared, ..Frame::default() }));
        FrameGuard(true)
    }

    fn pop(mut self) -> Frame {
        self.0 = false;
        FRAMES.with(|f| f.borrow_mut().pop()).unwrap_or_default()
    }
}

impl Drop for FrameGuard {
    fn drop(&mut self) {
        if self.0 {
            FRAMES.with(|f| f.borrow_mut().pop());
        }
    }
}

#[cfg(test)]
#[path = "folder_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "folder_soundness_tests.rs"]
mod soundness;
