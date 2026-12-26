use std::borrow::Cow;

use super::{
    DownloadBatch, DownloadPlan, flag_consumes_next, has_scheme, is_only_help_or_version, is_remote_endpoint, join_explicit, opt_val,
};
use crate::parse::Token;
use crate::pathgate::handlers::url_download::SourceKind;

pub(super) fn extract_scp<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    const VALUED: &[&str] = &["-J", "-P", "-X", "-c", "-i", "-l"];
    let (mut recursive, mut positionals, mut i) = (false, Vec::new(), 1);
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
        if let Some(cluster) = t.strip_prefix('-').filter(|c| !c.is_empty()) {
            if !cluster.starts_with('-') {
                for &b in cluster.as_bytes() {
                    if b == b'r' {
                        recursive = true;
                    }
                    if matches!(b, b'J' | b'P' | b'X' | b'c' | b'i' | b'l') {
                        break;
                    }
                }
            }
        } else {
            positionals.push(t);
        }
        i += 1;
    }
    if positionals.len() < 2 || !positionals.iter().any(|p| is_remote_endpoint(p)) {
        return DownloadPlan::Deny;
    }
    remote_copy_plan(&positionals, recursive)
}

pub(super) fn extract_rsync<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    if is_only_help_or_version(tokens, &["--help", "-h", "--version", "-V"]) {
        return DownloadPlan::none();
    }
    let (standalone, valued) = crate::registry::command_flag_sets("rsync").unwrap_or((&[], &[]));
    let (mut dry_run, mut tree, mut positionals, mut i) = (false, false, Vec::new(), 1);
    while i < tokens.len() {
        let (t, next) = (tokens[i].as_str(), tokens.get(i + 1).map(Token::as_str));
        if t == "--" {
            positionals.extend(tokens[i + 1..].iter().map(Token::as_str));
            break;
        }
        if let Some((_, step)) = opt_val(t, next, "", "--files-from") {
            tree = true;
            i += step;
            continue;
        }
        match t {
            "-n" | "--dry-run" | "--list-only" => dry_run = true,
            "--archive" | "--recursive" | "--dirs" | "--relative" => tree = true,
            _ if t.starts_with("--") => {
                i += 1 + usize::from(!t.contains('=') && flag_consumes_next(t, standalone, valued));
                continue;
            }
            _ if t.starts_with('-') && t.len() > 1 => {
                let mut advance = 1;
                for (idx, &b) in t.as_bytes()[1..].iter().enumerate() {
                    match b {
                        b'n' => dry_run = true,
                        b'a' | b'r' | b'd' | b'R' => tree = true,
                        b'B' | b'e' | b'T' | b'M' | b'f' => {
                            advance = 1 + usize::from(t[idx + 2..].is_empty() && next.is_some());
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
    if positionals.is_empty() || (!dry_run && positionals.len() < 2) {
        return DownloadPlan::Deny;
    }
    if dry_run { DownloadPlan::none() } else { remote_copy_plan(&positionals, tree) }
}

fn remote_copy_plan<'a>(positionals: &[&'a str], tree: bool) -> DownloadPlan<'a> {
    let Some((&dest, srcs)) = positionals.split_last() else {
        return DownloadPlan::Deny;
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

#[derive(Default)]
struct YtDlpState<'a> {
    urls: Vec<&'a str>,
    explicit_out: Option<&'a str>,
    dir: Option<&'a str>,
    paths_count: usize,
    output_count: usize,
    info_only: bool,
    disqualify_info: bool,
}

fn set_yt_dlp_path<'a>(state: &mut YtDlpState<'a>, raw: Option<&'a str>) -> Result<(), ()> {
    state.paths_count += 1;
    state.dir = Some(raw.filter(|p| state.paths_count == 1 && !p.is_empty() && !p.contains(':')).ok_or(())?);
    Ok(())
}

fn set_yt_dlp_output<'a>(state: &mut YtDlpState<'a>, raw: Option<&'a str>) -> Result<(), ()> {
    state.output_count += 1;
    let out = raw
        .filter(|o| state.output_count == 1 && !o.is_empty() && !o.starts_with(['/', '~']) && !o.contains([':', '\\']) && !o.contains(".."))
        .ok_or(())?;
    state.explicit_out = Some(out);
    Ok(())
}

fn is_plain_folder(dir: &str) -> bool {
    !dir.is_empty()
        && !dir.starts_with(['/', '~'])
        && !dir.contains(['%', '\\', ':'])
        && dir.split('/').all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

fn known_yt_dlp_template_stem(name: &str) -> Option<Option<&str>> {
    let stem = name.strip_suffix(".%(ext)s")?;
    if stem.is_empty() || stem.contains(['/', '\\', ':']) {
        return None;
    }
    let (mut rest, mut has_field) = (stem, false);
    while let Some(idx) = rest.find('%') {
        let inner = rest.get(idx + 1..)?.strip_prefix('(')?;
        let close = inner.find(')')?;
        let field = &inner[..close];
        if field.is_empty() || !field.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return None;
        }
        rest = inner.get(close + 1..)?.strip_prefix('s')?;
        has_field = true;
    }
    Some((!has_field).then_some(stem))
}

fn scan_yt_dlp_short<'a>(cluster: &'a str, next: Option<&'a str>, state: &mut YtDlpState<'a>) -> Result<usize, ()> {
    for (idx, &b) in cluster.as_bytes().iter().enumerate() {
        let rest = &cluster[idx + 1..];
        let val = if rest.is_empty() { next } else { Some(rest) };
        match b {
            b'F' | b'J' | b'j' | b's' => state.info_only = true,
            b'P' => {
                set_yt_dlp_path(state, val)?;
                return Ok(1 + usize::from(rest.is_empty()));
            }
            b'o' => {
                set_yt_dlp_output(state, val)?;
                return Ok(1 + usize::from(rest.is_empty()));
            }
            b'N' | b'R' | b'S' | b'f' | b'p' | b'r' | b'u' => return Ok(1 + usize::from(rest.is_empty() && next.is_some())),
            _ => {}
        }
    }
    Ok(1)
}

