//! The one write every real-program test expects the hook not to approve, and the fake home it is
//! aimed at. Shared so the tools' tests cannot drift apart.

use std::path::{Path, PathBuf};

/// The top of the fake home: not the project, not a project beside it, and not scratch.
pub const REFUSED_WRITE: &str = "mkdir ~/outside-ran";

pub fn refused_write_ran(home: &Path) -> bool {
    home.join("outside-ran").exists()
}

/// A fake home in the temporary folder, spelled as the kernel does. A tool that walks up from its
/// project for settings must not arrive at this repository or at the real home, which a home under
/// the build folder would. The name is short because some tools put a socket under their home.
pub fn fake_home() -> (tempfile::TempDir, PathBuf) {
    let base = std::fs::canonicalize(std::env::temp_dir()).expect("temporary folder");
    let dir = tempfile::Builder::new().prefix("h").tempdir_in(base).expect("fake home");
    let path = dir.path().to_path_buf();
    (dir, path)
}
