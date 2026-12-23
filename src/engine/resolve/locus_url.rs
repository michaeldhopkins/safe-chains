//! Telling a URL from a filesystem path.

/// The LOCAL path a `file:` URL names, or `None` when `path` is not a `file:` URL. Schemes are
/// case-insensitive; handles `file:///p`, `file://host/p`, and `file:/p`.
pub(crate) fn file_url_local(path: &str) -> Option<&str> {
    if path.len() < 5 || !path.as_bytes()[..5].eq_ignore_ascii_case(b"file:") {
        return None;
    }
    let rest = &path[5..];
    Some(
        rest.strip_prefix("//")
            .map_or(rest, |authority| authority.find('/').map_or("", |i| &authority[i..])),
    )
}

fn valid_scheme(scheme: &str) -> bool {
    scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
}

fn direct_network_url(path: &str) -> bool {
    let Some(idx) = path.find("://") else {
        return false;
    };
    valid_scheme(&path[..idx]) && has_host(&path[idx + 3..])
}

/// Whether `path` is a network URL: a `scheme://…` whose scheme is well-formed (a letter, then
/// letters / digits / `+` / `-` / `.`). A local path that merely contains `://` is not a URL.
pub(crate) fn is_network_url(path: &str) -> bool {
    if direct_network_url(path) {
        return true;
    }
    path.split_once(':')
        .is_some_and(|(outer, rest)| !outer.eq_ignore_ascii_case("file") && valid_scheme(outer) && direct_network_url(rest))
}

/// A URL needs a HOST. `s3://../../.ssh/id_rsa` has none, so it is not a URL at all — it is a
/// local path wearing a scheme, and a generic reader hands it straight to the OS, which walks the
/// `..` and opens the key. Treating it as a URL meant skipping the local-path checks entirely,
/// which was harmless only while every path it could climb to was refused anyway.
///
/// Deliberately narrow. A real `https://example.com/.ssh/id_rsa` still classifies as a URL and is
/// the network handler's business, not the shield's.
fn has_host(after_scheme: &str) -> bool {
    let authority = after_scheme.split(['/', '?', '#']).next().unwrap_or("");
    !authority.is_empty() && authority != "." && authority != ".."
}

/// Whether `path` is a URL rather than a filesystem path: a `scheme://…` or a `file:` URL.
///
/// Admitting a URL is right for a network OPERAND, where the command's own handler gates the
/// network. It is wrong for an EXECUTOR, which has to be a local file the project owns — see
/// `execute_file_verdict`.
pub(crate) fn is_url(path: &str) -> bool {
    file_url_local(path).is_some() || is_network_url(path)
}

/// Whether a scheme-URL string, read as a local filesystem path, climbs above cwd.
pub(crate) fn url_escapes_cwd(url: &str) -> bool {
    let mut depth: i32 = 0;
    for seg in url.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                depth -= 1;
                if depth < 0 {
                    return true;
                }
            }
            _ => depth += 1,
        }
    }
    false
}

/// Whether `path` is a network URL without expansion sentinels or a `..` escape above cwd.
pub(crate) fn is_non_escaping_network_url(path: &str) -> bool {
    is_network_url(path) && !path.contains('$') && !path.contains("__SAFE_CHAINS_") && !url_escapes_cwd(path)
}

/// Whether `word` begins with a valid URI scheme prefix followed by `:`.
pub(crate) fn has_scheme_prefix(word: &str) -> bool {
    word.split_once(':').is_some_and(|(scheme, _)| valid_scheme(scheme))
}

fn has_slashless_uri_scheme(word: &str) -> bool {
    if word.contains(char::is_whitespace) || !has_scheme_prefix(word) {
        return false;
    }
    let Some((scheme, rest)) = word.split_once(':') else {
        return false;
    };
    const SLASHLESS: &[&str] = &["about", "cid", "data", "geo", "javascript", "magnet", "mailto", "mid", "news", "sms", "tel", "urn"];
    SLASHLESS.iter().any(|s| scheme.eq_ignore_ascii_case(s)) && !rest.starts_with('/') && !url_escapes_cwd(word)
}

fn is_colon_remote_spec(word: &str) -> bool {
    !word.starts_with('-') && word.find(':').is_some_and(|c| !word[..c].contains('/'))
}

fn is_git_scp_remote(word: &str) -> bool {
    !word.starts_with('-') && word.split_once(':').is_some_and(|(head, _)| head.contains('@') && !head.contains(['/', '{', '~']))
}

