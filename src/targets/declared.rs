use super::{HookFormat, UNKNOWN_WORKDIR};
use crate::engine::resolve::regions::Spelled;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanonPath(String);

impl CanonPath {
    /// Canonicalize an existing, readable directory on disk at the hook boundary.
    pub fn resolve_dir(raw: &str) -> Option<Self> {
        if !raw.starts_with('/')
            || raw == UNKNOWN_WORKDIR
            || raw == crate::pathctx::UNRESOLVED_CWD
            || crate::pathctx::names_data_volume_dotdot(raw)
            || raw.contains(['$', '\n', '\r', '\0'])
            || raw.contains("__SAFE_CHAINS_")
        {
            return None;
        }
        let real = std::fs::canonicalize(raw).ok()?;
        let meta = std::fs::metadata(&real).ok()?;
        if !meta.is_dir() || std::fs::read_dir(&real).is_err() {
            return None;
        }
        let text = real.to_str()?;
        Some(Self(Spelled::of(text).as_str().to_string()))
    }

    /// A directory named as plain text: absolute, no `.` or `..` component, and no link anywhere
    /// in the path, so the text, the folder the kernel opens and the folder a runtime that folds
    /// `..` as text opens are the same one. A name that fails any of those is refused. A trailing
    /// slash is the same folder. The system's own links (`/tmp`, `/var`) are read in their short
    /// spelling, which `resolve_dir` also returns.
    pub fn resolve_plain_dir(raw: &str) -> Option<Self> {
        let named = if raw.len() > 1 { raw.strip_suffix('/').unwrap_or(raw) } else { raw };
        let plain = named.split('/').skip(1).all(|part| !part.is_empty() && part != "." && part != "..");
        if !plain && named != "/" {
            return None;
        }
        let resolved = Self::resolve_dir(named)?;
        (resolved.as_str() == Spelled::of(named).as_str()).then_some(resolved)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

pub(crate) struct HookEnvelopeDirs {
    pub(crate) cwd: Option<String>,
    pub(crate) cwd_declared: bool,
    pub(crate) root: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CwdSource {
    Harness,
    Model,
}

#[derive(Clone)]
pub struct HookInput {
    pub command: String,
    cwd: Option<String>,
    /// True when `cwd` is an absolute directory the model named in place of the folder the harness
    /// reported. That directory is where the command runs and never becomes the project root.
    cwd_declared: bool,
    /// The project root, when the harness supplies one (HP-19) — a `*_PROJECT_DIR` env var
    /// for most, `workspace_roots` in the payload for cursor. Absent for codex/copilot.
    root: Option<String>,
    /// The harness's session/conversation id, when it supplies one. It comes from the harness's
    /// own envelope, so the agent cannot forge it.
    pub session_id: Option<String>,
    /// The harness's permission mode as its envelope names it (Grok's `permissionMode`). Only a
    /// target whose `gated_policy_for` depends on it reads it; the rest leave it `None`.
    pub permission_mode: Option<String>,
    target_is_remote: bool,
    omitted_folder_roots: Option<Vec<String>>,
}

impl HookInput {
    pub(super) fn new(command: String, dirs: HookEnvelopeDirs, session_id: Option<String>, permission_mode: Option<String>) -> Self {
        Self {
            command,
            cwd: dirs.cwd,
            cwd_declared: dirs.cwd_declared,
            root: dirs.root,
            session_id,
            permission_mode,
            target_is_remote: false,
            omitted_folder_roots: None,
        }
    }

    pub fn for_command(command: String) -> Self {
        Self {
            command,
            cwd: None,
            cwd_declared: false,
            root: None,
            session_id: None,
            permission_mode: None,
            target_is_remote: false,
            omitted_folder_roots: None,
        }
    }

    pub(super) fn with_remote(mut self, remote: bool) -> Self {
        self.target_is_remote = remote;
        self
    }

    pub(super) fn with_omitted_folder_roots(mut self, roots: Vec<String>) -> Self {
        self.omitted_folder_roots = Some(roots);
        self
    }

    pub fn omitted_folder_roots(&self) -> Option<&[String]> {
        self.omitted_folder_roots.as_deref()
    }

    pub fn with_folder(&self, dir: &str) -> Self {
        let reported = if std::path::Path::new(dir).is_dir() { dir.to_string() } else { String::new() };
        let dirs = envelope_dirs(self.root.clone(), Some(reported), CwdSource::Model, None);
        Self { cwd: dirs.cwd, cwd_declared: dirs.cwd_declared, omitted_folder_roots: None, ..self.clone() }
    }

    pub fn target_is_remote(&self) -> bool {
        self.target_is_remote
    }

    #[cfg(test)]
    pub(super) fn raw_cwd(&self) -> Option<&str> {
        self.cwd.as_deref()
    }

    /// The workspace root the envelope named, before any directory check.
    pub fn named_root(&self) -> Option<&str> {
        self.root.as_deref()
    }

    #[cfg(test)]
    pub(super) fn raw_root(&self) -> Option<&str> {
        self.root.as_deref()
    }

    #[cfg(test)]
    pub(super) fn raw_cwd_declared(&self) -> bool {
        self.cwd_declared
    }
}

/// The single directory decision for a hook invocation.
///
/// Under `--root`, this returns only [`HookDirs::Known`] or [`HookDirs::Unknown`], never an
/// unvalidated envelope directory. Without `--root`, [`HookDirs::Unrooted`] preserves the
/// existing harness behavior.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HookDirs {
    Known {
        cwd: CanonPath,
        root: Option<CanonPath>,
        reported: CanonPath,
    },
    Unknown,
    Unrooted {
        cwd: Option<String>,
        root: Option<String>,
        reported: Option<String>,
        runs_there: bool,
        log_cwd: Option<String>,
        log_root: Option<String>,
    },
}

impl HookDirs {
    pub fn path_ctx(&self, session_id: Option<String>) -> crate::pathctx::PathCtx {
        let to_root = |raw: Option<&str>| {
            raw.filter(|r| !crate::pathctx::folder::is_unknown(r))
                .map_or(crate::pathctx::Root::Unknown, |r| crate::pathctx::Root::Known(r.to_string()))
        };
        match self {
            HookDirs::Known { cwd, root, .. } => {
                crate::pathctx::PathCtx::new(Some(cwd.as_str().to_string()), to_root(root.as_ref().map(CanonPath::as_str)), session_id)
            }
            HookDirs::Unknown => crate::pathctx::PathCtx::new(Some(UNKNOWN_WORKDIR.to_string()), crate::pathctx::Root::Unknown, session_id),
            HookDirs::Unrooted { cwd, root, .. } => crate::pathctx::PathCtx::new(cwd.clone(), to_root(root.as_deref()), session_id),
        }
    }

    pub fn reported_cwd(&self) -> (Option<String>, bool) {
        match self {
            HookDirs::Known { reported, .. } => (Some(reported.as_str().to_string()), true),
            HookDirs::Unknown => (None, false),
            HookDirs::Unrooted { reported, runs_there, .. } => (reported.clone(), *runs_there),
        }
    }

    pub fn log_dirs(&self) -> (Option<&str>, Option<&str>) {
        match self {
            HookDirs::Known { cwd, root, .. } => (Some(cwd.as_str()), root.as_ref().map(CanonPath::as_str)),
            HookDirs::Unknown => (None, None),
            HookDirs::Unrooted { log_cwd, log_root, .. } => (log_cwd.as_deref(), log_root.as_deref()),
        }
    }

    pub fn accepted_cwd(&self) -> Option<&CanonPath> {
        match self {
            HookDirs::Known { cwd, .. } => Some(cwd),
            HookDirs::Unknown | HookDirs::Unrooted { .. } => None,
        }
    }

    pub fn is_confined_unknown(&self) -> bool {
        matches!(self, HookDirs::Unknown)
    }
}

/// Decide the working directory, project root, reported cwd, and log directories once for a hook
/// invocation. Every hook consumer reads its result. The exception is the project-file search,
/// which reads the envelope's root.
pub fn hook_dirs(format: &dyn HookFormat, input: &HookInput, explicit_root: Option<&str>) -> HookDirs {
    match explicit_root {
        Some(raw_root) => explicit_hook_dirs(format, input, raw_root),
        None => unrooted_hook_dirs(format, input),
    }
}

fn explicit_hook_dirs(format: &dyn HookFormat, input: &HookInput, raw_root: &str) -> HookDirs {
    if !format.cwd_is_the_commands() || !crate::engine::resolve::regions::is_explicit_workspace_root(raw_root) {
        return HookDirs::Unknown;
    }
    let Some(canon_root) = CanonPath::resolve_dir(raw_root) else {
        return HookDirs::Unknown;
    };
    if !crate::engine::resolve::regions::is_explicit_workspace_root(canon_root.as_str()) {
        return HookDirs::Unknown;
    }
    let Some(raw_cwd) = input.cwd.as_deref() else {
        return HookDirs::Unknown;
    };
    let Some(canon_cwd) = CanonPath::resolve_dir(raw_cwd) else {
        return HookDirs::Unknown;
    };
    if !explicit_cwd_in_root(raw_cwd, &canon_cwd, raw_root, &canon_root, input.cwd_declared) {
        return HookDirs::Unknown;
    }
    HookDirs::Known { cwd: canon_cwd.clone(), root: Some(canon_root), reported: canon_cwd }
}

fn relative_tail<'a>(path: &'a Spelled, root: &str) -> Option<&'a str> {
    path.after(&Spelled::of(root)).map(|rest| rest.trim_matches('/'))
}

