use crate::parse::Token;

#[derive(Clone, Copy)]
pub(crate) struct FlagTable {
    pub(crate) standalone: &'static [&'static str],
    pub(crate) valued: &'static [&'static str],
    pub(crate) optional_valued: &'static [&'static str],
    pub(crate) two_char_short: &'static [&'static str],
    pub(crate) options_stop_at_operand: bool,
}

impl FlagTable {
    pub(crate) fn long_takes_value(&self, flag: &str) -> bool {
        !flag.contains('=') && self.valued.contains(&flag)
    }

    pub(crate) fn short_takes_value(&self, b: u8) -> bool {
        std::str::from_utf8(&[b'-', b]).is_ok_and(|f| self.valued.contains(&f))
    }

    pub(crate) fn short_step(&self, cluster: &str) -> usize {
        for (idx, &b) in cluster.as_bytes().iter().enumerate() {
            if self.short_takes_value(b) {
                return 1 + usize::from(idx + 1 >= cluster.len());
            }
        }
        1
    }

    pub(crate) fn has_two_char_short(&self, a: u8, b: u8) -> bool {
        std::str::from_utf8(&[b'-', a, b]).is_ok_and(|f| self.two_char_short.contains(&f))
    }

    #[cfg(test)]
    pub(crate) fn admits(&self, flag: &str) -> bool {
        self.standalone.contains(&flag)
            || self.valued.contains(&flag)
            || self.optional_valued.contains(&flag)
            || self.two_char_short.contains(&flag)
    }
}

pub(crate) fn flags_allowed(table: &FlagTable, tokens: &[Token]) -> bool {
    let mut i = 1;
    let mut seen_operand = false;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        if t == "--" {
            return !(table.options_stop_at_operand && seen_operand);
        }
        if !t.starts_with('-') || t == "-" {
            seen_operand = true;
            i += 1;
            continue;
        }
        if table.options_stop_at_operand && seen_operand {
            return false;
        }
        if t.starts_with("--") {
            if let Some((name, _)) = t.split_once('=') {
                if !table.valued.contains(&name) && !table.optional_valued.contains(&name) {
                    return false;
                }
                i += 1;
            } else if table.standalone.contains(&t) || table.optional_valued.contains(&t) {
                i += 1;
            } else if table.valued.contains(&t) {
                if i + 1 >= tokens.len() {
                    return false;
                }
                i += 2;
            } else {
                return false;
            }
        } else {
            let Some(step) = check_short_cluster(table, &t[1..], i + 1 < tokens.len()) else {
                return false;
            };
            i += step;
        }
    }
    true
}

fn check_short_cluster(table: &FlagTable, cluster: &str, has_next: bool) -> Option<usize> {
    let bytes = cluster.as_bytes();
    let mut idx = 0;
    while idx < bytes.len() {
        if idx + 1 < bytes.len() && table.has_two_char_short(bytes[idx], bytes[idx + 1]) {
            idx += 2;
            continue;
        }
        let buf = [b'-', bytes[idx]];
        let Ok(short) = std::str::from_utf8(&buf) else {
            return None;
        };
        if table.standalone.contains(&short) {
            idx += 1;
            continue;
        }
        if table.valued.contains(&short) {
            let glued = idx + 1 < bytes.len();
            return if glued || has_next { Some(1 + usize::from(!glued)) } else { None };
        }
        return None;
    }
    Some(1)
}

pub(crate) const CURL: FlagTable = FlagTable {
    standalone: &[
        "--compressed", "--fail", "--globoff", "--head", "--include", "--insecure", "--ipv4", "--ipv6", "--location", "--no-buffer",
        "--no-progress-meter", "--remote-name", "--show-error", "--silent", "--verbose", "-4", "-6", "-I", "-L", "-N", "-O", "-S", "-f",
        "-g", "-i", "-k", "-s", "-v",
    ],
    valued: &[
        "--connect-timeout", "--header", "--max-time", "--output", "--request", "--user-agent", "--write-out", "-A", "-H", "-X", "-m",
        "-o", "-w",
    ],
    optional_valued: &[],
    two_char_short: &[],
    options_stop_at_operand: false,
};

