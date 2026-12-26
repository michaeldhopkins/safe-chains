use std::borrow::Cow;

use super::{DownloadBatch, DownloadPlan, flag_consumes_next, has_scheme, is_only_help_or_version, join_explicit, opt_val};
use crate::parse::Token;
use crate::pathgate::handlers::url_download::{SourceKind, UrlOptions};

pub(super) fn is_bare_host_url(word: &str, require_path: bool) -> bool {
    if word.is_empty() || word.starts_with(['.', '/', '~', '-']) || word.contains(['\\', '\0']) || word.contains("://") {
        return false;
    }
    let (host_port, rest) = word.find(['/', '?', '#']).map_or((word, ""), |i| (&word[..i], &word[i..]));
    let (host, has_port) = match host_port.split_once(':') {
        Some((h, p)) if !p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit()) => (h, true),
        Some(_) => return false,
        None => (host_port, false),
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let (mut count, mut all_ipv4, mut last) = (0usize, true, "");
    for label in host.split('.') {
        if label.is_empty()
            || label.starts_with('-')
            || label.ends_with('-')
            || !label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return false;
        }
        all_ipv4 &= label.len() <= 3 && label.bytes().all(|b| b.is_ascii_digit());
        count += 1;
        last = label;
    }
    (count == 4 && all_ipv4)
        || (count >= 2
            && last.len() >= 2
            && last.bytes().all(|b| b.is_ascii_alphabetic())
            && (!require_path || has_port || rest.starts_with('/')))
}

fn parse_aria2c_short<'a>(
    cluster: &'a str,
    next: Option<&'a str>,
    force_seq: &mut bool,
    explicit_out: &mut Option<Option<&'a str>>,
    dir: &mut Option<&'a str>,
) -> usize {
    for (idx, &b) in cluster.as_bytes().iter().enumerate() {
        let rest = &cluster[idx + 1..];
        let val = if rest.is_empty() { next } else { Some(rest) };
        let step = 1 + usize::from(rest.is_empty() && next.is_some());
        match b {
            b'Z' => *force_seq = true,
            b'o' => {
                *explicit_out = Some(val);
                return step;
            }
            b'd' => {
                *dir = val;
                return step;
            }
            b'U' | b'j' | b'k' | b'l' | b'm' | b's' | b't' | b'x' => return step,
            _ => {}
        }
    }
    1
}

pub(super) fn extract_aria2c<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    if is_only_help_or_version(tokens, &["--help", "-h", "--version", "-v"]) {
        return DownloadPlan::none();
    }
    let (standalone, valued) = crate::registry::command_flag_sets("aria2c").unwrap_or((&[], &[]));
    let (mut urls, mut explicit_out, mut dir) = (Vec::new(), None, None);
    let (mut force_seq, mut no_metalink, mut no_torrent, mut i) = (false, false, false, 1);
    while i < tokens.len() {
        let (t, next) = (tokens[i].as_str(), tokens.get(i + 1).map(Token::as_str));
        if t == "--" {
            urls.extend(tokens[i + 1..].iter().map(Token::as_str));
            break;
        }
        let step = if let Some((val, step)) = opt_val(t, next, "-o", "--out") {
            explicit_out = Some(val);
            step
        } else if let Some((val, step)) = opt_val(t, next, "-d", "--dir") {
            dir = val;
            step
        } else if let Some((val, step)) = opt_val(t, next, "", "--follow-metalink") {
            no_metalink = val == Some("false");
            step
        } else if let Some((val, step)) = opt_val(t, next, "", "--follow-torrent") {
            no_torrent = val == Some("false");
            step
        } else if matches!(t, "-Z" | "--force-sequential") || t.starts_with("--force-sequential=") {
            force_seq = true;
            1
        } else if t.starts_with("--") {
            1 + usize::from(!t.contains('=') && flag_consumes_next(t, standalone, valued))
        } else if let Some(cluster) = t.strip_prefix('-').filter(|c| !c.is_empty()) {
            parse_aria2c_short(cluster, next, &mut force_seq, &mut explicit_out, &mut dir)
        } else {
            urls.push(t);
            1
        };
        i += step;
    }
    if urls.is_empty() || urls.iter().any(|u| !has_scheme(u, &["http", "https", "ftp", "ftps"])) {
        return DownloadPlan::Deny;
    }
    let mut explicit_writes = Vec::new();
    if let Some(out) = explicit_out {
        let Some(path) = out.filter(|p| !p.is_empty()) else {
            return DownloadPlan::Deny;
        };
        explicit_writes.push(join_explicit(dir, path));
        if !force_seq && no_metalink && no_torrent {
            return DownloadPlan::Check { explicit_writes, batches: Vec::new() };
        }
    }
    let mut sources: Vec<(&'a str, SourceKind)> = urls.iter().map(|&u| (u, SourceKind::Url(UrlOptions::ARIA2C))).collect();
    sources.push(("", SourceKind::Unknown));
    DownloadPlan::Check { explicit_writes, batches: vec![DownloadBatch { dest_dir: dir.map(Cow::Borrowed), sources }] }
}

