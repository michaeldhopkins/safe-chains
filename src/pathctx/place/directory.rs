//! Where a folder named by a command or a harness really is on disk.

use super::physical;
use crate::pathctx::UNRESOLVED_CWD;
use crate::pathctx::lexical::{lexical_join, names_no_known_directory};

/// The directory the kernel would open for absolute `path`, or `path` when nothing on it is a link.
pub(crate) fn physical_directory(path: &str) -> String {
    if !path.starts_with('/') {
        return path.to_string();
    }
    physical::resolve_chdir(path).unwrap_or_else(|| path.to_string())
}

/// The directory the kernel would open for `path`, normalized when no link or unresolvable pattern
/// lies along it.
pub(crate) fn placed_literal_directory(path: &str) -> String {
    if !path.starts_with('/') || names_no_known_directory(path) {
        return UNRESOLVED_CWD.to_string();
    }
    physical::resolve_chdir(path).unwrap_or_else(|| lexical_join("/", path))
}
