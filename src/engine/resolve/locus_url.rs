#[derive(Clone, Copy, Debug)]
pub(crate) enum WordPosition<'a> {
    Local,
    Flag { verb: &'a str, flag: &'a str },
    CommandWord { verb: &'a str, args: &'a [&'a str], index: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WordReading<'a> {
    Local(&'a str),
    DualLocal(&'a str, &'a str),
    AddressAllowed,
    AddressDenied { clean: bool },
    AddressOrLocal { address_allowed: bool, local: &'a str },
}

impl WordReading<'_> {
    pub(crate) fn skip_for_operands(self, word: &str) -> bool {
        match self {
            Self::AddressAllowed => true,
            Self::AddressDenied { clean } => clean,
            Self::AddressOrLocal { address_allowed, .. } => address_allowed && !word.contains("://"),
            Self::Local(_) | Self::DualLocal(_, _) => false,
        }
    }
}

/// The LOCAL path a `file:` URL names, or `None` when `path` is not a `file:` URL. Schemes are
/// case-insensitive; handles `file:///p`, `file://host/p`, and `file:/p`.
pub(crate) fn file_url_local(path: &str) -> Option<&str> {
    if path.len() < 5 || !path.as_bytes()[..5].eq_ignore_ascii_case(b"file:") {
        return None;
    }
    let rest = &path[5..];
    Some(
        rest.strip_prefix("//")
            .map_or(rest, |authority| authority.find('/').map_or("", |i| &authority[i..])),
    )
}

/// Whether `word` is a shell environment variable assignment preceding a command.
pub(crate) fn is_env_assignment(word: &str) -> bool {
    !word.starts_with('-')
        && word
            .split_once('=')
            .is_some_and(|(name, _)| !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
}

pub(crate) fn classify_word<'a>(pos: WordPosition<'a>, word: &'a str) -> WordReading<'a> {
    match pos {
        WordPosition::Local => file_url_local(word).map_or(WordReading::Local(word), |local| WordReading::DualLocal(local, word)),
        WordPosition::Flag { verb, flag } => classify_flag_value(verb, flag, word),
        WordPosition::CommandWord { verb, args, index } => classify_command_word(verb, args, index, word),
    }
}

fn verb_base(verb: &str) -> &str {
    verb.rsplit('/').next().unwrap_or(verb)
}

fn valid_scheme(scheme: &str) -> bool {
    scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
}

/// A URL needs a HOST. `s3://../../.ssh/id_rsa` has none, so it is not a URL at all — it is a
/// local path wearing a scheme, and a generic reader hands it straight to the OS, which walks the
/// `..` and opens the key.
fn has_host(after_scheme: &str) -> bool {
    let authority = after_scheme.split(['/', '?', '#']).next().unwrap_or("");
    !authority.is_empty() && authority != "." && authority != ".."
}

fn url_scheme_and_rest(word: &str) -> Option<(&str, &str)> {
    let idx = word.find("://")?;
    let scheme = &word[..idx];
    let rest = &word[idx + 3..];
    (valid_scheme(scheme) && has_host(rest)).then_some((scheme, rest))
}

fn url_escapes_cwd(url: &str) -> bool {
    let mut depth: i32 = 0;
    for seg in url.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                depth -= 1;
                if depth < 0 {
                    return true;
                }
            }
            _ => depth += 1,
        }
    }
    false
}

fn is_clean_url(word: &str) -> bool {
    !word.contains('$')
        && !word.contains("__SAFE_CHAINS_")
        && !word.contains(crate::cst::eval::PATH_STANDIN)
        && !url_escapes_cwd(word)
}

fn scheme_in(scheme: &str, allowed: &[&str]) -> bool {
    allowed.iter().any(|s| scheme.eq_ignore_ascii_case(s))
}

fn has_slashless_uri_scheme(word: &str) -> bool {
    if word.contains(char::is_whitespace) {
        return false;
    }
    let Some((scheme, rest)) = word.split_once(':') else {
        return false;
    };
    const SLASHLESS: &[&str] = &["about", "cid", "data", "geo", "javascript", "magnet", "mailto", "mid", "news", "sms", "tel", "urn"];
    SLASHLESS.iter().any(|s| scheme.eq_ignore_ascii_case(s)) && !rest.starts_with('/') && !url_escapes_cwd(word)
}

fn is_colon_remote_spec(word: &str) -> bool {
    !word.starts_with('-') && word.find(':').is_some_and(|c| !word[..c].contains('/'))
}

fn is_git_scp_remote(word: &str) -> bool {
    !word.starts_with('-') && word.split_once(':').is_some_and(|(head, _)| head.contains('@') && !head.contains(['/', '{', '~']))
}

fn url_scheme_or_blob(word: &str) -> Option<(&str, &str, &str)> {
    if let Some((scheme, rest)) = url_scheme_and_rest(word) {
        return Some((scheme, rest, word));
    }
    if word.len() > 5 && word.as_bytes()[..5].eq_ignore_ascii_case(b"blob:") {
        let inner = &word[5..];
        let (scheme, rest) = url_scheme_and_rest(inner)?;
        return Some((scheme, rest, inner));
    }
    None
}

/// A hosted `scheme://` address (or `blob:` of one) that does not climb above where it starts.
pub(crate) fn is_whole_address(word: &str) -> bool {
    url_scheme_or_blob(word).is_some_and(|(_, _, target)| is_clean_url(target))
}

fn address_only_if_scheme<'a>(word: &'a str, allowed: &[&str], slashless: bool) -> WordReading<'a> {
    if let Some(local) = file_url_local(word) {
        return WordReading::Local(local);
    }
    if let Some((scheme, _)) = url_scheme_and_rest(word)
        && scheme_in(scheme, allowed)
    {
        return if is_clean_url(word) { WordReading::AddressAllowed } else { WordReading::AddressDenied { clean: false } };
    }
    if slashless && has_slashless_uri_scheme(word) {
        return if is_clean_url(word) { WordReading::AddressAllowed } else { WordReading::AddressDenied { clean: false } };
    }
    if let Some((_, _, target)) = url_scheme_or_blob(word) {
        return WordReading::AddressDenied { clean: is_clean_url(target) };
    }
    if has_slashless_uri_scheme(word) {
        return WordReading::AddressDenied { clean: is_clean_url(word) };
    }
    WordReading::Local(word)
}

