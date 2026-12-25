//! URL-derived download filenames for `curl` and `wget`.
//!
//! `curl -O` / `--remote-name` / `--remote-name-all` and `wget` without `-O` derive the local
//! output filename from the URL rather than from an explicit path flag. Each derived name is
//! judged through the same write gate as `curl -o <name>`; server-chosen names (`-J`,
//! `--remote-header-name`, `--content-disposition`, `--trust-server-names`), URLs with globs, and
//! URLs whose filename cannot be read fail closed.

use super::{Role, gate};
use crate::parse::Token;

#[derive(Clone, Copy)]
enum UrlTool {
    Curl,
    Wget { force_dirs: bool },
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
    output_dir: Option<&'a str>,
}

fn check_curl_segment(seg: &CurlSegment<'_>) -> bool {
    if let Some(dir) = seg.output_dir
        && seg.outputs.iter().any(|out| match out {
            CurlOutput::Explicit(opt) => match opt.filter(|p| !p.is_empty()) {
                None => true,
                Some(path) if path != "-" && !path.starts_with(['/', '~']) => {
                    gate(Role::Write, &format!("{}/{path}", dir.trim_end_matches('/')))
                }
                Some(_) => false,
            },
            CurlOutput::RemoteName => false,
        })
    {
        return true;
    }
    let has_remote = seg.remote_name_all || seg.outputs.iter().any(|o| matches!(o, CurlOutput::RemoteName));
    if !has_remote {
        return false;
    }
    let dangling = seg
        .outputs
        .get(seg.urls.len()..)
        .is_some_and(|rest| rest.iter().any(|o| matches!(o, CurlOutput::RemoteName)));
    if seg.urls.is_empty() || dangling {
        return true;
    }
    seg.urls.iter().enumerate().any(|(slot, &url)| {
        let writes_remote = match seg.outputs.get(slot) {
            Some(CurlOutput::RemoteName) => true,
            Some(CurlOutput::Explicit(_)) => false,
            None => seg.remote_name_all,
        };
        writes_remote && url_target_denied(url, seg.output_dir, UrlTool::Curl)
    })
}

fn is_curl_valued_flag(flag: &str) -> bool {
    matches!(flag, "-H" | "--header" | "-w" | "--write-out" | "-A" | "--user-agent" | "-X" | "--request" | "-x" | "--proxy")
        || crate::registry::handler_policy_flag_sets("curl", "options").is_some_and(|(_, valued)| valued.iter().any(|f| f == flag))
}

fn scan_curl_short<'a>(cluster: &'a str, next: Option<&'a str>, seg: &mut CurlSegment<'a>) -> Result<usize, ()> {
    for (idx, &b) in cluster.as_bytes().iter().enumerate() {
        let rest = &cluster[idx + 1..];
        match b {
            b'J' => return Err(()),
            b'O' => seg.outputs.push(CurlOutput::RemoteName),
            b'o' => {
                seg.outputs.push(CurlOutput::Explicit(if rest.is_empty() { next } else { Some(rest) }));
                return Ok(1 + usize::from(rest.is_empty()));
            }
            b'w' | b'A' | b'H' | b'X' | b'm' | b'x' => return Ok(1 + usize::from(rest.is_empty())),
            _ => {}
        }
    }
    Ok(1)
}

fn step_curl<'a>(t: &'a str, next: Option<&'a str>, seg: &mut CurlSegment<'a>) -> Result<usize, ()> {
    match t {
        "-J" | "--remote-header-name" => return Err(()),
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
            Some(cluster) => return scan_curl_short(cluster, next, seg),
            None => seg.urls.push(t),
        },
    }
    Ok(1)
}

pub(super) fn curl_download(tokens: &[Token]) -> bool {
    let mut seg = CurlSegment::default();
    let mut i = 1;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        if t == "--" {
            seg.urls.extend(tokens[i + 1..].iter().map(Token::as_str));
            break;
        }
        if t == "--next" || t == "-:" {
            if check_curl_segment(&seg) {
                return true;
            }
            seg = CurlSegment::default();
            i += 1;
            continue;
        }
        let Ok(step) = step_curl(t, tokens.get(i + 1).map(Token::as_str), &mut seg) else {
            return true;
        };
        i += step;
    }
    check_curl_segment(&seg)
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum WgetDirs {
    #[default]
    Flat,
    Force,
}

#[derive(Default)]
struct WgetState<'a> {
    urls: Vec<&'a str>,
    explicit_output: Option<Option<&'a str>>,
    dir_prefix: Option<&'a str>,
    dirs: WgetDirs,
    spider: bool,
    reads_urls_from_file: bool,
}

