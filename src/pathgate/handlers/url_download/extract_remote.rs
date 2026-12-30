use std::borrow::Cow;

use super::super::flags::{self, flags_allowed};
use super::super::strip_prefix_ci;
use super::http::is_bare_host_url;
use super::{
    DownloadBatch, DownloadPlan, flag_consumes_next, has_scheme, is_only_help_or_version, is_remote_endpoint, join_explicit, opt_val,
};
use crate::parse::Token;
use crate::pathgate::handlers::url_download::SourceKind;

fn remote_path_has_shell_meta(operand: &str) -> bool {
    is_remote_endpoint(operand) && operand.contains([';', '|', '&', '(', ')', '<', '>', '`', '$', '\'', '"'])
}

pub(super) fn extract_scp<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    if !flags_allowed(&flags::SCP, tokens) {
        return DownloadPlan::Deny;
    }
    let (mut recursive, mut positionals, mut i) = (false, Vec::new(), 1);
    while i < tokens.len() {
        let t = tokens[i].as_str();
        if t == "--" {
            positionals.extend(tokens[i + 1..].iter().map(Token::as_str));
            break;
        }
        if !t.starts_with('-') || t == "-" {
            positionals.extend(tokens[i..].iter().map(Token::as_str));
            break;
        }
        let cluster = &t[1..];
        let mut advance = 1;
        for (idx, &b) in cluster.as_bytes().iter().enumerate() {
            if b == b'r' {
                recursive = true;
            }
            if flags::SCP.short_takes_value(b) {
                advance = 1 + usize::from(idx + 1 >= cluster.len());
                break;
            }
        }
        i += advance;
    }
    if positionals.len() < 2 || !positionals.iter().any(|p| is_remote_endpoint(p)) {
        return DownloadPlan::Deny;
    }
    if positionals.iter().any(|p| remote_path_has_shell_meta(p)) {
        return DownloadPlan::Deny;
    }
    if positionals
        .iter()
        .any(|p| (strip_prefix_ci(p, "scp://").is_some() || strip_prefix_ci(p, "sftp://").is_some()) && p.contains('%'))
    {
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
        match t {
            "-n" | "--dry-run" | "--list-only" => dry_run = true,
            "--archive" | "--recursive" | "--dirs" => tree = true,
            _ if t.starts_with("--") => {
                i += 1 + usize::from(!t.contains('=') && flag_consumes_next(t, standalone, valued));
                continue;
            }
            _ if t.starts_with('-') && t.len() > 1 => {
                let mut advance = 1;
                for (idx, &b) in t.as_bytes()[1..].iter().enumerate() {
                    match b {
                        b'n' => dry_run = true,
                        b'a' | b'r' | b'd' => tree = true,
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
    if positionals.iter().any(|p| remote_path_has_shell_meta(p)) {
        return DownloadPlan::Deny;
    }
    if dry_run {
        return DownloadPlan::none();
    }
    let Some((&dest, srcs)) = positionals.split_last() else {
        return DownloadPlan::Deny;
    };
    if is_remote_endpoint(dest) || !srcs.iter().any(|s| is_remote_endpoint(s)) {
        return DownloadPlan::none();
    }
    if !flags_allowed(&flags::RSYNC, tokens) {
        return DownloadPlan::Deny;
    }
    remote_copy_plan(&positionals, tree)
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
    if remote_srcs.len() != srcs.len() {
        return DownloadPlan::Deny;
    }
    let mut sources: Vec<(&'a str, SourceKind)> = remote_srcs.into_iter().map(|s| (s, SourceKind::RemotePath)).collect();
    if tree {
        sources.push(("", SourceKind::Unknown));
    }
    DownloadPlan::Check { explicit_writes: Vec::new(), batches: vec![DownloadBatch { dest_dir: Some(Cow::Borrowed(dest)), sources }] }
}

const YT_DLP_INFO_TRIGGERS: &[&str] = &[
    "-F", "--list-formats", "--list-subs", "--list-thumbnails", "-J", "--dump-single-json", "-j", "--dump-json", "-s", "--simulate",
    "--get-title", "--get-url", "--get-id", "--get-filename", "--get-format", "--get-duration", "--get-description", "--get-thumbnail",
];

fn print_has_stage(val: &str) -> bool {
    val.split_once(':').is_some_and(|(head, _)| {
        let trimmed = head.trim();
        trimmed.is_empty() || trimmed.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    })
}

fn is_yt_dlp_video_id(word: &str) -> bool {
    !word.is_empty()
        && word.len() <= 64
        && !word.starts_with('-')
        && word.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn is_yt_dlp_info_only(tokens: &[Token]) -> bool {
    if !flags_allowed(&flags::YT_DLP_INFO, tokens) {
        return false;
    }
    let (mut triggered, mut urls, mut i) = (false, Vec::new(), 1);
    while i < tokens.len() {
        let (t, next) = (tokens[i].as_str(), tokens.get(i + 1).map(Token::as_str));
        if t == "--" {
            urls.extend(tokens[i + 1..].iter().map(Token::as_str));
            break;
        }
        if let Some((val, step)) = opt_val(t, next, "", "--print") {
            let Some(v) = val.filter(|v| !v.is_empty()) else {
                return false;
            };
            if print_has_stage(v) {
                return false;
            }
            triggered = true;
            i += step;
            continue;
        }
        if YT_DLP_INFO_TRIGGERS.contains(&t) {
            triggered = true;
            i += 1;
        } else if t.starts_with("--") {
            i += 1 + usize::from(flags::YT_DLP_INFO.long_takes_value(t));
        } else if let Some(cluster) = t.strip_prefix('-').filter(|c| !c.is_empty()) {
            let mut advance = 1;
            for (idx, &b) in cluster.as_bytes().iter().enumerate() {
                if matches!(b, b'F' | b'J' | b'j' | b's') {
                    triggered = true;
                }
                if flags::YT_DLP_INFO.short_takes_value(b) {
                    advance = 1 + usize::from(idx + 1 >= cluster.len());
                    break;
                }
            }
            i += advance;
        } else {
            urls.push(t);
            i += 1;
        }
    }
    triggered
        && !urls.is_empty()
        && urls
            .iter()
            .all(|u| has_scheme(u, &["http", "https"]) || is_bare_host_url(u) || is_yt_dlp_video_id(u))
}

fn is_plain_folder(dir: &str) -> bool {
    !dir.is_empty()
        && !dir.starts_with(['/', '~'])
        && !dir.contains(['%', '\\', ':'])
        && dir.split('/').all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

fn consume_printf_fmt(s: &str) -> Option<&str> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        let prec_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        let prec = &bytes[prec_start..i];
        if prec.is_empty() || prec.iter().all(|&b| b == b'0') {
            return None;
        }
    }
    if i < bytes.len() && matches!(bytes[i], b's' | b'd') { Some(&s[i + 1..]) } else { None }
}

fn valid_yt_dlp_template(rest: &str) -> bool {
    if rest.is_empty() || rest.contains(['\\', ':', '$', '`', '\0']) {
        return false;
    }
    let mut cur = rest;
    while let Some(idx) = cur.find('%') {
        let Some(inner) = cur.get(idx + 1..).and_then(|s| s.strip_prefix('(')) else {
            return false;
        };
        let Some(close) = inner.find(')') else {
            return false;
        };
        let field = &inner[..close];
        if field.is_empty() || !field.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return false;
        }
        let Some(after) = inner.get(close + 1..).and_then(consume_printf_fmt) else {
            return false;
        };
        cur = after;
    }
    true
}

fn split_template_prefix(tpl: &str) -> Option<(Option<&str>, &str)> {
    let mut split_at = 0usize;
    for seg in tpl.split('/') {
        if seg.contains('%') {
            break;
        }
        if seg.is_empty() || seg == "." || seg == ".." {
            return None;
        }
        split_at += seg.len() + 1;
    }
    if split_at == 0 {
        Some((None, tpl))
    } else {
        let dir = &tpl[..split_at - 1];
        let rest = tpl.get(split_at..)?;
        is_plain_folder(dir).then_some((Some(dir), rest))
    }
}

fn parse_yt_dlp_output<'a>(raw: Option<&'a str>, count: &mut usize, out: &mut Option<&'a str>) -> Result<(), ()> {
    *count += 1;
    let val = raw
        .filter(|o| *count == 1 && !o.is_empty() && !o.starts_with(['/', '~']) && !o.contains([':', '\\']) && !o.contains(".."))
        .ok_or(())?;
    *out = Some(val);
    Ok(())
}

fn parse_yt_dlp_path<'a>(raw: Option<&'a str>, count: &mut usize, dir: &mut Option<&'a str>) -> Result<(), ()> {
    *count += 1;
    *dir = Some(raw.filter(|p| *count == 1 && !p.is_empty() && !p.contains(':')).ok_or(())?);
    Ok(())
}

fn build_yt_dlp_plan<'a>(urls: Vec<&'a str>, explicit_out: Option<&'a str>, dir: Option<&'a str>) -> DownloadPlan<'a> {
    if urls.is_empty() || urls.iter().any(|u| !has_scheme(u, &["http", "https"])) {
        return DownloadPlan::Deny;
    }
    let Some(tpl) = explicit_out else {
        let mut sources: Vec<(&'a str, SourceKind)> = urls.iter().map(|&u| (u, SourceKind::HttpUrl)).collect();
        sources.push(("", SourceKind::Unknown));
        return DownloadPlan::Check {
            explicit_writes: Vec::new(),
            batches: vec![DownloadBatch { dest_dir: dir.map(Cow::Borrowed), sources }],
        };
    };
    if !tpl.contains('%') {
        return DownloadPlan::Check { explicit_writes: vec![join_explicit(dir, tpl)], batches: Vec::new() };
    }
    let Some((tpl_dir, rest)) = split_template_prefix(tpl) else {
        return DownloadPlan::Deny;
    };
    if !valid_yt_dlp_template(rest) {
        return DownloadPlan::Deny;
    }
    let joined_dir: Option<Cow<'a, str>> = match (dir, tpl_dir) {
        (Some(d), Some(td)) => Some(Cow::Owned(format!("{}/{td}", d.trim_end_matches('/')))),
        (Some(d), None) => Some(Cow::Borrowed(d)),
        (None, Some(td)) => Some(Cow::Borrowed(td)),
        (None, None) => None,
    };
    let mut explicit_writes = Vec::new();
    for seg in rest.split('/').filter(|s| !s.is_empty()) {
        if !seg.contains('%') {
            explicit_writes.push(join_explicit(joined_dir.as_deref(), seg));
        } else if let Some(stem) = seg.strip_suffix(".%(ext)s").filter(|s| !s.is_empty() && !s.contains('%')) {
            for ext in ["json", "jsonc", "toml", "conf"] {
                explicit_writes.push(join_explicit(joined_dir.as_deref(), &format!("{stem}.{ext}")));
            }
        }
    }
    DownloadPlan::Check { explicit_writes, batches: vec![DownloadBatch { dest_dir: joined_dir, sources: vec![("", SourceKind::Unknown)] }] }
}

