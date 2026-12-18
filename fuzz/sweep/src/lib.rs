//! `$TMPDIR/sc-fuzz-setup-<pid>-<suffix>` directories left by earlier `setup_merge` processes.
//!
//! libFuzzer exits without running destructors, so the directory created for one run stays behind.
//! The process holds `flock(LOCK_EX)` on `sc-fuzz-lock` inside that directory for its whole life.
//! The kernel drops the lock when the process exits — destructors do not have to run — and the lock
//! is still held if the pid is reused or the name belongs to a pid in another pid namespace.
//! A later run removes a sibling only when every one of these is true: the name is the exact
//! shape, `symlink_metadata` says it is a real directory, `st_uid` is this process's euid, and a
//! non-blocking exclusive lock of `sc-fuzz-lock` succeeds. The lock is opened through the
//! directory fd (`O_NOFOLLOW | O_DIRECTORY`) and held until the directory entry is unlinked.
//! That lock file is removed last, so a sweep that stops early leaves it for the next run.
//! Anything else is left in place.

use std::ffi::{CStr, CString};
use std::fs::File;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::io::{FromRawFd, RawFd};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Once};

#[cfg(test)]
use std::cell::Cell;

const SETUP_PREFIX: &str = "sc-fuzz-setup-";
const SUFFIX_LEN: usize = 16;
const LOCK_FILE: &str = "sc-fuzz-lock";
const PARTIAL_PREFIX: &str = ".sc-fuzz-partial-";

/// Directory this process owns under `parent`, plus the lock that keeps the sweep from removing it.
///
/// Dropping the guard removes the directory and releases its lock. When stored in a `static`
/// (which Rust does not drop on exit), the `atexit` handler removes the directory on normal and
/// error exits; fuzz targets whose panic hook aborts can also call [`cleanup_registered`].
#[must_use = "dropping the guard removes the setup directory and releases its lock"]
pub struct SetupRoot {
    path: PathBuf,
    owned: OwnedDir,
    lock: Option<File>,
}

#[derive(Clone)]
struct OwnedDir {
    parent: PathBuf,
    name: CString,
    dir_id: FileId,
    lock_id: FileId,
}

impl SetupRoot {
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[cfg(test)]
    fn abandon_without_removing(mut self) {
        let _ = take_exit_entry(self.owned.lock_id);
        drop(self.lock.take());
        forget_lock(self.owned.lock_id);
    }
}

impl Drop for SetupRoot {
    fn drop(&mut self) {
        // Remove while the exclusive lock is still held, then close the fd before forgetting the
        // inode. On macOS a second open in this process does not conflict with a lock we already
        // hold, and closing that extra fd would release it.
        if let Some(entry) = take_exit_entry(self.owned.lock_id) {
            remove_owned(&entry);
        }
        drop(self.lock.take());
        forget_lock(self.owned.lock_id);
    }
}

/// Create `sc-fuzz-setup-<pid>-<suffix>` under `parent` and lock it for this process.
///
/// The directory is created under a name the sweep does not admit, the lock is taken, and only
/// then is it renamed into the admitted shape. A sweep cannot observe the final name with a free
/// lock, and `create_dir_all` cannot adopt a directory left by a dead pid.
pub fn setup_root(parent: &Path) -> io::Result<SetupRoot> {
    let parent_fd = open_dir(parent).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "setup parent is not a directory"))?;
    let canonical_parent = std::fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
    let pid = std::process::id();
    let mut last = io::Error::other("could not create a setup directory");
    for _ in 0..8 {
        let suffix = random_suffix()?;
        let partial = format!("{PARTIAL_PREFIX}{suffix}");
        let final_name = format!("{SETUP_PREFIX}{pid}-{suffix}");
        match create_locked(&parent_fd, &partial, &final_name) {
            Ok((lock, lock_id, dir_id, name)) => {
                let owned = OwnedDir { parent: canonical_parent, name, dir_id, lock_id };
                register_exit_cleanup(owned.clone());
                return Ok(SetupRoot { path: parent.join(final_name), owned, lock: Some(lock) });
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => last = err,
            Err(err) => return Err(err),
        }
    }
    Err(last)
}

/// Remove every setup directory still owned by this process.
///
/// Invoked automatically via `atexit` on normal and error exits; callers whose panic hook aborts
/// (bypassing `atexit`) can also call this before aborting.
pub fn cleanup_registered() {
    let Ok(mut list) = EXIT_CLEANUP.try_lock() else {
        return;
    };
    let entries = std::mem::take(&mut *list);
    drop(list);
    for entry in entries {
        remove_owned(&entry);
    }
}

