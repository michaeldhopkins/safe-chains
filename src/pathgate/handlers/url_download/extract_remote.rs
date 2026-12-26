use std::borrow::Cow;

use super::{DownloadBatch, DownloadPlan, flag_consumes_next, has_scheme, is_remote_endpoint, join_explicit};
use crate::parse::Token;
use crate::pathgate::handlers::url_download::SourceKind;

pub(super) fn extract_scp<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    const VALUED: &[&str] = &["-J", "-P", "-X", "-c", "-i", "-l"];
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
                        b'B' | b'e' | b'T' | b'M' | b'f' => {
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
    DownloadPlan::Check { explicit_writes: Vec::new(), batches: vec![DownloadBatch { dest_dir: Some(Cow::Borrowed(dest)), sources }] }
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum YtDlpAction {
    #[default]
    Download,
    Simulate,
    ListOnly,
}

#[derive(Default)]
struct YtDlpState<'a> {
    urls: Vec<&'a str>,
    explicit_out: Option<&'a str>,
    dir: Option<&'a str>,
    paths_count: usize,
    output_count: usize,
    action: YtDlpAction,
    writes_sidecar: bool,
    force_download: bool,
}

fn set_yt_dlp_path<'a>(state: &mut YtDlpState<'a>, raw: Option<&'a str>) -> Result<(), ()> {
    state.paths_count += 1;
    if state.paths_count > 1 {
        return Err(());
    }
    let dir = raw.filter(|p| !p.is_empty() && !p.contains(':')).ok_or(())?;
    state.dir = Some(dir);
    Ok(())
}

fn set_yt_dlp_output<'a>(state: &mut YtDlpState<'a>, raw: Option<&'a str>) -> Result<(), ()> {
    state.output_count += 1;
    if state.output_count > 1 {
        return Err(());
    }
    let out = raw.filter(|o| !o.is_empty()).ok_or(())?;
    if out.contains(':') || out.starts_with(['/', '~']) || out.contains("..") || out.contains('\\') {
        return Err(());
    }
    state.explicit_out = Some(out);
    Ok(())
}

fn scan_yt_dlp_short<'a>(cluster: &'a str, next: Option<&'a str>, state: &mut YtDlpState<'a>) -> Result<usize, ()> {
    for (idx, &b) in cluster.as_bytes().iter().enumerate() {
        let rest = &cluster[idx + 1..];
        match b {
            b'h' | b'F' => state.action = YtDlpAction::ListOnly,
            b's' | b'j' | b'J' => {
                if state.action == YtDlpAction::Download {
                    state.action = YtDlpAction::Simulate;
                }
            }
            b'P' => {
                let val = if rest.is_empty() { next } else { Some(rest) };
                set_yt_dlp_path(state, val)?;
                return Ok(1 + usize::from(rest.is_empty()));
            }
            b'o' => {
                let val = if rest.is_empty() { next } else { Some(rest) };
                set_yt_dlp_output(state, val)?;
                return Ok(1 + usize::from(rest.is_empty()));
            }
            b'N' | b'R' | b'S' | b'f' | b'p' | b'r' | b'u' => {
                return Ok(1 + usize::from(rest.is_empty() && next.is_some()));
            }
            _ => {}
        }
    }
    Ok(1)
}

