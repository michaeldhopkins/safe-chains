use std::borrow::Cow;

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
        DownloadSource::Degit => remote::extract_degit(tokens),
    }
}

pub(super) fn join_explicit(dir: Option<&str>, path: &str) -> String {
    match dir {
        Some(d) if !d.is_empty() && path != "-" && !path.starts_with(['/', '~']) => {
            format!("{}/{path}", d.trim_end_matches('/'))
        }
        _ => path.to_string(),
    }
}

pub(super) fn is_remote_endpoint(operand: &str) -> bool {
    operand.find(':').is_some_and(|c| !operand[..c].contains('/'))
}

enum CurlOutput<'a> {
    RemoteName,
    Explicit(Option<&'a str>),
}

#[derive(Default)]
struct CurlSegment<'a> {
    urls: Vec<&'a str>,
    outputs: Vec<CurlOutput<'a>>,
    remote_name_all: bool,
    server_name: bool,
    output_dir: Option<&'a str>,
}

fn is_curl_valued_flag(flag: &str) -> bool {
    matches!(flag, "-H" | "--header" | "-w" | "--write-out" | "-A" | "--user-agent" | "-X" | "--request" | "-x" | "--proxy")
        || crate::registry::handler_policy_flag_sets("curl", "options").is_some_and(|(_, valued)| valued.iter().any(|f| f == flag))
}

fn scan_curl_short<'a>(cluster: &'a str, next: Option<&'a str>, seg: &mut CurlSegment<'a>) -> usize {
    for (idx, &b) in cluster.as_bytes().iter().enumerate() {
        let rest = &cluster[idx + 1..];
        match b {
            b'J' => seg.server_name = true,
            b'O' => seg.outputs.push(CurlOutput::RemoteName),
            b'o' => {
                seg.outputs.push(CurlOutput::Explicit(if rest.is_empty() { next } else { Some(rest) }));
                return 1 + usize::from(rest.is_empty());
            }
            b'w' | b'A' | b'H' | b'X' | b'm' | b'x' => return 1 + usize::from(rest.is_empty()),
            _ => {}
        }
    }
    1
}

fn step_curl<'a>(t: &'a str, next: Option<&'a str>, seg: &mut CurlSegment<'a>) -> Result<usize, ()> {
    match t {
        "-J" | "--remote-header-name" => seg.server_name = true,
        "--remote-name-all" => seg.remote_name_all = true,
        "-O" | "--remote-name" => seg.outputs.push(CurlOutput::RemoteName),
        "-o" | "--output" => {
            seg.outputs.push(CurlOutput::Explicit(next));
            return Ok(2);
        }
        "--output-dir" => {
            seg.output_dir = Some(next.ok_or(())?);
            return Ok(2);
        }
        "--url" => {
            seg.urls.push(next.ok_or(())?);
            return Ok(2);
        }
        _ if t.starts_with("--output=") => seg.outputs.push(CurlOutput::Explicit(t.strip_prefix("--output="))),
        _ if t.starts_with("--output-dir=") => seg.output_dir = t.strip_prefix("--output-dir="),
        _ if t.starts_with("--url=") => seg.urls.push(&t["--url=".len()..]),
        _ if is_curl_valued_flag(t) => return Ok(2),
        _ if t.starts_with("--") => {}
        _ => match t.strip_prefix('-').filter(|c| !c.is_empty()) {
            Some(cluster) => return Ok(scan_curl_short(cluster, next, seg)),
            None => seg.urls.push(t),
        },
    }
    Ok(1)
}

