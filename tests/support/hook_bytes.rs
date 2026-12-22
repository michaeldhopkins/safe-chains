//! Spawning the binary in hook mode with arbitrary stdin bytes (not necessarily UTF-8).
//! Kept separate from `hooks.rs` so test binaries that only send raw bytes do not carry unused
//! `&str` helpers.

use std::io::Write;
use std::process::{Command, Stdio};

pub fn run_hook_bytes(args: &[&str], stdin_payload: &[u8]) -> (String, String, i32) {
    let base = std::fs::canonicalize(std::env::var_os("TMPDIR").unwrap_or_else(|| "/tmp".into())).expect("temp dir");
    let home = tempfile::Builder::new().tempdir_in(base).expect("tempdir");
    let mut child = Command::new(env!("CARGO_BIN_EXE_safe-chains"))
        .args(args)
        .env("HOME", home.path())
        .env_remove("XDG_CONFIG_HOME")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn safe-chains");
    match child.stdin.as_mut().expect("stdin was piped").write_all(stdin_payload) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => {}
        Err(e) => panic!("write to safe-chains stdin failed: {e}"),
    }
    let out = child.wait_with_output().expect("wait");
    (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned(), out.status.code().unwrap_or(-1))
}
