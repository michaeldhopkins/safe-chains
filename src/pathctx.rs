//! The directory context the harness supplies (HP-19): the working directory a command
//! runs in, and the project root. It exists to make relative-path classification honest —
//! `cd /etc && echo > ./x` must be seen as writing `/etc/x`, not a worktree file.
//!
//! The context is **ambient** for one command evaluation: a single `cwd`/`root` pair threads
//! logically through the whole recursive verdict tree (script → pipeline → cmd → redirect →
//! leaf). Rather than add a pass-through parameter to ~15 recursive functions across `cst`,
//! `handlers`, and `engine`, it lives in a scoped thread-local, installed by
//! [`enter`] at the top of an evaluation and read at exactly two leaves: legacy
//! `is_safe_write_target` and engine `classify_locus`, both via `place`.
//!
//! Everything is fail-open to *today's* behavior: with no `cwd`/`root` (or an unresolvable
//! path) `place` returns the path as written, so the classifiers behave exactly as before
//! — the signal tightens when present, never a regression when absent.

use std::cell::RefCell;

pub mod anchor;
pub mod consumer;
pub mod folder;
pub(crate) mod macos_links;
mod root;
mod temp_root;
pub(crate) use folder::judging;
pub use root::{Root, mark_target_is_remote, root};
pub(crate) use root::{enter_unresolved_cwd, folder_on_disk, target_is_remote};
pub use temp_root::{under_temp, under_temp_root};
mod home;
pub mod item_shape;
mod lexical;
pub(crate) mod line_links;
mod place;
pub(crate) mod rails_env;
mod vars;
pub use item_shape::{Binding, Facts, ItemShape, ItemShapeGuard, binding, enter_loop_shape, enter_stdin_shape, loop_shape, stdin_shape};
#[cfg(test)]
pub(crate) use lexical::{enter_home, guard_listing, walks_real_home};
pub(crate) use lexical::{home_dir, is_data_volume_prefix, names_data_volume_dotdot, names_data_volume_dotdot_joined};
use place::physical;
#[cfg(test)]
pub(crate) use place::take_place_steps;
pub(crate) use place::{
    Here, Placed, here, join_cwd_candidates, join_cwd_chdir, keeps_the_link, on_the_link,
    physical::{DATA_VOLUME, system_spelling},
    physical_directory, place, place_at, placed_literal_directory,
};
pub use place::{join_cwd, join_cwd_mode};
pub use vars::{LoopGuard, VarGuard, enter_loop_var, enter_var, expand_vars, names_a_loop_var};
pub(crate) use vars::{forget_shell_setters, read_shell_setters};

/// The working directory and project root for the command under evaluation.
///
/// Built with [`PathCtx::new`], taking the project root as a [`Root`] so a caller cannot omit
/// an unknown root into a fallback on `cwd`.
#[derive(Clone)]
pub struct PathCtx {
    cwd: Option<String>,
    root: Option<String>,
    /// The harness's session id, when it supplies one. Only used to recognize this session's
    /// SCRATCHPAD — see [`in_session_scratchpad`].
    session_id: Option<String>,
    /// Whether `cwd` was reported under `/System/Volumes/Data/<firmlink>/...` and turned into its
    /// plain spelling; climbing past the top component in `bash` `cd -L` still lands on the data
    /// volume, so such climbs become unknown.
    cwd_from_data_volume: bool,
}

impl PathCtx {
    /// Build an evaluation directory context with an explicit [`Root`].
    ///
    /// [`Root::Unknown`] (or a blank/unknown-marker `Root::Known`) records the unknown-folder
    /// sentinel so `folder_code` tools ask instead of trusting `cwd`.
    #[must_use]
    pub fn new(cwd: Option<String>, root: Root, session_id: Option<String>) -> Self {
        let mut cwd_from_data_volume = false;
        let cwd = cwd.map(|c| {
            if lexical::names_data_volume_dotdot(&c) {
                UNRESOLVED_CWD.to_string()
            } else if let Some(plain) = lexical::plain_data_volume_session_dir(&c) {
                cwd_from_data_volume = true;
                plain
            } else if c.starts_with('/') && lexical::has_dotdot_after_component(&c) {
                // A folder reported with `..` under the root reads as inside it wherever it leads,
                // so it is placed as `cd` places its target.
                join_cwd(None, &c).unwrap_or_else(|| UNRESOLVED_CWD.to_string())
            } else {
                c
            }
        });
        let root_str = match root {
            Root::Known(r)
                if !r.is_empty() && !folder::is_unknown(&r) && !r.contains("__SAFE_CHAINS_") && !lexical::names_data_volume_dotdot(&r) =>
            {
                let r = lexical::plain_data_volume_session_dir(&r).unwrap_or(r);
                if r.starts_with('/') && lexical::has_dotdot_after_component(&r) {
                    join_cwd(None, &r)
                        .filter(|placed| placed.starts_with('/') && placed != UNRESOLVED_CWD)
                        .map_or_else(|| crate::targets::UNKNOWN_WORKDIR.to_string(), without_dot_names)
                } else {
                    without_dot_names(r)
                }
            }
            Root::Known(_) | Root::Unknown => crate::targets::UNKNOWN_WORKDIR.to_string(),
        };
        Self { cwd, root: Some(root_str), session_id, cwd_from_data_volume }
    }

    const fn no_context() -> Self {
        Self { cwd: None, root: None, session_id: None, cwd_from_data_volume: false }
    }