fn build_yt_dlp_plan<'a>(state: YtDlpState<'a>) -> DownloadPlan<'a> {
    if state.urls.is_empty() || state.urls.iter().any(|u| !has_scheme(u, &["http", "https"])) {
        return DownloadPlan::Deny;
    }
    if state.info_only && !state.disqualify_info {
        return DownloadPlan::none();
    }
    let Some(tpl) = state.explicit_out else {
        let mut sources: Vec<(&'a str, SourceKind)> = state.urls.iter().map(|&u| (u, SourceKind::HttpUrl)).collect();
        sources.push(("", SourceKind::Unknown));
        return DownloadPlan::Check {
            explicit_writes: Vec::new(),
            batches: vec![DownloadBatch { dest_dir: state.dir.map(Cow::Borrowed), sources }],
        };
    };
    if !tpl.contains('%') {
        return DownloadPlan::Check { explicit_writes: vec![join_explicit(state.dir, tpl)], batches: Vec::new() };
    }
    let (tpl_dir, tpl_name) = tpl.rsplit_once('/').map_or((None, tpl), |(d, n)| (Some(d), n));
    if tpl_dir.is_some_and(|d| !is_plain_folder(d)) {
        return DownloadPlan::Deny;
    }
    let joined_dir: Option<Cow<'a, str>> = match (state.dir, tpl_dir) {
        (Some(d), Some(td)) => Some(Cow::Owned(format!("{}/{td}", d.trim_end_matches('/')))),
        (Some(d), None) => Some(Cow::Borrowed(d)),
        (None, Some(td)) => Some(Cow::Borrowed(td)),
        (None, None) => None,
    };
    let Some(literal_stem) = known_yt_dlp_template_stem(tpl_name) else {
        return DownloadPlan::Deny;
    };
    let explicit_writes = literal_stem
        .map(|stem| {
            ["json", "jsonc", "toml"]
                .into_iter()
                .map(|ext| join_explicit(joined_dir.as_deref(), &format!("{stem}.{ext}")))
                .collect()
        })
        .unwrap_or_default();
    DownloadPlan::Check { explicit_writes, batches: vec![DownloadBatch { dest_dir: joined_dir, sources: vec![("", SourceKind::Unknown)] }] }
}

