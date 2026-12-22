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
    if TEMP_ROOTS.iter().any(|r| path.starts_with(r)) {
        return true;
    }
    if crate::engine::resolve::regions::current_os() == "macos"
        && (MACOS_TEMP_ROOTS.iter().any(|r| path.starts_with(r)) || macos_user_temporary(path))
    {
        return true;
    }
    std::env::var("TMPDIR").ok().is_some_and(|t| {
        let t = t.trim_end_matches('/');
        !t.is_empty() && t.starts_with('/') && path.starts_with(&format!("{t}/"))
    })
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
pub(crate) fn macos_user_temporary(path: &str) -> bool {
    user_temporary(path, "/var/folders/") || user_temporary(path, "/private/var/folders/")
}

pub(super) fn matches_session_component(id: &str, path: &str) -> bool {
    if id.len() < 8 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return false;
    }
    let tag = claude_session_tag(id);
    path.split('/').any(|seg| seg == id || seg == tag)
}

fn claude_session_tag(id: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(id.as_bytes());
    let prefix = [digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7]];
    format!("{:012}", u64::from_be_bytes(prefix) % 1_000_000_000_000)
}

fn user_temporary(path: &str, prefix: &str) -> bool {
    let Some(rest) = path.strip_prefix(prefix) else {
        return false;
    };
    let mut parts = rest.split('/');
    let seg = |part: Option<&str>| part.is_some_and(|part| !part.is_empty() && part != "." && part != "..");
    seg(parts.next()) && seg(parts.next()) && parts.next() == Some("T") && parts.next().is_some()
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
            prop_assert_eq!(super::macos_user_temporary(&path), kind == "T");
            prop_assert!(!super::macos_user_temporary(&short));
            prop_assert!(!super::macos_user_temporary(&deep));
            prop_assert!(!super::macos_user_temporary(&bare));
            prop_assert!(!super::macos_user_temporary(&dot));
            prop_assert!(!super::macos_user_temporary(&dotdot));
            prop_assert!(super::macos_user_temporary(&nested));
        }
    }
}
