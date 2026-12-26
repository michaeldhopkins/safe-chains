//! The protected places under `~`, for judging a name that no placed path stands behind.

use std::sync::LazyLock;

use super::super::{Matcher, REGIONS};

/// One node under `~`: its segments, whether it pins one file, and whether it shields a secret.
pub(crate) struct HomeNode {
    pub segments: Vec<String>,
    pub exact: bool,
    pub secret: bool,
}

/// Every node under `~`. A relative path that starts with the end of one (`LaunchAgents/x` for
/// `~/Library/LaunchAgents/`, `git/config` for `~/.config/git/`) can be that place whichever folder
/// under home the command runs in, and an exact node's file name (`credentials` from
/// `~/.cargo/credentials`) can be that file.
pub(crate) fn home_nodes() -> &'static [HomeNode] {
    static NODES: LazyLock<Vec<HomeNode>> = LazyLock::new(|| {
        REGIONS
            .nodes
            .iter()
            .filter_map(|n| match &n.matcher {
                Matcher::Exact(p) => p.strip_prefix("~/").map(|p| (p, true, n.role.reads_secret)),
                Matcher::Prefix(p) => p.strip_prefix("~/").map(|p| (p, false, n.role.reads_secret)),
                _ => None,
            })
            .map(|(p, exact, secret)| HomeNode {
                segments: p.split('/').filter(|s| !s.is_empty()).map(str::to_string).collect(),
                exact,
                secret,
            })
            .filter(|n| !n.segments.is_empty())
            .collect()
    });
    &NODES
}