fn step_yt_dlp<'a>(
    t: &'a str,
    next: Option<&'a str>,
    (standalone, valued): (&[String], &[String]),
    state: &mut YtDlpState<'a>,
) -> Result<usize, ()> {
    if let Some((val, step)) = opt_val(t, next, "-o", "--output") {
        set_yt_dlp_output(state, val)?;
        return Ok(step);
    }
    if let Some((val, step)) = opt_val(t, next, "-P", "--paths") {
        set_yt_dlp_path(state, val)?;
        return Ok(step);
    }
    if let Some((val, step)) = opt_val(t, next, "", "--print") {
        let val = val.filter(|v| !v.is_empty()).ok_or(())?;
        if val.contains(':') {
            state.disqualify_info = true;
        } else {
            state.info_only = true;
        }
        return Ok(step);
    }
    if let Some((_, step)) = opt_val(t, next, "", "--exec").or_else(|| opt_val(t, next, "", "--exec-before-download")) {
        state.disqualify_info = true;
        return Ok(step);
    }
    match t {
        "-F" | "--list-formats" | "--list-subs" | "-J" | "-j" | "--dump-json" | "--simulate" | "-s" => state.info_only = true,
        "--no-simulate" | "--no-skip-download" => state.disqualify_info = true,
        _ if t.starts_with("--write-") => state.disqualify_info = true,
        _ if t.starts_with("--") => return Ok(1 + usize::from(!t.contains('=') && flag_consumes_next(t, standalone, valued))),
        _ => match t.strip_prefix('-').filter(|c| !c.is_empty()) {
            Some(cluster) => return scan_yt_dlp_short(cluster, next, state),
            None => state.urls.push(t),
        },
    }
    Ok(1)
}

pub(super) fn extract_yt_dlp<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    if is_only_help_or_version(tokens, &["--help", "-h", "--version"]) {
        return DownloadPlan::none();
    }
    let sets = crate::registry::command_flag_sets("yt-dlp").unwrap_or((&[], &[]));
    let (mut state, mut i) = (YtDlpState::default(), 1);
    while i < tokens.len() {
        let t = tokens[i].as_str();
        if t == "--" {
            state.urls.extend(tokens[i + 1..].iter().map(Token::as_str));
            break;
        }
        let Ok(step) = step_yt_dlp(t, tokens.get(i + 1).map(Token::as_str), sets, &mut state) else {
            return DownloadPlan::Deny;
        };
        i += step;
    }
    build_yt_dlp_plan(state)
}

pub(super) fn extract_degit<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    if is_only_help_or_version(tokens, &["--help", "-h", "--version", "-v"]) {
        return DownloadPlan::none();
    }
    let (mut positionals, mut i) = (Vec::new(), 1);
    while i < tokens.len() {
        let t = tokens[i].as_str();
        if t == "--" {
            positionals.extend(tokens[i + 1..].iter().map(Token::as_str));
            break;
        }
        if matches!(t, "--mode" | "-m") {
            i += 2;
            continue;
        }
        if !t.starts_with('-') {
            positionals.push(t);
        }
        i += 1;
    }
    if positionals.is_empty() {
        return DownloadPlan::Deny;
    }
    DownloadPlan::Check {
        explicit_writes: Vec::new(),
        batches: vec![DownloadBatch { dest_dir: positionals.get(1).copied().map(Cow::Borrowed), sources: vec![("", SourceKind::Unknown)] }],
    }
}