fn tail_has_protected_dir(tail: &str) -> bool {
    tail.split('/')
        .filter(|part| !part.is_empty())
        .any(|part| part.starts_with('.') || crate::engine::resolve::regions::metadata::is_hooks_root_component(part))
}

fn explicit_cwd_in_root(raw_cwd: &str, canon_cwd: &CanonPath, raw_root: &str, canon_root: &CanonPath, cwd_declared: bool) -> bool {
    let cwd_named = Spelled::of(canon_cwd.as_str());
    let Some(canon_tail) = relative_tail(&cwd_named, canon_root.as_str()) else {
        return false;
    };
    let Some(lex_cwd) = crate::pathctx::join_cwd(None, raw_cwd).map(|dir| Spelled::of(&dir)) else {
        return false;
    };
    let Some(lex_root) = crate::pathctx::join_cwd(None, raw_root) else {
        return false;
    };
    let Some(lex_tail) = relative_tail(&lex_cwd, canon_root.as_str()).or_else(|| relative_tail(&lex_cwd, &lex_root)) else {
        return false;
    };
    if tail_has_protected_dir(canon_tail) || tail_has_protected_dir(lex_tail) {
        return false;
    }
    if crate::engine::resolve::regions::protection_covers(canon_cwd.as_str())
        || crate::engine::resolve::regions::protection_covers(lex_cwd.as_str())
    {
        return false;
    }
    project_root_beside(cwd_declared, canon_cwd.as_str(), Some(canon_root.as_str().to_string())) == canon_root.as_str()
}