fn scan_wget_short<'a>(cluster: &'a str, next: Option<&'a str>, valued: &[String], state: &mut WgetState<'a>) -> Result<usize, ()> {
    for (idx, &b) in cluster.as_bytes().iter().enumerate() {
        let rest = &cluster[idx + 1..];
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
                state.reads_urls_from_file = true;
                return Ok(1 + usize::from(rest.is_empty()));
            }
            b'x' => state.dirs = WgetDirs::Force,
            _ => {
                let short = [b'-', b];
                if let Ok(flag) = std::str::from_utf8(&short)
                    && valued.iter().any(|v| v == flag)
                {
                    return Ok(1 + usize::from(rest.is_empty()));
                }
            }
        }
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
        "--content-disposition" | "--trust-server-names" => return Err(()),
        "--spider" => state.spider = true,
        "-O" | "--output-document" => {
            state.explicit_output = Some(next);
            return Ok(2);
        }
        "-P" | "--directory-prefix" => {
            state.dir_prefix = Some(next.ok_or(())?);
            return Ok(2);
        }
        "-x" | "--force-directories" | "--protocol-directories" => state.dirs = WgetDirs::Force,
        "-i" | "--input-file" | "--input-metalink" => {
            state.reads_urls_from_file = true;
            return Ok(2);
        }
        _ if t.starts_with("--output-document=") => state.explicit_output = Some(t.strip_prefix("--output-document=")),
        _ if t.starts_with("--directory-prefix=") => state.dir_prefix = t.strip_prefix("--directory-prefix="),
        _ if t.starts_with("--input-file=") || t.starts_with("--input-metalink=") => state.reads_urls_from_file = true,
        _ if standalone.iter().any(|s| s == t) => {}
        _ if t.starts_with("--") => return Ok(1 + usize::from(!t.contains('=') && valued.iter().any(|v| v == t))),
        _ => match t.strip_prefix('-').filter(|c| !c.is_empty()) {
            Some(cluster) => return scan_wget_short(cluster, next, valued, state),
            None => state.urls.push(t),
        },
    }
    Ok(1)
}

pub(super) fn wget_download(tokens: &[Token]) -> bool {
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
            return true;
        };
        i += step;
    }
    if state.spider {
        return false;
    }
    if let Some(out) = state.explicit_output {
        return out.is_none_or(str::is_empty);
    }
    if state.reads_urls_from_file {
        return true;
    }
    let force_dirs = state.dirs == WgetDirs::Force;
    state.urls.iter().any(|url| url_target_denied(url, state.dir_prefix, UrlTool::Wget { force_dirs }))
}

fn url_target_denied(url: &str, dir_prefix: Option<&str>, tool: UrlTool) -> bool {
    let Some(names) = url_write_names(url, tool) else {
        return true;
    };
    names.iter().any(|name| {
        let target = match dir_prefix {
            Some(dir) if !dir.is_empty() => format!("{}/{name}", dir.trim_end_matches('/')),
            _ => name.clone(),
        };
        gate(Role::Write, &target)
    })
}

fn url_write_names(url: &str, tool: UrlTool) -> Option<Vec<String>> {
    if url.is_empty()
        || url.contains(['\0', '$', '`', '{', '}', '[', ']', '*'])
        || url.contains("__SAFE_CHAINS_")
        || url.contains(crate::cst::eval::PATH_STANDIN)
    {
        return None;
    }
    let after_scheme = strip_url_scheme(url, tool)?;
    let before_query = after_scheme.split('#').next()?.split('?').next()?;
    let (authority, path_after_slash) = match before_query.split_once('/') {
        Some((auth, path)) => (auth, Some(path)),
        None => (before_query, None),
    };
    if authority.is_empty() || authority == "." || authority == ".." {
        return None;
    }
    let Some(path) = path_after_slash.filter(|p| !p.is_empty() && !p.ends_with('/')) else {
        return match tool {
            UrlTool::Curl => None,
            UrlTool::Wget { force_dirs } => {
                let mut out = vec!["index.html".to_string()];
                if force_dirs && let Some(trimmed) = path_after_slash.map(|p| p.trim_end_matches('/')).filter(|p| !p.is_empty()) {
                    out.push(format!("{trimmed}/index.html"));
                }
                Some(out)
            }
        };
    };
    let raw_name = path.rsplit('/').next()?;
    let decoded = decode_filename(raw_name)?;
    let mut out = vec![raw_name.to_string()];
    if decoded != raw_name {
        out.push(decoded);
    }
    if let UrlTool::Wget { force_dirs: true } = tool {
        out.push(path.to_string());
        if let Some(decoded_path) = percent_decode_utf8(path)
            && decoded_path != path
        {
            out.push(decoded_path);
        }
    }
    Some(out)
}

