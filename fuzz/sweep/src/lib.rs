//! `$TMPDIR/sc-fuzz-setup-<pid>` directories left by earlier `setup_merge` processes.
//!
//! libFuzzer exits without running destructors, so the directory created for one run stays behind.
//! The next run removes sibling directories whose pid is not a live process, and never its own.
//! `kill(pid, 0)` failing with `ESRCH` means the pid is gone; `EPERM` means it is alive.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

const SETUP_PREFIX: &str = "sc-fuzz-setup-";

/// Directory this process owns under `parent`.
pub fn setup_root(parent: &Path, pid: u32) -> PathBuf {
    parent.join(format!("{SETUP_PREFIX}{pid}"))
}

/// Remove dead `sc-fuzz-setup-<pid>` directories under `parent`. `own_pid` is never removed.
pub fn remove_dead_setup_dirs(parent: &Path, own_pid: u32) {
    sweep_dead_setup_dirs(parent, own_pid, process_alive);
}

fn sweep_dead_setup_dirs(parent: &Path, own_pid: u32, alive: impl Fn(u32) -> bool) {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let Some(pid) = pid_from_name(&entry.file_name()) else {
            continue;
        };
        if pid == own_pid || alive(pid) {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if !kind.is_dir() {
            continue;
        }
        let _ = std::fs::remove_dir_all(entry.path());
    }
}

fn pid_from_name(name: &OsStr) -> Option<u32> {
    let name = name.to_str()?;
    name.strip_prefix(SETUP_PREFIX)?.parse().ok()
}

/// `kill(pid, 0)` returned `rc` and `errno`. Success and every errno other than `ESRCH` — including
/// `EPERM` — mean the process is alive. Only `ESRCH` means it is gone.
#[cfg(unix)]
fn kill_status_is_alive(rc: i32, errno: Option<i32>) -> bool {
    rc == 0 || errno != Some(libc::ESRCH)
}

#[cfg(unix)]
fn process_alive(pid: u32) -> bool {
    // `kill(0, …)` addresses the calling process group, not pid 0.
    if pid == 0 {
        return true;
    }
    let Ok(pid) = i32::try_from(pid) else {
        return true;
    };
    // SAFETY: signal 0 does not deliver a signal. It only reports whether `pid` exists.
    let rc = unsafe { libc::kill(pid, 0) };
    kill_status_is_alive(rc, std::io::Error::last_os_error().raw_os_error())
}

#[cfg(not(unix))]
fn process_alive(_pid: u32) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::{setup_root, sweep_dead_setup_dirs};
    use std::path::{Path, PathBuf};

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn scratch() -> Scratch {
        let path = std::env::temp_dir().join(format!("setup-sweep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("scratch");
        Scratch(path)
    }

    fn put_dir(path: &Path) {
        std::fs::create_dir(path).expect("dir");
        std::fs::write(path.join("marker"), b"x").expect("marker");
    }

    #[test]
    fn dead_pid_is_removed_and_live_own_and_non_numeric_stay() {
        let scratch = scratch();
        let root = &scratch.0;
        let own = 11u32;
        let live = 22u32;
        let dead = 33u32;
        let dead_file_pid = 44u32;
        put_dir(&setup_root(root, own));
        put_dir(&setup_root(root, live));
        put_dir(&setup_root(root, dead));
        std::fs::write(setup_root(root, dead_file_pid), b"not a directory").expect("file");
        let odd = root.join("sc-fuzz-setup-not-a-pid");
        std::fs::create_dir(&odd).expect("non-numeric");
        let other = root.join("unrelated");
        std::fs::create_dir(&other).expect("unrelated");

        // `own` is not in the live set, so it stays only because it is ours.
        sweep_dead_setup_dirs(root, own, |pid| pid == live);

        assert!(!setup_root(root, dead).exists(), "dead pid directory is removed");
        assert!(setup_root(root, live).join("marker").is_file(), "live pid directory stays");
        assert!(setup_root(root, own).join("marker").is_file(), "this process's directory stays");
        assert!(setup_root(root, dead_file_pid).is_file(), "a non-directory with a dead pid stays");
        assert!(odd.is_dir(), "a non-numeric suffix stays");
        assert!(other.is_dir(), "a name outside the prefix stays");
    }

    #[cfg(unix)]
    #[test]
    fn esrch_means_dead_and_eperm_or_success_means_alive() {
        assert!(!super::kill_status_is_alive(-1, Some(libc::ESRCH)));
        assert!(super::kill_status_is_alive(-1, Some(libc::EPERM)));
        assert!(super::kill_status_is_alive(0, Some(libc::ESRCH)), "a successful kill ignores a stale errno");
        assert!(super::kill_status_is_alive(-1, Some(libc::EINVAL)));
        assert!(super::kill_status_is_alive(-1, None));
    }

    #[cfg(unix)]
    #[test]
    fn this_process_is_alive_and_an_unused_pid_is_not() {
        assert!(super::process_alive(std::process::id()));
        assert!(super::process_alive(0), "pid 0 is not a process id we can prove dead");
        assert!(!super::process_alive(2_147_483_647), "pid i32::MAX is not a live process");
    }
}