fn unrooted_hook_dirs(format: &dyn HookFormat, input: &HookInput) -> HookDirs {
    use crate::engine::resolve::regions::WorkspaceRoot;
    let named_root = input.root.as_deref();
    let (valid_root, dropped, climbed_link_root) = match named_root {
        None => (None, false, false),
        Some(root) => match crate::engine::resolve::regions::workspace_root_status(root) {
            WorkspaceRoot::Accepted => (Some(root.to_string()), false, false),
            WorkspaceRoot::LinkClimbed => (None, true, true),
            WorkspaceRoot::Rejected => (None, true, false),
        },
    };
    let valid_cwd = input
        .cwd
        .as_deref()
        .filter(|cwd| crate::engine::resolve::regions::is_workspace_root(cwd))
        .map(str::to_string);
    let (ctx_cwd, ctx_root) = if !format.cwd_is_the_commands() {
        // The command does not run in the envelope cwd, so the cwd is the unknown folder.
        // A usable root is the project. No root named adopts a workspace cwd, or the unknown
        // folder when the cwd is not one. A dropped root is the unknown folder either way.
        let root =
            if dropped { UNKNOWN_WORKDIR.to_string() } else { valid_root.or(valid_cwd).unwrap_or_else(|| UNKNOWN_WORKDIR.to_string()) };
        (Some(UNKNOWN_WORKDIR.to_string()), Some(root))
    } else {
        match (&input.cwd, &valid_cwd) {
            (Some(_), Some(cwd)) if dropped => {
                // The cwd is a workspace and the named root was dropped. The command runs in
                // that cwd. The project is the unknown folder, not the cwd.
                (Some(cwd.clone()), Some(UNKNOWN_WORKDIR.to_string()))
            }
            (Some(_), Some(cwd)) => {
                // A usable root beside this workspace cwd: a declared cwd outside the root drops
                // it, and one inside keeps it. No root named adopts the cwd.
                let root = project_root_beside(input.cwd_declared, cwd, valid_root);
                (Some(cwd.clone()), Some(root))
            }
            (Some(raw), None) if valid_root.is_none() && !climbed_link_root && is_a_plain_folder(raw) => {
                // No usable root (and not refused for climbing through a link), and the cwd is an
                // ordinary folder. The command runs there. Absent and older-dropped roots keep
                // this answer; a root refused for climbing through a link leads to the unknown folder.
                (Some(raw.clone()), Some(UNKNOWN_WORKDIR.to_string()))
            }
            (Some(raw), None) => {
                // The cwd is not a workspace and not an ordinary folder. The command runs in
                // the unknown folder. A usable root is kept when the cwd is the unknown
                // sentinel, unless the envelope's own folder is one the model picked away from it.
                // A dropped root is not a usable root, so it is not kept.
                let root = if dropped || input.cwd_declared {
                    UNKNOWN_WORKDIR.to_string()
                } else {
                    (raw == UNKNOWN_WORKDIR)
                        .then_some(valid_root)
                        .flatten()
                        .unwrap_or_else(|| UNKNOWN_WORKDIR.to_string())
                };
                (Some(UNKNOWN_WORKDIR.to_string()), Some(root))
            }
            (None, _) => {
                // No cwd was given. A usable root stays the project and the cwd stays absent.
                // A dropped root and no root named both leave the unknown folder: there is no
                // cwd to adopt and no usable project to keep.
                match valid_root {
                    Some(root) => (None, Some(root)),
                    None => (Some(UNKNOWN_WORKDIR.to_string()), Some(UNKNOWN_WORKDIR.to_string())),
                }
            }
        }
    };
    let cwd_unplaced = input.cwd.as_deref() == Some(UNKNOWN_WORKDIR);
    let (reported, runs_there) = match (cwd_unplaced, &input.root) {
        (true, Some(root)) => (Some(root.clone()), false),
        _ => (input.cwd.clone(), format.cwd_is_the_commands()),
    };
    HookDirs::Unrooted { cwd: ctx_cwd, root: ctx_root, reported, runs_there, log_cwd: input.cwd.clone(), log_root: input.root.clone() }
}

fn is_a_plain_folder(dir: &str) -> bool {
    let plain = |d: &str| {
        d.starts_with('/')
            && d != "/"
            && !d.contains('$')
            && !d.contains("__SAFE_CHAINS_")
            && d.split('/').all(|part| part != "." && part != "..")
            && !crate::engine::resolve::regions::names_a_secret_text(d)
    };
    plain(dir) && std::fs::canonicalize(dir).is_ok_and(|real| real.is_dir() && real.to_str().is_some_and(plain))
}

/// The directory a command runs in when the call can name one (`Cwd`, `dir_path`, `directory`)
/// beside the cwd the harness reports, and whether that directory replaces the reported one.
/// A call that names none runs in the reported folder. One that names an absolute folder runs
/// there; the bool is true when that folder is not the one the harness reported, so a model-chosen
/// directory never becomes the project root. Anything else (a relative or empty name) is a
/// directory the hook cannot place, so the command is judged in the unknown folder.
pub(crate) fn declared_cwd(reported: Option<String>, declared: Option<&str>) -> (Option<String>, bool) {
    match declared {
        None => (reported, false),
        Some(dir) if dir.starts_with('/') => (Some(dir.to_string()), reported.as_deref() != Some(dir)),
        Some(_) => (Some(UNKNOWN_WORKDIR.to_string()), true),
    }
}

pub(super) fn envelope_dirs(
    root: Option<String>,
    reported: Option<String>,
    reported_source: CwdSource,
    declared: Option<&str>,
) -> HookEnvelopeDirs {
    let empty_reported = reported.as_deref() == Some("");
    let top_level = reported.filter(|folder| !folder.is_empty());
    let (cwd, mut cwd_declared) = declared_cwd(top_level.clone().or_else(|| Some(UNKNOWN_WORKDIR.to_string())), declared);
    if let Some(dir) = declared {
        if let Some(root_dir) = root.as_deref()
            && dir.starts_with('/')
            && !super::codex::is_the_root(root_dir, dir)
        {
            cwd_declared = true;
        }
        return HookEnvelopeDirs { cwd, cwd_declared, root };
    }
    cwd_declared |= empty_reported;
    if reported_source == CwdSource::Model
        && let (Some(root_dir), Some(folder)) = (root.as_deref(), top_level.as_deref())
        && folder.starts_with('/')
        && folder != UNKNOWN_WORKDIR
        && !super::codex::is_the_root(root_dir, folder)
    {
        cwd_declared = true;
    }
    HookEnvelopeDirs { cwd, cwd_declared, root }
}

/// The project while a command runs in `cwd`. A directory the model named that is not inside the
/// project is where the writes and the code land, so the project stops being the root. A named
/// directory inside the project keeps it. The directory the harness reported keeps it too.
pub(crate) fn project_root_beside(cwd_declared: bool, cwd: &str, project: Option<String>) -> String {
    let placed = crate::pathctx::placed_literal_directory(cwd);
    let inside = project
        .as_deref()
        .is_some_and(|root| directory_holds(&placed, &crate::pathctx::physical_directory(root)));
    if cwd_declared && !inside { UNKNOWN_WORKDIR.to_string() } else { project.unwrap_or_else(|| cwd.to_string()) }
}

