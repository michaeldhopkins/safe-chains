use crate::ReachReason;
use crate::userconfig::Access;

use super::folder_of;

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

pub(super) fn approves_with(command: &str, grants: &[(String, Access)], approved: &dyn Fn(&str) -> bool) -> bool {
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
