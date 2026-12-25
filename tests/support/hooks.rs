//! Spawning the binary in hook mode, shared by the hook integration tests.
//!
//! Pulled out of `integration_hooks.rs` when the file-length gate went in: that file is pinned, so
//! new code goes elsewhere — and the spawn plumbing was never what that file is about.
//!
//! In `tests/support/` rather than `tests/`, because cargo builds every top-level `tests/*.rs` as
//! its own test binary and a helper module is not a test.

use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_safe-chains")
}

/// A temporary folder spelled the way the kernel does (`/private/var/...`, not `/var/...`): the hook
/// takes the workspace root from its own working directory, so a home spelled another way would not
/// contain it.
pub fn canonical_tempdir() -> tempfile::TempDir {
    let base = std::fs::canonicalize(std::env::var_os("TMPDIR").unwrap_or_else(|| "/tmp".into())).expect("temp dir");
    tempfile::Builder::new().tempdir_in(base).expect("tempdir")
}

/// Run the binary with `args`, piping `stdin_payload` in. Returns (stdout, stderr, exit code).
///
/// The process's working directory is `dir` when given: Codex runs its hooks in the turn folder,
/// and the hook takes the workspace root from it. `HOME` is `home` when given, else a fresh bare
/// temporary directory that drops when this call returns (never the ambient home, and never a
/// static `TempDir` that leaks in `$TMPDIR`).
pub fn run_hook_in(
    args: &[&str],
    stdin_payload: &str,
    dir: Option<&std::path::Path>,
    home: Option<&std::path::Path>,
) -> (String, String, i32) {
    let owned;
    let home = match home {
        Some(home) => home,
        None => {
            owned = canonical_tempdir();
            owned.path()
        }
    };
    let mut command = Command::new(binary());
    if let Some(dir) = dir {
        command.current_dir(dir);
    }
    let child = command
        .args(args)
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("CLAUDE_PROJECT_DIR")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn safe-chains");
    finish(child, stdin_payload.as_bytes())
}

const ANSWER_LIMIT: Duration = Duration::from_secs(20);

/// Sends `stdin` and waits for the answer. A child that gives none in [`ANSWER_LIMIT`] is stopped
/// and the test fails, so a hook that hangs cannot hang the suite.
pub fn finish(mut child: Child, stdin: &[u8]) -> (String, String, i32) {
    let mut input = child.stdin.take().expect("stdin was piped");
    let sent = stdin.to_vec();
    // Error paths exit before reading stdin, which races with the write, so its result is ignored.
    let writer = std::thread::spawn(move || input.write_all(&sent));
    // Both pipes are drained on threads, so a full pipe cannot look like a hang.
    let stdout = drain(child.stdout.take().expect("stdout was piped"));
    let stderr = drain(child.stderr.take().expect("stderr was piped"));
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().expect("wait") {
            break status;
        }
        if started.elapsed() > ANSWER_LIMIT {
            let _ = child.kill();
            let _ = child.wait();
            panic!("safe-chains did not answer within {ANSWER_LIMIT:?}");
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let _ = writer.join();
    let text = |reader: JoinHandle<Vec<u8>>| String::from_utf8_lossy(&reader.join().expect("read the answer")).into_owned();
    (text(stdout), text(stderr), status.code().unwrap_or(-1))
}

fn drain(mut pipe: impl Read + Send + 'static) -> JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.read_to_end(&mut bytes);
        bytes
    })
}