fn address_or_local_url<'a>(word: &'a str, schemes: &[&str], colon_remote: bool, git_scp: bool) -> WordReading<'a> {
    if let Some(local) = file_url_local(word) {
        return WordReading::DualLocal(local, word);
    }
    if let Some((scheme, _)) = url_scheme_and_rest(word)
        && (schemes.is_empty() || scheme_in(scheme, schemes))
    {
        return WordReading::AddressOrLocal { address_allowed: is_clean_url(word), local: word };
    }
    if (colon_remote && is_colon_remote_spec(word)) || (git_scp && is_git_scp_remote(word)) {
        return WordReading::AddressOrLocal { address_allowed: is_clean_url(word), local: word };
    }
    WordReading::Local(word)
}

const HTTP_SCHEMES: &[&str] = &["http", "https"];
const FETCH_SCHEMES: &[&str] = &["http", "https", "ftp", "ftps"];
const CURL_SCHEMES: &[&str] = &["http", "https", "ftp", "ftps", "sftp", "s3", "dict", "gopher", "ldap", "ldaps", "rtsp", "smb", "smbs"];
const ARIA2_SCHEMES: &[&str] = &["http", "https", "ftp", "ftps", "sftp"];
const PROXY_SCHEMES: &[&str] = &["http", "https", "socks4", "socks4a", "socks5", "socks5h"];
const LDAP_SCHEMES: &[&str] = &["ldap", "ldaps", "ldapi", "cldap"];
const VCS_PKG_SCHEMES: &[&str] = &[
    "http", "https", "ftp", "ftps", "ssh", "git", "git+http", "git+https", "git+ssh", "git+file", "hg", "hg+http", "hg+https", "hg+ssh",
    "svn", "svn+ssh", "svn+http", "svn+https", "oci", "docker", "s3", "gs", "az",
];
const IPP_SCHEMES: &[&str] = &["ipp", "ipps", "http", "https"];
const DOGGO_SCHEMES: &[&str] = &["tls", "https", "quic", "tcp", "udp"];

fn classify_flag_value<'a>(verb: &str, flag: &str, word: &'a str) -> WordReading<'a> {
    let base = verb_base(verb);
    match (base, flag) {
        ("aws", "--endpoint-url") => address_only_if_scheme(word, HTTP_SCHEMES, false),
        ("oci", "--target-uri") => address_only_if_scheme(word, HTTP_SCHEMES, false),
        ("open", "-u") => address_only_if_scheme(word, HTTP_SCHEMES, false),
        ("ldapurl" | "ldapsearch" | "ldapwhoami" | "ldapcompare", "-H") => address_only_if_scheme(word, LDAP_SCHEMES, false),
        ("curl", "-x" | "--proxy") => address_only_if_scheme(word, PROXY_SCHEMES, false),
        ("wget" | "xh" | "http" | "https" | "httpie" | "yt-dlp" | "youtube-dl", "--proxy") => {
            address_only_if_scheme(word, PROXY_SCHEMES, false)
        }
        ("aria2c", "--all-proxy" | "--http-proxy" | "--https-proxy" | "--ftp-proxy") => address_only_if_scheme(word, PROXY_SCHEMES, false),
        ("cargo", "--git") => address_or_local_url(word, VCS_PKG_SCHEMES, false, true),
        ("atlas", "--url" | "--to") => address_or_local_url(word, &[], false, false),
        ("tar" | "gtar" | "bsdtar" | "cpio", "-f" | "--file" | "-F" | "-I" | "-O") => address_or_local_url(word, &[], true, false),
        _ => file_url_local(word).map_or(WordReading::Local(word), |local| WordReading::DualLocal(local, word)),
    }
}