    #[cfg(test)]
    pub(crate) fn test_dirs(&self) -> (Option<&str>, Option<&str>) {
        let Self { cwd, root, session_id: _, cwd_from_data_volume: _ } = self;
        (cwd.as_deref(), root.as_deref())
    }
}

thread_local! {
    static CURRENT: RefCell<PathCtx> = const { RefCell::new(PathCtx::no_context()) };
    static REPORTED: RefCell<Option<String>> = const { RefCell::new(None) };
    static REPORTED_RAW: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// A root without `.` names, doubled or trailing slashes. The rules that read its names
/// (which folder is its parent) must not answer differently for one. An absolute root with `..` is
/// placed before it gets here, since `..` can follow a link.
fn without_dot_names(root: String) -> String {
    let names: Vec<&str> = root.split('/').filter(|name| !matches!(*name, "" | ".")).collect();
    if root.starts_with('/') {
        format!("/{}", names.join("/"))
    } else if names.is_empty() {
        root
    } else {
        names.join("/")
    }
}

/// Install `ctx` as the ambient directory context until the returned [`Guard`] drops.
///
/// The one place the project root is resolved: the context holds the folder the kernel opens, so no
/// later check can tell how the root was spelled.
///
/// ```compile_fail
/// #![deny(unused_must_use)]
/// use safe_chains::pathctx::{PathCtx, Root, enter};
/// enter(PathCtx::new(None, Root::Unknown, None));
/// ```
#[must_use]
pub fn enter(mut ctx: PathCtx) -> Guard {
    let (reported, raw, here, remote) = (
        REPORTED.with(|r| r.replace(ctx.cwd.clone())),
        REPORTED_RAW.with(|r| r.replace(None)),
        place::swap_here(None),
        root::swap_remote(false),
    );
    physical::evaluation_begins();
    ctx.root = ctx.root.map(|root| physical::root(&root));
    Guard(CURRENT.with(|c| c.replace(ctx)), place::swap_extended_glob_cwd(false), Some((reported, raw, here, remote)))
}

/// Record the folder the harness reported. `runs_there` is whether the harness runs the command in
/// it (`HookFormat::cwd_is_the_commands`); when not, the folder is never taken for where it runs.
pub fn note_reported_cwd(cwd: Option<String>, runs_there: bool) {
    let active = !target_is_remote();
    place::note_here(cwd.as_deref().filter(|_| active), active && runs_there);
    REPORTED_RAW.with(|r| *r.borrow_mut() = cwd.filter(|_| active));
}

pub(crate) fn display_cwd() -> Option<String> {
    if let Some(c) = cwd().filter(|c| !folder::is_unknown(c) && c != UNRESOLVED_CWD) {
        return Some(c);
    }
    REPORTED_RAW.with(|r| r.borrow().clone()).filter(|c| !folder::is_unknown(c) && c != UNRESOLVED_CWD)
}

pub(crate) fn reported_is_secret() -> bool {
    use crate::engine::resolve::regions::names_a_secret_text;
    let spelled = REPORTED_RAW.with(|r| r.borrow().as_deref().is_some_and(names_a_secret_text));
    spelled || here().is_some_and(|here| names_a_secret_text(&here.physical))
}

pub(super) type Saved = (Option<String>, Option<String>, Option<Here>, bool);

pub struct Guard(pub(super) PathCtx, pub(super) bool, pub(super) Option<Saved>);

impl Drop for Guard {
    fn drop(&mut self) {
        CURRENT.with(|c| *c.borrow_mut() = std::mem::replace(&mut self.0, PathCtx::no_context()));
        place::swap_extended_glob_cwd(self.1);
        if let Some((reported, raw, here, remote)) = self.2.take() {
            REPORTED.with(|r| *r.borrow_mut() = reported);
            REPORTED_RAW.with(|r| *r.borrow_mut() = raw);
            place::swap_here(here);
            root::swap_remote(remote);
            physical::evaluation_ends();
        }
    }
}

/// Run `f` with the ambient `cwd` temporarily replaced (root unchanged) — used by intra-line
/// `cd` tracking as it walks a chain's statements. Restored on drop.
#[must_use]
pub fn enter_cwd(cwd: Option<String>) -> Guard {
    enter_cwd_with_glob(cwd, false)
}

#[must_use]
pub(crate) fn enter_cwd_with_glob(cwd: Option<String>, extended_glob: bool) -> Guard {
    let prev = CURRENT.with(|c| {
        let mut b = c.borrow_mut();
        // `session_id` is carried through unchanged: a `cd` mid-chain must not drop scratchpad
        // recognition (the session is the same session whatever directory it walks into).
        PathCtx {
            cwd: std::mem::replace(&mut b.cwd, cwd),
            root: b.root.clone(),
            session_id: b.session_id.clone(),
            cwd_from_data_volume: b.cwd_from_data_volume,
        }
    });
    Guard(prev, place::swap_extended_glob_cwd(extended_glob), None)
}

/// Whether a `cd` earlier on the line moved the working directory away from the one the harness
/// reported.
pub(crate) fn moved_by_cd() -> bool {
    REPORTED.with(|r| *r.borrow() != cwd())
}

/// The ambient working directory, if known.
pub fn cwd() -> Option<String> {
    CURRENT.with(|c| c.borrow().cwd.clone())
}

/// Whether the absolute, already placed `abs` lies at or below the project root as the kernel sees
/// it, including a root that is itself a protected place.
pub(crate) fn placed_in_root(placed: &Placed) -> bool {
    match root() {
        Root::Known(root) if !target_is_remote() && root.starts_with('/') => crate::engine::resolve::regions::lies_in_root(placed, &root),
        Root::Known(_) | Root::Unknown => false,
    }
}

pub fn in_session_scratchpad(path: &str) -> bool {
    let Some(id) = CURRENT.with(|c| c.borrow().session_id.clone()) else {
        return false;
    };
    if !temp_root::usable_session_id(&id) {
        return false;
    }
    let below = temp_root::below_temp_roots(path);
    let by_id = !below.is_empty() && temp_root::names_session_id(&id, path);
    by_id || consumer::claude_uid().is_some_and(|uid| below.iter().any(|rest| temp_root::in_claude_tag_layout(&id, uid, rest)))
}

thread_local! {
    static STDIN_REPR: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Bind the representative PATH of the items arriving on stdin, for the duration of the guard —
/// set by the pipeline walker to the previous stage's output-path locus. An operand-injecting
/// consumer (`xargs`) reads it so `find / | xargs cat` gates the injected operand at `/`, while
/// `find ./src | xargs cat` gates it at the workspace (mirrors `find -exec`'s `{}` binding).
#[must_use]
pub fn enter_stdin_repr(repr: String) -> StdinReprGuard {
    STDIN_REPR.with(|v| v.borrow_mut().push(repr));
    StdinReprGuard
}

/// The current stdin-item representative, or `None` when the source is unknown (no pipe / an
/// unmodeled producer) — in which case the consumer worst-cases the injected operand.
pub fn stdin_item_repr() -> Option<String> {
    STDIN_REPR.with(|v| v.borrow().last().cloned())
}

pub struct StdinReprGuard;

impl Drop for StdinReprGuard {
    fn drop(&mut self) {
        STDIN_REPR.with(|v| {
            v.borrow_mut().pop();
        });
    }
}

thread_local! {
    static RIPGREP_CONFIG: RefCell<Vec<bool>> = const { RefCell::new(Vec::new()) };
}

pub(crate) const RIPGREP_CONFIG_PATH: &str = "RIPGREP_CONFIG_PATH";

#[must_use]
pub(crate) fn bind_ripgrep_config(follows: Option<bool>) -> RipgrepConfigGuard {
    if let Some(follows) = follows {
        RIPGREP_CONFIG.with(|v| v.borrow_mut().push(follows));
    }
    RipgrepConfigGuard(follows.is_some())
}

/// Whether rg's config file makes it follow links: the one its own prefix names, or else the one
/// named in the environment it inherits from us.
pub(crate) fn ripgrep_config_follows() -> bool {
    RIPGREP_CONFIG
        .with(|v| v.borrow().last().copied())
        .unwrap_or_else(|| config_file_follows(std::env::var_os(RIPGREP_CONFIG_PATH), cwd().as_deref()))
}

/// A config file that cannot be read may say anything, so it counts as following.
fn config_file_follows(path: Option<std::ffi::OsString>, cwd: Option<&str>) -> bool {
    let Some(path) = path.filter(|path| !path.is_empty()).map(std::path::PathBuf::from) else { return false };
    let path = match cwd {
        _ if path.is_absolute() => path,
        Some(cwd) => std::path::Path::new(cwd).join(path),
        None => return true,
    };
    std::fs::read_to_string(path).map_or(true, |text| {
        text.lines()
            .map(str::trim)
            .any(|line| line.starts_with("--follow") || (line.starts_with('-') && !line.starts_with("--") && line.contains('L')))
    })
}

pub(crate) struct RipgrepConfigGuard(bool);

impl Drop for RipgrepConfigGuard {
    fn drop(&mut self) {
        if self.0 {
            RIPGREP_CONFIG.with(|v| {
                let _ = v.borrow_mut().pop();
            });
        }
    }
}

/// Place a path argument put to `use_`. A write or a rebind is recorded as one the command leaf
/// being judged NAMED (`folder`).
pub(crate) fn place_for_at(pos: crate::engine::resolve::locus::WordPosition<'_>, path: &str, use_: anchor::Use) -> Placed {
    if use_.mutates() {
        folder::note_named_write();
    }
    place_at(pos, path, Some(use_))
}

pub(crate) fn resolve_physical(raw: &str) -> String {
    place::resolve_physical(raw)
}

/// The cwd after a `cd` whose target cannot be pinned. It looks like a path AND is unpinnable, so
/// every later relative path resolved against it worst-cases in both gate layers.
pub(crate) const UNRESOLVED_CWD: &str = crate::cst::eval::PATH_STANDIN;

#[cfg(test)]
#[path = "pathctx/place_tests.rs"]
mod place_tests;

#[cfg(test)]
#[path = "pathctx/root_consumers_tests.rs"]
mod root_consumers_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve(path: &str) -> String {
        place(path, None).into_judged()
    }

    #[test]
    fn an_inherited_ripgrep_config_follows_when_it_says_so_or_cannot_be_read() {
        let dir = tempfile::tempdir().expect("scratch");
        let cwd = dir.path().to_str().expect("utf-8");
        for (name, text) in [
            ("long", "--follow\n"),
            ("short", "  -iL\n"),
            ("plain", "--smart-case\n--max-columns=10\n"),
            ("glob", "--glob=*L*\n--type-add=L:*.l\n"),
        ] {
            std::fs::write(dir.path().join(name), text).expect("config");
        }
        let follows = |path: Option<&str>, cwd: Option<&str>| config_file_follows(path.map(Into::into), cwd);
        assert!(follows(Some("long"), Some(cwd)));
        assert!(follows(Some("short"), Some(cwd)));
        assert!(follows(Some("missing"), Some(cwd)));
        assert!(follows(Some("plain"), None));
        assert!(!follows(Some("plain"), Some(cwd)));
        assert!(!follows(Some("glob"), Some(cwd)));
        assert!(!follows(Some(dir.path().join("plain").to_str().expect("utf-8")), None));
        assert!(!follows(Some(""), Some(cwd)));
        assert!(!follows(None, Some(cwd)));
    }

    #[test]
    fn a_root_that_is_not_absolute_has_nothing_placed_in_it() {
        let _home = enter_home("/root".to_string());
        // A project that is itself a protected place keeps its paths absolute when placed.
        let holds = |root: &str| {
            let _g = enter(PathCtx { cwd: Some(root.into()), root: Some(root.into()), session_id: None, cwd_from_data_volume: false });
            placed_in_root(&place("/root/.ssh/a", None))
        };
        assert!(holds("/root/.ssh"));
        assert!(!holds("root/.ssh"));
    }

    const SID: &str = "7676dbc5-a265-43b3-a0f8-49666792bd9b";

    fn with_session<T>(id: Option<&str>, f: impl FnOnce() -> T) -> T {
        let _g = enter(PathCtx::new(Some("/home/u/proj".into()), Root::Known("/home/u/proj".into()), id.map(str::to_string)));
        f()
    }

    /// The recognition rule is a SECURITY boundary: matching a path that is not really this
    /// session's scratchpad would hand `sandbox-scope` (and therefore EXECUTE) to foreign code. So
    /// enumerate the spoofing class rather than one example — every way a hostile or unrelated path
    /// could try to look like the scratchpad must fail, and every legitimate spelling must match.
    /// A macOS temp root is a legitimate spelling only on macOS.
    #[test]
    fn only_this_sessions_scratchpad_is_recognized() {
        let scratch = format!("/private/tmp/claude-501/-Users-u-proj/{SID}/scratchpad");
        let shared = [format!("/tmp/{SID}/x.sh"), format!("/tmp/some-other-harness/{SID}/work/x.sh"), format!("/var/tmp/{SID}/x.sh")];
        let macos = [
            format!("{scratch}/build.sh"),
            format!("{scratch}/nested/deep/gen.py"),
            scratch,
            format!("/var/folders/xx/yy/T/{SID}/x.sh"),
            format!("/private/var/folders/xx/yy/T/{SID}/x.sh"),
        ];
        let rejected = [
            "/private/tmp/claude-501/-Users-u-proj/00000000-1111-2222-3333-444444444444/scratchpad/x.sh".to_string(),
            format!("/tmp/{SID}-evil/x.sh"),
            format!("/tmp/evil-{SID}/x.sh"),
            format!("/tmp/a{SID}/x.sh"),
            format!("/home/u/{SID}/x.sh"),
            format!("~/.ssh/{SID}/id_rsa"),
            format!("/etc/{SID}/passwd"),
            "/tmp/evil.sh".to_string(),
            "/private/tmp/downloaded.sh".to_string(),
            format!("/TMP/{SID}/x.sh"),
            format!("/System/Volumes/Data/tmp/{SID}/x.sh"),
            format!("/VAR/folders/xx/yy/T/{SID}/x.sh"),
            format!("/System/Volumes/Data/private/var/folders/xx/yy/T/{SID}/x.sh"),
        ];
        let recognize = |paths: &[String], yes: bool| {
            with_session(Some(SID), || {
                for p in paths {
                    assert_eq!(in_session_scratchpad(p), yes, "{p}");
                }
            });
        };
        recognize(&shared, true);
        recognize(&rejected, false);
        crate::engine::resolve::regions::with_os("macos", || recognize(&macos, true));
        crate::engine::resolve::regions::with_os("linux", || {
            recognize(&shared, true);
            recognize(&macos, false);
        });
    }

    /// Fail closed on every degenerate session id: no harness id, or one too short/odd to be a
    /// trustworthy anchor, must recognize NOTHING — never widen a path.
    #[test]
    fn a_missing_or_unusable_session_id_recognizes_nothing() {
        let path = format!("/tmp/{SID}/x.sh");
        with_session(None, || {
            let _claude = consumer::enter_claude_harness_as(Some(501));
            assert!(!in_session_scratchpad(&path), "no session id → no recognition");
            assert!(!in_session_scratchpad(&format!("/tmp/claude-501/s/{}/scratchpad/x.sh", sha256_session_tag(SID))));
        });
        for weak in ["", "abc", "1234567", "..", "/", "a/b", "id with space", "x*y"] {
            with_session(Some(weak), || {
                let _claude = consumer::enter_claude_harness_as(Some(501));
                assert!(!in_session_scratchpad(&format!("/tmp/{weak}/x.sh")), "weak id {weak:?} must not anchor recognition");
                assert!(
                    !in_session_scratchpad(&format!("/tmp/claude-501/s/{}/scratchpad/x.sh", sha256_session_tag(weak))),
                    "weak id {weak:?} must not anchor hashed scratchpad"
                );
            });
        }
    }

    fn sha256_session_tag(id: &str) -> String {
        use sha2::{Digest, Sha256};
        let digest = Sha256::digest(id.as_bytes());
        let prefix = [digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7]];
        format!("{:012}", u64::from_be_bytes(prefix) % 1_000_000_000_000)
    }

    proptest::proptest! {
        #[test]
        fn claude_v21355_hashed_scratchpad_is_recognized_only_in_its_own_layout(
            id in "[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}",
            other_id in "[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}",
            file in "[a-z]{1,8}\\.(sh|py|txt)",
        ) {
            proptest::prop_assume!(id != other_id);
            let tag = sha256_session_tag(&id);
            let other_tag = sha256_session_tag(&other_id);
            proptest::prop_assume!(tag != other_tag);
            let legacy = format!("/tmp/claude-501/-Users-u-proj/{id}/scratchpad/{file}");
            let current = format!("/tmp/claude-501/s/{tag}/scratchpad/{file}");
            let _claude = consumer::enter_claude_harness_as(Some(501));
            {
                let _g = enter(PathCtx::new(Some("/home/u/proj".into()), Root::Known("/home/u/proj".into()), Some(id)));
                proptest::prop_assert!(in_session_scratchpad(&legacy), "{}", legacy);
                proptest::prop_assert!(in_session_scratchpad(&current), "{}", current);
                if cfg!(target_os = "macos") {
                    let private = format!("/private/tmp/claude-501/s/{tag}/scratchpad/{file}");
                    proptest::prop_assert!(in_session_scratchpad(&private), "{}", private);
                }
                let folder = format!("/tmp/claude-501/s/{tag}/scratchpad");
                proptest::prop_assert!(in_session_scratchpad(&folder), "{}", folder);
                for uid in [None, Some(502)] {
                    let _other = consumer::enter_claude_harness_as(uid);
                    proptest::prop_assert!(!in_session_scratchpad(&current), "uid {:?} must reject {}", uid, current);
                    proptest::prop_assert!(in_session_scratchpad(&legacy), "{}", legacy);
                }
                for bad in [
                    format!("/tmp/{tag}/{file}"),
                    format!("/tmp/{tag}"),
                    format!("/tmp/claude-502/s/{tag}/scratchpad/{file}"),
                    format!("/tmp/claude/s/{tag}/scratchpad/{file}"),
                    format!("/tmp/claude-501/s/{tag}/{file}"),
                    format!("/tmp/claude-501/{tag}/scratchpad/{file}"),
                    format!("/tmp/a/claude-501/s/{tag}/scratchpad/{file}"),
                    format!("/tmp/claude-501/s/{tag}/scratchpad/../{file}"),
                    format!("/tmp/claude-501/s/{other_tag}/scratchpad/{file}"),
                    format!("/tmp/claude-501/s/{tag}-evil/scratchpad/{file}"),
                    format!("/tmp/claude-501/s/evil-{tag}/scratchpad/{file}"),
                    format!("/tmp/claude-501/s/{}/scratchpad/{file}", &tag[1..]),
                    format!("/etc/s/{tag}/scratchpad/{file}"),
                    format!("~/.ssh/{tag}/id_rsa"),
                    format!("/home/u/s/{tag}/scratchpad/{file}"),
                    format!("/TMP/claude-501/s/{tag}/scratchpad/{file}"),
                ] {
                    proptest::prop_assert!(!in_session_scratchpad(&bad), "must reject {bad}");
                }
                let escaped = place(&format!("/tmp/claude-501/s/{tag}/scratchpad/../../{file}"), None).into_judged();
                proptest::prop_assert!(!in_session_scratchpad(&escaped), "escaped path must fail: {escaped}");
                let cmd = format!("bash /tmp/claude-501/s/{tag}/scratchpad/{file}");
                proptest::prop_assert!(crate::is_safe_command(&cmd), "scratchpad script must run: {cmd}");
                let dot_git = format!("/tmp/claude-501/s/{tag}/scratchpad/.git/hooks/pre-commit");
                proptest::prop_assert!(
                    !crate::engine::resolve::write_target_verdict(&dot_git).is_allowed(),
                    ".git inside scratchpad must stay write-frozen: {dot_git}"
                );
            }
            {
                let _g = enter(PathCtx::new(
                    Some("/home/u/proj".into()),
                    Root::Known("/home/u/proj".into()),
                    Some(other_id),
                ));
                proptest::prop_assert!(!in_session_scratchpad(&current), "wrong session must reject {current}");
                let wrong_cmd = format!("bash /tmp/claude-501/s/{tag}/scratchpad/{file}");
                proptest::prop_assert!(!crate::is_safe_command(&wrong_cmd), "{}", wrong_cmd);
            }
        }
    }

    #[test]
    fn under_temp_never_slices_inside_a_multibyte_character() {
        let prefix = "/system/volumes/data";
        for filler in ["\u{fffd}", "\u{e9}", "\u{1f600}"] {
            for cut in 0..=prefix.len() {
                let path = format!("{}{filler}{}", &prefix[..cut], &prefix[cut..]);
                assert!(!under_temp(&path), "{path}");
            }
        }
        assert!(under_temp("/System/Volumes/Data/tmp/x"));
    }

    #[test]
    fn under_temp_folds_case_and_firmlinks_without_making_them_temp_roots() {
        for path in [
            "/TMP/y", "/Tmp/y", "/PRIVATE/TMP/y", "/private/TMP/y", "/System/Volumes/Data/tmp/y", "/System/Volumes/Data/private/tmp/y",
            "/VAR/folders/xx/yy/T/y", "/Var/Folders/xx/yy/T/y",
        ] {
            assert!(under_temp(path), "{path}");
            assert!(crate::engine::resolve::locus::under_temp(path), "locus: {path}");
            assert!(!under_temp_root(path), "exact prefix must stay strict: {path}");
        }
        assert!(under_temp("/tmp/y"));
        assert!(under_temp_root("/tmp/y"));
        assert!(!under_temp("/etc/y"));
        assert!(!under_temp("/tmpfile/y"));
    }

    #[test]
    fn macos_system_links_temp_recognition_never_loosens_on_linux() {
        for os in ["macos", "linux"] {
            crate::engine::resolve::regions::with_os(os, || {
                for path in [
                    "/private/tmp/app",
                    "/System/Volumes/Data/tmp/x",
                    "/System/Volumes/Data/private/tmp/app",
                    "/System/Volumes/Data/private/var/folders/xx/yy/C/cache",
                ] {
                    assert!(under_temp(path), "{os}: {path}");
                }
            });
        }
    }

    /// `C/`, `0/` and `X/` hold caches and state. Only the per-user temporary directory is a temp
    /// root, and only on macOS, where that directory exists.
    #[test]
    fn only_the_user_temporary_directory_under_var_folders_is_a_temp_root() {
        let accepted = format!("/var/folders/xx/yy/T/{SID}/x.sh");
        let private_accepted = format!("/private/var/folders/xx/yy/T/{SID}/x.sh");
        let cache = format!("/var/folders/xx/yy/C/{SID}/x.sh");
        let private_cache = format!("/private/var/folders/xx/yy/C/{SID}/x.sh");
        let rejected = [
            cache.clone(),
            private_cache,
            "/var/folders/xx/yy/0/x".to_string(),
            "/private/var/folders/xx/yy/0/x".to_string(),
            "/var/folders/xx/yy/X/x".to_string(),
            "/private/var/folders/xx/yy/X/x".to_string(),
            "/var/folders/xx/T/x.sh".to_string(),
            format!("/var/folders/xx/yy/zz/T/{SID}/x.sh"),
        ];
        crate::engine::resolve::regions::with_os("macos", || {
            with_session(Some(SID), || {
                assert!(under_temp_root(&accepted), "{accepted}");
                assert!(in_session_scratchpad(&accepted), "{accepted}");
                assert!(under_temp_root(&private_accepted), "{private_accepted}");
                assert!(in_session_scratchpad(&private_accepted), "{private_accepted}");
                for path in &rejected {
                    assert!(!under_temp_root(path), "must not be a temp root: {path}");
                    assert!(!in_session_scratchpad(path), "must not be a scratchpad: {path}");
                    assert!(under_temp(path), "the broad check still sees it: {path}");
                }
            });
        });
        crate::engine::resolve::regions::with_os("linux", || {
            with_session(Some(SID), || {
                for path in [&accepted, &private_accepted].into_iter().chain(rejected.iter()) {
                    assert!(!under_temp_root(path), "linux: {path}");
                    assert!(!in_session_scratchpad(path), "linux: {path}");
                }
                assert!(under_temp(&accepted));
                assert!(under_temp_root("/tmp/x"));
                assert!(under_temp_root("/var/tmp/x"));
                assert!(!under_temp_root("/private/tmp/x"));
                assert!(!under_temp_root("/private/var/tmp/x"));
            });
        });
    }

    #[test]
    fn a_shallow_var_folders_path_is_not_a_temp_root() {
        for path in ["/var/folders/xx/yy/T/y", "/private/var/folders/xx/yy/T/y", "/var/folders/x", "/private/var/folders/x"] {
            assert!(under_temp(path), "{path}");
        }
        for path in ["/var/folders/x", "/private/var/folders/x", "/var/folders", "/private/var/folders", "/var/folders-extra/y"] {
            assert!(!under_temp_root(path), "{path}");
        }
    }

    #[test]
    fn no_context_leaves_paths_unchanged() {
        assert_eq!(resolve("./x"), "./x");
        assert_eq!(resolve("config"), "config");
        assert_eq!(resolve("/etc/x"), "/etc/x");
    }

    #[test]
    fn relative_inside_the_project_stays_worktree_relative() {
        let _g = enter(PathCtx::new(Some("/Users/u/proj/sub".into()), Root::Known("/Users/u/proj".into()), None));
        assert_eq!(resolve("x"), "sub/x", "cwd under root → root-relative");
        assert_eq!(resolve("./y"), "sub/y");
        assert_eq!(resolve("../z"), "z", ".. that stays inside root");
    }

    #[test]
    fn relative_outside_the_project_becomes_absolute() {
        let _g = enter(PathCtx::new(Some("/etc".into()), Root::Known("/Users/u/proj".into()), None));
        assert_eq!(resolve("x"), "/etc/x", "cd /etc → the real target");
        assert_eq!(resolve("passwd"), "/etc/passwd");
        assert_eq!(resolve("no-such-dir/*"), "/etc/no-such-dir/*");
    }

    #[test]
    fn dotdot_escaping_the_project_becomes_absolute() {
        let _g = enter(PathCtx::new(Some("/Users/u/proj".into()), Root::Known("/Users/u/proj".into()), None));
        assert_eq!(resolve("../../../etc/x"), "/etc/x");
    }

    #[test]
    fn absolute_in_root_becomes_root_relative_outside_stays_absolute() {
        let _g = enter(PathCtx::new(Some("/Users/u/proj/sub".into()), Root::Known("/Users/u/proj".into()), None));
        // absolute INSIDE root → root-relative (worktree), matching the relative spelling
        assert_eq!(resolve("/Users/u/proj/main.rs"), "main.rs");
        assert_eq!(resolve("/Users/u/proj/sub/x"), "sub/x");
        assert_eq!(resolve("/Users/u/proj/a/../b"), "b", "normalized in place");
        assert_eq!(resolve("/Users/u/proj"), ".", "the project root itself");
        // absolute OUTSIDE root → unchanged (classified as machine)
        assert_eq!(resolve("/usr/bin/x"), "/usr/bin/x");
        assert_eq!(resolve("/Users/u/proj/../../etc/x"), "/Users/etc/x", "climbs to /Users, still outside root");
        assert_eq!(resolve("/Users/u/proj/../../../etc/x"), "/etc/x", "escapes to /etc via ..");
        assert_eq!(
            resolve("/Users/u/proj-evil/secret"),
            "/Users/u/proj-evil/secret",
            "a sibling dir is not confused for inside by bare string prefix",
        );
        // home / unpinnable → returned as-is (the classifiers handle these)
        assert_eq!(resolve("$HOME/x"), "$HOME/x");
        assert_eq!(resolve("~/x"), "~/x");
    }

    #[test]
    fn a_home_spelled_path_inside_root_becomes_root_relative() {
        let Some(home) = crate::process_home::var().ok().filter(|h| h.starts_with('/') && h.len() > 1) else {
            return;
        };
        let root = format!("{home}/projects/app");
        let _g = enter(PathCtx::new(Some(format!("{root}/sub")), Root::Known(root), None));
        assert_eq!(resolve("~/projects/app/src/main.rs"), "src/main.rs");
        assert_eq!(resolve("~/projects/app"), ".");
        assert_eq!(resolve("~/projects/app/"), ".");
        let under = |rest: &str| format!("~/projects/{rest}");
        assert_eq!(resolve(&under("app/a/../b")), "b");
        assert_eq!(resolve(&under("app/.git/hooks/pre-commit")), ".git/hooks/pre-commit");
        for (outside, why) in [("peer/x", "a sibling"), ("app-evil/x", "no bare string prefix"), ("app/../../.ssh/id_rsa", "an escape")] {
            assert_eq!(resolve(&under(outside)), under(outside), "{why} stays home-spelled");
        }
        assert_eq!(resolve("~/.ssh/id_rsa"), "~/.ssh/id_rsa");
        assert_eq!(resolve("~"), "~");
        assert_eq!(resolve("~bob/projects/app/x"), "~bob/projects/app/x", "another user's home is not ours");
    }

    #[test]
    fn a_home_spelled_path_needs_an_absolute_root() {
        let _none = enter(PathCtx::new(Some("/w".into()), Root::Unknown, None));
        assert_eq!(resolve("~/x"), "~/x");
        drop(_none);
        let _rel = enter(PathCtx::new(Some("/w".into()), Root::Known("w".into()), None));
        assert_eq!(resolve("~/x"), "~/x");
    }

    #[test]
    fn a_home_rooted_workspace_leaves_home_paths_to_the_home_classifiers() {
        let Some(home) = crate::process_home::var().ok().filter(|h| h.starts_with('/') && h.len() > 1) else {
            return;
        };
        let _g = enter(PathCtx::new(Some(home.clone()), Root::Known(home.clone()), None));
        assert_eq!(resolve("~"), "~");
        assert_eq!(resolve("~/notes.txt"), "~/notes.txt");
        assert_eq!(resolve("notes.txt"), format!("{home}/notes.txt"));
        assert_eq!(resolve("."), home);
    }

    #[test]
    fn a_home_spelled_path_is_not_resolved_from_outside_the_root_or_through_a_glob() {
        let Some(home) = crate::process_home::var().ok().filter(|h| h.starts_with('/') && h.len() > 1) else {
            return;
        };
        let root = format!("{home}/projects/app");
        let outside = enter(PathCtx::new(Some("/etc".into()), Root::Known(root.clone()), None));
        assert_eq!(resolve("~/projects/app/x"), "~/projects/app/x", "a quoted `~` would name a directory under the cwd");
        drop(outside);
        let _g = enter(PathCtx::new(Some(root.clone()), Root::Known(root), None));
        for glob in ["app/.ss?/id_rsa", "app/*"].map(|rest| format!("~/projects/{rest}")) {
            assert_eq!(resolve(&glob), glob);
        }
    }

    #[test]
    fn a_home_spelled_path_is_not_resolved_into_a_protected_root() {
        let Some(home) = crate::process_home::var().ok().filter(|h| h.starts_with('/') && h.len() > 1) else {
            return;
        };
        let root = format!("{home}/.ssh");
        let _g = enter(PathCtx::new(Some(root.clone()), Root::Known(root), None));
        assert_eq!(resolve("~/.ssh/id_rsa"), "~/.ssh/id_rsa");
    }

    #[test]
    fn a_root_holding_a_protected_place_keeps_every_path_absolute() {
        let _g = enter(PathCtx::new(Some("/".into()), Root::Known("/".into()), None));
        assert_eq!(resolve("/etc/shadow"), "/etc/shadow");
        assert_eq!(resolve("etc/sudoers"), "/etc/sudoers");
        assert_eq!(resolve("etc"), "/etc");
        assert_eq!(resolve("/srv/app/x"), "/srv/app/x");
        assert_eq!(resolve("."), "/");
        drop(_g);
        let _etc = enter(PathCtx::new(Some("/etc".into()), Root::Known("/etc".into()), None));
        assert_eq!(resolve("hosts"), "hosts", "an unprotected file in a root below every home is the worktree");
        assert_eq!(resolve("sudoers"), "/etc/sudoers");
        assert_eq!(resolve("."), "/etc", "the root itself is above a protected place");
        drop(_etc);
        let _inside = enter(PathCtx::new(Some("/root/app".into()), Root::Known("/root/app".into()), None));
        assert_eq!(resolve("/root/app/x"), "/root/app/x");
    }

    #[test]
    fn loop_var_expands_to_its_representative_per_face() {
        let _g = enter_loop_var("f".into(), "read_item".into(), "write_item".into());
        assert_eq!(expand_vars("$f", false), "read_item");
        assert_eq!(expand_vars("$f", true), "write_item");
        assert_eq!(expand_vars("${f}", false), "read_item");
        assert_eq!(expand_vars("$f.bak", false), "read_item.bak", "compound suffix");
        assert_eq!(expand_vars("pre/$f", false), "pre/read_item");
        assert_eq!(expand_vars("$foo", false), "$foo", "$foo is not $f");
        assert_eq!(expand_vars("$g", false), "$g", "unbound var untouched");
        assert_eq!(expand_vars("plain", false), "plain");
    }

    #[test]
    fn loop_var_binding_is_scoped_and_nests() {
        assert_eq!(expand_vars("$f", false), "$f", "no binding");
        {
            let _outer = enter_loop_var("f".into(), "outer".into(), "outer".into());
            {
                let _inner = enter_loop_var("f".into(), "inner".into(), "inner".into());
                assert_eq!(expand_vars("$f", false), "inner", "innermost wins");
            }
            assert_eq!(expand_vars("$f", false), "outer", "inner popped on drop");
        }
        assert_eq!(expand_vars("$f", false), "$f", "all popped");
    }

    #[test]
    fn the_guard_restores_on_drop() {
        {
            let _g = enter(PathCtx::new(Some("/etc".into()), Root::Known("/r".into()), None));
            assert_eq!(resolve("x"), "/etc/x");
        }
        assert_eq!(resolve("x"), "x", "context cleared after the guard drops");
    }

    const PROBE_VAR: &str = "SAFE_CHAINS_TMPDIR_PROBE_PATH";

    fn tmpdir_verdict(tmpdir: &str, path: &str) -> bool {
        let out = std::process::Command::new(std::env::current_exe().expect("test exe"))
            .args(["--exact", "pathctx::tests::tmpdir_probe", "--nocapture", "--test-threads=1"])
            .env("TMPDIR", tmpdir)
            .env(PROBE_VAR, path)
            .output()
            .expect("spawn probe");
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "probe failed for TMPDIR={tmpdir:?} path={path:?}: {stdout}");
        match (stdout.contains("PROBE_VERDICT=true"), stdout.contains("PROBE_VERDICT=false")) {
            (true, false) => true,
            (false, true) => false,
            _ => panic!("probe did not run for TMPDIR={tmpdir:?} path={path:?}: {stdout}"),
        }
    }

    #[test]
    fn tmpdir_probe() {
        let Ok(path) = std::env::var(PROBE_VAR) else {
            return;
        };
        println!("PROBE_VERDICT={}", under_temp_root(&path));
    }

    #[test]
    fn a_tmpdir_root_counts_only_when_absolute_and_non_empty() {
        for (tmpdir, path, expected) in [
            ("/work/scratch", "/work/scratch/x.sh", true),
            ("/work/scratch/", "/work/scratch/x.sh", true),
            ("/work/scratch//", "/work/scratch/nested/x.sh", true),
            ("/work/scratch", "/work/scratch", false),
            ("/work/scratch", "/work/scratchy/x.sh", false),
            ("/work/scratch", "/work/other/x.sh", false),
            ("/work/scratch", "work/scratch/x.sh", false),
            ("", "/x.sh", false),
            ("", "/", false),
            ("/", "/x.sh", false),
            ("//", "/x.sh", false),
            ("scratch", "scratch/x.sh", false),
            ("scratch/", "scratch/x.sh", false),
            ("./scratch", "./scratch/x.sh", false),
            ("$SCRATCH", "$SCRATCH/x.sh", false),
            ("relative/dir", "relative/dir/x.sh", false),
        ] {
            assert_eq!(tmpdir_verdict(tmpdir, path), expected, "TMPDIR={tmpdir:?} path={path:?}");
        }
    }

    #[test]
    fn the_fixed_temp_roots_hold_whatever_tmpdir_says() {
        let mut roots = vec!["/tmp/x", "/var/tmp/x"];
        if cfg!(target_os = "macos") {
            roots.extend(["/private/tmp/x", "/private/var/tmp/x", "/var/folders/xx/yy/T/x"]);
        }
        for tmpdir in ["", "scratch", "/work/scratch"] {
            for path in &roots {
                assert!(tmpdir_verdict(tmpdir, path), "TMPDIR={tmpdir:?} path={path:?}");
            }
            for path in ["/var/folders/x", "/private/var/folders/x"] {
                assert!(!tmpdir_verdict(tmpdir, path), "TMPDIR={tmpdir:?} path={path:?}");
            }
            if !cfg!(target_os = "macos") {
                assert!(!tmpdir_verdict(tmpdir, "/private/tmp/x"), "TMPDIR={tmpdir:?}");
                assert!(!tmpdir_verdict(tmpdir, "/private/var/tmp/x"), "TMPDIR={tmpdir:?}");
                assert!(!tmpdir_verdict(tmpdir, "/var/folders/xx/yy/T/x"), "TMPDIR={tmpdir:?}");
            }
            assert!(!tmpdir_verdict(tmpdir, "/tmp"), "the bare root is not under itself");
            assert!(!tmpdir_verdict(tmpdir, "/var/folders"), "the bare macOS root is not under itself");
            assert!(!tmpdir_verdict(tmpdir, "/VAR/folders/x"), "a case variant is a different directory");
        }
    }
}
