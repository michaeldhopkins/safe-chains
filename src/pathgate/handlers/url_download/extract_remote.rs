use super::{DownloadBatch, DownloadPlan, flag_consumes_next, is_remote_endpoint, join_explicit};
use crate::parse::Token;
use crate::pathgate::handlers::url_download::SourceKind;

pub(super) fn extract_scp<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    const VALUED: &[&str] = &["-D", "-F", "-J", "-P", "-S", "-c", "-i", "-l", "-o", "-s"];
    let mut recursive = false;
    let mut positionals = Vec::new();
    let mut i = 1;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        if t == "--" {
            positionals.extend(tokens[i + 1..].iter().map(Token::as_str));
            break;
        }
        if VALUED.contains(&t) {
            i += 2;
            continue;
        }
        if t.starts_with('-') && t.len() > 1 {
            if !t.starts_with("--") {
                for &b in &t.as_bytes()[1..] {
                    if b == b'r' {
                        recursive = true;
                    }
                    let short = [b'-', b];
                    if let Ok(s) = std::str::from_utf8(&short)
                        && VALUED.contains(&s)
                    {
                        break;
                    }
                }
            }
            i += 1;
            continue;
        }
        positionals.push(t);
        i += 1;
    }
    remote_copy_plan(&positionals, recursive)
}

pub(super) fn extract_rsync<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    let (standalone, valued) = crate::registry::command_flag_sets("rsync").unwrap_or((&[], &[]));
    let mut dry_run = false;
    let mut tree = false;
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
            "-n" | "--dry-run" | "--list-only" => dry_run = true,
            "--archive" | "--recursive" | "--dirs" | "--relative" => tree = true,
            "--files-from" => {
                tree = true;
                i += 2;
                continue;
            }
            _ if t.starts_with("--files-from=") => tree = true,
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
                        b'n' => dry_run = true,
                        b'a' | b'r' | b'd' | b'R' => tree = true,
                        b'e' | b'T' | b'M' | b'f' => {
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
    if dry_run {
        return DownloadPlan::none();
    }
    remote_copy_plan(&positionals, tree)
}

fn remote_copy_plan<'a>(positionals: &[&'a str], tree: bool) -> DownloadPlan<'a> {
    let Some((&dest, srcs)) = positionals.split_last() else {
        return DownloadPlan::none();
    };
    if is_remote_endpoint(dest) {
        return DownloadPlan::none();
    }
    let remote_srcs: Vec<&'a str> = srcs.iter().copied().filter(|s| is_remote_endpoint(s)).collect();
    if remote_srcs.is_empty() {
        return DownloadPlan::none();
    }
    let mut sources: Vec<(&'a str, SourceKind)> = remote_srcs.into_iter().map(|s| (s, SourceKind::RemotePath)).collect();
    if tree {
        sources.push(("", SourceKind::Unknown));
    }
    DownloadPlan::Check { explicit_writes: Vec::new(), batches: vec![DownloadBatch { dest_dir: Some(dest), sources }] }
}

pub(super) fn extract_yt_dlp<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    let (standalone, valued) = crate::registry::command_flag_sets("yt-dlp").unwrap_or((&[], &[]));
    let mut urls = Vec::new();
    let mut explicit_out: Option<&'a str> = None;
    let mut dir: Option<&'a str> = None;
    let mut inspect = false;
    let mut force_download = false;
    let mut from_file = false;
    let mut i = 1;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        let next = tokens.get(i + 1).map(Token::as_str);
        if t == "--" {
            urls.extend(tokens[i + 1..].iter().map(Token::as_str));
            break;
        }
        match t {
            "--help" | "-h" | "--version" | "-F" | "--list-formats" | "-s" | "--simulate" | "--skip-download" | "-j" | "-J"
            | "--dump-json" | "--dump-single-json" | "--get-url" | "--get-title" | "--get-id" | "--get-thumbnail"
            | "--get-description" | "--get-duration" | "--get-filename" | "--get-format" | "--print" => {
                inspect = true;
                if t == "--print" && next.is_some() {
                    i += 2;
                    continue;
                }
            }
            "--no-simulate" | "--no-skip-download" => force_download = true,
            "-o" | "--output" => {
                explicit_out = next;
                i += 1 + usize::from(next.is_some());
                continue;
            }
            "-P" | "--paths" => {
                if let Some(raw) = next {
                    dir = yt_dlp_home_dir(raw);
                }
                i += 1 + usize::from(next.is_some());
                continue;
            }
            "-a" | "--batch-file" => {
                from_file = true;
                i += 1 + usize::from(next.is_some());
                continue;
            }
            _ if t.starts_with("--output=") => explicit_out = t.strip_prefix("--output="),
            _ if t.starts_with("--paths=") => dir = t.strip_prefix("--paths=").and_then(yt_dlp_home_dir),
            _ if t.starts_with("--batch-file=") => from_file = true,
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
    if inspect && !force_download {
        return DownloadPlan::none();
    }
    if urls.is_empty() && !from_file {
        return DownloadPlan::none();
    }
    if let Some(out) = explicit_out.filter(|o| !o.is_empty() && !o.contains('%'))
        && !from_file
    {
        return DownloadPlan::Check { explicit_writes: vec![join_explicit(dir, out)], batches: Vec::new() };
    }
    let mut sources: Vec<(&'a str, SourceKind)> = urls.iter().map(|&u| (u, SourceKind::HttpUrl)).collect();
    sources.push(("", SourceKind::Unknown));
    DownloadPlan::Check { explicit_writes: Vec::new(), batches: vec![DownloadBatch { dest_dir: dir, sources }] }
}

fn yt_dlp_home_dir(raw: &str) -> Option<&str> {
    if let Some((prefix, rest)) = raw.split_once(':') {
        (prefix == "home" && !rest.is_empty()).then_some(rest)
    } else {
        (!raw.is_empty()).then_some(raw)
    }
}

pub(super) fn extract_degit<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    let mut positionals = Vec::new();
    let mut i = 1;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        if t == "--" {
            positionals.extend(tokens[i + 1..].iter().map(Token::as_str));
            break;
        }
        if matches!(t, "--help" | "-h" | "--version" | "-v") {
            return DownloadPlan::none();
        }
        if matches!(t, "--mode" | "-m") {
            i += 2;
            continue;
        }
        if t.starts_with('-') {
            i += 1;
            continue;
        }
        positionals.push(t);
        i += 1;
    }
    if positionals.is_empty() {
        return DownloadPlan::none();
    }
    let dest_dir = positionals.get(1).copied();
    DownloadPlan::Check {
        explicit_writes: Vec::new(),
        batches: vec![DownloadBatch { dest_dir, sources: vec![("", SourceKind::Unknown)] }],
    }
}