fn flag_consumes_value(verb: &str, token: &str) -> bool {
    if !token.starts_with('-') || token == "-" || token == "--" || token.contains('=') {
        return false;
    }
    let extra_curl = matches!(
        verb_base(verb),
        "curl" if matches!(token, "-o" | "--output" | "-H" | "--header" | "-w" | "--write-out" | "-A" | "--user-agent" | "-X" | "--request")
    );
    if extra_curl {
        return true;
    }
    let sets = match verb_base(verb) {
        "curl" => crate::registry::handler_policy_flag_sets("curl", "options"),
        "open" => crate::registry::fallback_flag_sets("open"),
        other => crate::registry::command_flag_sets(other),
    };
    let Some((standalone, valued)) = sets else {
        return false;
    };
    if crate::policy::takes_next_word(standalone, valued, token) {
        return true;
    }
    if !token.starts_with("--") && token.len() > 2 {
        let last = token.as_bytes()[token.len() - 1];
        let short = [b'-', last];
        if let Ok(s) = std::str::from_utf8(&short) {
            return crate::policy::takes_next_word(standalone, valued, s)
                || (verb_base(verb) == "curl" && matches!(last, b'o' | b'w' | b'A' | b'H' | b'X'));
        }
    }
    false
}

fn classify_command_word<'a>(verb: &str, args: &'a [&'a str], index: usize, word: &'a str) -> WordReading<'a> {
    if index == 0 {
        return WordReading::Local(word);
    }
    if let Some((flag, val)) = word.split_once('=')
        && flag.starts_with('-')
    {
        return match classify_flag_value(verb, flag, val) {
            WordReading::AddressAllowed => WordReading::AddressAllowed,
            WordReading::AddressDenied { clean } => WordReading::AddressDenied { clean },
            WordReading::DualLocal(a, b) => WordReading::DualLocal(a, b),
            WordReading::AddressOrLocal { address_allowed, .. } => WordReading::AddressOrLocal { address_allowed, local: word },
            WordReading::Local(_) => WordReading::Local(word),
        };
    }
    if word.starts_with('-') && word != "-" {
        return WordReading::Local(word);
    }
    let after_dd = args[1..index].contains(&"--");
    if !after_dd
        && let Some(prev) = index.checked_sub(1).and_then(|i| args.get(i).copied())
        && flag_consumes_value(verb, prev)
    {
        return classify_flag_value(verb, prev, word);
    }
    match verb_base(verb) {
        "curl" => address_only_if_scheme(word, CURL_SCHEMES, true),
        "wget" | "axel" | "fetch" => address_only_if_scheme(word, FETCH_SCHEMES, true),
        "http" | "https" | "xh" | "httpie" => address_only_if_scheme(word, HTTP_SCHEMES, true),
        "yt-dlp" | "youtube-dl" => address_only_if_scheme(word, HTTP_SCHEMES, false),
        "aria2c" => {
            if word.len() >= 7 && word.as_bytes()[..7].eq_ignore_ascii_case(b"magnet:") && is_clean_url(word) {
                WordReading::AddressAllowed
            } else {
                address_only_if_scheme(word, ARIA2_SCHEMES, false)
            }
        }
        "open" => address_only_if_scheme(word, HTTP_SCHEMES, false),
        "doggo" => {
            if let Some(rest) = word.strip_prefix('@') {
                address_only_if_scheme(rest, DOGGO_SCHEMES, false)
            } else {
                WordReading::Local(word)
            }
        }
        "ipptool" => address_only_if_scheme(word, IPP_SCHEMES, false),
        "allume" | "muse" if args[1..index].contains(&"url-create") => address_only_if_scheme(word, HTTP_SCHEMES, false),
        "simctl" if args[1..index].contains(&"openurl") => address_only_if_scheme(word, HTTP_SCHEMES, false),
        "scp" | "sftp" | "rsync" => address_or_local_url(word, &["rsync", "ssh", "sftp", "scp"], true, false),
        "tar" | "gtar" | "bsdtar" if !args.contains(&"--force-local") && tar_archive_index(args) == Some(index) => {
            address_or_local_url(word, &[], true, false)
        }
        "cpio" if !args.contains(&"--force-local") && cpio_archive_arg(args, index) => address_or_local_url(word, &[], true, false),
        "git" | "scalar" | "hg" | "svn" | "jj" | "cargo" | "pip" | "pip3" | "uv" | "npm" | "yarn" | "pnpm" | "bun" | "npx" | "bunx"
        | "gem" | "bundle" | "composer" | "helm" | "kustomize" | "docker" | "podman" | "pandoc" => {
            address_or_local_url(word, VCS_PKG_SCHEMES, false, true)
        }
        _ => file_url_local(word).map_or(WordReading::Local(word), |local| WordReading::DualLocal(local, word)),
    }
}

