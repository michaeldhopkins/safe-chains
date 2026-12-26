use std::borrow::Cow;

use super::{DownloadBatch, DownloadPlan, flag_consumes_next, has_scheme, join_explicit};
use crate::parse::Token;
use crate::pathgate::handlers::url_download::{SourceKind, UrlOptions};

pub(super) fn extract_aria2c<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    let (standalone, valued) = crate::registry::command_flag_sets("aria2c").unwrap_or((&[], &[]));
    let mut urls = Vec::new();
    let mut explicit_out: Option<Option<&'a str>> = None;
    let mut dir: Option<&'a str> = None;
    let mut force_sequential = false;
    let mut info_only = false;
    let mut i = 1;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        let next = tokens.get(i + 1).map(Token::as_str);
        if t == "--" {
            urls.extend(tokens[i + 1..].iter().map(Token::as_str));
            break;
        }
        match t {
            "--help" | "-h" | "--version" | "-v" => info_only = true,
            "-Z" | "--force-sequential" => force_sequential = true,
            "-o" | "--out" => {
                explicit_out = Some(next);
                i += 1 + usize::from(next.is_some());
                continue;
            }
            "-d" | "--dir" => {
                dir = next;
                i += 1 + usize::from(next.is_some());
                continue;
            }
            _ if t.starts_with("--out=") => explicit_out = Some(t.strip_prefix("--out=")),
            _ if t.starts_with("--dir=") => dir = t.strip_prefix("--dir="),
            _ if t.starts_with("--force-sequential=") => force_sequential = true,
            _ if t.starts_with("--") => {
                if !t.contains('=') && flag_consumes_next(t, next, standalone, valued) {
                    i += 2;
                    continue;
                }
            }
            _ if t.starts_with('-') && t.len() > 1 => {
                let mut advance = 1;
                for (idx, &b) in t.as_bytes()[1..].iter().enumerate() {
                    let rest = &t[idx + 2..];
                    match b {
                        b'Z' => force_sequential = true,
                        b'h' | b'v' => info_only = true,
                        b'o' => {
                            explicit_out = Some(if rest.is_empty() { next } else { Some(rest) });
                            advance = 1 + usize::from(rest.is_empty() && next.is_some());
                            break;
                        }
                        b'd' => {
                            dir = if rest.is_empty() { next } else { Some(rest) };
                            advance = 1 + usize::from(rest.is_empty() && next.is_some());
                            break;
                        }
                        b'U' | b'j' | b'k' | b'l' | b'm' | b's' | b't' | b'x' => {
                            advance = 1 + usize::from(rest.is_empty() && next.is_some());
                            break;
                        }
                        _ => {}
                    }
                }
                i += advance;
                continue;
            }
            _ => urls.push(t),
        }
        i += 1;
    }
    if urls.iter().any(|u| !has_scheme(u, &["http", "https", "ftp", "ftps"])) {
        return DownloadPlan::Deny;
    }
    if info_only {
        return DownloadPlan::none();
    }
    let mut explicit_writes = Vec::new();
    let mut batches = Vec::new();
    if let Some(out) = explicit_out
        && !force_sequential
    {
        if let Some(path) = out.filter(|p| !p.is_empty()) {
            explicit_writes.push(join_explicit(dir, path));
        } else if !urls.is_empty() {
            return DownloadPlan::Deny;
        }
        return DownloadPlan::Check { explicit_writes, batches };
    }
    if let Some(Some(path)) = explicit_out
        && !path.is_empty()
    {
        explicit_writes.push(join_explicit(dir, path));
    }
    if urls.is_empty() {
        return DownloadPlan::none();
    }
    let kind = SourceKind::Url(UrlOptions::ARIA2C);
    let mut sources: Vec<(&'a str, SourceKind)> = urls.iter().map(|&u| (u, kind)).collect();
    sources.push(("", SourceKind::Unknown));
    batches.push(DownloadBatch { dest_dir: dir.map(Cow::Borrowed), sources });
    DownloadPlan::Check { explicit_writes, batches }
}

fn is_http_method(word: &str) -> bool {
    matches!(word.to_ascii_uppercase().as_str(), "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS" | "TRACE" | "CONNECT")
}

fn is_httpie_url(word: &str) -> bool {
    if has_scheme(word, &["http", "https"]) {
        return true;
    }
    if let Some(rest) = word.strip_prefix(':') {
        let port = rest.split(['/', '?', '#']).next().unwrap_or("");
        return !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit());
    }
    word == "localhost" || word.strip_prefix("localhost").is_some_and(|rest| rest.starts_with([':', '/', '?', '#']))
}

fn is_httpie_item(word: &str) -> bool {
    word.contains(['=', ':'])
}

pub(super) fn extract_httpie<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    let cmd = crate::registry::canonical_name(tokens[0].command_name());
    let (standalone, valued) = crate::registry::command_flag_sets(cmd).unwrap_or((&[], &[]));
    let mut download = false;
    let mut explicit_out: Option<Option<&'a str>> = None;
    let mut positionals = Vec::new();
    let mut i = 1;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        let next = tokens.get(i + 1).map(Token::as_str);
        if t == "--" {
            positionals.extend(tokens[i + 1..].iter().map(Token::as_str));
            break;
        }
        match t {
            "-d" | "--download" => download = true,
            "-o" | "--output" => {
                explicit_out = Some(next);
                i += 1 + usize::from(next.is_some());
                continue;
            }
            _ if t.starts_with("--output=") => explicit_out = Some(t.strip_prefix("--output=")),
            _ if t.starts_with("--") => {
                if !t.contains('=') && flag_consumes_next(t, next, standalone, valued) {
                    i += 2;
                    continue;
                }
            }
            _ if t.starts_with('-') && t.len() > 1 => {
                let mut advance = 1;
                for (idx, &b) in t.as_bytes()[1..].iter().enumerate() {
                    let rest = &t[idx + 2..];
                    match b {
                        b'd' => download = true,
                        b'o' => {
                            explicit_out = Some(if rest.is_empty() { next } else { Some(rest) });
                            advance = 1 + usize::from(rest.is_empty() && next.is_some());
                            break;
                        }
                        b'a' | b'A' | b'p' | b's' => {
                            advance = 1 + usize::from(rest.is_empty() && next.is_some());
                            break;
                        }
                        _ => {}
                    }
                }
                i += advance;
                continue;
            }
            _ => positionals.push(t),
        }
        i += 1;
    }
    let (url, items) = match positionals.as_slice() {
        [] => (None, &[][..]),
        [first, second, rest @ ..] if is_http_method(first) => (Some(*second), rest),
        [first, rest @ ..] if !is_http_method(first) => (Some(*first), rest),
        _ => return DownloadPlan::Deny,
    };
    if let Some(u) = url
        && (!is_httpie_url(u) || items.iter().any(|item| !is_httpie_item(item)))
    {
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
    let Some(url) = url else {
        return DownloadPlan::Deny;
    };
    let kind = SourceKind::Url(UrlOptions::HTTPIE);
    DownloadPlan::Check {
        explicit_writes: Vec::new(),
        batches: vec![DownloadBatch { dest_dir: None, sources: vec![(url, kind), ("", SourceKind::Unknown)] }],
    }
}
