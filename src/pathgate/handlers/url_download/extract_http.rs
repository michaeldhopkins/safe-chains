use std::borrow::Cow;

use super::super::flags::{self, flags_allowed};
use super::{DownloadBatch, DownloadPlan, flag_consumes_next, has_scheme, is_only_help_or_version, join_explicit, opt_val};
use crate::parse::Token;
use crate::pathgate::handlers::url_download::{SourceKind, UrlOptions};

pub(super) fn is_bare_host_url(word: &str) -> bool {
    if word.is_empty() || word.starts_with(['.', '/', '~', '-']) || word.contains(['\\', '\0']) || word.contains("://") {
        return false;
    }
    let host_port = word.find(['/', '?', '#']).map_or(word, |i| &word[..i]);
    let host = match host_port.split_once(':') {
        Some((h, p)) if !p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit()) => h,
        Some(_) => return false,
        None => host_port,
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
    if !word.contains(['/', ':']) && crate::pathgate::handlers::gate(crate::pathgate::Role::Write, word) {
        return false;
    }
    (count == 4 && all_ipv4) || (count >= 2 && last.len() >= 2 && last.bytes().all(|b| b.is_ascii_alphabetic()))
}

fn parse_aria2c_short<'a>(
    cluster: &'a str,
    next: Option<&'a str>,
    explicit_out: &mut Option<Option<&'a str>>,
    dir: &mut Option<&'a str>,
) -> usize {
    for (idx, ch) in cluster.char_indices() {
        if !ch.is_ascii() {
            continue;
        }
        let (b, rest) = (ch as u8, &cluster[idx + 1..]);
        let val = if rest.is_empty() { next } else { Some(rest) };
        let step = 1 + usize::from(rest.is_empty() && next.is_some());
        if b == b'o' {
            *explicit_out = Some(val);
            return step;
        }
        if b == b'd' {
            *dir = val;
            return step;
        }
        if flags::ARIA2C.short_takes_value(b) {
            return step;
        }
    }
    1
}

pub(super) fn extract_aria2c<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    if is_only_help_or_version(tokens, &["--help", "-h", "--version", "-v"]) {
        return DownloadPlan::none();
    }
    if !flags_allowed(&flags::ARIA2C, tokens) {
        return DownloadPlan::Deny;
    }
    let (mut urls, mut explicit_out, mut dir) = (Vec::new(), None, None);
    let (mut no_metalink, mut no_torrent, mut i) = (false, false, 1);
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
        } else if t.starts_with("--") {
            1 + usize::from(flags::ARIA2C.long_takes_value(t))
        } else if let Some(cluster) = t.strip_prefix('-').filter(|c| !c.is_empty()) {
            parse_aria2c_short(cluster, next, &mut explicit_out, &mut dir)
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
        if no_metalink && no_torrent {
            return DownloadPlan::Check { explicit_writes, batches: Vec::new() };
        }
    }
    let mut sources: Vec<(&'a str, SourceKind)> = urls.iter().map(|&u| (u, SourceKind::Url(UrlOptions::ARIA2C))).collect();
    sources.push(("", SourceKind::Unknown));
    DownloadPlan::Check { explicit_writes, batches: vec![DownloadBatch { dest_dir: dir.map(Cow::Borrowed), sources }] }
}

fn is_safe_http_method(word: &str) -> bool {
    let methods = crate::registry::handler_policy_flag_sets("curl", "methods").map_or(&[][..], |(s, _)| s);
    methods.iter().any(|method| method.eq_ignore_ascii_case(word))
}

fn is_httpie_url(word: &str) -> bool {
    has_scheme(word, &["http", "https"])
        || word.strip_prefix(':').is_some_and(|rest| {
            let port = rest.split(['/', '?', '#']).next().unwrap_or("");
            !port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit())
        })
        || is_bare_host_url(word)
}

