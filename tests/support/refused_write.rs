//! The one write every real-program test expects the hook not to approve, and the fake home it is
//! aimed at. Shared so the tools' tests cannot drift apart.

use std::path::{Path, PathBuf};

/// The top of the fake home: not the project, not a project beside it, and not scratch.
pub const REFUSED_WRITE: &str = "mkdir ~/outside-ran";

pub fn refused_write_ran(home: &Path) -> bool {
    home.join("outside-ran").exists()
}

/// A fake home under the build folder. A home under a temporary folder would make the refused write
/// a scratch write, which the hook approves. The name is short because some tools put a socket under
/// their home.
pub fn fake_home() -> (tempfile::TempDir, PathBuf) {
    let base = std::fs::canonicalize(env!("CARGO_TARGET_TMPDIR")).expect("build folder");
    assert!(
        ["/tmp", "/private", "/var"].iter().all(|temporary| !base.starts_with(temporary)),
        "build outside the temporary folders to run this test, not in {}",
        base.display()
    );
    let dir = tempfile::Builder::new().prefix("h").tempdir_in(base).expect("fake home");
    let path = dir.path().to_path_buf();
    (dir, path)
}
