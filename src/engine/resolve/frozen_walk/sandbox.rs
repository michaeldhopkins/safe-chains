//! Where a walk may go: what counts as outside the sandbox, and what a link target may be.

use super::is_frozen;

pub(super) fn outside_sandbox(base: &str) -> bool {
    let placed = crate::pathctx::on_the_link(|| crate::pathctx::place(&format!("{}/f", base.trim_end_matches('/')), None));
    let judged = placed.judged();
    let canonical = super::super::locus::canonicalize(judged);
    (judged.starts_with('/') || judged.starts_with('~'))
        && (super::super::locus::is_unpinnable(&canonical) || {
            let role = super::super::regions::classify_text(&canonical);
            role.read_locus >= crate::engine::facet::LocalLocus::User && role.write_locus >= crate::engine::facet::LocalLocus::User
        })
}

pub(super) fn clean_in_root(target: &std::path::Path, root: Option<&std::path::Path>) -> bool {
    root.and_then(|r| target.strip_prefix(r).ok())
        .is_some_and(|rel| rel.components().all(|c| c.as_os_str().to_str().is_some_and(|s| !is_frozen(s))))
}
