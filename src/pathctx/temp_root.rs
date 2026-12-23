const TEMP_ROOTS: &[&str] = &["/tmp/", "/var/tmp/"];
const MACOS_TEMP_ROOTS: &[&str] = &["/private/tmp/", "/private/var/tmp/"];
const TEMP_ROOTS_ANY_CASE: &[&str] =
    &["/tmp/", "/private/tmp/", "/var/tmp/", "/private/var/tmp/", "/var/folders/", "/private/var/folders/"];

/// Whether `path` is under a temporary-filesystem root. `/tmp` and `/var/tmp` count on every
/// platform. On macOS, so do `/private/tmp`, `/private/var/tmp`, and
/// `/var/folders/<segment>/<segment>/T` with its `/private` spelling. `$TMPDIR` counts too.
///
/// The match is exact, including case. Scratchpad recognition uses this and not [`under_temp`]:
/// folding `/TMP` into the scratchpad on a case-sensitive volume would treat a different directory
/// as this session's.
pub fn under_temp_root(path: &str) -> bool {
    !below_temp_roots(path).is_empty()
}

pub(super) fn below_temp_roots(path: &str) -> Vec<&str> {
    let mut below: Vec<&str> = TEMP_ROOTS.iter().filter_map(|r| path.strip_prefix(r)).collect();
    if crate::engine::resolve::regions::current_os() == "macos" {
        below.extend(MACOS_TEMP_ROOTS.iter().filter_map(|r| path.strip_prefix(r)));
        below.extend(below_macos_user_temporary(path));
    }
    if let Ok(t) = std::env::var("TMPDIR") {
        let t = t.trim_end_matches('/');
        if !t.is_empty() && t.starts_with('/') {
            below.extend(path.strip_prefix(&format!("{t}/")));
        }
    }
    below
}

/// Whether `path` names a temporary directory, including a case variant, the macOS data-volume
/// firmlink spelling (`/System/Volumes/Data/tmp`), and `/var/folders`. Shared by folder-code,
/// config-dir and locus checks. This recognizes a place to refuse; it does not admit the path
/// as scratch storage. A case variant of `/tmp` stays `machine` for writes on a case-sensitive volume.
pub fn under_temp(path: &str) -> bool {
    let folded = strip_data_volume(path).to_ascii_lowercase();
    let dir = if folded.ends_with('/') { folded } else { format!("{folded}/") };
    TEMP_ROOTS_ANY_CASE.iter().any(|root| dir.starts_with(root)) || tmpdir_spellings().iter().any(|root| dir.starts_with(root))
}

fn strip_data_volume(path: &str) -> String {
    let mut rest = path;
    const PREFIX: &str = "/system/volumes/data";
    // `get`, not a slice: a multi-byte character can straddle the prefix length.
    while rest.get(..PREFIX.len()).is_some_and(|head| head.eq_ignore_ascii_case(PREFIX)) {
        let after = &rest[PREFIX.len()..];
        if after.is_empty() || after.starts_with('/') {
            rest = after;
            continue;
        }
        break;
    }
    rest.to_string()
}

fn tmpdir_spellings() -> Vec<String> {
    let Ok(raw) = std::env::var("TMPDIR") else { return Vec::new() };
    let dir = raw.trim_end_matches('/').to_ascii_lowercase();
    if dir.len() <= 1 || !dir.starts_with('/') {
        return Vec::new();
    }
    let mut out = vec![format!("{dir}/")];
    if let Some(rest) = dir.strip_prefix("/private/") {
        out.push(format!("/{rest}/"));
    } else if dir == "/tmp" || dir.starts_with("/tmp/") || dir == "/var" || dir.starts_with("/var/") {
        out.push(format!("/private{dir}/"));
    }
    out
}

/// `/var/folders/<segment>/<segment>/T/<child>`, or the `/private` spelling of that directory.
pub(super) fn below_macos_user_temporary(path: &str) -> Option<&str> {
    user_temporary(path, "/var/folders/").or_else(|| user_temporary(path, "/private/var/folders/"))
}

pub(super) fn usable_session_id(id: &str) -> bool {
    id.len() >= 8 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub(super) fn names_session_id(id: &str, path: &str) -> bool {
    path.split('/').any(|seg| seg == id)
}

pub(super) fn in_claude_tag_layout(id: &str, uid: u32, below_root: &str) -> bool {
    let mut parts = below_root.split('/');
    let layout = [format!("claude-{uid}"), "s".to_string(), claude_session_tag(id), "scratchpad".to_string()];
    layout.iter().all(|expected| parts.next() == Some(expected.as_str())) && parts.all(|part| part != "..")
}

fn claude_session_tag(id: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(id.as_bytes());
    let prefix = [digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7]];
    format!("{:012}", u64::from_be_bytes(prefix) % 1_000_000_000_000)
}

fn user_temporary<'a>(path: &'a str, prefix: &str) -> Option<&'a str> {
    let mut parts = path.strip_prefix(prefix)?.splitn(4, '/');
    let seg = |part: Option<&str>| part.is_some_and(|part| !part.is_empty() && part != "." && part != "..");
    if seg(parts.next()) && seg(parts.next()) && parts.next() == Some("T") { parts.next() } else { None }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn a_user_temporary_directory_is_exactly_two_segments_then_t(
            first in "[A-Za-z0-9_-]{1,8}",
            second in "[A-Za-z0-9_-]{1,12}",
            rest in "[A-Za-z0-9._-]{1,16}",
            kind in prop::sample::select(vec!["T", "C", "0", "X", "t", "TT", "tmp"]),
            root in prop::sample::select(vec!["/var/folders", "/private/var/folders"]),
        ) {
            let path = format!("{root}/{first}/{second}/{kind}/{rest}");
            let short = format!("{root}/{first}/{kind}/{rest}");
            let deep = format!("{root}/{first}/{second}/zz/{kind}/{rest}");
            let bare = format!("{root}/{first}/{second}/T");
            let dot = format!("{root}/./{second}/T/{rest}");
            let dotdot = format!("{root}/{first}/../T/{rest}");
            let nested = format!("{root}/{first}/{second}/T/{rest}/nested");
            prop_assert_eq!(super::below_macos_user_temporary(&path).is_some(), kind == "T");
            prop_assert!(!super::below_macos_user_temporary(&short).is_some());
            prop_assert!(!super::below_macos_user_temporary(&deep).is_some());
            prop_assert!(!super::below_macos_user_temporary(&bare).is_some());
            prop_assert!(!super::below_macos_user_temporary(&dot).is_some());
            prop_assert!(!super::below_macos_user_temporary(&dotdot).is_some());
            prop_assert!(super::below_macos_user_temporary(&nested).is_some());
        }
    }
}
