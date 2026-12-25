//! Path arithmetic for the directory context: joining, home expansion and expressing a path
//! against the project root, all lexical (no filesystem access).

use std::borrow::Cow;

#[cfg(test)]
use std::cell::RefCell;

#[cfg(test)]
thread_local! {
    static HOME_OVERRIDE: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// `$HOME` when it is absolute. A unit test can stand a fixture in for the process home, so a
/// listing of `~/Library` or `/Users` does not open the real one. Otherwise the installed test
/// home, then the environment.
pub(crate) fn home_dir() -> Option<String> {
    #[cfg(test)]
    if let Some(home) = HOME_OVERRIDE.with(|slot| slot.borrow().clone()).filter(|home| home.starts_with('/')) {
        return Some(home);
    }
    crate::process_home::var().ok().filter(|home| home.starts_with('/'))
}

/// Install `home` as [`home_dir`] until the guard drops. The process `$HOME` stays what a listing
/// guard compares against, so the fixture is not mistaken for the real one.
#[cfg(test)]
#[must_use]
pub(crate) fn enter_home(home: String) -> HomeGuard {
    HomeGuard(HOME_OVERRIDE.with(|slot| slot.replace(Some(home))))
}

#[cfg(test)]
pub(crate) struct HomeGuard(Option<String>);

#[cfg(test)]
impl Drop for HomeGuard {
    fn drop(&mut self) {
        let previous = self.0.take();
        HOME_OVERRIDE.with(|slot| *slot.borrow_mut() = previous);
    }
}

/// Whether listing `path` would open the process home, or a directory under `/Users` or `/home`.
///
/// `open` of a TCC-protected folder (`~/Library/Keychains`, `~/Desktop`, another user's home)
/// waits for a consent prompt. A launchd job has no prompt, so the open never returns. The
/// process home is the one in the environment, not a fixture installed with [`enter_home`].
#[cfg(test)]
pub(crate) fn walks_real_home(path: &str, real_home: Option<&str>) -> bool {
    let path = normalize_listing(path);
    if let Some(home) = real_home.map(normalize_listing).filter(|home| home.len() > 1)
        && (path == home || path.starts_with(&format!("{home}/")))
    {
        return true;
    }
    const ROOTS: &[&str] = &["/Users", "/home", "/System/Volumes/Data/Users", "/System/Volumes/Data/home"];
    ROOTS.iter().any(|root| listing_under(&path, root))
}

#[cfg(test)]
fn listing_under(path: &str, root: &str) -> bool {
    let (path, root) = if cfg!(target_os = "macos") {
        (path.to_ascii_lowercase(), root.to_ascii_lowercase())
    } else {
        (path.to_string(), root.to_string())
    };
    path == root || path.starts_with(&format!("{root}/"))
}

#[cfg(test)]
fn normalize_listing(path: &str) -> String {
    let mut out = String::new();
    for seg in path.split('/').filter(|seg| !seg.is_empty() && *seg != ".") {
        out.push('/');
        out.push_str(seg);
    }
    if out.is_empty() { "/".into() } else { out }
}

/// Fail the current test when listing `path` would open a directory under the real home, `/Users`
/// or `/home`. A path that is not there is not such a directory: `open` returns at once. A path
/// that is there, or that cannot be stated, is refused before `open`, which is what blocks.
/// Production calls nothing.
#[cfg(test)]
pub(crate) fn guard_listing(path: &str) {
    let real = crate::process_home::var().ok();
    if !walks_real_home(path, real.as_deref()) {
        return;
    }
    if std::fs::symlink_metadata(path).is_err_and(|err| err.kind() == std::io::ErrorKind::NotFound) {
        return;
    }
    panic!("a unit test listed {path}, under the real home or /Users or /home");
}

/// `~` / `~/rest` expanded against `$HOME`. `~user` is left alone (we cannot resolve another user's
/// home); `None` only when `~` is used and `$HOME` is unusable.
pub(super) fn expand_home(target: &str) -> Option<Cow<'_, str>> {
    let rest = match target {
        "~" => "",
        t => match t.strip_prefix("~/") {
            Some(r) => r,
            None => return Some(Cow::Borrowed(target)),
        },
    };
    let home = home_dir()?;
    Some(Cow::Owned(if rest.is_empty() { home } else { format!("{home}/{rest}") }))
}