pub(crate) const WGET: FlagTable = FlagTable {
    standalone: &[
        "--cache", "--check-certificate", "--continue", "--debug", "--dns-cache", "--http-keep-alive", "--ignore-length", "--inet4-only",
        "--inet6-only", "--no-check-certificate", "--no-clobber", "--no-config", "--no-cookies", "--no-dns-cache", "--no-hsts",
        "--no-http-keep-alive", "--no-iri", "--no-passive-ftp", "--no-proxy", "--no-use-server-timestamps", "--no-verbose",
        "--passive-ftp", "--quiet", "--random-wait", "--recursive", "--retry-connrefused", "--server-response", "--show-progress",
        "--spider", "--timestamping", "--use-server-timestamps", "--verbose", "-4", "-6", "-N", "-S", "-c", "-d", "-q", "-r", "-v",
    ],
    valued: &[
        "--append-output", "--certificate", "--certificate-type", "--ciphers", "--connect-timeout", "--crl-file", "--directory-prefix",
        "--dns-timeout", "--ftp-password", "--ftp-user", "--header", "--hsts-file", "--http-password", "--http-user", "--limit-rate",
        "--load-cookies", "--max-redirect", "--output-document", "--output-file", "--password", "--post-data", "--prefer-family",
        "--private-key", "--private-key-type", "--progress", "--proxy-password", "--proxy-user", "--quota", "--read-timeout", "--referer",
        "--retry-on-http-error", "--secure-protocol", "--start-pos", "--timeout", "--tries", "--user", "--user-agent", "--wait",
        "--waitretry", "-O", "-P", "-Q", "-T", "-U", "-a", "-o", "-t", "-w",
    ],
    optional_valued: &["--cookies"],
    two_char_short: &["-nc", "-nv"],
    options_stop_at_operand: false,
};

pub(crate) const ARIA2C: FlagTable = FlagTable {
    standalone: &[
        "--allow-overwrite", "--always-resume", "--async-dns", "--check-certificate", "--check-integrity", "--conditional-get",
        "--continue", "--disable-ipv6", "--dry-run", "--enable-color", "--enable-http-keep-alive", "--enable-http-pipelining",
        "--enable-mmap", "--ftp-pasv", "--ftp-reuse-connection", "--http-accept-gzip", "--http-auth-challenge", "--http-no-cache",
        "--human-readable", "--no-conf", "--no-netrc", "--no-want-digest-header", "--quiet", "--realtime-chunk-checksum", "--remote-time",
        "--reuse-uri", "--show-console-readout", "--stderr", "--truncate-console-readout", "--use-head", "-R", "-V", "-c", "-n", "-p",
        "-q",
    ],
    valued: &[
        "--all-proxy", "--all-proxy-passwd", "--all-proxy-user", "--ca-certificate", "--certificate", "--checksum", "--connect-timeout",
        "--console-log-level", "--dir", "--disk-cache", "--dscp", "--event-poll", "--file-allocation", "--follow-metalink",
        "--follow-torrent", "--ftp-passwd", "--ftp-proxy", "--ftp-proxy-passwd", "--ftp-proxy-user", "--ftp-user", "--header",
        "--http-passwd", "--http-proxy", "--http-proxy-passwd", "--http-proxy-user", "--http-user", "--https-proxy",
        "--https-proxy-passwd", "--https-proxy-user", "--load-cookies", "--log", "--log-level", "--lowest-speed-limit",
        "--max-concurrent-downloads", "--max-connection-per-server", "--max-download-limit", "--max-file-not-found", "--max-mmap-limit",
        "--max-overall-download-limit", "--max-resume-failure-tries", "--max-tries", "--min-split-size", "--min-tls-version",
        "--multiple-interface", "--netrc-path", "--no-file-allocation-limit", "--out", "--piece-length", "--private-key", "--proxy-method",
        "--referer", "--retry-wait", "--socket-recv-buffer-size", "--split", "--ssh-host-key-md", "--stop", "--stop-with-process",
        "--stream-piece-selector", "--summary-interval", "--timeout", "--uri-selector", "--user-agent", "-U", "-d", "-j", "-k", "-l", "-m",
        "-o", "-s", "-t", "-x",
    ],
    optional_valued: &[],
    two_char_short: &[],
    options_stop_at_operand: false,
};