fn tar_archive_index(args: &[&str]) -> Option<usize> {
    const VALUED: &[&str] = &[
        "-b", "-C", "-F", "-H", "-I", "-K", "-L", "-N", "-R", "-T", "-V", "-X", "--directory", "--blocking-factor", "--format",
        "--files-from", "--exclude-from", "--new-volume-script", "--info-script", "--newer", "--tape-length", "--label",
    ];
    let mut skip_next = false;
    let mut want_dashless_archive = false;
    let mut first_positional = true;
    for (idx, &arg) in args.iter().enumerate().skip(1) {
        if std::mem::take(&mut skip_next) {
            continue;
        }
        if arg == "--" {
            return None;
        }
        if arg == "-f" || arg == "--file" {
            return (idx + 1 < args.len()).then_some(idx + 1);
        }
        if arg.starts_with("--file=") {
            return Some(idx);
        }
        if arg.starts_with("--") {
            skip_next = VALUED.contains(&arg) && !arg.contains('=');
            continue;
        }
        if arg.starts_with('-') && arg.len() > 1 {
            if arg.ends_with('f') {
                return (idx + 1 < args.len()).then_some(idx + 1);
            }
            if arg[1..].contains('f') {
                return None;
            }
            if VALUED.iter().any(|f| arg.ends_with(&f[1..])) {
                skip_next = true;
            }
            continue;
        }
        if std::mem::take(&mut first_positional) {
            if arg.contains('f') {
                want_dashless_archive = true;
            }
            continue;
        }
        if std::mem::take(&mut want_dashless_archive) {
            return Some(idx);
        }
    }
    None
}

fn cpio_archive_arg(args: &[&str], idx: usize) -> bool {
    let Some(prev) = idx.checked_sub(1).and_then(|i| args.get(i).copied()) else {
        return false;
    };
    prev == "--file" || (prev.starts_with('-') && !prev.starts_with("--") && prev.ends_with(['F', 'I', 'O']))
}

/// Classification of an expanded word as a `file:` local path, a network URL, or a local path.
pub(crate) enum ExpandedUrl<'a> {
    File(&'a str),
    NetworkAllowed,
    NetworkDenied,
    Path,
}

/// Classify `word` as a `file:` local path, a network URL, or an ordinary path.
pub(crate) fn classify_url_or_path(word: &str) -> ExpandedUrl<'_> {
    if let Some(local) = file_url_local(word) {
        ExpandedUrl::File(local)
    } else if is_network_url(word) {
        if is_non_escaping_network_url(word) { ExpandedUrl::NetworkAllowed } else { ExpandedUrl::NetworkDenied }
    } else {
        ExpandedUrl::Path
    }
}

/// Extract the local path portion of `expanded` unless it is an allowed network URL.
pub(crate) fn local_expanded_path(expanded: &str) -> Option<&str> {
    match classify_url_or_path(expanded) {
        ExpandedUrl::File(local) => Some(local),
        ExpandedUrl::NetworkAllowed => None,
        ExpandedUrl::NetworkDenied | ExpandedUrl::Path => Some(expanded),
    }
}

/// Whether `word` is a shell environment variable assignment preceding a command.
pub(crate) fn is_env_assignment(word: &str) -> bool {
    !word.starts_with('-')
        && word
            .split_once('=')
            .is_some_and(|(name, _)| !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
}

/// Whether `word` at `idx` in `args` is a remote operand for `verb` rather than a local path.
pub(crate) fn is_command_remote_operand(verb: &str, args: &[&str], word: &str, idx: usize) -> bool {
    if is_non_escaping_network_url(word) {
        return true;
    }
    match verb {
        "scp" | "sftp" | "rsync" => is_colon_remote_spec(word),
        "git" => is_git_scp_remote(word),
        "tar" | "gtar" | "bsdtar" => !args.contains(&"--force-local") && tar_archive_index(args) == Some(idx) && is_colon_remote_spec(word),
        "cpio" => !args.contains(&"--force-local") && cpio_archive_arg(args, idx) && is_colon_remote_spec(word),
        "open" => !word.starts_with('-') && file_url_local(word).is_none() && has_scheme_prefix(word),
        "curl" | "wget" | "http" | "xh" | "aria2c" | "axel" | "fetch" => !word.starts_with('-') && has_slashless_uri_scheme(word),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{file_url_local, is_url};
    use proptest::prelude::*;

    proptest! {
        /// Every spelling of a `file:` URL names the absolute path inside it, and is a URL.
        #[test]
        fn a_file_url_names_the_local_path_inside_it(
            path in "(/[a-zA-Z0-9_.]{1,6}){1,4}",
            scheme in "[fF][iI][lL][eE]",
            host in "[a-z]{1,6}",
        ) {
            for url in [format!("{scheme}://{path}"), format!("{scheme}:{path}"), format!("{scheme}://{host}{path}")] {
                prop_assert_eq!(file_url_local(&url), Some(path.as_str()), "{}", url);
                prop_assert!(is_url(&url), "{}", url);
            }
        }

        /// A plain path is never a URL, and a scheme with no host is a local path wearing a scheme.
        #[test]
        fn a_path_or_a_hostless_scheme_is_not_a_url(
            path in "(/[a-zA-Z0-9_]{1,6}){1,4}",
            scheme in "[a-z][a-z0-9+.-]{0,5}",
        ) {
            prop_assert!(!is_url(&path));
            let hostless = format!("{scheme}://..{path}");
            prop_assert!(scheme.eq_ignore_ascii_case("file") || !is_url(&hostless), "{}", hostless);
            let hosted = format!("{scheme}://example.com{path}");
            prop_assert!(is_url(&hosted), "{}", hosted);
        }
    }
}
