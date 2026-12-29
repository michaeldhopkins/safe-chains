//! Whether the person has approved what a project file already holds, asked before anything adds
//! to it.

use std::path::Path;

use crate::registry::custom::{PinMatch, pin_match};

/// Adding to an unapproved file and pinning the result would approve entries the person was never
/// shown.
pub(super) fn needs_trust(project_file: &Path, existing: &[u8], user_source: &str) -> bool {
    match pin_match(project_file, existing, user_source) {
        PinMatch::Current => false,
        PinMatch::Stale => true,
        PinMatch::Absent => !existing.trim_ascii().is_empty(),
    }
}

pub(super) fn not_pinned(shown: &str, dir: &str) -> String {
    format!("`{shown}` is not pinned in ~/.config/safe-chains.toml. Read it, then run `safe-chains trust {dir}`.")
}

pub(super) fn pasteable_folder(dir: &Path) -> String {
    let canonical = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    crate::registry::custom::project_scan::shell_folder(&crate::sanitize_display(&canonical.to_string_lossy()))
}

/// Why `--suggest` offers no pin for this project file, when it does not.
pub fn trust_first(project_file: &Path, existing: &str) -> Option<String> {
    let user_source = super::user_config_path().and_then(|path| super::read_existing(&path)).unwrap_or_default();
    let parent = project_file.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    needs_trust(project_file, existing.as_bytes(), &user_source)
        .then(|| not_pinned(&crate::sanitize_display(&project_file.display().to_string()), &pasteable_folder(parent)))
}
