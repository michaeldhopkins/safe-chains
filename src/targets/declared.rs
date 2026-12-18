use super::{HookFormat, HookInput, UNKNOWN_WORKDIR, is_workspace_root};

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

fn explicit_cwd_in_root(cwd: &str, root: &str) -> bool {
    if project_root_beside(true, cwd, Some(root.to_string())) != root {
        return false;
    }
    let Some(placed) = crate::pathctx::join_cwd_chdir(None, cwd) else {
        return false;
    };
    let phys_root = crate::pathctx::physical_directory(root);
    let phys_root = phys_root.trim_end_matches('/');
    let Some(tail) = (if placed == phys_root { Some("") } else { placed.strip_prefix(phys_root).and_then(|s| s.strip_prefix('/')) }) else {
        return false;
    };
    !tail.split('/').any(|part| part.starts_with('.')) && !crate::engine::resolve::regions::protection_covers(&placed)
}

pub fn evaluation_dirs(format: &dyn HookFormat, input: &HookInput) -> (Option<String>, Option<String>) {
    evaluation_dirs_with_root(format, input, None)
}

pub fn evaluation_dirs_with_root(
    format: &dyn HookFormat,
    input: &HookInput,
    explicit_root: Option<&str>,
) -> (Option<String>, Option<String>) {
    let valid_explicit = explicit_root
        .filter(|r| crate::engine::resolve::regions::is_explicit_workspace_root(r))
        .map(str::to_string);
    // An explicit --root is authoritative: never fall back to or widen from envelope fields when it is set.
    let valid_root = if explicit_root.is_some() {
        valid_explicit.clone()
    } else {
        input.root.as_deref().filter(|r| is_workspace_root(r)).map(str::to_string)
    };
    let valid_cwd = input
        .cwd
        .as_deref()
        .filter(|c| {
            if explicit_root.is_some() {
                valid_explicit.as_deref().is_some_and(|r| explicit_cwd_in_root(c, r))
            } else {
                is_workspace_root(c)
            }
        })
        .map(str::to_string);
    if !format.cwd_is_the_commands() {
        let root = valid_root.or(valid_cwd).unwrap_or_else(|| UNKNOWN_WORKDIR.to_string());
        return (Some(UNKNOWN_WORKDIR.to_string()), Some(root));
    }
    match (&input.cwd, valid_cwd) {
        (Some(_), Some(cwd)) => {
            let root = project_root_beside(input.cwd_declared, &cwd, valid_root);
            (Some(cwd), Some(root))
        }
        (Some(raw), None) if explicit_root.is_none() && valid_root.is_none() && is_a_plain_folder(raw) => {
            (Some(raw.clone()), Some(UNKNOWN_WORKDIR.to_string()))
        }
        (Some(raw), None) => {
            let root = (raw == UNKNOWN_WORKDIR)
                .then_some(valid_root)
                .flatten()
                .unwrap_or_else(|| UNKNOWN_WORKDIR.to_string());
            (Some(UNKNOWN_WORKDIR.to_string()), Some(root))
        }
        (None, _) => match valid_root {
            Some(root) if explicit_root.is_some() => (Some(UNKNOWN_WORKDIR.to_string()), Some(root)),
            Some(root) => (None, Some(root)),
            None => (Some(UNKNOWN_WORKDIR.to_string()), Some(UNKNOWN_WORKDIR.to_string())),
        },
    }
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
        // `..` climbs from the link's target (`other`), not from the link's parent (`app`).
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
    fn explicit_root_never_falls_back_to_or_widens_from_envelope_fields() {
        let home = crate::process_home::var().expect("HOME");
        let ws = format!("{home}/.purview/upkeep/test-sc-p7842/workspace");
        let ws_sub = format!("{ws}/crates/foo");
        let other = format!("{home}/projects/test-sc-p7842-other-repo");

        use super::super::Target;
        let fmt = super::super::agy::AntigravityTarget.hook_format().expect("agy format");

        // Invalid explicit --root must fail closed to UNKNOWN_WORKDIR even if envelope names ~/projects/other-repo.
        let input = HookInput {
            command: "jj commit -m x".into(),
            cwd: Some(other.clone()),
            cwd_declared: false,
            root: Some(other.clone()),
            session_id: None,
            permission_mode: None,
        };
        assert_eq!(evaluation_dirs_with_root(fmt, &input, Some(&home)), (Some(UNKNOWN_WORKDIR.into()), Some(UNKNOWN_WORKDIR.into())),);
        let no_cwd = HookInput {
            command: "jj commit -m x".into(),
            cwd: None,
            cwd_declared: false,
            root: Some(other),
            session_id: None,
            permission_mode: None,
        };
        assert_eq!(evaluation_dirs_with_root(fmt, &no_cwd, Some(&home)), (Some(UNKNOWN_WORKDIR.into()), Some(UNKNOWN_WORKDIR.into())),);

        // Valid explicit --root accepts subdirs inside the root and rejects envelope cwd in another ~/projects repo.
        assert_eq!(evaluation_dirs_with_root(fmt, &input, Some(&ws)), (Some(UNKNOWN_WORKDIR.into()), Some(UNKNOWN_WORKDIR.into())),);
        let no_cwd_valid_root = HookInput {
            command: input.command.clone(),
            cwd: None,
            cwd_declared: false,
            root: input.root.clone(),
            session_id: None,
            permission_mode: None,
        };
        assert_eq!(evaluation_dirs_with_root(fmt, &no_cwd_valid_root, Some(&ws)), (Some(UNKNOWN_WORKDIR.into()), Some(ws.clone())),);
        let inside = HookInput { cwd: Some(ws_sub.clone()), root: None, ..input };
        assert_eq!(evaluation_dirs_with_root(fmt, &inside, Some(&ws)), (Some(ws_sub), Some(ws)),);
    }
}