/// Remove dead setup directories under `parent`.
///
/// Silent on a missing parent or an entry that cannot be removed. The lock file stays until the
/// rest of that directory is gone, so the next run can try again.
pub fn remove_dead_setup_dirs(parent: &Path) {
    let Some(parent_fd) = open_dir(parent) else {
        return;
    };
    let Some(names) = list_names(parent_fd.raw()) else {
        return;
    };
    for name in names {
        consider(&parent_fd, parent, &name);
    }
}

fn create_locked(parent: &Fd, partial: &str, final_name: &str) -> io::Result<(File, FileId, FileId, CString)> {
    let partial_c = CString::new(partial).map_err(|_| io::Error::other("partial name"))?;
    let final_c = CString::new(final_name).map_err(|_| io::Error::other("final name"))?;
    if unsafe { libc::mkdirat(parent.raw(), partial_c.as_ptr(), 0o700) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut partial_dir = PartialDir { parent: parent.raw(), name: partial_c, dir: None, lock: None, id: None, armed: true };
    let dir = open_dir_at(parent.raw(), partial_dir.name.as_c_str()).ok_or_else(io::Error::last_os_error)?;
    let dir_fd = dir.raw();
    let dir_id = fstat_id(dir_fd).ok_or_else(io::Error::last_os_error)?;
    partial_dir.dir = Some(dir);
    let lock_fd = unsafe {
        libc::openat(dir_fd, lock_name().as_ptr(), libc::O_RDWR | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC, 0o600)
    };
    if lock_fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let lock = Fd(lock_fd);
    let lock_raw = lock.raw();
    partial_dir.lock = Some(lock);
    if unsafe { libc::flock(lock_raw, libc::LOCK_EX) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let id = fstat_id(lock_raw).ok_or_else(io::Error::last_os_error)?;
    if !remember_lock(id) {
        return Err(io::Error::other("could not record the setup lock"));
    }
    partial_dir.id = Some(id);
    if unsafe { libc::renameat(parent.raw(), partial_dir.name.as_ptr(), parent.raw(), final_c.as_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // Rename consumed the partial name. If the final name is not this inode, do not unlink it:
    // it belongs to someone else, and Drop would still have the old name (already gone).
    if !dir_name_is(parent, final_c.as_c_str(), dir_fd) {
        partial_dir.armed = false;
        forget_lock(id);
        partial_dir.id = None;
        return Err(io::Error::other("setup directory changed during create"));
    }
    partial_dir.armed = false;
    let Some(lock) = partial_dir.lock.take() else {
        forget_lock(id);
        return Err(io::Error::other("setup lock disappeared"));
    };
    Ok((lock.into_file(), id, dir_id, final_c))
}

/// A half-created directory. Drop removes it unless `create_locked` disarmed it after the rename.
struct PartialDir {
    parent: RawFd,
    name: CString,
    dir: Option<Fd>,
    lock: Option<Fd>,
    id: Option<FileId>,
    armed: bool,
}

impl Drop for PartialDir {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        if let Some(id) = self.id.take() {
            forget_lock(id);
        }
        if let Some(dir) = self.dir.as_ref() {
            unsafe { libc::unlinkat(dir.raw(), lock_name().as_ptr(), 0) };
        }
        // Close the lock before unlinking the directory so the fd does not pin it.
        self.lock.take();
        self.dir.take();
        unsafe { libc::unlinkat(self.parent, self.name.as_ptr(), libc::AT_REMOVEDIR) };
    }
}

fn consider(parent: &Fd, parent_path: &Path, name: &CStr) {
    if !name_is_exact(name) {
        return;
    }
    let Some(listed) = listed_directory(parent_path, parent, name) else {
        return;
    };
    let id = file_id(&listed);
    if !owner_is_admitted(listed.st_uid) {
        return;
    }
    let Some(dir) = open_dir_at(parent.raw(), name) else {
        return;
    };
    if !opened_is(dir.raw(), id) || !owner_is_admitted(fstat_uid(dir.raw())) {
        return;
    }
    // `None` means the lock is held, missing, or not a regular file we could lock. Keep it.
    let Some(lock) = acquire_lock(&dir) else {
        return;
    };
    delete_if_stable(parent, parent_path, name, &dir, &lock, id);
}

fn listed_directory(parent_path: &Path, parent: &Fd, name: &CStr) -> Option<libc::stat> {
    let text = name.to_str().ok()?;
    let meta = std::fs::symlink_metadata(parent_path.join(text)).ok()?;
    // `symlink_metadata` does not follow a symlink, so a link is not a directory.
    if !meta.file_type().is_dir() {
        return None;
    }
    let st = lstat_at(parent.raw(), name)?;
    if !is_dir(st.st_mode) || stat_dev(&st) != meta.dev() || stat_ino(&st) != meta.ino() {
        return None;
    }
    Some(st)
}

fn acquire_lock(dir: &Fd) -> Option<Fd> {
    let listed = lstat_at(dir.raw(), lock_name())?;
    if !is_reg(listed.st_mode) {
        return None;
    }
    let id = file_id(&listed);
    // This process already holds the lock. Opening it again and closing the extra fd releases
    // the lock on macOS (the lock is per process, and any close of the file drops it).
    if we_hold(id) {
        return None;
    }
    let fd = open_lock(dir.raw())?;
    let opened = fstat_stat(fd.raw())?;
    if file_id(&opened) != id || !is_reg(opened.st_mode) {
        return None;
    }
    if we_hold(id) {
        // The inode became ours between the stat and the open. Do not close this fd.
        std::mem::forget(fd);
        return None;
    }
    if unsafe { libc::flock(fd.raw(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return None;
    }
    let locked = fstat_stat(fd.raw())?;
    if file_id(&locked) != id {
        return None;
    }
    Some(fd)
}

fn delete_if_stable(parent: &Fd, parent_path: &Path, name: &CStr, dir: &Fd, _lock: &Fd, id: FileId) {
    remove_locked_tree(parent, parent_path, name, dir, id);
}

fn remove_locked_tree(parent: &Fd, parent_path: &Path, name: &CStr, dir: &Fd, id: FileId) {
    if !identity_holds(parent, parent_path, name, dir, id) {
        return;
    }
    if !remove_tree(dir.raw(), 0) {
        return;
    }
    // A missing lock is kept. Unlink it only after the rest of the tree is gone and this inode
    // is still the directory at `name`, so a partial failure is retried by the next sweep.
    if !identity_holds(parent, parent_path, name, dir, id) {
        return;
    }
    let unlink_rc = unsafe { libc::unlinkat(dir.raw(), lock_name().as_ptr(), 0) };
    if unlink_rc != 0 && io::Error::last_os_error().kind() != io::ErrorKind::NotFound {
        return;
    }
    // The name can be replaced after the lock is taken. Unlink only while it still names this inode.
    if identity_holds(parent, parent_path, name, dir, id) {
        unsafe { libc::unlinkat(parent.raw(), name.as_ptr(), libc::AT_REMOVEDIR) };
    }
}

fn remove_owned(entry: &OwnedDir) {
    let Some(parent_fd) = open_dir(&entry.parent) else {
        return;
    };
    let Some(listed) = listed_directory(&entry.parent, &parent_fd, &entry.name) else {
        return;
    };
    if file_id(&listed) != entry.dir_id || !owner_is_admitted(listed.st_uid) {
        return;
    }
    let Some(dir) = open_dir_at(parent_fd.raw(), &entry.name) else {
        return;
    };
    if !opened_is(dir.raw(), entry.dir_id) || !owner_is_admitted(fstat_uid(dir.raw())) {
        return;
    }
    remove_locked_tree(&parent_fd, &entry.parent, &entry.name, &dir, entry.dir_id);
}

fn identity_holds(parent: &Fd, parent_path: &Path, name: &CStr, dir: &Fd, id: FileId) -> bool {
    let Some(listed) = listed_directory(parent_path, parent, name) else {
        return false;
    };
    file_id(&listed) == id && owner_is_admitted(listed.st_uid) && opened_is(dir.raw(), id) && owner_is_admitted(fstat_uid(dir.raw()))
}

fn opened_is(dirfd: RawFd, id: FileId) -> bool {
    fstat_stat(dirfd).is_some_and(|st| file_id(&st) == id && is_dir(st.st_mode))
}

fn fstat_uid(fd: RawFd) -> u32 {
    fstat_stat(fd).map(|st| st.st_uid).unwrap_or(u32::MAX)
}

/// `false` leaves the directory in place: a leftover file is safer than removing one we could not empty.
///
/// At depth 0 the setup lock is skipped. `delete_if_stable` unlinks it only after this returns `true`.
fn remove_tree(dirfd: RawFd, depth: u32) -> bool {
    if depth > 32 {
        return false;
    }
    let Some(names) = list_names(dirfd) else {
        return false;
    };
    let mut cleared = true;
    for name in names {
        if depth == 0 && name.to_bytes() == LOCK_FILE.as_bytes() {
            continue;
        }
        if !remove_one(dirfd, &name, depth) {
            cleared = false;
        }
    }
    cleared
}

fn remove_one(dirfd: RawFd, name: &CStr, depth: u32) -> bool {
    let Some(st) = lstat_at(dirfd, name) else {
        return unsafe { libc::unlinkat(dirfd, name.as_ptr(), 0) == 0 };
    };
    if is_dir(st.st_mode) {
        let Some(child) = open_dir_at(dirfd, name) else {
            return false;
        };
        if !remove_tree(child.raw(), depth + 1) {
            return false;
        }
        return unsafe { libc::unlinkat(dirfd, name.as_ptr(), libc::AT_REMOVEDIR) == 0 };
    }
    // A symlink, including one that points at a directory, is unlinked as itself.
    unsafe { libc::unlinkat(dirfd, name.as_ptr(), 0) == 0 }
}

fn name_is_exact(name: &CStr) -> bool {
    name.to_str().is_ok_and(exact_setup_name)
}

fn exact_setup_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix(SETUP_PREFIX) else {
        return false;
    };
    let Some((pid, suffix)) = rest.split_once('-') else {
        return false;
    };
    canonical_pid(pid) && canonical_suffix(suffix)
}

/// Decimal `u32` with no sign and no leading zero. `u32::parse` accepts `+42` and `00042`.
fn canonical_pid(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.is_empty() || bytes.len() > 10 {
        return false;
    }
    if bytes.len() > 1 && bytes[0] == b'0' {
        return false;
    }
    bytes.iter().all(|b| b.is_ascii_digit()) && text.parse::<u32>().is_ok()
}

fn canonical_suffix(text: &str) -> bool {
    text.len() == SUFFIX_LEN && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn owner_is_admitted(uid: u32) -> bool {
    uid == current_euid()
}

fn current_euid() -> u32 {
    // Tests that cannot `lchown` report a different euid here. The comparison above still runs.
    #[cfg(test)]
    if let Some(expected) = EXPECTED_EUID.with(Cell::get) {
        return expected;
    }
    unsafe { libc::geteuid() }
}

#[cfg(test)]
thread_local! {
    static EXPECTED_EUID: Cell<Option<u32>> = const { Cell::new(None) };
}

fn random_suffix() -> io::Result<String> {
    let mut bytes = [0u8; SUFFIX_LEN / 2];
    let rc = unsafe { libc::getentropy(bytes.as_mut_ptr().cast(), bytes.len()) };
    if rc != 0 {
        let mut file = File::open("/dev/urandom")?;
        std::io::Read::read_exact(&mut file, &mut bytes)?;
    }
    let mut out = String::with_capacity(SUFFIX_LEN);
    for byte in bytes {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0xf) as usize] as char);
    }
    Ok(out)
}

fn dir_name_is(parent: &Fd, name: &CStr, dirfd: RawFd) -> bool {
    match (lstat_at(parent.raw(), name), fstat_stat(dirfd)) {
        (Some(named), Some(opened)) => file_id(&named) == file_id(&opened) && is_dir(named.st_mode),
        _ => false,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct FileId {
    dev: u64,
    ino: u64,
}

fn file_id(st: &libc::stat) -> FileId {
    FileId { dev: stat_dev(st), ino: stat_ino(st) }
}

fn stat_dev(st: &libc::stat) -> u64 {
    // `dev_t` is `i32` on macOS and `u64` on Linux. The cast is the same one `MetadataExt::dev` uses.
    #[allow(clippy::unnecessary_cast)]
    let dev = st.st_dev as u64;
    dev
}

fn stat_ino(st: &libc::stat) -> u64 {
    st.st_ino
}

fn is_dir(mode: libc::mode_t) -> bool {
    (mode & libc::S_IFMT) == libc::S_IFDIR
}

fn is_reg(mode: libc::mode_t) -> bool {
    (mode & libc::S_IFMT) == libc::S_IFREG
}

fn fstat_id(fd: RawFd) -> Option<FileId> {
    fstat_stat(fd).map(|st| file_id(&st))
}

fn fstat_stat(fd: RawFd) -> Option<libc::stat> {
    let mut st = empty_stat();
    if unsafe { libc::fstat(fd, &mut st) } != 0 { None } else { Some(st) }
}

fn lstat_at(dirfd: RawFd, name: &CStr) -> Option<libc::stat> {
    let mut st = empty_stat();
    let rc = unsafe { libc::fstatat(dirfd, name.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW) };
    if rc != 0 { None } else { Some(st) }
}

fn empty_stat() -> libc::stat {
    // `stat` is a plain C struct. The syscall overwrites every field it reads back.
    unsafe { std::mem::zeroed() }
}

fn lock_name() -> &'static CStr {
    use std::sync::OnceLock;
    static NAME: OnceLock<CString> = OnceLock::new();
    NAME.get_or_init(|| CString::new(LOCK_FILE).expect("lock file name")).as_c_str()
}

struct Fd(RawFd);

impl Fd {
    fn raw(&self) -> RawFd {
        self.0
    }

    fn into_file(self) -> File {
        let fd = self.0;
        std::mem::forget(self);
        // SAFETY: `fd` is open and owned. `File` closes it.
        unsafe { File::from_raw_fd(fd) }
    }
}

impl Drop for Fd {
    fn drop(&mut self) {
        if self.0 >= 0 {
            unsafe { libc::close(self.0) };
            self.0 = -1;
        }
    }
}

fn open_dir(path: &Path) -> Option<Fd> {
    let c = CString::new(path.as_os_str().as_bytes()).ok()?;
    let fd = unsafe { libc::open(c.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC) };
    if fd < 0 { None } else { Some(Fd(fd)) }
}

fn open_dir_at(dirfd: RawFd, name: &CStr) -> Option<Fd> {
    let flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_DIRECTORY | libc::O_CLOEXEC;
    let fd = unsafe { libc::openat(dirfd, name.as_ptr(), flags, 0) };
    if fd < 0 { None } else { Some(Fd(fd)) }
}

fn open_lock(dirfd: RawFd) -> Option<Fd> {
    // `O_NONBLOCK` so a fifo planted in place of the lock cannot stall the sweep.
    let flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK;
    let fd = unsafe { libc::openat(dirfd, lock_name().as_ptr(), flags, 0) };
    if fd < 0 { None } else { Some(Fd(fd)) }
}

/// `None` when the directory cannot be listed. An empty vec is a directory with no entries.
fn list_names(dirfd: RawFd) -> Option<Vec<CString>> {
    let duped = unsafe { libc::dup(dirfd) };
    if duped < 0 {
        return None;
    }
    let dir = unsafe { libc::fdopendir(duped) };
    if dir.is_null() {
        unsafe { libc::close(duped) };
        return None;
    }
    let mut names = Vec::new();
    loop {
        let ent = unsafe { libc::readdir(dir) };
        if ent.is_null() {
            break;
        }
        // SAFETY: `readdir` returns a directory entry whose `d_name` is a NUL-terminated name.
        let name = unsafe { CStr::from_ptr((*ent).d_name.as_ptr()) };
        if name.to_bytes() == b"." || name.to_bytes() == b".." {
            continue;
        }
        names.push(name.to_owned());
    }
    unsafe { libc::closedir(dir) };
    Some(names)
}

static HELD_LOCKS: Mutex<Vec<FileId>> = Mutex::new(Vec::new());
static EXIT_CLEANUP: Mutex<Vec<OwnedDir>> = Mutex::new(Vec::new());
static ATEXIT_REGISTERED: Once = Once::new();

fn register_exit_cleanup(entry: OwnedDir) {
    if let Ok(mut list) = EXIT_CLEANUP.lock() {
        list.push(entry);
    }
    ATEXIT_REGISTERED.call_once(|| {
        unsafe { libc::atexit(cleanup_on_exit) };
    });
}

fn take_exit_entry(lock_id: FileId) -> Option<OwnedDir> {
    if let Ok(mut list) = EXIT_CLEANUP.lock() {
        if let Some(pos) = list.iter().position(|entry| entry.lock_id == lock_id) {
            return Some(list.swap_remove(pos));
        }
    }
    None
}

extern "C" fn cleanup_on_exit() {
    cleanup_registered();
}

fn remember_lock(id: FileId) -> bool {
    match HELD_LOCKS.lock() {
        Ok(mut held) => {
            held.push(id);
            true
        }
        Err(_) => false,
    }
}

fn forget_lock(id: FileId) {
    if let Ok(mut held) = HELD_LOCKS.lock() {
        if let Some(pos) = held.iter().position(|lock| *lock == id) {
            held.swap_remove(pos);
        }
    }
}

/// A poisoned registry fails closed: treat every lock as held so nothing is deleted.
fn we_hold(id: FileId) -> bool {
    match HELD_LOCKS.lock() {
        Ok(held) => held.contains(&id),
        Err(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::{EXPECTED_EUID, LOCK_FILE, cleanup_registered, current_euid, exact_setup_name, remove_dead_setup_dirs, setup_root};
    use std::fs::File;
    use std::io::Read;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
    use std::os::unix::io::AsRawFd;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    struct Scratch(PathBuf);

    impl Scratch {
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn scratch(label: &str) -> Scratch {
        let path = std::env::temp_dir().join(format!("setup-sweep-{}-{}-{label}", std::process::id(), unique()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("scratch");
        Scratch(path)
    }

    fn unique() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        N.fetch_add(1, Ordering::Relaxed)
    }

    fn plant(parent: &Path, name: &str) -> PathBuf {
        let path = parent.join(name);
        std::fs::create_dir(&path).expect("dir");
        File::options().write(true).create_new(true).mode(0o600).open(path.join(LOCK_FILE)).expect("lock");
        std::fs::write(path.join("marker"), b"x").expect("marker");
        path
    }

    /// Makes `current_euid` return `uid` until dropped. `owner_is_admitted` still compares against it.
    struct ReportEuid;

    impl ReportEuid {
        fn as_uid(uid: u32) -> Self {
            EXPECTED_EUID.with(|cell| cell.set(Some(uid)));
            ReportEuid
        }
    }

    impl Drop for ReportEuid {
        fn drop(&mut self) {
            EXPECTED_EUID.with(|cell| cell.set(None));
        }
    }

    struct Holder {
        child: std::process::Child,
        release: PathBuf,
    }

    impl Drop for Holder {
        fn drop(&mut self) {
            let _ = File::create(&self.release);
            let _ = self.child.wait();
        }
    }

    fn hold_lock(lock: &Path) -> Holder {
        let ready = lock.with_file_name(format!("ready-{}", unique()));
        let release = lock.with_file_name(format!("release-{}", unique()));
        let child = Command::new(std::env::current_exe().expect("test bin"))
            .arg("--exact")
            .arg("tests::lock_child_entry")
            .env("SETUP_SWEEP_MODE", "hold")
            .env("SETUP_SWEEP_LOCK", lock)
            .env("SETUP_SWEEP_READY", &ready)
            .env("SETUP_SWEEP_RELEASE", &release)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn lock holder");
        let mut holder = Holder { child, release };
        let start = Instant::now();
        while !ready.exists() {
            if start.elapsed() > Duration::from_secs(5) {
                let _ = holder.child.kill();
                let status = holder.child.wait();
                panic!("lock holder did not take the lock: {status:?}");
            }
            if let Some(status) = holder.child.try_wait().expect("try_wait") {
                let mut err = String::new();
                if let Some(stderr) = holder.child.stderr.as_mut() {
                    let _ = stderr.read_to_string(&mut err);
                }
                panic!("lock holder exited early ({status}): {err}");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        holder
    }

    fn lock_is_held(lock: &Path) -> bool {
        let output = Command::new(std::env::current_exe().expect("test bin"))
            .arg("--exact")
            .arg("tests::lock_child_entry")
            .env("SETUP_SWEEP_MODE", "probe")
            .env("SETUP_SWEEP_LOCK", lock)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .expect("spawn lock probe");
        assert!(
            output.status.code() == Some(0) || output.status.code() == Some(2),
            "probe failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        output.status.code() == Some(0)
    }

    fn try_give_to_other_user(path: &Path) -> bool {
        let Ok(c) = std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str())) else {
            return false;
        };
        let uid = current_euid().wrapping_add(1);
        // `gid` of -1 leaves the group unchanged. Changing the uid requires privilege we usually lack.
        let rc = unsafe { libc::lchown(c.as_ptr(), uid, libc::gid_t::MAX) };
        rc == 0
    }

    #[test]
    fn lock_child_entry() {
        let Ok(mode) = std::env::var("SETUP_SWEEP_MODE") else {
            return;
        };
        if mode == "exit-ok" || mode == "exit-err" || mode == "exit-abort" {
            let parent = PathBuf::from(std::env::var("SETUP_SWEEP_PARENT").expect("parent"));
            let out = PathBuf::from(std::env::var("SETUP_SWEEP_OUT").expect("out"));
            let root = setup_root(&parent).expect("setup_root");
            std::fs::write(root.path().join("marker"), b"live").expect("marker");
            std::fs::write(&out, root.path().as_os_str().as_encoded_bytes()).expect("record path");
            // Keep the SetupRoot alive until process exit, mirroring `static BEDS: OnceLock<Prepared>` in setup_merge.
            std::mem::forget(root);
            if mode == "exit-abort" {
                std::panic::set_hook(Box::new(|_| {
                    cleanup_registered();
                    std::process::abort();
                }));
                panic!("simulated fuzz assertion failure");
            }
            std::process::exit(if mode == "exit-ok" { 0 } else { 1 });
        }
        let path = std::env::var("SETUP_SWEEP_LOCK").expect("lock path");
        let file = File::open(&path).expect("open lock");
        if mode == "probe" {
            let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
            std::process::exit(if rc == 0 { 2 } else { 0 });
        }
        assert_eq!(mode, "hold");
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) };
        assert_eq!(rc, 0, "child flock: {}", std::io::Error::last_os_error());
        File::create(std::env::var("SETUP_SWEEP_READY").expect("ready")).expect("ready");
        let release = std::env::var("SETUP_SWEEP_RELEASE").expect("release");
        while !Path::new(&release).exists() {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn run_exit_child(mode: &str, parent: &Path) -> (std::process::ExitStatus, PathBuf) {
        let out = parent.join(format!("recorded-{}-{}.path", mode, unique()));
        let status = Command::new(std::env::current_exe().expect("test bin"))
            .arg("--exact")
            .arg("tests::lock_child_entry")
            .env("SETUP_SWEEP_MODE", mode)
            .env("SETUP_SWEEP_PARENT", parent)
            .env("SETUP_SWEEP_OUT", &out)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .status()
            .expect("spawn exit child");
        let created = PathBuf::from(std::fs::read_to_string(&out).expect("recorded path"));
        let _ = std::fs::remove_file(&out);
        (status, created)
    }

    #[test]
    fn setup_root_cleans_up_on_normal_and_error_exit() {
        let scratch = scratch("exit-cleanup");
        let root = scratch.path();

        let (ok_status, ok_dir) = run_exit_child("exit-ok", root);
        assert!(ok_status.success(), "normal exit child failed: {ok_status}");
        assert!(!ok_dir.exists(), "sc-fuzz-setup dir remained after normal exit: {}", ok_dir.display());

        let (err_status, err_dir) = run_exit_child("exit-err", root);
        assert_eq!(err_status.code(), Some(1), "error exit child status: {err_status}");
        assert!(!err_dir.exists(), "sc-fuzz-setup dir remained after error exit: {}", err_dir.display());

        let (abort_status, abort_dir) = run_exit_child("exit-abort", root);
        assert!(!abort_status.success(), "abort exit child unexpectedly succeeded");
        assert!(!abort_dir.exists(), "sc-fuzz-setup dir remained after panic/abort exit: {}", abort_dir.display());
    }

    #[test]
    fn setup_root_cleans_up_on_drop() {
        let scratch = scratch("drop-cleanup");
        let root = scratch.path();
        let own = setup_root(root).expect("setup root");
        let own_path = own.path().to_path_buf();
        std::fs::write(own_path.join("marker"), b"drop").expect("marker");
        drop(own);
        assert!(!own_path.exists(), "dropping SetupRoot removes its directory immediately");
    }

    #[test]
    fn remove_dead_setup_dirs_keeps_everything_except_an_exact_free_lock() {
        let scratch = scratch("rows");
        let root = scratch.path();
        let kept = [
            "sc-fuzz-setup-00042", "sc-fuzz-setup-+42", "sc-fuzz-setup-not-a-pid", "sc-fuzz-setup-notapid-0123456789abcdef",
            "sc-fuzz-setup-00042-0000000000000001", "sc-fuzz-setup-+42-0000000000000002", "sc-fuzz-setup-4294967296-0000000000000003",
            "sc-fuzz-setup-42-000000000000000A",
        ];
        for name in kept {
            plant(root, name);
        }
        // A free lock on the target: following the symlink would delete it, the same as a real directory.
        let link_target = plant(root, "link-target");
        let link = root.join("sc-fuzz-setup-77-0000000000000004");
        std::os::unix::fs::symlink(&link_target, &link).expect("symlink");

        let held = plant(root, "sc-fuzz-setup-43-0000000000000005");
        let _holder = hold_lock(&held.join(LOCK_FILE));
        let free = plant(root, "sc-fuzz-setup-42-0000000000000006");
        let as_file = root.join("sc-fuzz-setup-44-0000000000000007");
        std::fs::write(&as_file, b"not a directory").expect("file");
        let no_lock = root.join("sc-fuzz-setup-46-0000000000000008");
        std::fs::create_dir(&no_lock).expect("no lock");
        let linked_lock = plant(root, "sc-fuzz-setup-47-0000000000000009");
        std::fs::remove_file(linked_lock.join(LOCK_FILE)).expect("remove lock");
        std::os::unix::fs::symlink(root.join("unrelated-lock-target"), linked_lock.join(LOCK_FILE)).expect("lock symlink");
        let unrelated = root.join("unrelated");
        std::fs::create_dir(&unrelated).expect("unrelated");
        let own = setup_root(root).expect("setup root");
        std::fs::write(own.path().join("marker"), b"own").expect("own marker");

        remove_dead_setup_dirs(root);

        for name in kept {
            assert!(root.join(name).join("marker").is_file(), "{name} stays");
        }
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink(), "a symlink stays");
        assert!(link_target.is_dir(), "the symlink target stays");
        assert!(link_target.join("marker").is_file(), "the symlink target's marker stays");
        assert!(link_target.join(LOCK_FILE).is_file(), "the symlink target's free lock stays");
        assert!(held.join("marker").is_file(), "a lock held by a live child stays");
        assert!(!free.exists(), "a free lock on an exact owned directory is removed");
        assert!(as_file.is_file(), "a file with a setup-shaped name stays");
        assert!(no_lock.is_dir(), "a directory with no lock file stays");
        assert!(linked_lock.join("marker").is_file(), "a symlink lock file stays");
        assert!(unrelated.is_dir(), "a name outside the prefix stays");
        assert!(own.path().join("marker").is_file(), "this process's directory stays");
        assert!(exact_setup_name(own.path().file_name().unwrap().to_str().unwrap()), "created name is the admitted shape");
        assert!(lock_is_held(&own.path().join(LOCK_FILE)), "the sweep left this process's lock held");

        let foreign = plant(root, "sc-fuzz-setup-45-000000000000000a");
        if try_give_to_other_user(&foreign) {
            remove_dead_setup_dirs(root);
        } else {
            // `lchown` is not permitted. Report an euid this directory does not have, and let
            // `st_uid == euid` decide. Admitting every uid removes `foreign` and fails this test.
            let owner = std::fs::symlink_metadata(&foreign).expect("foreign owner").uid();
            let _report = ReportEuid::as_uid(owner.wrapping_add(1));
            remove_dead_setup_dirs(root);
        }
        assert!(foreign.join("marker").is_file(), "another uid stays");

        let own_path = own.path().to_path_buf();
        own.abandon_without_removing();
        assert!(own_path.is_dir(), "an abandoned dir stays until the next sweep");
        remove_dead_setup_dirs(root);
        assert!(!own_path.exists(), "releasing the lock lets the next sweep remove the directory");
    }

    #[test]
    fn partial_removal_leaves_the_lock_until_a_later_sweep() {
        let scratch = scratch("partial");
        let root = scratch.path();
        let dir = plant(root, "sc-fuzz-setup-7-0123456789abcdef");
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).expect("dir mode");
        let nested = dir.join("nested");
        std::fs::create_dir(&nested).expect("nested");
        std::fs::write(nested.join("keep"), b"keep").expect("keep");
        std::fs::set_permissions(&nested, std::fs::Permissions::from_mode(0o555)).expect("nested mode");

        remove_dead_setup_dirs(root);

        assert!(dir.is_dir(), "a partial removal leaves the directory");
        assert!(dir.join(LOCK_FILE).is_file(), "the lock stays so the next sweep retries");
        assert!(nested.join("keep").is_file(), "the unwritable nested file stays");

        std::fs::set_permissions(&nested, std::fs::Permissions::from_mode(0o755)).expect("chmod back");
        remove_dead_setup_dirs(root);
        assert!(!dir.exists(), "a later sweep removes the directory once the nested dir is writable");
    }
}