fn is_http_method(word: &str) -> bool {
    matches!(word.to_ascii_uppercase().as_str(), "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS" | "TRACE" | "CONNECT")
}

fn is_httpie_url(word: &str) -> bool {
    has_scheme(word, &["http", "https"])
        || word.strip_prefix(':').is_some_and(|rest| {
            let port = rest.split(['/', '?', '#']).next().unwrap_or("");
            !port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit())
        })
        || is_bare_host_url(word, false)
}

fn is_httpie_item(word: &str) -> bool {
    word.contains('=') || (word.contains(':') && !word.contains("://"))
}

pub(super) fn extract_httpie<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    if is_only_help_or_version(tokens, &["--help", "-h", "--version"]) {
        return DownloadPlan::none();
    }
    let cmd = crate::registry::canonical_name(tokens[0].command_name());
    let (standalone, valued) = crate::registry::command_flag_sets(cmd).unwrap_or((&[], &[]));
    let (mut download, mut explicit_out, mut positionals, mut i) = (false, None, Vec::new(), 1);
    while i < tokens.len() {
        let (t, next) = (tokens[i].as_str(), tokens.get(i + 1).map(Token::as_str));
        if t == "--" {
            positionals.extend(tokens[i + 1..].iter().map(Token::as_str));
            break;
        }
        let step = if let Some((val, step)) = opt_val(t, next, "-o", "--output") {
            explicit_out = Some(val);
            step
        } else if matches!(t, "-d" | "--download") {
            download = true;
            1
        } else if t.starts_with("--") {
            1 + usize::from(!t.contains('=') && flag_consumes_next(t, standalone, valued))
        } else if let Some(cluster) = t.strip_prefix('-').filter(|c| !c.is_empty()) {
            let mut advance = 1;
            for (idx, &b) in cluster.as_bytes().iter().enumerate() {
                let rest = &cluster[idx + 1..];
                if b == b'd' {
                    download = true;
                } else if matches!(b, b'o' | b'a' | b'A' | b'p' | b's') {
                    if b == b'o' {
                        explicit_out = Some(if rest.is_empty() { next } else { Some(rest) });
                    }
                    advance = 1 + usize::from(rest.is_empty() && next.is_some());
                    break;
                }
            }
            advance
        } else {
            positionals.push(t);
            1
        };
        i += step;
    }
    let (url, items) = match positionals.as_slice() {
        [first, second, rest @ ..] if is_http_method(first) => (*second, rest),
        [first, rest @ ..] if !is_http_method(first) => (*first, rest),
        _ => return DownloadPlan::Deny,
    };
    if !is_httpie_url(url) || items.iter().any(|item| !is_httpie_item(item)) {
        return DownloadPlan::Deny;
    }
    if let Some(out) = explicit_out {
        return match out.filter(|p| !p.is_empty()) {
            Some(path) => DownloadPlan::Check { explicit_writes: vec![path.to_string()], batches: Vec::new() },
            None => DownloadPlan::Deny,
        };
    }
    if !download {
        return DownloadPlan::none();
    }
    DownloadPlan::Check {
        explicit_writes: Vec::new(),
        batches: vec![DownloadBatch {
            dest_dir: None,
            sources: vec![(url, SourceKind::Url(UrlOptions::HTTPIE)), ("", SourceKind::Unknown)],
        }],
    }
}