pub(super) fn extract_yt_dlp<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    if is_only_help_or_version(tokens, &["--help", "-h", "--version"]) || is_yt_dlp_info_only(tokens) {
        return DownloadPlan::none();
    }
    if !flags_allowed(&flags::YT_DLP, tokens) {
        return DownloadPlan::Deny;
    }
    let (mut urls, mut explicit_out, mut dir, mut out_n, mut path_n, mut i) = (Vec::new(), None, None, 0, 0, 1);
    while i < tokens.len() {
        let (t, next) = (tokens[i].as_str(), tokens.get(i + 1).map(Token::as_str));
        if t == "--" {
            urls.extend(tokens[i + 1..].iter().map(Token::as_str));
            break;
        }
        let step = if let Some((val, step)) = opt_val(t, next, "-o", "--output") {
            if parse_yt_dlp_output(val, &mut out_n, &mut explicit_out).is_err() {
                return DownloadPlan::Deny;
            }
            step
        } else if let Some((val, step)) = opt_val(t, next, "-P", "--paths") {
            if parse_yt_dlp_path(val, &mut path_n, &mut dir).is_err() {
                return DownloadPlan::Deny;
            }
            step
        } else if t.starts_with("--") {
            1 + usize::from(flags::YT_DLP.long_takes_value(t))
        } else if let Some(cluster) = t.strip_prefix('-').filter(|c| !c.is_empty()) {
            let mut advance = 1;
            for (idx, ch) in cluster.char_indices() {
                if !ch.is_ascii() {
                    continue;
                }
                let (b, rest) = (ch as u8, &cluster[idx + 1..]);
                let val = if rest.is_empty() { next } else { Some(rest) };
                if b == b'o' {
                    if parse_yt_dlp_output(val, &mut out_n, &mut explicit_out).is_err() {
                        return DownloadPlan::Deny;
                    }
                    advance = 1 + usize::from(rest.is_empty());
                    break;
                }
                if b == b'P' {
                    if parse_yt_dlp_path(val, &mut path_n, &mut dir).is_err() {
                        return DownloadPlan::Deny;
                    }
                    advance = 1 + usize::from(rest.is_empty());
                    break;
                }
                if flags::YT_DLP.short_takes_value(b) {
                    advance = 1 + usize::from(rest.is_empty());
                    break;
                }
            }
            advance
        } else {
            urls.push(t);
            1
        };
        i += step;
    }
    build_yt_dlp_plan(urls, explicit_out, dir)
}