fn build_yt_dlp_plan<'a>(state: YtDlpState<'a>) -> DownloadPlan<'a> {
    if state.urls.iter().any(|u| !has_scheme(u, &["http", "https"])) {
        return DownloadPlan::Deny;
    }
    if state.action == YtDlpAction::ListOnly
        || (state.action == YtDlpAction::Simulate && !state.force_download && !state.writes_sidecar)
        || state.urls.is_empty()
    {
        return DownloadPlan::none();
    }
    if let Some(tpl) = state.explicit_out {
        if tpl.contains('%') {
            let (tpl_dir, tpl_name) = match tpl.rsplit_once('/') {
                Some((d, n)) => (Some(d), n),
                None => (None, tpl),
            };
            if tpl_dir.is_some_and(|d| d.contains('%')) {
                return DownloadPlan::Deny;
            }
            let joined_dir: Option<Cow<'a, str>> = match (state.dir, tpl_dir.filter(|d| !d.is_empty())) {
                (Some(d), Some(td)) => Some(Cow::Owned(format!("{}/{td}", d.trim_end_matches('/')))),
                (Some(d), None) => Some(Cow::Borrowed(d)),
                (None, Some(td)) => Some(Cow::Borrowed(td)),
                (None, None) => None,
            };
            let mut explicit_writes = Vec::new();
            if let Some((prefix, _)) = tpl_name.split_once('%')
                && !prefix.is_empty()
            {
                explicit_writes.push(join_explicit(joined_dir.as_deref(), prefix));
            }
            return DownloadPlan::Check {
                explicit_writes,
                batches: vec![DownloadBatch { dest_dir: joined_dir, sources: vec![("", SourceKind::Unknown)] }],
            };
        }
        return DownloadPlan::Check { explicit_writes: vec![join_explicit(state.dir, tpl)], batches: Vec::new() };
    }
    let mut sources: Vec<(&'a str, SourceKind)> = state.urls.iter().map(|&u| (u, SourceKind::HttpUrl)).collect();
    sources.push(("", SourceKind::Unknown));
    DownloadPlan::Check { explicit_writes: Vec::new(), batches: vec![DownloadBatch { dest_dir: state.dir.map(Cow::Borrowed), sources }] }
}

pub(super) fn extract_yt_dlp<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    let (standalone, valued) = crate::registry::command_flag_sets("yt-dlp").unwrap_or((&[], &[]));
    let mut state = YtDlpState::default();
    let mut i = 1;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        let next = tokens.get(i + 1).map(Token::as_str);
        if t == "--" {
            state.urls.extend(tokens[i + 1..].iter().map(Token::as_str));
            break;
        }
        match t {
            "--help" | "--version" | "--list-formats" | "--list-subs" | "--list-thumbnails" => {
                state.action = YtDlpAction::ListOnly;
            }
            "--simulate" | "--skip-download" | "--dump-json" | "--dump-single-json" | "--get-url" | "--get-title" | "--get-id"
            | "--get-thumbnail" | "--get-description" | "--get-duration" | "--get-filename" | "--get-format" | "--print" => {
                if state.action == YtDlpAction::Download {
                    state.action = YtDlpAction::Simulate;
                }
                if t == "--print" && next.is_some() {
                    i += 2;
                    continue;
                }
            }
            _ if t.starts_with("--print=") => {
                if state.action == YtDlpAction::Download {
                    state.action = YtDlpAction::Simulate;
                }
            }
            _ if t.starts_with("--write-") => state.writes_sidecar = true,
            "--no-simulate" | "--no-skip-download" => state.force_download = true,
            "-o" | "--output" => {
                if set_yt_dlp_output(&mut state, next).is_err() {
                    return DownloadPlan::Deny;
                }
                i += 2;
                continue;
            }
            "-P" | "--paths" => {
                if set_yt_dlp_path(&mut state, next).is_err() {
                    return DownloadPlan::Deny;
                }
                i += 2;
                continue;
            }
            _ if t.starts_with("--output=") => {
                if set_yt_dlp_output(&mut state, t.strip_prefix("--output=")).is_err() {
                    return DownloadPlan::Deny;
                }
            }
            _ if t.starts_with("--paths=") => {
                if set_yt_dlp_path(&mut state, t.strip_prefix("--paths=")).is_err() {
                    return DownloadPlan::Deny;
                }
            }
            _ if t.starts_with("--") => {
                if !t.contains('=') && flag_consumes_next(t, next, standalone, valued) {
                    i += 2;
                    continue;
                }
            }
            _ if t.starts_with('-') && t.len() > 1 => {
                let Ok(step) = scan_yt_dlp_short(&t[1..], next, &mut state) else {
                    return DownloadPlan::Deny;
                };
                i += step;
                continue;
            }
            _ => state.urls.push(t),
        }
        i += 1;
    }
    build_yt_dlp_plan(state)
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
    let dest_dir = positionals.get(1).copied().map(Cow::Borrowed);
    DownloadPlan::Check { explicit_writes: Vec::new(), batches: vec![DownloadBatch { dest_dir, sources: vec![("", SourceKind::Unknown)] }] }
}