pub(crate) const HTTPIE: FlagTable = FlagTable {
    standalone: &[
        "--all", "--body", "--check-status", "--chunked", "--compress", "--continue", "--debug", "--download", "--follow", "--form",
        "--headers", "--ignore-netrc", "--ignore-stdin", "--json", "--meta", "--multipart", "--offline", "--overwrite", "--path-as-is",
        "--quiet", "--stream", "--traceback", "--verbose", "-F", "-I", "-S", "-b", "-c", "-d", "-f", "-h", "-j", "-m", "-q", "-v", "-x",
    ],
    valued: &[
        "--auth", "--auth-type", "--cert", "--cert-key", "--cert-key-pass", "--default-scheme", "--format-options", "--max-headers",
        "--max-redirects", "--output", "--pretty", "--print", "--proxy", "--response-charset", "--response-mime", "--session-read-only",
        "--ssl", "--style", "--timeout", "--verify", "-A", "-a", "-o", "-p", "-s",
    ],
    optional_valued: &[],
    two_char_short: &[],
    options_stop_at_operand: false,
};

pub(crate) const XH: FlagTable = FlagTable {
    standalone: &[
        "--all", "--body", "--check-status", "--continue", "--curl", "--curl-long", "--debug", "--download", "--follow", "--form",
        "--headers", "--ignore-netrc", "--ignore-stdin", "--json", "--multipart", "--offline", "--overwrite", "--quiet", "--stream",
        "--verbose", "-F", "-I", "-S", "-b", "-c", "-d", "-f", "-h", "-j", "-m", "-q", "-v",
    ],
    valued: &[
        "--auth", "--auth-type", "--bearer", "--cert", "--cert-key", "--max-redirects", "--output", "--print", "--proxy", "--raw",
        "--session-read-only", "--ssl", "--style", "--timeout", "--verify", "-A", "-a", "-o", "-p", "-s",
    ],
    optional_valued: &[],
    two_char_short: &[],
    options_stop_at_operand: false,
};

pub(crate) const SCP: FlagTable = FlagTable {
    standalone: &["-3", "-4", "-6", "-B", "-C", "-O", "-p", "-q", "-r", "-s", "-v"],
    valued: &["-J", "-P", "-c", "-i", "-l"],
    optional_valued: &[],
    two_char_short: &[],
    options_stop_at_operand: true,
};

pub(crate) const RSYNC: FlagTable = FlagTable {
    standalone: &[
        "--8-bit-output", "--archive", "--checksum", "--compress", "--devices", "--dirs", "--existing", "--group", "--human-readable",
        "--ignore-existing", "--ignore-times", "--inplace", "--ipv4", "--ipv6", "--itemize-changes", "--links", "--no-D", "--no-W",
        "--no-iconv", "--no-links", "--no-motd", "--no-o", "--no-perms", "--no-times", "--no-whole-file", "--numeric-ids",
        "--omit-dir-times", "--omit-link-times", "--one-file-system", "--owner", "--partial", "--perms", "--progress", "--protect-args",
        "--prune-empty-dirs", "--quiet", "--recursive", "--safe-links", "--secluded-args", "--size-only", "--sparse", "--specials",
        "--stats", "--times", "--update", "--verbose", "--whole-file", "-4", "-6", "-8", "-D", "-P", "-S", "-W", "-a", "-c", "-d", "-g",
        "-h", "-i", "-l", "-m", "-o", "-p", "-q", "-r", "-s", "-t", "-u", "-v", "-x", "-z",
    ],
    valued: &[
        "--address", "--bwlimit", "--checksum-choice", "--compress-level", "--contimeout", "--exclude", "--include", "--info",
        "--max-size", "--min-size", "--modify-window", "--out-format", "--password-file", "--port", "--protocol", "--rsh",
        "--skip-compress", "--timeout", "-e",
    ],
    optional_valued: &[],
    two_char_short: &[],
    options_stop_at_operand: false,
};

