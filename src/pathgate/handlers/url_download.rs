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
mod flags;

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

    pub(crate) const CURL: Self = Self(0);
    pub(crate) const WGET: Self = Self(Self::ALLOW_FTP | Self::ALLOW_BARE_HOST | Self::INDEX_ON_DIR);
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
    crate::engine::resolve::frozen_reach::folder_holds_protected(folder)
}

fn resolve_remote_path(source: &str) -> WrittenName {
    if source.contains(['?', '\\', '~', '\'', '"', ';', '|', '&', '(', ')', '<', '>']) || source.chars().any(char::is_whitespace) {
        return WrittenName::Unknown;
    }
    let remote_path = if let Some(rest) = strip_prefix_ci(source, "scp://").or_else(|| strip_prefix_ci(source, "sftp://")) {
        if source.contains('%') {
            return WrittenName::Unknown;
        }
        let Some((_, path)) = rest.split_once('/') else {
            return WrittenName::Unknown;
        };
        path
    } else if let Some(rest) = strip_prefix_ci(source, "rsync://") {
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
    if name.is_empty() || name == "." || name == ".." {
        return WrittenName::Unknown;
    }
    WrittenName::Exact(vec![name.to_string()])
}

pub(crate) fn strip_prefix_ci<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    (text.len() >= prefix.len() && text.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())).then(|| &text[prefix.len()..])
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
        return if opts.index_on_dir() { WrittenName::Exact(vec!["index.html".to_string()]) } else { WrittenName::Unknown };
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
        &["opencode.json", "opencode.jsonc", "yt-dlp.conf", ".envrc", ".safe-chains.toml", ".git", ".jj", ".hg", ".sl", ".opencode"];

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

        #[test]
        fn adding_any_unlisted_flag_to_an_approved_download_makes_it_ask(
            tool_idx in 0usize..10,
            flag_kind in 0u8..3,
            long_name in "[a-z][a-z0-9-]{2,12}",
            short_ch in prop::char::range('a', 'z'),
            upper_ch in prop::char::range('A', 'Z'),
            with_value in any::<bool>(),
        ) {
            let baselines: &[(&str, DownloadSource, &[&str])] = &[
                ("curl", DownloadSource::Curl, &["curl", "-O", "https://example.com/a.tgz"]),
                ("wget", DownloadSource::Wget, &["wget", "https://example.com/a.tgz"]),
                ("aria2c", DownloadSource::Aria2c, &["aria2c", "--follow-metalink=false", "--follow-torrent=false", "-o", "a.tgz", "https://example.com/a.tgz"]),
                ("http", DownloadSource::Httpie, &["http", "-d", "-o", "a.tgz", "https://example.com/a.tgz"]),
                ("https", DownloadSource::Httpie, &["https", "-d", "-o", "a.tgz", "https://example.com/a.tgz"]),
                ("xh", DownloadSource::Httpie, &["xh", "-d", "-o", "a.tgz", "https://example.com/a.tgz"]),
                ("scp", DownloadSource::Scp, &["scp", "host:a.tgz", "."]),
                ("rsync", DownloadSource::Rsync, &["rsync", "host:a.tgz", "."]),
                ("yt-dlp", DownloadSource::YtDlp, &["yt-dlp", "-o", "a.mp4", "https://example.com/v"]),
                ("degit", DownloadSource::Degit, &["degit", "user/repo", "downloads"]),
            ];
            let (cmd, source, base) = baselines[tool_idx];
            let table = super::flags::download_table_for(cmd);
            prop_assert!(!check_download(source, &toks(base)), "baseline must be approved: {:?}", base);
            let flag = match flag_kind {
                0 => format!("--{long_name}"),
                1 => format!("-{short_ch}"),
                _ => format!("-{upper_ch}"),
            };
            prop_assume!(!table.admits(&flag));
            prop_assume!(!(cmd == "rsync" && matches!(flag.as_str(), "-n" | "--dry-run" | "--list-only")));
            let mut words: Vec<String> = vec![base[0].to_string()];
            if with_value && flag.starts_with("--") {
                words.push(format!("{flag}=val"));
            } else {
                words.push(flag.clone());
                if with_value {
                    words.push("val".to_string());
                }
            }
            words.extend(base[1..].iter().map(|s| (*s).to_string()));
            let built: Vec<Token> = words.iter().map(|w| Token::from_test(w)).collect();
            prop_assert!(check_download(source, &built), "unlisted flag `{flag}` was not denied on `{cmd}`: {:?}", words);
        }

        #[test]
        fn curl_output_holding_hash_digit_always_denies(
            flag in prop_oneof![Just("-o"), Just("--output"), Just("-sSo")],
            prefix in prop_oneof![Just(""), Just("sub/"), Just("opencode")],
            digit in 0u8..=9,
            suffix in prop_oneof![Just(""), Just(".json"), Just("/out")],
            globoff in any::<bool>(),
        ) {
            let out = format!("{prefix}#{digit}{suffix}");
            let mut words = vec!["curl"];
            if globoff {
                words.push("-g");
            }
            words.push(flag);
            words.push(&out);
            words.push("https://example.com/{a}");
            prop_assert!(check_download(DownloadSource::Curl, &toks(&words)), "curl output `{out}` was not denied");
        }

        #[test]
        fn scp_mixing_local_and_remote_sources_denies_in_either_order(
            local in prop_oneof![Just("a.txt"), Just("downloads/opencode.json"), Just("sub/file")],
            remote in prop_oneof![Just("h:b"), Just("user@host:dir/file.tgz")],
            dest in prop_oneof![Just("."), Just("downloads/")],
            remote_first in any::<bool>(),
        ) {
            let words = if remote_first {
                vec!["scp", remote, local, dest]
            } else {
                vec!["scp", local, remote, dest]
            };
            prop_assert!(check_download(DownloadSource::Scp, &toks(&words)), "mixed scp `{:?}` was not denied", words);
        }

        #[test]
        fn remote_path_with_any_shell_metacharacter_or_quote_denies_scp_and_rsync(
            ch in prop::sample::select(vec![';', '|', '&', '(', ')', '<', '>', '`', '$', '\'', '"']),
            prefix in prop_oneof![Just("h:"), Just("user@h:dir/"), Just("scp://h/"), Just("rsync://h/mod/"), Just("h::mod/")],
            dest in prop_oneof![Just("."), Just("downloads/")],
            dry_run in any::<bool>(),
        ) {
            let remote = format!("{prefix}a{ch}b");
            prop_assert!(
                check_download(DownloadSource::Scp, &toks(&["scp", &remote, dest])),
                "scp allowed remote `{remote}`"
            );
            let rsync_words = if dry_run {
                vec!["rsync", "-n", &remote, dest]
            } else {
                vec!["rsync", &remote, dest]
            };
            prop_assert!(
                check_download(DownloadSource::Rsync, &toks(&rsync_words)),
                "rsync allowed remote `{remote}` (dry_run={dry_run})"
            );
        }

        #[test]
        fn non_ascii_short_cluster_never_panics_any_downloader(
            idx in 0usize..9,
            prefix in prop::sample::select(vec!["", "r", "d", "O"]),
            non_ascii in prop::sample::select(vec!["\u{fffd}", "\u{fffd}\u{fffd}", "é", "日"]),
            tail in prop::sample::select(vec!["", "~/.ssh/key", "o/tmp/x"]),
        ) {
            let cases: &[(&str, DownloadSource, &str)] = &[
                ("curl", DownloadSource::Curl, "https://example.com/a.tgz"),
                ("wget", DownloadSource::Wget, "https://example.com/a.tgz"),
                ("aria2c", DownloadSource::Aria2c, "https://example.com/a.tgz"),
                ("http", DownloadSource::Httpie, "https://example.com/a.tgz"),
                ("xh", DownloadSource::Httpie, "https://example.com/a.tgz"),
                ("scp", DownloadSource::Scp, "host:a.tgz"),
                ("rsync", DownloadSource::Rsync, "host:a.tgz"),
                ("yt-dlp", DownloadSource::YtDlp, "https://example.com/v"),
                ("degit", DownloadSource::Degit, "user/repo"),
            ];
            let (cmd, source, url) = cases[idx];
            let flag = format!("-{prefix}{non_ascii}{tail}");
            prop_assert!(check_download(source, &toks(&[cmd, &flag, url, "."])));
        }
    }

    #[test]
    fn every_excluded_declared_flag_on_an_approved_download_makes_it_ask() {
        let baselines: &[(&str, DownloadSource, &[&str])] = &[
            ("curl", DownloadSource::Curl, &["curl", "-O", "https://example.com/a.tgz"]),
            ("wget", DownloadSource::Wget, &["wget", "https://example.com/a.tgz"]),
            (
                "aria2c",
                DownloadSource::Aria2c,
                &["aria2c", "--follow-metalink=false", "--follow-torrent=false", "-o", "a.tgz", "https://example.com/a.tgz"],
            ),
            ("http", DownloadSource::Httpie, &["http", "-d", "-o", "a.tgz", "https://example.com/a.tgz"]),
            ("xh", DownloadSource::Httpie, &["xh", "-d", "-o", "a.tgz", "https://example.com/a.tgz"]),
            ("scp", DownloadSource::Scp, &["scp", "host:a.tgz", "."]),
            ("rsync", DownloadSource::Rsync, &["rsync", "host:a.tgz", "."]),
            ("yt-dlp", DownloadSource::YtDlp, &["yt-dlp", "-o", "a.mp4", "https://example.com/v"]),
            ("degit", DownloadSource::Degit, &["degit", "user/repo", "downloads"]),
        ];
        for &(cmd, source, base) in baselines {
            let table = super::flags::download_table_for(cmd);
            assert!(!check_download(source, &toks(base)), "baseline must allow: {:?}", base);
            let Some((standalone, valued)) = crate::registry::command_flag_sets(cmd) else {
                continue;
            };
            for &flag in table.standalone.iter().chain(table.two_char_short.iter()) {
                assert!(standalone.iter().any(|s| s == flag), "{cmd}: table standalone flag `{flag}` not declared standalone");
            }
            for &flag in table.valued {
                assert!(valued.iter().any(|v| v == flag), "{cmd}: table valued flag `{flag}` not declared valued");
            }
            for &flag in table.optional_valued {
                assert!(
                    standalone.iter().any(|s| s == flag) && valued.iter().any(|v| v == flag),
                    "{cmd}: table optional_valued flag `{flag}` not declared optional_valued"
                );
            }
            for flag in standalone.iter().chain(valued.iter()) {
                if table.admits(flag) || matches!(flag.as_str(), "--help" | "-h" | "--version" | "-V" | "-v") {
                    continue;
                }
                if cmd == "rsync" && matches!(flag.as_str(), "-n" | "--dry-run" | "--list-only") {
                    continue;
                }
                let mut words: Vec<&str> = vec![base[0], flag.as_str()];
                if valued.contains(flag) && !standalone.contains(flag) {
                    words.push("val");
                }
                words.extend_from_slice(&base[1..]);
                assert!(check_download(source, &toks(&words)), "excluded declared flag `{flag}` was not denied on `{cmd}`: {:?}", words);
            }
        }
        let (yt_s, yt_v) = crate::registry::command_flag_sets("yt-dlp").expect("yt-dlp flag sets");
        for &flag in super::flags::YT_DLP_INFO.standalone {
            assert!(yt_s.iter().any(|s| s == flag), "yt-dlp info standalone flag `{flag}` not declared standalone");
        }
        for &flag in super::flags::YT_DLP_INFO.valued {
            assert!(yt_v.iter().any(|v| v == flag), "yt-dlp info valued flag `{flag}` not declared valued");
        }
    }
}