/// Express an absolute `abs` path relative to `root`: `.` if it IS the root, a root-relative path
/// if it's inside (classified as worktree), or the absolute path unchanged if it escaped (classified
/// as machine/etc.). The `inside.starts_with('/')` guard prevents a sibling like `/proj-evil` from
/// matching root `/proj` by bare string prefix. A path at, inside or above a protected
/// place the root contains stays absolute (`regions::keeps_absolute`), as from any workspace.
pub(super) fn express_relative_to_root(abs: &str, root: &str) -> String {
    if names_data_volume_dotdot(abs) || names_data_volume_dotdot(root) {
        return super::UNRESOLVED_CWD.to_string();
    }
    if abs == super::UNRESOLVED_CWD || root == super::UNRESOLVED_CWD {
        return abs.to_string();
    }
    let had_slash = root.starts_with('/');
    let mut root = root.trim_end_matches('/');
    while let Some(stripped) = root.strip_suffix("/.") {
        root = stripped.trim_end_matches('/');
    }
    let root = if root.is_empty() && had_slash { "/" } else { root };
    if crate::engine::resolve::regions::keeps_absolute(abs, root) {
        return abs.to_string();
    }
    use crate::engine::resolve::regions::Spelled;
    match Spelled::of(abs).after(&Spelled::of(root)) {
        Some("") => ".".to_string(), // the project root itself
        Some(inside) => inside.trim_start_matches('/').to_string(),
        None => abs.to_string(),
    }
}

/// Join a relative path onto an absolute base, resolving `.` and `..` purely lexically. A
/// `..` that would climb above `/` is clamped there. A `..` that would climb out of a substitution
/// placeholder is unresolved, since nobody knows what the placeholder stood for.
pub(super) fn lexical_join(base: &str, rel: &str) -> String {
    if names_data_volume_dotdot_joined(base, rel) {
        return super::UNRESOLVED_CWD.to_string();
    }
    let mut parts: Vec<&str> = base.split('/').filter(|s| !s.is_empty()).collect();
    for seg in rel.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if parts
                    .pop()
                    .is_some_and(|part| part.contains("__SAFE_CHAINS_") || part == "safe-chains-unknown-workdir")
                {
                    return super::UNRESOLVED_CWD.to_string();
                }
            }
            s => parts.push(s),
        }
    }
    format!("/{}", parts.join("/"))
}

/// Whether a `cd` target names a place we cannot pin for a reason other than the data-volume rule:
/// another user's home, a variable, an undeclared substitution, or a climb out of a sentinel.
pub(super) fn names_no_known_directory_other(expanded: &str) -> bool {
    let climbs_out_of_a_sentinel = expanded.contains("__SAFE_CHAINS_") && expanded.split('/').any(|part| part == "..");
    expanded.starts_with('~') || expanded.contains('$') || crate::cst::check::is_opaque_value(expanded) || climbs_out_of_a_sentinel
}

/// Whether a `cd` target names a place we cannot pin: another user's home, a variable, an
/// undeclared substitution, a climb out of a sentinel, or a data-volume path with `..`.
pub(super) fn names_no_known_directory(expanded: &str) -> bool {
    names_no_known_directory_other(expanded) || names_data_volume_dotdot(expanded)
}

