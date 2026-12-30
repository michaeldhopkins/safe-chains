use std::borrow::Cow;

use super::flags::{self, flags_allowed};
use super::{DownloadSource, SourceKind, UrlOptions};
use crate::parse::Token;

#[path = "extract_http.rs"]
mod http;
#[path = "extract_remote.rs"]
mod remote;

pub(super) struct DownloadBatch<'a> {
    pub(super) dest_dir: Option<Cow<'a, str>>,
    pub(super) sources: Vec<(&'a str, SourceKind)>,
}

pub(super) enum DownloadPlan<'a> {
    Deny,
    Check { explicit_writes: Vec<String>, batches: Vec<DownloadBatch<'a>> },
}

impl<'a> DownloadPlan<'a> {
    pub(super) fn none() -> Self {
        Self::Check { explicit_writes: Vec::new(), batches: Vec::new() }
    }
}

pub(super) fn extract<'a>(source: DownloadSource, tokens: &'a [Token]) -> DownloadPlan<'a> {
    match source {
        DownloadSource::Curl => extract_curl(tokens),
        DownloadSource::Wget => extract_wget(tokens),
        DownloadSource::Aria2c => http::extract_aria2c(tokens),
        DownloadSource::Httpie => http::extract_httpie(tokens),
        DownloadSource::Scp => remote::extract_scp(tokens),
        DownloadSource::Rsync => remote::extract_rsync(tokens),
        DownloadSource::YtDlp => remote::extract_yt_dlp(tokens),
        DownloadSource::Degit => extract_degit(tokens),
    }
}

pub(super) fn is_only_help_or_version(tokens: &[Token], flags: &[&str]) -> bool {
    tokens.len() > 1 && tokens[1..].iter().all(|t| flags.contains(&t.as_str()))
}

pub(super) fn flag_consumes_next(flag: &str, standalone: &[String], valued: &[String]) -> bool {
    valued.iter().any(|v| v == flag) && !standalone.iter().any(|s| s == flag)
}

pub(super) fn opt_val<'a>(t: &'a str, next: Option<&'a str>, short: &str, long: &str) -> Option<(Option<&'a str>, usize)> {
    if (!short.is_empty() && t == short) || t == long {
        Some((next, 1 + usize::from(next.is_some())))
    } else {
        t.strip_prefix(long).and_then(|r| r.strip_prefix('=')).map(|v| (Some(v), 1))
    }
}

pub(super) fn has_scheme(url: &str, schemes: &[&str]) -> bool {
    url.split_once("://")
        .is_some_and(|(scheme, rest)| !rest.is_empty() && schemes.iter().any(|allowed| scheme.eq_ignore_ascii_case(allowed)))
}

pub(super) fn join_explicit(dir: Option<&str>, path: &str) -> String {
    match dir {
        Some(d) if !d.is_empty() && path != "-" && !path.starts_with(['/', '~']) => format!("{}/{path}", d.trim_end_matches('/')),
        _ => path.to_string(),
    }
}

pub(super) fn is_remote_endpoint(operand: &str) -> bool {
    operand.find(':').is_some_and(|c| !operand[..c].contains('/'))
}

enum CurlOutput {
    RemoteName,
    Explicit,
}

fn curl_output_uses_glob_var(val: &str) -> bool {
    val.as_bytes().windows(2).any(|w| w[0] == b'#' && w[1].is_ascii_digit())
}

