use crate::engine::facet::LocalLocus;
use crate::engine::resolve::locus::{is_unpinnable, read_locus, write_locus};
use crate::verdict::{SafetyLevel, Verdict};

pub(super) fn config_dir_verdict(value: &str) -> Verdict {
    if in_scratch(value) || !in_a_normal_folder(value) { Verdict::Denied } else { Verdict::Allowed(SafetyLevel::Inert) }
}

pub(crate) fn uv_config_file_verdict(value: &str) -> Verdict {
    if matches!(value.strip_prefix("./").unwrap_or(value), "uv.toml" | "pyproject.toml") {
        crate::engine::resolve::execute_file_verdict(value)
    } else {
        Verdict::Denied
    }
}

pub(super) fn config_file_verdict(value: &str) -> Verdict {
    if in_scratch(value) {
        return Verdict::Denied;
    }
    crate::engine::resolve::execute_file_verdict(value)
}

fn in_a_normal_folder(value: &str) -> bool {
    let Some(abs) = crate::pathctx::join_cwd(None, value) else {
        return false;
    };
    let spelled = crate::engine::resolve::regions::Spelled::of(&abs);
    if crate::engine::resolve::regions::spelled_home().is_some_and(|home| spelled.after(&home).is_some()) {
        return true;
    }
    [abs.clone(), format!("{}/x", abs.trim_end_matches('/'))]
        .iter()
        .all(|p| matches!(read_locus(p), LocalLocus::Worktree | LocalLocus::WorktreeTrusted | LocalLocus::User))
}

pub(super) fn in_scratch(value: &str) -> bool {
    if !value.starts_with('/') && value != "~" && !value.starts_with("~/") {
        return true;
    }
    let Some(abs) = crate::pathctx::join_cwd(None, value) else {
        return true;
    };
    let dir = format!("{}/", abs.trim_end_matches('/'));
    if is_unpinnable(&abs) || crate::pathctx::under_temp(&dir) {
        return true;
    }
    // The root is held as the disk has it, so a path that goes through a link is asked in that form too.
    let mut spellings = vec![crate::pathctx::physical_directory(&abs), abs];
    spellings.extend(spellings.clone().iter().filter_map(|p| spelled_as_the_projects_parent(p)));
    spellings
        .iter()
        .flat_map(|p| [p.clone(), format!("{}/x", p.trim_end_matches('/'))])
        .any(|p| matches!(write_locus(&p), LocalLocus::Temp | LocalLocus::SandboxScope | LocalLocus::Adjacent))
}

fn spelled_as_the_projects_parent(abs: &str) -> Option<String> {
    let crate::pathctx::Root::Known(root) = crate::pathctx::root() else {
        return None;
    };
    let root = crate::pathctx::join_cwd(None, &root)?;
    let (parent, _) = root.trim_end_matches('/').rsplit_once('/')?;
    let head = abs.get(..parent.len())?;
    let rest = abs.get(parent.len()..)?;
    (head.eq_ignore_ascii_case(parent) && (rest.is_empty() || rest.starts_with('/'))).then(|| format!("{parent}{rest}"))
}

#[cfg(test)]
#[path = "config_dir_tests.rs"]
mod tests;

#[cfg(all(test, target_os = "macos"))]
#[path = "config_dir_spelling_tests.rs"]
mod spelling_tests;