/// Prefixes at `/` that enter or link into the macOS APFS data volume (`/System/Volumes/Data`).
///
/// Each entry is `(segments, macos_only)`:
/// - `["System", "Volumes", "Data"]`: the APFS data-volume mount point (`mount`, `synthetic.conf(5)`).
/// - `["home"]`: found by `ls -l /` (`home -> /System/Volumes/Data/home`) and `/etc/auto_master`
///   (`/home auto_home`). macOS-only because Linux keeps real user homes under `/home`.
/// - `[".VolumeIcon.icns"]`: found by `ls -la /`
///   (`.VolumeIcon.icns -> System/Volumes/Data/.VolumeIcon.icns`), the only other stock symlink at
///   `/` targeting `System/Volumes/Data`. macOS-only.
///
/// `/etc/synthetic.conf` and `/etc/synthetic.d` (`synthetic.conf(5)`) carry only host-local
/// entries (on this Mac, `nix`, a mount point rather than a link into the data volume).
/// `/etc`, `/tmp` and `/var` link to `private/{etc,tmp,var}` and are followed directly.
const DATA_VOLUME_PREFIXES: &[(&[&str], bool)] =
    &[(&["System", "Volumes", "Data"], false), (&["home"], true), (&[".VolumeIcon.icns"], true)];

/// Top-level APFS firmlinks from `/usr/share/firmlinks` whose path under `/System/Volumes/Data`
/// names the same directory as at `/`.
const MACOS_ROOT_FIRMLINKS: &[&str] = &["AppleInternal", "Applications", "Library", "Users", "Volumes", "cores", "opt", "pkg", "private"];

/// Turn a session folder or project root reported under `/System/Volumes/Data/<firmlink>/...` into
/// its plain macOS spelling once, so ordinary relative `..` inside the session keeps its answers.
/// Non-firmlink folders (`mnt`, `home`) and any path holding `..` are left untouched.
pub(super) fn plain_data_volume_session_dir(path: &str) -> Option<String> {
    if crate::engine::resolve::regions::current_os() != "macos" || names_data_volume_dotdot(path) {
        return None;
    }
    let rest = path.strip_prefix(super::DATA_VOLUME)?;
    let after_slash = rest.strip_prefix('/')?;
    let first = after_slash.split('/').next().unwrap_or("");
    if !MACOS_ROOT_FIRMLINKS.contains(&first) {
        return None;
    }
    Some(crate::engine::resolve::regions::Spelled::of(rest).as_str().to_string())
}

/// Whether joining relative `rel` onto `base` pops `base`'s top-level component.
///
/// Used when a session's folder was reported in `/System/Volumes/Data/<firmlink>/...` spelling:
/// ordinary `..` below the firmlink stays in the same folder, while climbing past the firmlink in
/// `bash`'s `cd -L` lands on `/System/Volumes/Data` instead of `/`.
pub(super) fn climbs_past_top_component(base: &str, rel: &str) -> bool {
    let mut depth = base.split('/').filter(|s| !s.is_empty() && *s != ".").count();
    for seg in rel.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return true;
                }
            }
            _ => depth += 1,
        }
    }
    false
}

/// Whether `segments` begins with the macOS data-volume prefix or a root link into it, ignoring
/// any leading `/private`, macOS lookup prefixes (`/.nofollow`, `/.resolve/<flags>`), or macOS
/// boot-volume link (`/Volumes/<name>`), matching each component under Unicode case/compatibility
/// foldings.
pub(crate) fn is_data_volume_prefix<S: AsRef<str>>(segments: &[S]) -> bool {
    use crate::engine::resolve::regions::{current_os, unicode_spelling::may_be_one_name};
    let is_macos = current_os() == "macos";
    let mut i = 0;
    while i < segments.len() {
        let seg = segments[i].as_ref();
        if may_be_one_name(seg, ".nofollow") || may_be_one_name(seg, "private") {
            i += 1;
        } else if may_be_one_name(seg, ".resolve") {
            i = (i + 2).min(segments.len());
        } else if is_macos
            && may_be_one_name(seg, "Volumes")
            && segments
                .get(i + 1)
                .is_some_and(|name| super::place::boot_volume::is_boot_volume_link(name.as_ref()))
        {
            i += 2;
        } else {
            break;
        }
    }
    let tail = &segments[i..];
    DATA_VOLUME_PREFIXES.iter().any(|&(prefix, macos_only)| {
        (!macos_only || is_macos)
            && tail.len() >= prefix.len()
            && prefix.iter().enumerate().all(|(k, want)| may_be_one_name(tail[k].as_ref(), want))
    })
}