fn is_safe_httpie_item(word: &str) -> bool {
    if word.contains(['\r', '\n']) {
        return false;
    }
    let Some(pos) = word.find(['=', ':', '@', ';']) else {
        return false;
    };
    let key = &word[..pos];
    if key.is_empty() || key.contains('\\') {
        return false;
    }
    let rest = &word[pos..];
    if let Some(after_eq) = rest.strip_prefix("==") {
        return !after_eq.starts_with('@');
    }
    if let Some(after_colon) = rest.strip_prefix(':') {
        if after_colon.starts_with(['=', '@', ':']) || rest.starts_with("://") {
            return false;
        }
        let headers = crate::registry::handler_policy_flag_sets("curl", "headers").map_or(&[][..], |(s, _)| s);
        let trimmed = key.trim();
        return headers.iter().any(|header| trimmed.eq_ignore_ascii_case(header));
    }
    false
}

pub(super) fn extract_httpie<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    if is_only_help_or_version(tokens, &["--help", "-h", "--version"]) {
        return DownloadPlan::none();
    }
    let cmd = crate::registry::canonical_name(tokens[0].command_name());
    let table = if cmd == "xh" { &flags::XH } else { &flags::HTTPIE };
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
            for (idx, ch) in cluster.char_indices() {
                if !ch.is_ascii() {
                    continue;
                }
                let (b, rest) = (ch as u8, &cluster[idx + 1..]);
                if b == b'd' {
                    download = true;
                } else if table.short_takes_value(b) {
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
        [first, second, rest @ ..] if is_safe_http_method(first) => (*second, rest),
        [first, rest @ ..] if !is_safe_http_method(first) => (*first, rest),
        _ => return DownloadPlan::Deny,
    };
    if !is_httpie_url(url) || items.iter().any(|item| !is_safe_httpie_item(item)) {
        return DownloadPlan::Deny;
    }
    if !download && explicit_out.is_none() {
        return DownloadPlan::none();
    }
    if !flags_allowed(table, tokens) {
        return DownloadPlan::Deny;
    }
    if let Some(out) = explicit_out {
        return match out.filter(|p| !p.is_empty()) {
            Some(path) => DownloadPlan::Check { explicit_writes: vec![path.to_string()], batches: Vec::new() },
            None => DownloadPlan::Deny,
        };
    }
    DownloadPlan::Check {
        explicit_writes: Vec::new(),
        batches: vec![DownloadBatch {
            dest_dir: None,
            sources: vec![(url, SourceKind::Url(UrlOptions::HTTPIE)), ("", SourceKind::Unknown)],
        }],
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        #[test]
        fn httpie_request_items_refuse_all_body_and_file_separators(
            key in "[a-zA-Z][a-zA-Z0-9_-]{0,12}",
            separator in prop::sample::select(&["=", ":=", "@", "=@", ":=@", "==@", ":@", ";"][..]),
            value in "[a-zA-Z0-9_./-]{0,16}",
        ) {
            let item = format!("{key}{separator}{value}");
            prop_assert!(!is_safe_httpie_item(&item), "{}", item);
        }

        #[test]
        fn httpie_methods_match_curl_read_only_methods(
            method in prop::sample::select(&["POST", "PUT", "PATCH", "DELETE", "TRACE", "CONNECT", "PROPFIND", "MKCOL", "post", "delete"][..]),
        ) {
            prop_assert!(!is_safe_http_method(method), "{}", method);
        }

        #[test]
        fn httpie_query_params_and_safe_headers_are_allowed(
            key in "[a-zA-Z][a-zA-Z0-9_-]{0,12}",
            value in "[a-zA-Z0-9][a-zA-Z0-9_./-]{0,15}",
            header in prop::sample::select(&["Accept", "Authorization", "User-Agent", "X-Request-ID"][..]),
        ) {
            let query = format!("{key}=={value}");
            let header_item = format!("{header}:{value}");
            prop_assert!(is_safe_httpie_item(&query), "{}", query);
            prop_assert!(is_safe_httpie_item(&header_item), "{}", header_item);
        }
    }
}