fn flush_curl_segment<'a>(
    seg: &CurlSegment<'a>,
    explicit_writes: &mut Vec<String>,
    batches: &mut Vec<DownloadBatch<'a>>,
) -> Result<(), ()> {
    if let Some(dir) = seg.output_dir {
        for out in &seg.outputs {
            if let CurlOutput::Explicit(opt) = out {
                let path = opt.filter(|p| !p.is_empty()).ok_or(())?;
                if path != "-" && !path.starts_with(['/', '~']) {
                    explicit_writes.push(join_explicit(Some(dir), path));
                }
            }
        }
    }
    let has_remote = seg.remote_name_all || seg.outputs.iter().any(|o| matches!(o, CurlOutput::RemoteName));
    if !has_remote && !seg.server_name {
        return Ok(());
    }
    let dangling = seg
        .outputs
        .get(seg.urls.len()..)
        .is_some_and(|rest| rest.iter().any(|o| matches!(o, CurlOutput::RemoteName)));
    if seg.urls.is_empty() || dangling {
        return Err(());
    }
    let mut sources = Vec::new();
    if seg.server_name {
        sources.push(("", SourceKind::Unknown));
    }
    for (slot, &url) in seg.urls.iter().enumerate() {
        let writes_remote = match seg.outputs.get(slot) {
            Some(CurlOutput::RemoteName) => true,
            Some(CurlOutput::Explicit(_)) => false,
            None => seg.remote_name_all,
        };
        if writes_remote {
            sources.push((url, SourceKind::HttpUrl));
        }
    }
    if !sources.is_empty() {
        batches.push(DownloadBatch { dest_dir: seg.output_dir.map(Cow::Borrowed), sources });
    }
    Ok(())
}

fn extract_curl<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    let mut explicit_writes = Vec::new();
    let mut batches = Vec::new();
    let mut seg = CurlSegment::default();
    let mut i = 1;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        if t == "--" {
            seg.urls.extend(tokens[i + 1..].iter().map(Token::as_str));
            break;
        }
        if t == "--next" || t == "-:" {
            if flush_curl_segment(&seg, &mut explicit_writes, &mut batches).is_err() {
                return DownloadPlan::Deny;
            }
            seg = CurlSegment::default();
            i += 1;
            continue;
        }
        let Ok(step) = step_curl(t, tokens.get(i + 1).map(Token::as_str), &mut seg) else {
            return DownloadPlan::Deny;
        };
        i += step;
    }
    if flush_curl_segment(&seg, &mut explicit_writes, &mut batches).is_err() {
        return DownloadPlan::Deny;
    }
    DownloadPlan::Check { explicit_writes, batches }
}

#[derive(Default)]
struct WgetState<'a> {
    urls: Vec<&'a str>,
    explicit_output: Option<Option<&'a str>>,
    dir_prefix: Option<&'a str>,
    flags: u8,
}

const WGET_FORCE_DIRS: u8 = 1 << 0;
const WGET_CUT_DIRS: u8 = 1 << 1;
const WGET_RECURSIVE: u8 = 1 << 2;
const WGET_SERVER_NAME: u8 = 1 << 3;
const WGET_SPIDER: u8 = 1 << 4;
const WGET_FROM_FILE: u8 = 1 << 5;

fn scan_wget_short<'a>(cluster: &'a str, next: Option<&'a str>, valued: &[String], state: &mut WgetState<'a>) -> Result<usize, ()> {
    let bytes = cluster.as_bytes();
    let mut idx = 0;
    while idx < bytes.len() {
        let b = bytes[idx];
        let rest = &cluster[idx + 1..];
        if b == b'n' && bytes.get(idx + 1).is_some_and(|c| matches!(c, b'c' | b'd' | b'H' | b'h' | b'p' | b'v')) {
            idx += 2;
            continue;
        }
        match b {
            b'O' => {
                state.explicit_output = Some(if rest.is_empty() { next } else { Some(rest) });
                return Ok(1 + usize::from(rest.is_empty()));
            }
            b'P' => {
                state.dir_prefix = Some(if rest.is_empty() { next.ok_or(())? } else { rest });
                return Ok(1 + usize::from(rest.is_empty()));
            }
            b'i' => {
                state.flags |= WGET_FROM_FILE;
                return Ok(1 + usize::from(rest.is_empty()));
            }
            b'x' => state.flags |= WGET_FORCE_DIRS,
            b'r' | b'm' | b'p' => state.flags |= WGET_RECURSIVE,
            _ => {
                let short = [b'-', b];
                if let Ok(flag) = std::str::from_utf8(&short)
                    && valued.iter().any(|v| v == flag)
                {
                    return Ok(1 + usize::from(rest.is_empty()));
                }
            }
        }
        idx += 1;
    }
    Ok(1)
}