fn strip_url_scheme(url: &str, tool: UrlTool) -> Option<&str> {
    if let Some((scheme, rest)) = url.split_once("://") {
        let allowed = match tool {
            UrlTool::Curl => scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"),
            UrlTool::Wget { .. } => {
                scheme.eq_ignore_ascii_case("http")
                    || scheme.eq_ignore_ascii_case("https")
                    || scheme.eq_ignore_ascii_case("ftp")
                    || scheme.eq_ignore_ascii_case("ftps")
            }
        };
        return allowed.then_some(rest);
    }
    match tool {
        UrlTool::Curl => None,
        UrlTool::Wget { .. } => {
            if url.len() >= 5 && url.as_bytes()[..5].eq_ignore_ascii_case(b"file:") {
                return None;
            }
            if let Some((head, tail)) = url.split_once(':') {
                let port = tail.split(['/', '?', '#']).next().unwrap_or("");
                if head.contains('/') || port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
            }
            Some(url)
        }
    }
}

fn decode_filename(raw: &str) -> Option<String> {
    if raw.is_empty() || raw == "." || raw == ".." || raw.contains(['/', '\\']) {
        return None;
    }
    let decoded = percent_decode_utf8(raw)?;
    if decoded.is_empty()
        || decoded == "."
        || decoded == ".."
        || decoded.contains(['/', '\\', '\0', '$', '`', '*', '?', '[', ']', '{', '}'])
    {
        return None;
    }
    Some(decoded)
}

fn percent_decode_utf8(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hi = hex_digit(*bytes.get(i + 1)?)?;
            let lo = hex_digit(*bytes.get(i + 2)?)?;
            let decoded = (hi << 4) | lo;
            if decoded == 0 {
                return None;
            }
            out.push(decoded);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{curl_download, wget_download};
    use crate::parse::Token;
    use crate::pathgate::should_deny;

    fn toks(words: &[&str]) -> Vec<Token> {
        words.iter().map(|w| Token::from_test(w)).collect()
    }

    const PROTECTED: &[&str] =
        &["opencode.json", "opencode.jsonc", ".envrc", ".safe-chains.toml", ".git", ".jj", ".hg", ".sl", ".opencode"];

    proptest! {
        #[test]
        fn url_derived_filename_agrees_with_explicit_curl_output(
            which in 0..PROTECTED.len(),
            host in "[a-z]{3,10}\\.[a-z]{2,4}",
            prefix in prop_oneof![Just(String::new()), "[a-z0-9_-]{1,8}/"],
            suffix in prop_oneof![Just(String::new()), Just("?v=1".to_string()), Just("#top".to_string())],
        ) {
            let name = PROTECTED[which];
            let url = format!("https://{host}/{prefix}{name}{suffix}");
            let explicit = should_deny("curl", &toks(&["curl", "-o", name, "https://example.com"]));
            let curl_o = should_deny("curl", &toks(&["curl", "-O", &url]));
            let curl_long = should_deny("curl", &toks(&["curl", "--remote-name", &url]));
            let curl_all = should_deny("curl", &toks(&["curl", "--remote-name-all", &url]));
            let wget_plain = should_deny("wget", &toks(&["wget", &url]));
            prop_assert!(explicit, "baseline curl -o {} must deny", name);
            prop_assert_eq!(curl_o, explicit, "curl -O {}", url);
            prop_assert_eq!(curl_long, explicit, "curl --remote-name {}", url);
            prop_assert_eq!(curl_all, explicit, "curl --remote-name-all {}", url);
            prop_assert_eq!(wget_plain, explicit, "wget {}", url);
        }

        #[test]
        fn ordinary_url_filenames_remain_allowed_for_curl_and_wget(
            host in "[a-z]{3,10}\\.[a-z]{2,4}",
            stem in "[a-z][a-z0-9_-]{1,10}",
            ext in prop_oneof![Just("tar.gz"), Just("zip"), Just("txt"), Just("csv")],
        ) {
            let url = format!("https://{host}/releases/{stem}.{ext}");
            prop_assert!(!curl_download(&toks(&["curl", "-O", &url])), "curl -O {}", url);
            prop_assert!(!wget_download(&toks(&["wget", &url])), "wget {}", url);
        }

        #[test]
        fn globbed_or_unreadable_urls_always_deny_when_deriving_filename(
            host in "[a-z]{3,10}\\.[a-z]{2,4}",
            glob in prop_oneof![Just("{a,b}"), Just("[1-3]"), Just("file*"), Just("%ZZ"), Just("")],
        ) {
            let url = format!("https://{host}/{glob}");
            prop_assert!(curl_download(&toks(&["curl", "-O", &url])), "curl -O {}", url);
            if !glob.is_empty() {
                prop_assert!(wget_download(&toks(&["wget", &url])), "wget {}", url);
            }
        }
    }
}