fn directory_holds(dir: &str, root: &str) -> bool {
    !root.is_empty() && root != "/" && crate::engine::resolve::regions::holds(root, dir)
}

#[cfg(test)]
mod tests {
    use super::super::Target;
    use super::*;

    proptest::proptest! {
        #[test]
        fn a_named_directory_is_used_only_when_absolute_and_otherwise_unknown(dir in ".{0,24}", reported in "/[a-z]{1,8}") {
            let (got, declared_it) = declared_cwd(Some(reported.clone()), Some(&dir));
            let absolute = dir.starts_with('/');
            let expected = if absolute { dir.clone() } else { UNKNOWN_WORKDIR.to_string() };
            proptest::prop_assert_eq!(got, Some(expected));
            proptest::prop_assert_eq!(declared_it, !absolute || dir != reported);
            proptest::prop_assert_eq!(declared_cwd(Some(reported.clone()), None), (Some(reported), false));
        }

        #[test]
        fn envelope_dirs_separates_model_and_harness_folders(
            top in proptest::option::of(".{0,20}"),
            arg in proptest::option::of(".{0,20}"),
            from_model in proptest::bool::ANY,
        ) {
            let source = if from_model { CwdSource::Model } else { CwdSource::Harness };
            let dirs = envelope_dirs(Some("/w".to_string()), top.clone(), source, arg.as_deref());
            proptest::prop_assert_eq!(dirs.root.as_deref(), Some("/w"));
            let top_clean = top.as_deref().filter(|folder| !folder.is_empty());
            match arg.as_deref() {
                Some(dir) if dir.starts_with('/') => {
                    proptest::prop_assert_eq!(dirs.cwd.as_deref(), Some(dir));
                    let expected_declared = top_clean.unwrap_or(UNKNOWN_WORKDIR) != dir || !super::super::codex::is_the_root("/w", dir);
                    proptest::prop_assert_eq!(dirs.cwd_declared, expected_declared);
                }
                Some(_) => {
                    proptest::prop_assert_eq!(dirs.cwd.as_deref(), Some(UNKNOWN_WORKDIR));
                    proptest::prop_assert!(dirs.cwd_declared);
                }
                None => {
                    proptest::prop_assert_eq!(dirs.cwd.as_deref(), Some(top_clean.unwrap_or(UNKNOWN_WORKDIR)));
                    let expected_declared = top.as_deref() == Some("")
                        || (from_model
                            && top_clean.is_some_and(|folder| {
                                folder.starts_with('/') && folder != UNKNOWN_WORKDIR && !super::super::codex::is_the_root("/w", folder)
                            }));
                    proptest::prop_assert_eq!(dirs.cwd_declared, expected_declared);
                }
            }
        }

        #[test]
        fn explicit_root_rejects_any_non_directory_or_out_of_root_cwd_to_unknown(
            bad in "(\\.\\./[a-z]{1,8}|[a-z]{1,8}|/[a-z]{1,8}/\\$[A-Z]+|/nonexistent/[a-z]{1,8})"
        ) {
            let base = tempfile::tempdir().expect("tempdir");
            let ws = base.path().join(".purview/upkeep/p7842-prop/workspace");
            std::fs::create_dir_all(&ws).expect("mkdir ws");
            let ws_str = ws.to_str().expect("utf8");
            let fmt = super::super::agy::AntigravityTarget.hook_format().expect("agy format");
            let input = HookInput::new(
                "ls".into(),
                HookEnvelopeDirs { cwd: Some(bad), cwd_declared: false, root: Some(ws_str.to_string()) },
                None,
                None,
            );
            proptest::prop_assert_eq!(hook_dirs(fmt, &input, Some(ws_str)), HookDirs::Unknown);
        }
    }

    #[test]
    fn a_named_directory_outside_the_project_drops_the_project_root() {
        let project = Some("/projects/app".to_string());
        let unknown = UNKNOWN_WORKDIR.to_string();
        assert_eq!(project_root_beside(true, "/projects/other", project.clone()), unknown);
        assert_eq!(project_root_beside(true, "/projects/app-extra", project.clone()), unknown);
        assert_eq!(project_root_beside(true, "/projects/app", project.clone()), "/projects/app");
        assert_eq!(project_root_beside(true, "/projects/app/", project.clone()), "/projects/app");
        assert_eq!(project_root_beside(true, "/projects/app/src", project.clone()), "/projects/app");
        assert_eq!(project_root_beside(true, "/projects/app/src", Some("/projects/app/".to_string())), "/projects/app/");
        assert_eq!(project_root_beside(false, "/projects/other", project.clone()), "/projects/app");
        assert_eq!(project_root_beside(true, "/projects/other", None), unknown);
        assert_eq!(project_root_beside(false, "/projects/other", None), "/projects/other");
    }

    #[test]
    fn a_named_directory_that_climbs_out_of_the_project_drops_the_project_root() {
        let project = Some("/projects/app".to_string());
        let unknown = UNKNOWN_WORKDIR.to_string();
        assert_eq!(project_root_beside(true, "/projects/app/../other", project.clone()), unknown);
        assert_eq!(project_root_beside(true, "/projects/app/src/../lib", project), "/projects/app");
    }

    #[test]
    fn a_named_link_to_another_workspace_drops_the_project_root() {
        let base = tempfile::tempdir().expect("tempdir");
        let app = base.path().join("app");
        let other = base.path().join("other");
        std::fs::create_dir(&app).expect("app");
        std::fs::create_dir(&other).expect("other");
        std::fs::create_dir(other.join("sub")).expect("sub");
        std::os::unix::fs::symlink("../other/sub", app.join("lnk")).expect("link");
        let app_text = app.to_str().expect("utf-8 app");
        let link_text = app.join("lnk").to_str().expect("utf-8 link").to_string();
        assert_eq!(project_root_beside(true, &link_text, Some(app_text.to_string())), UNKNOWN_WORKDIR.to_string());
        let climbed = app.join("lnk").join("..");
        let climbed_text = climbed.to_str().expect("utf-8 climbed");
        assert_eq!(project_root_beside(true, climbed_text, Some(app_text.to_string())), UNKNOWN_WORKDIR.to_string());
    }