fn step_wget<'a>(
    t: &'a str,
    next: Option<&'a str>,
    (standalone, valued): (&[String], &[String]),
    state: &mut WgetState<'a>,
) -> Result<usize, ()> {
    match t {
        "--content-disposition" | "--trust-server-names" => state.flags |= WGET_SERVER_NAME,
        "--spider" => state.flags |= WGET_SPIDER,
        "--recursive" | "--mirror" | "--page-requisites" => state.flags |= WGET_RECURSIVE,
        "-x" | "--force-directories" | "--protocol-directories" => state.flags |= WGET_FORCE_DIRS,
        "--cut-dirs" => {
            state.flags |= WGET_CUT_DIRS;
            return Ok(2);
        }
        "-O" | "--output-document" => {
            state.explicit_output = Some(next);
            return Ok(2);
        }
        "-P" | "--directory-prefix" => {
            state.dir_prefix = Some(next.ok_or(())?);
            return Ok(2);
        }
        "-i" | "--input-file" | "--input-metalink" => {
            state.flags |= WGET_FROM_FILE;
            return Ok(2);
        }
        "--metalink-over-http" => state.flags |= WGET_FROM_FILE,
        _ if t.starts_with("--cut-dirs=") => state.flags |= WGET_CUT_DIRS,
        _ if t.starts_with("--output-document=") => state.explicit_output = Some(t.strip_prefix("--output-document=")),
        _ if t.starts_with("--directory-prefix=") => state.dir_prefix = t.strip_prefix("--directory-prefix="),
        _ if t.starts_with("--input-file=") || t.starts_with("--input-metalink=") => state.flags |= WGET_FROM_FILE,
        _ if t.starts_with("--") && standalone.iter().any(|s| s == t) => {}
        _ if t.starts_with("--") => return Ok(1 + usize::from(!t.contains('=') && valued.iter().any(|v| v == t))),
        _ => match t.strip_prefix('-').filter(|c| !c.is_empty()) {
            Some(cluster) => return scan_wget_short(cluster, next, valued, state),
            None => state.urls.push(t),
        },
    }
    Ok(1)
}

pub(super) fn has_scheme(url: &str, schemes: &[&str]) -> bool {
    url.split_once("://")
        .is_some_and(|(scheme, rest)| !rest.is_empty() && schemes.iter().any(|allowed| scheme.eq_ignore_ascii_case(allowed)))
}

fn extract_wget<'a>(tokens: &'a [Token]) -> DownloadPlan<'a> {
    let sets = crate::registry::command_flag_sets("wget").unwrap_or((&[], &[]));
    let mut state = WgetState::default();
    let mut i = 1;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        if t == "--" {
            state.urls.extend(tokens[i + 1..].iter().map(Token::as_str));
            break;
        }
        let Ok(step) = step_wget(t, tokens.get(i + 1).map(Token::as_str), sets, &mut state) else {
            return DownloadPlan::Deny;
        };
        i += step;
    }
    if state.urls.iter().any(|u| !has_scheme(u, &["http", "https", "ftp", "ftps"])) {
        return DownloadPlan::Deny;
    }
    if state.flags & WGET_SPIDER != 0 {
        return DownloadPlan::none();
    }
    if let Some(out) = state.explicit_output {
        return if out.is_none_or(str::is_empty) { DownloadPlan::Deny } else { DownloadPlan::none() };
    }
    let force_dirs = state.flags & WGET_FORCE_DIRS != 0;
    let unknown =
        state.flags & (WGET_RECURSIVE | WGET_SERVER_NAME | WGET_FROM_FILE) != 0 || (force_dirs && state.flags & WGET_CUT_DIRS != 0);
    if state.urls.is_empty() && state.flags & WGET_FROM_FILE == 0 {
        return DownloadPlan::none();
    }
    let kind = SourceKind::Url(if force_dirs { UrlOptions::WGET_FORCE_DIRS } else { UrlOptions::WGET });
    let mut sources: Vec<(&'a str, SourceKind)> = state.urls.iter().map(|&u| (u, kind)).collect();
    if unknown {
        sources.push(("", SourceKind::Unknown));
    }
    DownloadPlan::Check {
        explicit_writes: Vec::new(),
        batches: vec![DownloadBatch { dest_dir: state.dir_prefix.map(Cow::Borrowed), sources }],
    }
}

pub(super) fn flag_consumes_next(flag: &str, next: Option<&str>, standalone: &[String], valued: &[String]) -> bool {
    valued.iter().any(|v| v == flag) && next.is_some_and(|n| !standalone.iter().any(|s| s == flag) || !n.starts_with('-'))
}