pub(crate) const YT_DLP_INFO: FlagTable = FlagTable {
    standalone: &[
        "--check-all-formats", "--check-formats", "--dump-json", "--dump-single-json", "--flat-playlist", "--force-ipv4", "--force-ipv6",
        "--format-sort-force", "--geo-bypass", "--get-description", "--get-duration", "--get-filename", "--get-format", "--get-id",
        "--get-thumbnail", "--get-title", "--get-url", "--ignore-config", "--ignore-errors", "--legacy-server-connect", "--list-formats",
        "--list-subs", "--list-thumbnails", "--no-call-home", "--no-check-certificate", "--no-color", "--no-config", "--no-cookies",
        "--no-format-sort-force", "--no-playlist", "--no-quiet", "--no-update", "--no-warnings", "--prefer-free-formats", "--quiet",
        "--simulate", "--verbose", "-4", "-6", "-F", "-J", "-i", "-j", "-q", "-s", "-v",
    ],
    valued: &[
        "--add-headers", "--client-certificate", "--client-certificate-key", "--client-certificate-password", "--default-search",
        "--extractor-args", "--extractor-retries", "--format", "--format-sort", "--geo-bypass-country", "--geo-bypass-ip-block",
        "--impersonate", "--max-downloads", "--netrc-location", "--password", "--playlist-end", "--playlist-items", "--playlist-start",
        "--print", "--proxy", "--referer", "--retries", "--socket-timeout", "--source-address", "--twofactor", "--user-agent",
        "--username", "--video-password", "--xff", "-R", "-S", "-f", "-p", "-u",
    ],
    optional_valued: &[],
    two_char_short: &[],
    options_stop_at_operand: false,
};

pub(crate) const YT_DLP: FlagTable = FlagTable {
    standalone: &[
        "--abort-on-error", "--abort-on-unavailable-fragment", "--audio-multistreams", "--break-on-existing", "--break-per-input",
        "--check-all-formats", "--check-formats", "--continue", "--flat-playlist", "--force-ipv4", "--force-ipv6", "--force-overwrites",
        "--format-sort-force", "--geo-bypass", "--hls-prefer-ffmpeg", "--hls-prefer-native", "--hls-use-mpegts", "--ignore-config",
        "--ignore-errors", "--ignore-no-formats-error", "--legacy-server-connect", "--mtime", "--newline", "--no-abort-on-error",
        "--no-call-home", "--no-check-certificate", "--no-color", "--no-config", "--no-continue", "--no-cookies", "--no-format-sort-force",
        "--no-mtime", "--no-overwrites", "--no-part", "--no-playlist", "--no-playlist-reverse", "--no-progress", "--no-quiet",
        "--no-update", "--no-warnings", "--overwrites", "--playlist-random", "--playlist-reverse", "--prefer-free-formats", "--progress",
        "--quiet", "--reverse-playlist", "--skip-unavailable-fragments", "--verbose", "--video-multistreams", "-4", "-6", "-c", "-i", "-q",
        "-v", "-w",
    ],
    valued: &[
        "--add-headers", "--break-match-filter", "--buffer-size", "--client-certificate", "--client-certificate-key",
        "--client-certificate-password", "--concurrent-fragments", "--dateafter", "--datebefore", "--default-search", "--download-archive",
        "--download-sections", "--extractor-args", "--extractor-retries", "--file-access-retries", "--format", "--format-sort",
        "--fragment-retries", "--geo-bypass-country", "--geo-bypass-ip-block", "--http-chunk-size", "--impersonate", "--limit-rate",
        "--match-filter", "--match-title", "--max-downloads", "--max-filesize", "--max-sleep-interval", "--min-filesize",
        "--min-sleep-interval", "--netrc-location", "--output", "--password", "--paths", "--playlist-end", "--playlist-items",
        "--playlist-start", "--proxy", "--referer", "--reject-title", "--retries", "--retry-sleep", "--socket-timeout", "--source-address",
        "--throttled-rate", "--twofactor", "--user-agent", "--username", "--video-password", "--wait-for-video", "--xff", "-N", "-P", "-R",
        "-S", "-f", "-o", "-p", "-r", "-u",
    ],
    optional_valued: &[],
    two_char_short: &[],
    options_stop_at_operand: false,
};

pub(crate) const DEGIT: FlagTable = FlagTable {
    standalone: &["--cache", "--disable-cache", "--force", "--verbose", "-D", "-c", "-f", "-v"],
    valued: &["--mode", "-m"],
    optional_valued: &[],
    two_char_short: &[],
    options_stop_at_operand: false,
};

#[cfg(test)]
pub(crate) fn download_table_for(cmd: &str) -> &'static FlagTable {
    match cmd {
        "curl" => &CURL,
        "wget" => &WGET,
        "aria2c" => &ARIA2C,
        "http" | "https" => &HTTPIE,
        "xh" => &XH,
        "scp" => &SCP,
        "rsync" => &RSYNC,
        "yt-dlp" | "youtube-dl" => &YT_DLP,
        "degit" | "tiged" => &DEGIT,
        _ => panic!("unknown downloader `{cmd}`"),
    }
}