fn extract_curl<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    if is_only_help_or_version(tokens, &["--help", "-h", "--version", "-V"]) {
        return DownloadPlan::none();
    }
    if !flags_allowed(&flags::CURL, tokens) {
        return DownloadPlan::Deny;
    }
    let (mut urls, mut outputs, mut i) = (Vec::new(), Vec::new(), 1);
    while i < tokens.len() {
        let (t, next) = (tokens[i].as_str(), tokens.get(i + 1).map(Token::as_str));
        if t == "--" {
            urls.extend(tokens[i + 1..].iter().map(Token::as_str));
            break;
        }
        let step = if let Some((val, step)) = opt_val(t, next, "-o", "--output") {
            if val.is_none_or(curl_output_uses_glob_var) {
                return DownloadPlan::Deny;
            }
            outputs.push(CurlOutput::Explicit);
            step
        } else if matches!(t, "-O" | "--remote-name") {
            outputs.push(CurlOutput::RemoteName);
            1
        } else if t.starts_with("--") {
            1 + usize::from(flags::CURL.long_takes_value(t))
        } else if let Some(cluster) = t.strip_prefix('-').filter(|c| !c.is_empty()) {
            let mut advance = 1;
            for (idx, ch) in cluster.char_indices() {
                if !ch.is_ascii() {
                    continue;
                }
                let (b, rest) = (ch as u8, &cluster[idx + 1..]);
                if b == b'O' {
                    outputs.push(CurlOutput::RemoteName);
                } else if flags::CURL.short_takes_value(b) {
                    if b == b'o' {
                        let val = if rest.is_empty() { next } else { Some(rest) };
                        if val.is_none_or(curl_output_uses_glob_var) {
                            return DownloadPlan::Deny;
                        }
                        outputs.push(CurlOutput::Explicit);
                    }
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
    if urls.is_empty() {
        return DownloadPlan::Deny;
    }
    if !outputs.iter().any(|o| matches!(o, CurlOutput::RemoteName)) {
        return DownloadPlan::none();
    }
    if outputs
        .get(urls.len()..)
        .is_some_and(|rest| rest.iter().any(|o| matches!(o, CurlOutput::RemoteName)))
    {
        return DownloadPlan::Deny;
    }
    let sources: Vec<(&'a str, SourceKind)> = urls
        .iter()
        .enumerate()
        .filter_map(|(slot, &url)| matches!(outputs.get(slot), Some(CurlOutput::RemoteName)).then_some((url, SourceKind::HttpUrl)))
        .collect();
    DownloadPlan::Check { explicit_writes: Vec::new(), batches: vec![DownloadBatch { dest_dir: None, sources }] }
}

fn scan_wget_short<'a>(
    cluster: &'a str,
    next: Option<&'a str>,
    explicit_output: &mut Option<Option<&'a str>>,
    dir_prefix: &mut Option<&'a str>,
    recursive: &mut bool,
) -> Result<usize, ()> {
    let (bytes, mut idx) = (cluster.as_bytes(), 0);
    while idx < bytes.len() {
        if idx + 1 < bytes.len() && flags::WGET.has_two_char_short(bytes[idx], bytes[idx + 1]) {
            idx += 2;
            continue;
        }
        let Some(ch) = cluster[idx..].chars().next() else {
            break;
        };
        let rest = &cluster[idx + ch.len_utf8()..];
        if ch.is_ascii() {
            let b = ch as u8;
            match b {
                b'O' => {
                    *explicit_output = Some(if rest.is_empty() { next } else { Some(rest) });
                    return Ok(1 + usize::from(rest.is_empty()));
                }
                b'P' => {
                    *dir_prefix = Some(if rest.is_empty() { next.ok_or(())? } else { rest });
                    return Ok(1 + usize::from(rest.is_empty()));
                }
                b'r' => *recursive = true,
                _ if flags::WGET.short_takes_value(b) => return Ok(1 + usize::from(rest.is_empty())),
                _ => {}
            }
        }
        idx += ch.len_utf8();
    }
    Ok(1)
}

fn extract_wget<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    if is_only_help_or_version(tokens, &["--help", "-h", "--version", "-V"]) {
        return DownloadPlan::none();
    }
    if !flags_allowed(&flags::WGET, tokens) {
        return DownloadPlan::Deny;
    }
    let (mut urls, mut explicit_output, mut dir_prefix, mut spider, mut recursive, mut i) = (Vec::new(), None, None, false, false, 1);
    while i < tokens.len() {
        let (t, next) = (tokens[i].as_str(), tokens.get(i + 1).map(Token::as_str));
        if t == "--" {
            urls.extend(tokens[i + 1..].iter().map(Token::as_str));
            break;
        }
        let step = if let Some((val, step)) = opt_val(t, next, "-O", "--output-document") {
            explicit_output = Some(val);
            step
        } else if let Some((val, step)) = opt_val(t, next, "-P", "--directory-prefix") {
            let Some(dir) = val else { return DownloadPlan::Deny };
            dir_prefix = Some(dir);
            step
        } else if t == "--spider" {
            spider = true;
            1
        } else if t == "--recursive" {
            recursive = true;
            1
        } else if t.starts_with("--") {
            1 + usize::from(flags::WGET.long_takes_value(t))
        } else if let Some(cluster) = t.strip_prefix('-').filter(|c| !c.is_empty()) {
            let Ok(step) = scan_wget_short(cluster, next, &mut explicit_output, &mut dir_prefix, &mut recursive) else {
                return DownloadPlan::Deny;
            };
            step
        } else {
            urls.push(t);
            1
        };
        i += step;
    }
    if urls.is_empty() || urls.iter().any(|u| !has_scheme(u, &["http", "https", "ftp", "ftps"]) && !http::is_bare_host_url(u)) {
        return DownloadPlan::Deny;
    }
    if spider {
        return DownloadPlan::none();
    }
    if let Some(out) = explicit_output {
        return if out.is_none_or(str::is_empty) { DownloadPlan::Deny } else { DownloadPlan::none() };
    }
    let mut sources: Vec<(&'a str, SourceKind)> = urls.iter().map(|&u| (u, SourceKind::Url(UrlOptions::WGET))).collect();
    if recursive {
        sources.push(("", SourceKind::Unknown));
    }
    DownloadPlan::Check { explicit_writes: Vec::new(), batches: vec![DownloadBatch { dest_dir: dir_prefix.map(Cow::Borrowed), sources }] }
}

fn extract_degit<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    if is_only_help_or_version(tokens, &["--help", "-h", "--version", "-v"]) {
        return DownloadPlan::none();
    }
    if !flags_allowed(&flags::DEGIT, tokens) {
        return DownloadPlan::Deny;
    }
    let (mut positionals, mut i) = (Vec::new(), 1);
    while i < tokens.len() {
        let t = tokens[i].as_str();
        if t == "--" {
            positionals.extend(tokens[i + 1..].iter().map(Token::as_str));
            break;
        }
        if t.starts_with("--") {
            i += 1 + usize::from(flags::DEGIT.long_takes_value(t));
        } else if let Some(cluster) = t.strip_prefix('-').filter(|c| !c.is_empty()) {
            i += flags::DEGIT.short_step(cluster);
        } else {
            positionals.push(t);
            i += 1;
        }
    }
    if positionals.is_empty() {
        return DownloadPlan::Deny;
    }
    DownloadPlan::Check {
        explicit_writes: Vec::new(),
        batches: vec![DownloadBatch { dest_dir: positionals.get(1).copied().map(Cow::Borrowed), sources: vec![("", SourceKind::Unknown)] }],
    }
}