/// Whether `path` has or reaches the macOS data-volume prefix (or a root link into it) AND
/// contains a `..` component.
///
/// On macOS, firmlinks under `/System/Volumes/Data` and links into it (such as `/home`) make `..`
/// climb to a different folder than lexical text folding predicts. Every `..`-folding entry point
/// shares this rule and treats such a path as unknown.
pub(crate) fn names_data_volume_dotdot(path: &str) -> bool {
    let path = crate::engine::resolve::locus::url::file_url_local(path).unwrap_or(path);
    names_data_volume_dotdot_segments(path.starts_with('/'), path.split('/'))
}

/// Like [`names_data_volume_dotdot`] for `rel` joined onto `base` before any `..` folding.
pub(crate) fn names_data_volume_dotdot_joined(base: &str, rel: &str) -> bool {
    let base = crate::engine::resolve::locus::url::file_url_local(base).unwrap_or(base);
    let rel = crate::engine::resolve::locus::url::file_url_local(rel).unwrap_or(rel);
    names_data_volume_dotdot_segments(base.starts_with('/'), base.split('/').chain(rel.split('/')))
}

fn names_data_volume_dotdot_segments<'a>(anchored: bool, segments: impl Iterator<Item = &'a str> + Clone) -> bool {
    if !segments.clone().any(|seg| seg == "..") {
        return false;
    }
    let mut could_be_at_top = anchored;
    let mut stack: Vec<&'a str> = Vec::new();
    for seg in segments {
        match seg {
            "" | "." => {}
            ".." => {
                if could_be_at_top && is_data_volume_prefix(&stack) {
                    return true;
                }
                if stack.pop().is_none() {
                    could_be_at_top = true;
                }
            }
            other => {
                stack.push(other);
                if could_be_at_top && is_data_volume_prefix(&stack) {
                    return true;
                }
            }
        }
    }
    could_be_at_top && is_data_volume_prefix(&stack)
}

pub(super) fn has_dotdot_after_component(path: &str) -> bool {
    path.split('/')
        .filter(|s| !matches!(*s, "" | "."))
        .skip_while(|s| *s == "..")
        .skip(1)
        .any(|s| s == "..")
}

pub(super) fn declared_substitution_directory(cur: Option<&str>, expanded: &str) -> Option<(String, String)> {
    use crate::engine::facet::{FacetTerm, LocalLocus};
    let after = expanded.strip_prefix(crate::cst::eval::TAGGED_PREFIX)?;
    let (term, tail) = after.split_once("__").unwrap_or(("", ""));
    let Some(tag) = LocalLocus::from_term(&term.to_lowercase().replace('_', "-")) else {
        return Some((super::UNRESOLVED_CWD.to_string(), String::new()));
    };
    let Some(cur) = cur.filter(|c| c.starts_with('/') && *c != super::UNRESOLVED_CWD) else {
        return Some((super::UNRESOLVED_CWD.to_string(), String::new()));
    };
    let here = crate::engine::resolve::locus::read_locus(cur);
    if here == tag {
        return Some((cur.to_string(), tail.trim_start_matches('/').to_string()));
    }
    let in_band = |locus: LocalLocus| locus >= LocalLocus::SandboxScope && locus <= LocalLocus::WorktreeTrusted;
    if in_band(tag) && !in_band(here) {
        return Some((super::UNRESOLVED_CWD.to_string(), String::new()));
    }
    let base = match tag {
        LocalLocus::Temp => "/tmp",
        _ => return Some((super::UNRESOLVED_CWD.to_string(), String::new())),
    };
    Some((base.to_string(), tail.trim_start_matches('/').to_string()))
}