    #[test]
    fn a_project_reached_through_a_link_keeps_its_root() {
        let base = tempfile::tempdir().expect("tempdir");
        let app = base.path().join("real").join("app");
        std::fs::create_dir_all(app.join("src")).expect("app");
        std::os::unix::fs::symlink("real", base.path().join("lnk")).expect("link");
        let through = base.path().join("lnk").join("app");
        let through_text = through.to_str().expect("utf-8 project").to_string();
        let src_text = through.join("src").to_str().expect("utf-8 src").to_string();
        assert_eq!(project_root_beside(true, &src_text, Some(through_text.clone())), through_text);
    }

    #[test]
    fn hook_dirs_enforces_explicit_root_and_rejects_escapes_missing_unreadable_and_dotdirs() {
        let base = tempfile::tempdir().expect("tempdir");
        let home = base.path().canonicalize().expect("canon home");
        let ws = home.join(".purview/upkeep/test-sc-p7842/workspace");
        let ws_sub = ws.join("crates/foo");
        let dot_dir = ws.join(".jj");
        let agents_dir = ws.join("_agent");
        let other = home.join("projects/test-sc-p7842-other-repo");
        let file = ws.join("Cargo.toml");
        for dir in [&ws, &ws_sub, &dot_dir, &agents_dir, &other] {
            std::fs::create_dir_all(dir).expect("mkdir");
        }
        std::fs::write(&file, "").expect("write file");
        std::os::unix::fs::symlink(&other, ws.join("link_out")).expect("symlink out");
        std::os::unix::fs::symlink(&ws_sub, other.join("link_in")).expect("symlink in");

        let ws_str = ws.to_str().expect("utf8");
        let ws_sub_str = ws_sub.to_str().expect("utf8");
        let other_str = other.to_str().expect("utf8");
        let fmt = super::super::agy::AntigravityTarget.hook_format().expect("agy format");

        let make = |cwd: Option<&str>, root: Option<&str>| {
            HookInput::new(
                "jj commit -m x".into(),
                HookEnvelopeDirs { cwd: cwd.map(str::to_string), cwd_declared: false, root: root.map(str::to_string) },
                None,
                None,
            )
        };

        let unreadable = ws.join("unreadable");
        let missing = ws.join("missing");
        let link_out = ws.join("link_out");
        let link_in = other.join("link_in");
        std::fs::create_dir_all(&unreadable).expect("mkdir unreadable");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(&unreadable).expect("stat").permissions();
            perms.set_mode(0o000);
            std::fs::set_permissions(&unreadable, perms).expect("chmod 000");
        }

        let unreadable_ok = std::fs::read_dir(&unreadable).is_err();
        let file_str = file.to_str().expect("utf8");
        let missing_str = missing.to_str().expect("utf8");
        let dot_str = dot_dir.to_str().expect("utf8");
        let agents_str = agents_dir.to_str().expect("utf8");
        let unreadable_str = unreadable.to_str().expect("utf8");
        let link_out_str = link_out.to_str().expect("utf8");
        let link_in_str = link_in.to_str().expect("utf8");
        let real_home = crate::process_home::var().ok();

        let mut cases: Vec<(&str, Option<&str>)> = vec![
            ("/", Some(ws_sub_str)),
            ("/Users", Some(ws_sub_str)),
            ("/private", Some(ws_sub_str)),
            (file_str, Some(ws_sub_str)),
            (missing_str, Some(ws_sub_str)),
            (ws_str, Some(other_str)),
            (ws_str, None),
            (ws_str, Some(dot_str)),
            (ws_str, Some(agents_str)),
            (ws_str, Some(file_str)),
            (ws_str, Some(missing_str)),
            (ws_str, Some(link_out_str)),
            (ws_str, Some(link_in_str)),
        ];
        if unreadable_ok {
            cases.push((ws_str, Some(unreadable_str)));
        }
        if let Some(ref rh) = real_home {
            cases.push((rh.as_str(), Some(rh.as_str())));
        }

