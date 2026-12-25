use super::{DownloadBatch, DownloadPlan, flag_consumes_next, join_explicit};
use crate::parse::Token;
use crate::pathgate::handlers::url_download::SourceKind;

pub(super) fn extract_aria2c<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    let (standalone, valued) = crate::registry::command_flag_sets("aria2c").unwrap_or((&[], &[]));
    let mut urls = Vec::new();
    let mut explicit_out: Option<Option<&'a str>> = None;
    let mut dir: Option<&'a str> = None;
    let mut from_file = false;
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
            "--help" | "-h" | "--version" | "-v" | "--show-files" | "-S" => info_only = true,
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
            "-i" | "--input-file" | "-T" | "--torrent-file" | "-M" | "--metalink-file" | "-P" | "--parameterized-uri" => {
                from_file = true;
                if flag_consumes_next(t, next, standalone, valued) {
                    i += 2;
                    continue;
                }
            }
            _ if t.starts_with("--out=") => explicit_out = Some(t.strip_prefix("--out=")),
            _ if t.starts_with("--dir=") => dir = t.strip_prefix("--dir="),
            _ if t.starts_with("--input-file=")
                || t.starts_with("--torrent-file=")
                || t.starts_with("--metalink-file=")
                || t.starts_with("--parameterized-uri=") =>
            {
                from_file = true;
            }
            _ if t.starts_with("-o") && t.len() > 2 => explicit_out = Some(Some(&t[2..])),
            _ if t.starts_with("-d") && t.len() > 2 => dir = Some(&t[2..]),
            _ if t.starts_with('-') => {
                if !t.contains('=') && flag_consumes_next(t, next, standalone, valued) {
                    i += 2;
                    continue;
                }
            }
            _ => urls.push(t),
        }
        i += 1;
    }
    if info_only {
        return DownloadPlan::none();
    }
    let mut explicit_writes = Vec::new();
    let mut batches = Vec::new();
    if let Some(out) = explicit_out {
        if let Some(path) = out.filter(|p| !p.is_empty()) {
            explicit_writes.push(join_explicit(dir, path));
        } else if !urls.is_empty() || from_file {
            return DownloadPlan::Deny;
        }
        if from_file {
            batches.push(DownloadBatch { dest_dir: dir, sources: vec![("", SourceKind::Unknown)] });
        }
        return DownloadPlan::Check { explicit_writes, batches };
    }
    if urls.is_empty() && !from_file {
        return DownloadPlan::none();
    }
    let kind = SourceKind::Url { allow_ftp: true, allow_bare_host: false, index_on_dir: false, force_dirs: false };
    let mut sources: Vec<(&'a str, SourceKind)> = urls.iter().map(|&u| (u, kind)).collect();
    sources.push(("", SourceKind::Unknown));
    batches.push(DownloadBatch { dest_dir: dir, sources });
    DownloadPlan::Check { explicit_writes, batches }
}

fn is_http_method(word: &str) -> bool {
    matches!(
        word.to_ascii_uppercase().as_str(),
        "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS" | "TRACE" | "CONNECT"
    )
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
                        b'a' | b'A' | b'p' | b'x' => {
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
    if let Some(Some(out)) = explicit_out
        && !out.is_empty()
    {
        return DownloadPlan::Check { explicit_writes: vec![out.to_string()], batches: Vec::new() };
    }
    if !download {
        return DownloadPlan::none();
    }
    if explicit_out.is_some() && !positionals.is_empty() {
        return DownloadPlan::Deny;
    }
    let url = match positionals.as_slice() {
        [] => return DownloadPlan::none(),
        [first, second, ..] if is_http_method(first) => *second,
        [first, ..] => *first,
    };
    let kind = SourceKind::Url { allow_ftp: false, allow_bare_host: true, index_on_dir: false, force_dirs: false };
    DownloadPlan::Check {
        explicit_writes: Vec::new(),
        batches: vec![DownloadBatch { dest_dir: None, sources: vec![(url, kind), ("", SourceKind::Unknown)] }],
    }
}
