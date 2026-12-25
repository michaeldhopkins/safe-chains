//! Whether ack's own configuration turns on `--follow`. Unless told `--noenv`, ack reads options
//! from `/etc/ackrc`, the user's `$ACKRC` or `~/.ackrc`, a project `.ackrc` found from the working
//! directory upward, and `ACK_OPTIONS`, all before its command line.

use std::io::Read;
use std::path::{Path, PathBuf};

pub(super) fn follows() -> bool {
    let env = |name: &str| {
        let value = if name == "HOME" { crate::process_home::var_os() } else { std::env::var_os(name) };
        value.filter(|value| !value.is_empty())
    };
    if env("ACK_OPTIONS").is_some_and(|options| options.to_string_lossy().split_whitespace().any(says_follow)) {
        return true;
    }
    let mut files = vec![PathBuf::from("/etc/ackrc")];
    files.extend(env("ACKRC").map(PathBuf::from));
    files.extend(env("HOME").map(|home| Path::new(&home).join(".ackrc")));
    let Some(cwd) = crate::pathctx::cwd() else { return true };
    files.extend(Path::new(&cwd).ancestors().flat_map(|dir| [dir.join(".ackrc"), dir.join("_ackrc")]));
    files.iter().any(|file| file_follows(file))
}

/// The largest configuration read. A real one is a few lines.
const LIMIT: u64 = 1 << 20;

/// A file that exists but cannot be read may say anything, so it counts as following. So does one
/// that is not a regular file, since opening a pipe waits for a writer, or one over [`LIMIT`].
fn file_follows(file: &Path) -> bool {
    match read_bounded(file) {
        Ok(Some(text)) => text.lines().map(str::trim).any(says_follow),
        Ok(None) => true,
        Err(error) => error.kind() != std::io::ErrorKind::NotFound,
    }
}

fn read_bounded(file: &Path) -> std::io::Result<Option<String>> {
    if !std::fs::metadata(file)?.is_file() {
        return Ok(None);
    }
    let mut text = String::new();
    std::fs::File::open(file)?.take(LIMIT + 1).read_to_string(&mut text)?;
    Ok((text.len() as u64 <= LIMIT).then_some(text))
}

/// ack takes any unambiguous abbreviation of a long option, so `--fo` and `--foll` are `--follow`.
fn says_follow(word: &str) -> bool {
    let name = word.strip_prefix("--").map(|body| body.split('=').next().unwrap_or(body));
    name.is_some_and(|name| name.len() >= 2 && "follow".starts_with(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_follow_option_in_a_readable_file_follows() {
        let dir = tempfile::tempdir().expect("scratch");
        let write = |name: &str, text: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, text).expect("rc");
            path
        };
        assert!(file_follows(&write("long", "--follow\n")));
        assert!(file_follows(&write("abbreviated", "# c\n  --fol\n")));
        assert!(!file_follows(&write("plain", "--smart-case\n--nofollow\n--fx\n")));
        assert!(!file_follows(&dir.path().join("missing")));
        assert!(file_follows(dir.path()));
        assert!(!says_follow("-f") && !says_follow("--f") && !says_follow("--follows"));
    }

    #[test]
    #[cfg(unix)]
    fn a_file_that_would_hang_or_fill_memory_is_not_read() {
        let dir = tempfile::tempdir().expect("scratch");
        let pipe = dir.path().join("pipe");
        assert!(std::process::Command::new("mkfifo").arg(&pipe).status().expect("mkfifo").success());
        let (sent, got) = std::sync::mpsc::channel();
        std::thread::spawn(move || sent.send(file_follows(&pipe)));
        assert_eq!(got.recv_timeout(std::time::Duration::from_secs(5)), Ok(true), "reading a pipe waits for a writer");

        let big = dir.path().join("big");
        let limit = 1 << 20;
        std::fs::write(&big, "x\n".repeat(limit)).expect("big");
        assert!(file_follows(&big));
        std::fs::write(&big, "x\n".repeat(limit / 2)).expect("at the limit");
        assert!(!file_follows(&big));
    }
}