        for (root_arg, cwd_arg) in cases {
            let dirs = hook_dirs(fmt, &make(cwd_arg, Some(other_str)), Some(root_arg));
            assert_eq!(dirs, HookDirs::Unknown, "root={root_arg} cwd={cwd_arg:?}");
            assert_eq!(dirs.reported_cwd(), (None, false));
            assert_eq!(dirs.log_dirs(), (None, None));
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(&unreadable).expect("stat").permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&unreadable, perms).expect("chmod 755");
        }

        let _home = fold_away_other_home(ws_str);
        let dirs = hook_dirs(fmt, &make(Some(ws_sub_str), Some(other_str)), Some(ws_str));
        let expected_ws = CanonPath::resolve_dir(ws_str).expect("canon ws");
        let expected_sub = CanonPath::resolve_dir(ws_sub_str).expect("canon sub");
        assert_eq!(dirs, HookDirs::Known { cwd: expected_sub.clone(), root: Some(expected_ws.clone()), reported: expected_sub.clone() });
        assert_eq!(dirs.log_dirs(), (Some(expected_sub.as_str()), Some(expected_ws.as_str())));
    }

    /// A temp directory under `/Users/<name>` or `/home/<name>` is another person's home when this
    /// process has no matching home, and a working directory there is refused before the checks
    /// below. Folding that prefix to `~` makes the directory this home. Elsewhere the path is
    /// already not someone else's home, and the guard is a no-op.
    #[must_use]
    fn fold_away_other_home(path: &str) -> Option<impl Drop> {
        let home = ["/Users/", "/home/"].iter().find_map(|parent| {
            let user = path.strip_prefix(parent)?.split('/').next().filter(|user| !user.is_empty())?;
            Some(format!("{parent}{user}"))
        });
        home.map(crate::pathctx::enter_home)
    }

    fn spelled(path: &std::path::Path) -> String {
        let canon = path.canonicalize().expect("canonicalize");
        crate::pathctx::system_spelling(canon.to_str().expect("utf8").to_string())
    }

    fn explicit_case(fmt: &dyn HookFormat, root: &str, cwd: &str) -> HookDirs {
        let input = HookInput::new(
            "ls".into(),
            HookEnvelopeDirs { cwd: Some(cwd.to_string()), cwd_declared: false, root: Some(root.to_string()) },
            None,
            None,
        );
        hook_dirs(fmt, &input, Some(root))
    }

    fn known_inside(root: &str, cwd: &str) -> HookDirs {
        let root = CanonPath::resolve_dir(root).expect("root");
        let cwd = CanonPath::resolve_dir(cwd).expect("cwd");
        HookDirs::Known { cwd: cwd.clone(), root: Some(root), reported: cwd }
    }

    /// A harness whose envelope `cwd` is not the directory the command runs in.
    struct CommandsRunElsewhere;

    impl HookFormat for CommandsRunElsewhere {
        fn parse_input(&self, _stdin: &str) -> Result<HookInput, super::super::ParseError> {
            Err(super::super::ParseError::unparseable("unused"))
        }

        fn render_response(&self, _verdict: crate::verdict::Verdict) -> super::super::HookResponse {
            super::super::HookResponse { stdout: String::new(), exit_code: 0 }
        }

        fn decision_pointer(&self) -> &'static str {
            "/decision"
        }

        fn cwd_is_the_commands(&self) -> bool {
            false
        }

        #[cfg(any(test, feature = "test-home"))]
        fn cwd_envelope(&self, _command: &str, _cwd: Option<&serde_json::Value>) -> String {
            String::new()
        }
    }

    /// A relative name, a `$` in the name, and the marker the hook reserves are not directories it
    /// will use, even when a directory of that name exists. A real absolute directory is.
    #[test]
    fn resolve_dir_accepts_only_an_absolute_directory_with_an_ordinary_name() {
        let base = tempfile::tempdir().expect("tempdir");
        let project = base.path().join("project");
        let dollar = base.path().join("price$tag");
        let marker = base.path().join("x__SAFE_CHAINS_y");
        let file = base.path().join("notes.txt");
        std::fs::create_dir_all(&project).expect("project");
        std::fs::create_dir_all(&dollar).expect("dollar");
        std::fs::create_dir_all(&marker).expect("marker");
        std::fs::write(&file, "x").expect("file");
        assert!(std::path::Path::new("src").is_dir(), "cwd must be the package root, where src is a real directory");

        let project_str = project.to_str().expect("utf8");
        let accepted = CanonPath::resolve_dir(project_str).expect("a real directory resolves");
        assert!(accepted.as_str().ends_with("/project"), "{}", accepted.as_str());
        assert!(accepted.as_str().starts_with('/'));

        let missing = base.path().join("missing");
        for raw in [
            "src",
            dollar.to_str().expect("utf8"),
            marker.to_str().expect("utf8"),
            file.to_str().expect("utf8"),
            missing.to_str().expect("utf8"),
            UNKNOWN_WORKDIR,
            crate::pathctx::UNRESOLVED_CWD,
        ] {
            assert_eq!(CanonPath::resolve_dir(raw), None, "{raw}");
        }
    }

    /// Explicit mode needs both a harness whose cwd is where the command runs and a root that is
    /// not spelled as a protected directory. A symlink named `.ssh` is that spelling even when it
    /// points at an ordinary project; the project itself, named plainly, is accepted.
    #[test]
    fn an_explicit_root_rejects_a_misplaced_cwd_and_a_root_spelled_as_a_secret() {
        let base = tempfile::tempdir().expect("tempdir");
        let ws = base.path().join("ws");
        let src = ws.join("src");
        std::fs::create_dir_all(&src).expect("src");
        let link = base.path().join(".ssh");
        std::os::unix::fs::symlink(&ws, &link).expect("symlink");
        let ws_str = ws.to_str().expect("utf8");
        let src_str = src.to_str().expect("utf8");
        let link_str = link.to_str().expect("utf8");
        let agy = super::super::agy::AntigravityTarget.hook_format().expect("agy format");
        let _home = fold_away_other_home(ws_str);

        assert_eq!(explicit_case(agy, ws_str, src_str), known_inside(ws_str, src_str));
        assert_eq!(
            CanonPath::resolve_dir(link_str).expect("symlink resolves").as_str(),
            CanonPath::resolve_dir(ws_str).expect("ws").as_str()
        );
        assert_eq!(explicit_case(agy, link_str, src_str), HookDirs::Unknown, "a root spelled .ssh is not an explicit project");
        assert_eq!(
            explicit_case(&CommandsRunElsewhere, ws_str, src_str),
            HookDirs::Unknown,
            "the command does not run in the envelope cwd"
        );
    }

    /// A hooks directory is rejected on the canonical spelling and on the spelling the envelope
    /// used, including when only one of the two is the hooks name (a link either way).
    #[test]
    fn an_explicit_working_directory_rejects_a_hooks_directory_on_either_spelling() {
        let agy = super::super::agy::AntigravityTarget.hook_format().expect("agy format");

        let canon_side = tempfile::tempdir().expect("tempdir");
        let ws = canon_side.path().join("ws");
        let real = ws.join("_agent");
        let clean = ws.join("src");
        std::fs::create_dir_all(&real).expect("hooks dir");
        std::fs::create_dir_all(&clean).expect("src");
        let via = ws.join("via_hooks");
        std::os::unix::fs::symlink("_agent", &via).expect("link to hooks dir");
        let ws_str = ws.to_str().expect("utf8");
        let via_str = via.to_str().expect("utf8");
        let clean_str = clean.to_str().expect("utf8");
        let _home = fold_away_other_home(ws_str);
        assert!(
            CanonPath::resolve_dir(via_str).expect("via").as_str().ends_with("/_agent"),
            "the link must resolve to the hooks directory"
        );
        assert_eq!(explicit_case(agy, ws_str, clean_str), known_inside(ws_str, clean_str));
        assert_eq!(explicit_case(agy, ws_str, via_str), HookDirs::Unknown);

        let lex_side = tempfile::tempdir().expect("tempdir");
        let ws2 = lex_side.path().join("ws");
        let plain = ws2.join("plain");
        std::fs::create_dir_all(&plain).expect("plain");
        let named = ws2.join("_agent");
        std::os::unix::fs::symlink("plain", &named).expect("hooks name to a plain dir");
        let ws2_str = ws2.to_str().expect("utf8");
        let plain_str = plain.to_str().expect("utf8");
        let named_str = named.to_str().expect("utf8");
        assert!(CanonPath::resolve_dir(named_str).expect("named").as_str().ends_with("/plain"));
        assert_eq!(explicit_case(agy, ws2_str, plain_str), known_inside(ws2_str, plain_str));
        assert_eq!(explicit_case(agy, ws2_str, named_str), HookDirs::Unknown);
    }

    /// `~/go/bin` is a persistence directory. Explicit mode rejects a working directory that lands
    /// there on either spelling: the real `bin` reached through another name, and another
    /// directory reached through a link named `bin`. The plain directory beside it is kept.
    /// The home is a fixture, so this does not open the real `~/go`.
    #[test]
    fn an_explicit_working_directory_rejects_a_persistence_directory_on_either_spelling() {
        let agy = super::super::agy::AntigravityTarget.hook_format().expect("agy format");

        let canon_home = tempfile::tempdir().expect("tempdir");
        let home = spelled(canon_home.path());
        let root = format!("{home}/go");
        let work = format!("{root}/work");
        std::fs::create_dir_all(&work).expect("work");
        std::fs::create_dir_all(format!("{root}/bin/src")).expect("bin");
        std::os::unix::fs::symlink("bin", format!("{root}/via")).expect("via");
        let via_src = format!("{root}/via/src");
        let bin_src = format!("{root}/bin/src");
        assert!(CanonPath::resolve_dir(&via_src).expect("via").as_str().ends_with("/bin/src"), "via must resolve into ~/go/bin");
        let _guard = crate::pathctx::enter_home(home);
        assert_eq!(explicit_case(agy, &root, &work), known_inside(&root, &work), "a plain directory under ~/go stays an explicit project");
        assert_eq!(explicit_case(agy, &root, &bin_src), HookDirs::Unknown, "the real bin directory is persistence");
        assert_eq!(explicit_case(agy, &root, &via_src), HookDirs::Unknown, "a link into ~/go/bin is still bin");
        drop(_guard);

        let lex_home = tempfile::tempdir().expect("tempdir");
        let home = spelled(lex_home.path());
        let root = format!("{home}/go");
        std::fs::create_dir_all(format!("{root}/plain/src")).expect("plain");
        std::os::unix::fs::symlink("plain", format!("{root}/bin")).expect("bin link");
        let plain_src = format!("{root}/plain/src");
        let through_bin = format!("{root}/bin/src");
        assert!(CanonPath::resolve_dir(&through_bin).expect("bin").as_str().ends_with("/plain/src"));
        let _home = crate::pathctx::enter_home(home);
        assert_eq!(explicit_case(agy, &root, &plain_src), known_inside(&root, &plain_src));
        assert_eq!(explicit_case(agy, &root, &through_bin), HookDirs::Unknown, "the envelope spelled this as ~/go/bin");
    }

    /// The unknown working-directory sentinel reports the project the envelope named, and the
    /// command does not run in that project. A placed cwd still reports itself and does run there.
    #[test]
    fn an_unknown_working_directory_reports_the_project_root_and_does_not_run_there() {
        let agy = super::super::agy::AntigravityTarget.hook_format().expect("agy format");
        let make = |cwd: Option<&str>, root: Option<&str>| {
            HookInput::new(
                "ls".into(),
                HookEnvelopeDirs { cwd: cwd.map(str::to_string), cwd_declared: false, root: root.map(str::to_string) },
                None,
                None,
            )
        };
        let unplaced = hook_dirs(agy, &make(Some(UNKNOWN_WORKDIR), Some("/projects/app")), None);
        assert_eq!(unplaced.reported_cwd(), (Some("/projects/app".to_string()), false));
        let placed = hook_dirs(agy, &make(Some("/projects/app"), None), None);
        assert_eq!(placed.reported_cwd(), (Some("/projects/app".to_string()), true));
    }

    /// Without a project root, an ordinary folder is kept as the working directory and the root
    /// stays the unknown folder. A `$`, the reserved marker, a `.` or `..` component, `/`, and a
    /// secret directory are not that folder. A dot name that is not a secret (`.cache`) is.
    #[test]
    fn an_unrooted_plain_folder_is_kept_and_every_other_spelling_is_the_unknown_folder() {
        let base = tempfile::tempdir().expect("tempdir");
        let plain = base.path().join("plainfolder");
        let dollar = base.path().join("price$tag");
        let marker = base.path().join("x__SAFE_CHAINS_y");
        let secret = base.path().join(".ssh");
        let cache = base.path().join(".cache");
        let child = base.path().join("child");
        for dir in [&plain, &dollar, &marker, &secret, &cache, &child] {
            std::fs::create_dir_all(dir).expect("mkdir");
        }
        let plain_str = plain.to_str().expect("utf8").to_string();
        let dot = format!("{}/./plainfolder", base.path().to_str().expect("utf8"));
        let dotdot = format!("{}/child/../plainfolder", base.path().to_str().expect("utf8"));
        assert!(std::path::Path::new(&dot).is_dir() && std::path::Path::new(&dotdot).is_dir(), "the dot spellings must exist");

        let kept = [plain_str.as_str(), cache.to_str().expect("utf8")];
        let rejected = [
            dollar.to_str().expect("utf8"),
            marker.to_str().expect("utf8"),
            secret.to_str().expect("utf8"),
            dot.as_str(),
            dotdot.as_str(),
            "/",
        ];
        let agy = super::super::agy::AntigravityTarget.hook_format().expect("agy format");
        let ctx_of = |raw: &str| {
            let input =
                HookInput::new("ls".into(), HookEnvelopeDirs { cwd: Some(raw.to_string()), cwd_declared: false, root: None }, None, None);
            hook_dirs(agy, &input, None).path_ctx(None)
        };
        for raw in kept {
            let ctx = ctx_of(raw);
            assert_eq!(ctx.test_dirs(), (Some(raw), Some(UNKNOWN_WORKDIR)), "kept {raw}");
        }
        for raw in rejected {
            let ctx = ctx_of(raw);
            assert_eq!(ctx.test_dirs(), (Some(UNKNOWN_WORKDIR), Some(UNKNOWN_WORKDIR)), "rejected {raw}");
        }
    }

    /// The real path must be a directory AND an ordinary spelling. A regular file whose path is
    /// ordinary is not a folder, and a link to a secret directory is a folder whose real path is
    /// not ordinary; each fails one arm of the check on the canonical path.
    #[cfg(unix)]
    #[test]
    fn a_file_or_a_link_to_a_secret_folder_is_not_a_plain_folder() {
        let base = tempfile::tempdir().expect("tempdir");
        let file = base.path().join("plainfile");
        std::fs::write(&file, "x").expect("write");
        let secret = base.path().join(".ssh");
        std::fs::create_dir_all(&secret).expect("mkdir");
        let link = base.path().join("innocent");
        std::os::unix::fs::symlink(&secret, &link).expect("symlink");
        let folder = base.path().join("realfolder");
        std::fs::create_dir_all(&folder).expect("mkdir");

        assert!(is_a_plain_folder(folder.to_str().expect("utf8")), "a real ordinary folder is plain");
        assert!(!is_a_plain_folder(file.to_str().expect("utf8")), "a regular file is not a folder");
        assert!(!is_a_plain_folder(link.to_str().expect("utf8")), "a link to a secret folder is not plain");
    }

    #[test]
    fn f2_a_root_refused_for_climbing_through_a_link_does_not_open_a_scratch_cwd() {
        let base = tempfile::tempdir_in("/Library/Caches").or_else(|_| tempfile::tempdir()).expect("tempdir");
        let home = spelled(base.path()).to_string() + "/home";
        let app = format!("{home}/projects/app");
        let other = format!("{home}/projects/other/sub");
        let deep = format!("{app}/sub/deep");
        for dir in [&app, &other, &deep] {
            std::fs::create_dir_all(dir).expect("mkdir");
        }
        std::os::unix::fs::symlink(&other, format!("{app}/to-other")).expect("link to other");
        std::os::unix::fs::symlink(&deep, format!("{app}/to-deep")).expect("link to deep");
        let beside = spelled(base.path()).to_string() + "/beside-tmp";
        std::fs::create_dir_all(&beside).expect("mkdir beside");
        let scratch = tempfile::Builder::new().prefix("sc-f2-").tempdir_in("/tmp").expect("scratch under /tmp");
        let scratch_s = format!("/tmp/{}", scratch.path().file_name().expect("name").to_str().expect("utf8"));

        let _home = crate::pathctx::enter_home(home.clone());
        let agy = super::super::agy::AntigravityTarget.hook_format().expect("agy format");
        for cwd in [scratch_s.as_str(), beside.as_str()] {
            for bad_root in [format!("{app}/to-other/.."), format!("{app}/to-deep/..")] {
                let input = HookInput::new(
                    "touch new.txt".into(),
                    HookEnvelopeDirs { cwd: Some(cwd.to_string()), cwd_declared: false, root: Some(bad_root.clone()) },
                    None,
                    None,
                );
                let ctx = hook_dirs(agy, &input, None).path_ctx(None);
                let (opened, root) = ctx.test_dirs();
                assert_eq!(opened, Some(UNKNOWN_WORKDIR), "climbed root {bad_root} opened {cwd}");
                assert_eq!(root, Some(UNKNOWN_WORKDIR), "climbed root {bad_root}");
            }
            for older in [None, Some(home.as_str()), Some("/"), Some(cwd)] {
                let input = HookInput::new(
                    "touch new.txt".into(),
                    HookEnvelopeDirs { cwd: Some(cwd.to_string()), cwd_declared: false, root: older.map(str::to_string) },
                    None,
                    None,
                );
                let ctx = hook_dirs(agy, &input, None).path_ctx(None);
                let (opened, root) = ctx.test_dirs();
                assert_eq!(opened, Some(cwd), "older root {older:?} closed {cwd}");
                assert_eq!(root, Some(UNKNOWN_WORKDIR), "older root {older:?}");
            }
        }
    }

    #[test]
    fn macos_system_links_do_not_match_explicit_root_on_linux() {
        let _home = crate::pathctx::enter_home("/home/u".to_string());
        let check = |root: &str, cwd: &str| {
            let canon_root = CanonPath(crate::pathctx::system_spelling(root.to_string()));
            let canon_cwd = CanonPath(crate::pathctx::system_spelling(cwd.to_string()));
            explicit_cwd_in_root(cwd, &canon_cwd, root, &canon_root, false)
        };
        crate::engine::resolve::regions::with_os("macos", || {
            assert!(check("/home/u/projects/app", "/System/Volumes/Data/home/u/projects/app"));
            assert!(check("/tmp/app", "/private/tmp/app"));
        });
        crate::engine::resolve::regions::with_os("linux", || {
            assert!(!check("/home/u/projects/app", "/System/Volumes/Data/home/u/projects/app"));
            assert!(!check("/tmp/app", "/private/tmp/app"));
            assert!(check("/home/u/projects/app", "/home/u/projects/app"));
            assert!(check("/System/Volumes/Data/home/u/projects/app", "/System/Volumes/Data/home/u/projects/app"));
            assert!(check("/tmp/app", "/tmp/app"));
            assert!(check("/private/tmp/app", "/private/tmp/app"));
        });
    }
}