fn tar_archive_index(args: &[&str]) -> Option<usize> {
    const VALUED: &[&str] = &[
        "-b", "-C", "-F", "-H", "-I", "-K", "-L", "-N", "-R", "-T", "-V", "-X", "--directory", "--blocking-factor", "--format",
        "--files-from", "--exclude-from", "--new-volume-script", "--info-script", "--newer", "--tape-length", "--label",
    ];
    let mut skip_next = false;
    let mut want_dashless_archive = false;
    let mut first_positional = true;
    for (idx, &arg) in args.iter().enumerate().skip(1) {
        if std::mem::take(&mut skip_next) {
            continue;
        }
        if arg == "--" {
            return None;
        }
        if arg == "-f" || arg == "--file" {
            return (idx + 1 < args.len()).then_some(idx + 1);
        }
        if arg.starts_with("--file=") {
            return Some(idx);
        }
        if arg.starts_with("--") {
            skip_next = VALUED.contains(&arg) && !arg.contains('=');
            continue;
        }
        if arg.starts_with('-') && arg.len() > 1 {
            if arg.ends_with('f') {
                return (idx + 1 < args.len()).then_some(idx + 1);
            }
            if arg[1..].contains('f') {
                return None;
            }
            if VALUED.iter().any(|f| arg.ends_with(&f[1..])) {
                skip_next = true;
            }
            continue;
        }
        if std::mem::take(&mut first_positional) {
            if arg.contains('f') {
                want_dashless_archive = true;
            }
            continue;
        }
        if std::mem::take(&mut want_dashless_archive) {
            return Some(idx);
        }
    }
    None
}

fn cpio_archive_arg(args: &[&str], idx: usize) -> bool {
    let Some(prev) = idx.checked_sub(1).and_then(|i| args.get(i).copied()) else {
        return false;
    };
    prev == "--file" || (prev.starts_with('-') && !prev.starts_with("--") && prev.ends_with(['F', 'I', 'O']))
}

#[cfg(test)]
mod tests {
    use super::{WordPosition, WordReading, classify_word, file_url_local};
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn a_file_url_names_the_local_path_inside_it(
            path in "(/[a-zA-Z0-9_.]{1,6}){1,4}",
            scheme in "[fF][iI][lL][eE]",
            host in "[a-z]{1,6}",
        ) {
            for url in [format!("{scheme}://{path}"), format!("{scheme}:{path}"), format!("{scheme}://{host}{path}")] {
                prop_assert_eq!(file_url_local(&url), Some(path.as_str()), "{}", url);
            }
        }

        #[test]
        fn a_path_or_a_hostless_scheme_is_not_a_url(
            path in "(/[a-zA-Z0-9_]{1,6}){1,4}",
            scheme in "[a-z][a-z0-9+.-]{0,5}",
        ) {
            prop_assert_eq!(classify_word(WordPosition::Local, &path), WordReading::Local(path.as_str()));
            let hostless = format!("{scheme}://..{path}");
            prop_assume!(!scheme.eq_ignore_ascii_case("file"));
            let hostless_args = ["curl", hostless.as_str()];
            prop_assert_eq!(classify_word(WordPosition::CommandWord { verb: "curl", args: &hostless_args, index: 1 }, &hostless), WordReading::Local(hostless.as_str()));
            let hosted = format!("https://example.com{path}");
            let hosted_args = ["curl", hosted.as_str()];
            prop_assert_eq!(classify_word(WordPosition::CommandWord { verb: "curl", args: &hosted_args, index: 1 }, &hosted), WordReading::AddressAllowed);
            prop_assert_eq!(classify_word(WordPosition::Local, &hosted), WordReading::Local(hosted.as_str()));
        }
    }
}
