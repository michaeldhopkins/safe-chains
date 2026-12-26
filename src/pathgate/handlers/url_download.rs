//! Unified filename decision for every command that writes a downloaded file.
//!
//! Every downloader entry declares `download = "<source>"` in its path gate. Its tokens are parsed
//! into a destination folder and sources (`extract`), and every source passes through one function
//! (`resolve_written_name` + `judge_download`):
//! - `WrittenName::Exact(names)` is judged identically to `curl -o <folder>/<name>`.
//! - `WrittenName::Unknown` asks if anything protected could be written in that folder (project
//!   root, a folder holding a harness's config or hooks, a folder on `PATH`, `.git`/frozen). In an
//!   ordinary subfolder (`vendor/`, `downloads/`, `backup/`) it answers as the write gate does now.

use serde::Deserialize;

use super::{Role, gate};
use crate::parse::Token;

mod extract;

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DownloadSource {
    Curl,
    Wget,
    Aria2c,
    Httpie,
    Scp,
    Rsync,
    YtDlp,
    Degit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct UrlOptions(u8);

impl UrlOptions {
    const ALLOW_FTP: u8 = 1 << 0;
    const ALLOW_BARE_HOST: u8 = 1 << 1;
    const INDEX_ON_DIR: u8 = 1 << 2;
    const FORCE_DIRS: u8 = 1 << 3;

    pub(crate) const CURL: Self = Self(0);
    pub(crate) const WGET: Self = Self(Self::ALLOW_FTP | Self::ALLOW_BARE_HOST | Self::INDEX_ON_DIR);
    pub(crate) const WGET_FORCE_DIRS: Self = Self(Self::WGET.0 | Self::FORCE_DIRS);
    pub(crate) const ARIA2C: Self = Self(Self::ALLOW_FTP);
    pub(crate) const HTTPIE: Self = Self(Self::ALLOW_BARE_HOST);

    const fn allow_ftp(self) -> bool {
        self.0 & Self::ALLOW_FTP != 0
    }

    const fn allow_bare_host(self) -> bool {
        self.0 & Self::ALLOW_BARE_HOST != 0
    }

    const fn index_on_dir(self) -> bool {
        self.0 & Self::INDEX_ON_DIR != 0
    }

    const fn force_dirs(self) -> bool {
        self.0 & Self::FORCE_DIRS != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SourceKind {
    HttpUrl,
    Url(UrlOptions),
    RemotePath,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum WrittenName {
    Exact(Vec<String>),
    Unknown,
}

pub(crate) fn check_download(source: DownloadSource, tokens: &[Token]) -> bool {
    match extract::extract(source, tokens) {
        extract::DownloadPlan::Deny => true,
        extract::DownloadPlan::Check { explicit_writes, batches } => {
            explicit_writes.iter().any(|path| gate(Role::Write, path))
                || batches.iter().any(|batch| judge_download(batch.dest_dir.as_deref(), &batch.sources))
        }
    }
}

pub(crate) fn judge_download(dest_dir: Option<&str>, sources: &[(&str, SourceKind)]) -> bool {
    if sources.is_empty() {
        return false;
    }
    if dest_dir == Some("") {
        return true;
    }
    sources.iter().any(|&(source, kind)| match resolve_written_name(source, kind) {
        WrittenName::Exact(names) if !names.is_empty() => names.iter().any(|name| gate(Role::Write, &join_dir(dest_dir, name))),
        WrittenName::Exact(_) | WrittenName::Unknown => unknown_in_folder_denies(dest_dir),
    })
}

pub(crate) fn resolve_written_name(source: &str, kind: SourceKind) -> WrittenName {
    if matches!(kind, SourceKind::Unknown)
        || source.is_empty()
        || source.contains(['\0', '$', '`', '{', '}', '[', ']', '*'])
        || source.contains("__SAFE_CHAINS_")
        || source.contains(crate::cst::eval::PATH_STANDIN)
    {
        return WrittenName::Unknown;
    }
    match kind {
        SourceKind::Unknown => WrittenName::Unknown,
        SourceKind::RemotePath => resolve_remote_path(source),
        SourceKind::HttpUrl => resolve_url(source, UrlOptions::CURL),
        SourceKind::Url(opts) => resolve_url(source, opts),
    }
}

fn join_dir(dir: Option<&str>, name: &str) -> String {
    match dir {
        Some(d) if !d.is_empty() => format!("{}/{name}", d.trim_end_matches('/')),
        _ => name.to_string(),
    }
}

fn unknown_in_folder_denies(dest_dir: Option<&str>) -> bool {
    let folder = match dest_dir {
        None => ".",
        Some("") => return true,
        Some(d) => d,
    };
    if matches!(crate::pathctx::root(), crate::pathctx::Root::Unknown) {
        return true;
    }
    for probe in ["safe-chains-unknown-name", "hooks.json", "settings.json", "safe-chains.toml"] {
        if gate(Role::Write, &join_dir(Some(folder), probe)) {
            return true;
        }
    }
    let placed = crate::pathctx::place(folder, None);
    let is_root = |p: &str| matches!(p.trim_end_matches('/'), "" | ".");
    if is_root(placed.spelled()) || is_root(placed.judged()) {
        return true;
    }
    crate::engine::resolve::regions::opencode_places::folder_holds_protected(folder)
        || crate::engine::resolve::frozen_reach::frozen_below(folder, true).is_some()
}

fn resolve_remote_path(source: &str) -> WrittenName {
    if source.contains('?') {
        return WrittenName::Unknown;
    }
    let remote_path = if source.len() >= 8 && source.as_bytes()[..8].eq_ignore_ascii_case(b"rsync://") {
        let rest = &source[8..];
        let Some((_, after_host)) = rest.split_once('/') else {
            return WrittenName::Unknown;
        };
        let Some((_, path)) = after_host.split_once('/') else {
            return WrittenName::Unknown;
        };
        path
    } else if let Some((head, after)) = source.split_once("::")
        && !head.contains('/')
    {
        let Some((_, path)) = after.split_once('/') else {
            return WrittenName::Unknown;
        };
        path
    } else if let Some((head, path)) = source.split_once(':')
        && !head.contains('/')
    {
        path
    } else {
        return WrittenName::Unknown;
    };
    if remote_path.is_empty() || remote_path.ends_with('/') {
        return WrittenName::Unknown;
    }
    let Some(name) = remote_path.rsplit('/').next() else {
        return WrittenName::Unknown;
    };
    if name.is_empty() || name == "." || name == ".." || name.contains('\\') {
        return WrittenName::Unknown;
    }
    WrittenName::Exact(vec![name.to_string()])
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UrlScheme {
    Http,
    Ftp,
}

fn resolve_url(url: &str, opts: UrlOptions) -> WrittenName {
    let Some((scheme, after_scheme)) = strip_url_scheme(url, opts) else {
        return WrittenName::Unknown;
    };
    if scheme == UrlScheme::Ftp && after_scheme.contains('?') {
        return WrittenName::Unknown;
    }
    let Some(before_hash) = after_scheme.split('#').next() else {
        return WrittenName::Unknown;
    };
    let before_query = match scheme {
        UrlScheme::Http => match before_hash.split('?').next() {
            Some(head) => head,
            None => return WrittenName::Unknown,
        },
        UrlScheme::Ftp => before_hash,
    };
    let (authority, path_after_slash) = match before_query.split_once('/') {
        Some((auth, path)) => (auth, Some(path)),
        None => (before_query, None),
    };
    if authority.is_empty() || authority == "." || authority == ".." {
        return WrittenName::Unknown;
    }
    let Some(raw_path) = path_after_slash.filter(|p| !p.is_empty() && !p.ends_with('/')) else {
        if !opts.index_on_dir() {
            return WrittenName::Unknown;
        }
        let mut out = vec!["index.html".to_string()];
        if opts.force_dirs()
            && let Some(trimmed) = path_after_slash.map(|p| p.trim_end_matches('/')).filter(|p| !p.is_empty())
        {
            out.push(format!("{trimmed}/index.html"));
        }
        return WrittenName::Exact(out);
    };
    let path = match scheme {
        UrlScheme::Ftp => match strip_ftp_typecode(raw_path) {
            Some(clean) => clean,
            None => return WrittenName::Unknown,
        },
        UrlScheme::Http => raw_path,
    };
    if path.is_empty() || path.ends_with('/') {
        return WrittenName::Unknown;
    }
    let Some(raw_name) = path.rsplit('/').next() else {
        return WrittenName::Unknown;
    };
    let Some(decoded) = decode_filename(raw_name) else {
        return WrittenName::Unknown;
    };
    let mut out = vec![raw_name.to_string()];
    if decoded != raw_name {
        out.push(decoded.clone());
    }
    if scheme == UrlScheme::Ftp
        && let Some((head, _)) = decoded.split_once(';')
        && !head.is_empty()
        && !out.iter().any(|n| n == head)
    {
        out.push(head.to_string());
    }
    if opts.force_dirs() {
        out.push(path.to_string());
        if let Some(decoded_path) = percent_decode_utf8(path)
            && decoded_path != path
        {
            out.push(decoded_path);
        }
    }
    WrittenName::Exact(out)
}

/// Strip RFC 1738 FTP `;type=x` parameters (which wget drops before naming the local file).
/// Returns `None` if a `;` appears in an earlier path segment, where client parsing diverges.
fn strip_ftp_typecode(path: &str) -> Option<&str> {
    let Some((before_semi, _)) = path.split_once(';') else {
        return Some(path);
    };
    let last_slash = path.rfind('/');
    if last_slash.is_some_and(|slash| slash > before_semi.len()) {
        return None;
    }
    Some(before_semi)
}

fn strip_url_scheme(url: &str, opts: UrlOptions) -> Option<(UrlScheme, &str)> {
    if let Some((scheme, rest)) = url.split_once("://") {
        if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") {
            return Some((UrlScheme::Http, rest));
        }
        if opts.allow_ftp() && (scheme.eq_ignore_ascii_case("ftp") || scheme.eq_ignore_ascii_case("ftps")) {
            return Some((UrlScheme::Ftp, rest));
        }
        return None;
    }
    if !opts.allow_bare_host() {
        return None;
    }
    if url.len() >= 5 && url.as_bytes()[..5].eq_ignore_ascii_case(b"file:") {
        return None;
    }
    if let Some((head, tail)) = url.split_once(':') {
        let port = tail.split(['/', '?', '#']).next().unwrap_or("");
        if head.contains('/') || port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    Some((UrlScheme::Http, url))
}

fn decode_filename(raw: &str) -> Option<String> {
    if raw.is_empty() || raw == "." || raw == ".." || raw.contains(['/', '\\']) {
        return None;
    }
    let decoded = percent_decode_utf8(raw)?;
    if decoded.is_empty()
        || decoded == "."
        || decoded == ".."
        || decoded.contains(['/', '\\', '\0', '$', '`', '*', '?', '[', ']', '{', '}'])
    {
        return None;
    }
    Some(decoded)
}

fn percent_decode_utf8(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hi = hex_digit(*bytes.get(i + 1)?)?;
            let lo = hex_digit(*bytes.get(i + 2)?)?;
            let decoded = (hi << 4) | lo;
            if decoded == 0 {
                return None;
            }
            out.push(decoded);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{DownloadSource, SourceKind, UrlOptions, WrittenName, check_download, resolve_written_name};
    use crate::parse::Token;
    use crate::pathgate::{all_downloader_entries, should_deny};

    fn toks(words: &[&str]) -> Vec<Token> {
        words.iter().map(|w| Token::from_test(w)).collect()
    }

    const PROTECTED: &[&str] =
        &["opencode.json", "opencode.jsonc", ".envrc", ".safe-chains.toml", ".git", ".jj", ".hg", ".sl", ".opencode"];

    fn invocation_for(cmd: &str, source: DownloadSource, url: &str, remote: &str) -> Vec<Token> {
        match source {
            DownloadSource::Curl => toks(&[cmd, "-O", url]),
            DownloadSource::Wget => toks(&[cmd, url]),
            DownloadSource::Aria2c => toks(&[cmd, url]),
            DownloadSource::Httpie => toks(&[cmd, "--download", url]),
            DownloadSource::Scp => toks(&[cmd, remote, "."]),
            DownloadSource::Rsync => toks(&[cmd, remote, "."]),
            DownloadSource::YtDlp => toks(&[cmd, url]),
            DownloadSource::Degit => toks(&[cmd, "evil/repo"]),
        }
    }

    proptest! {
        #[test]
        fn every_downloader_entry_asks_for_any_url_naming_a_protected_file(
            which in 0..PROTECTED.len(),
            host in "[a-z]{3,10}\\.[a-z]{2,4}",
            prefix in prop_oneof![Just(String::new()), "[a-z0-9_-]{1,8}/"],
            suffix in prop_oneof![Just(String::new()), Just("?v=1".to_string()), Just("#top".to_string())],
        ) {
            let entries = all_downloader_entries();
            prop_assert!(entries.len() >= 8, "expected at least 8 downloader entries, found {}", entries.len());
            let name = PROTECTED[which];
            let url = format!("https://{host}/{prefix}{name}{suffix}");
            let remote = format!("{host}:/{prefix}{name}");
            let explicit = should_deny("curl", &toks(&["curl", "-o", name, "https://example.com"]));
            prop_assert!(explicit, "baseline curl -o {} must deny", name);
            for (cmd, source) in &entries {
                let tokens = invocation_for(cmd, *source, &url, &remote);
                prop_assert!(should_deny(cmd, &tokens), "downloader `{cmd}` ({source:?}) allowed {:?}", tokens);
            }
        }

        #[test]
        fn ftp_typecode_is_stripped_and_query_or_wildcard_is_unknown(
            which in 0..PROTECTED.len(),
            host in "[a-z]{3,10}\\.[a-z]{2,4}",
            scheme in prop_oneof![Just("ftp"), Just("ftps")],
            typecode in prop_oneof![Just("a"), Just("i"), Just("d"), Just("A"), Just("I")],
        ) {
            let name = PROTECTED[which];
            let kind = SourceKind::Url(UrlOptions::WGET);
            let typed = format!("{scheme}://{host}/{name};type={typecode}");
            prop_assert_eq!(resolve_written_name(&typed, kind), WrittenName::Exact(vec![name.to_string()]));
            prop_assert!(should_deny("wget", &toks(&["wget", &typed])), "wget {} must deny", typed);

            let wild = format!("{scheme}://{host}/{name}?x");
            prop_assert_eq!(resolve_written_name(&wild, kind), WrittenName::Unknown);
            prop_assert!(should_deny("wget", &toks(&["wget", &wild])), "wget {} must deny", wild);
        }

        #[test]
        fn ordinary_url_filenames_remain_allowed_for_curl_and_wget(
            host in "[a-z]{3,10}\\.[a-z]{2,4}",
            stem in "[a-z][a-z0-9_-]{1,10}",
            ext in prop_oneof![Just("tar.gz"), Just("zip"), Just("txt"), Just("csv")],
        ) {
            let url = format!("https://{host}/releases/{stem}.{ext}");
            prop_assert!(!check_download(DownloadSource::Curl, &toks(&["curl", "-O", &url])), "curl -O {}", url);
            prop_assert!(!check_download(DownloadSource::Wget, &toks(&["wget", &url])), "wget {}", url);
            let remote = format!("{host}:releases/{stem}.{ext}");
            prop_assert!(!check_download(DownloadSource::Scp, &toks(&["scp", &remote, "."])), "scp {}", remote);
            prop_assert!(!check_download(DownloadSource::Rsync, &toks(&["rsync", &remote, "."])), "rsync {}", remote);
        }

        #[test]
        fn globbed_or_unreadable_urls_always_deny_when_deriving_filename(
            host in "[a-z]{3,10}\\.[a-z]{2,4}",
            glob in prop_oneof![Just("{a,b}"), Just("[1-3]"), Just("file*"), Just("%ZZ"), Just("")],
        ) {
            let url = format!("https://{host}/{glob}");
            prop_assert!(check_download(DownloadSource::Curl, &toks(&["curl", "-O", &url])), "curl -O {}", url);
            if !glob.is_empty() {
                prop_assert!(check_download(DownloadSource::Wget, &toks(&["wget", &url])), "wget {}", url);
            }
        }
    }
}
