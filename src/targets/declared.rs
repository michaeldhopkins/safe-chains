use super::{HookFormat, UNKNOWN_WORKDIR, is_workspace_root};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanonPath(String);

impl CanonPath {
    /// Canonicalize an existing, readable directory on disk at the hook boundary.
    pub fn resolve_dir(raw: &str) -> Option<Self> {
        if !raw.starts_with('/')
            || raw == UNKNOWN_WORKDIR
            || raw == crate::pathctx::UNRESOLVED_CWD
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
        Some(Self(crate::pathctx::system_spelling(text.to_string())))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

pub(super) struct HookEnvelopeDirs {
    pub(super) cwd: Option<String>,
    pub(super) cwd_declared: bool,
    pub(super) root: Option<String>,
}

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
}

impl HookInput {
    pub(super) fn new(command: String, dirs: HookEnvelopeDirs, session_id: Option<String>, permission_mode: Option<String>) -> Self {
        Self { command, cwd: dirs.cwd, cwd_declared: dirs.cwd_declared, root: dirs.root, session_id, permission_mode }
    }

    pub fn for_command(command: String) -> Self {
        Self { command, cwd: None, cwd_declared: false, root: None, session_id: None, permission_mode: None }
    }

    #[cfg(test)]
    pub(super) fn raw_cwd(&self) -> Option<&str> {
        self.cwd.as_deref()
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
        match self {
            HookDirs::Known { cwd, root, .. } => crate::pathctx::PathCtx {
                cwd: Some(cwd.as_str().to_string()),
                root: root.as_ref().map(|r| r.as_str().to_string()),
                session_id,
            },
            HookDirs::Unknown => {
                crate::pathctx::PathCtx { cwd: Some(UNKNOWN_WORKDIR.to_string()), root: Some(UNKNOWN_WORKDIR.to_string()), session_id }
            }
            HookDirs::Unrooted { cwd, root, .. } => crate::pathctx::PathCtx { cwd: cwd.clone(), root: root.clone(), session_id },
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
/// invocation. Every hook consumer reads its result; nothing else reads `HookInput`'s raw dirs.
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

fn relative_tail<'a>(path: &'a str, root: &str) -> Option<&'a str> {
    let root = root.trim_end_matches('/');
    let path = path.trim_end_matches('/');
    if path == root { Some("") } else { path.strip_prefix(root).and_then(|s| s.strip_prefix('/')) }
}

fn tail_has_protected_dir(tail: &str) -> bool {
    tail.split('/')
        .filter(|part| !part.is_empty())
        .any(|part| part.starts_with('.') || crate::engine::resolve::regions::metadata::is_hooks_root_component(part))
}

fn explicit_cwd_in_root(raw_cwd: &str, canon_cwd: &CanonPath, raw_root: &str, canon_root: &CanonPath, cwd_declared: bool) -> bool {
    let Some(canon_tail) = relative_tail(canon_cwd.as_str(), canon_root.as_str()) else {
        return false;
    };
    let Some(lex_cwd) = crate::pathctx::join_cwd(None, raw_cwd).map(crate::pathctx::system_spelling) else {
        return false;
    };
    let Some(lex_root) = crate::pathctx::join_cwd(None, raw_root).map(crate::pathctx::system_spelling) else {
        return false;
    };
    let Some(lex_tail) = relative_tail(&lex_cwd, canon_root.as_str()).or_else(|| relative_tail(&lex_cwd, &lex_root)) else {
        return false;
    };
    if tail_has_protected_dir(canon_tail) || tail_has_protected_dir(lex_tail) {
        return false;
    }
    if crate::engine::resolve::regions::protection_covers(canon_cwd.as_str())
        || crate::engine::resolve::regions::protection_covers(&lex_cwd)
    {
        return false;
    }
    project_root_beside(cwd_declared, canon_cwd.as_str(), Some(canon_root.as_str().to_string())) == canon_root.as_str()
}

fn unrooted_hook_dirs(format: &dyn HookFormat, input: &HookInput) -> HookDirs {
    let valid_root = input.root.as_deref().filter(|r| is_workspace_root(r)).map(str::to_string);
    let valid_cwd = input.cwd.as_deref().filter(|c| is_workspace_root(c)).map(str::to_string);
    let (ctx_cwd, ctx_root) = if !format.cwd_is_the_commands() {
        let root = valid_root.or(valid_cwd).unwrap_or_else(|| UNKNOWN_WORKDIR.to_string());
        (Some(UNKNOWN_WORKDIR.to_string()), Some(root))
    } else {
        match (&input.cwd, valid_cwd) {
            (Some(_), Some(cwd)) => {
                let root = project_root_beside(input.cwd_declared, &cwd, valid_root);
                (Some(cwd), Some(root))
            }
            (Some(raw), None) if valid_root.is_none() && is_a_plain_folder(raw) => (Some(raw.clone()), Some(UNKNOWN_WORKDIR.to_string())),
            (Some(raw), None) => {
                let root = (raw == UNKNOWN_WORKDIR)
                    .then_some(valid_root)
                    .flatten()
                    .unwrap_or_else(|| UNKNOWN_WORKDIR.to_string());
                (Some(UNKNOWN_WORKDIR.to_string()), Some(root))
            }
            (None, _) => match valid_root {
                Some(root) => (None, Some(root)),
                None => (Some(UNKNOWN_WORKDIR.to_string()), Some(UNKNOWN_WORKDIR.to_string())),
            },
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
        Some(_) => (Some(UNKNOWN_WORKDIR.to_string()), false),
    }
}

/// The project while a command runs in `cwd`. A directory the model named that is not inside the
/// project is where the writes and the code land, so the project stops being the root. A named
/// directory inside the project keeps it. The directory the harness reported keeps it too.
pub(crate) fn project_root_beside(cwd_declared: bool, cwd: &str, project: Option<String>) -> String {
    let placed = placed_directory(cwd);
    // Open the root the same way. A project typed through a link still holds a directory that
    // resolves inside it; comparing the typed spelling drops that project.
    let inside = project
        .as_deref()
        .is_some_and(|root| directory_holds(&placed, &crate::pathctx::physical_directory(root)));
    if cwd_declared && !inside { UNKNOWN_WORKDIR.to_string() } else { project.unwrap_or_else(|| cwd.to_string()) }
}

/// The directory `chdir(2)` opens for `cwd`. Folding `..` before the link is followed climbs
/// from the link, and the kernel climbs from the link's target.
fn placed_directory(cwd: &str) -> String {
    crate::pathctx::join_cwd_chdir(None, cwd).unwrap_or_else(|| cwd.to_string())
}

fn directory_holds(dir: &str, root: &str) -> bool {
    let root = root.trim_end_matches('/');
    let dir = dir.trim_end_matches('/');
    !root.is_empty() && (dir == root || dir.starts_with(&format!("{root}/")))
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
            proptest::prop_assert_eq!(declared_it, absolute && dir != reported);
            proptest::prop_assert_eq!(declared_cwd(Some(reported.clone()), None), (Some(reported), false));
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

        let dirs = hook_dirs(fmt, &make(Some(ws_sub_str), Some(other_str)), Some(ws_str));
        let expected_ws = CanonPath::resolve_dir(ws_str).expect("canon ws");
        let expected_sub = CanonPath::resolve_dir(ws_sub_str).expect("canon sub");
        assert_eq!(dirs, HookDirs::Known { cwd: expected_sub.clone(), root: Some(expected_ws.clone()), reported: expected_sub.clone() });
        assert_eq!(dirs.log_dirs(), (Some(expected_sub.as_str()), Some(expected_ws.as_str())));
    }
}
