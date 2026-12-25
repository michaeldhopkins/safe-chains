use super::super::{Frozen, Matcher, REGIONS, ci_starts_with, current_os, metadata};

/// Whether a glob may expand onto a write-frozen node or a hooks config.
pub(crate) fn glob_reaches_frozen(path: &str) -> bool {
    if !path.contains(['*', '?', '[']) {
        return false;
    }
    if path.starts_with('~') && path != "~" && !path.starts_with("~/") {
        return true;
    }
    let home = crate::pathctx::home_dir();
    let fold = current_os() == "macos";
    let forms = normalize_glob_forms(path, home.as_deref(), fold);
    forms.iter().any(|form| {
        if metadata::matches_hooks_config(form, fold) {
            return true;
        }
        let Some((root, segs)) = split_anchored(form) else {
            return false;
        };
        REGIONS
            .nodes
            .iter()
            .filter(|n| n.applies_here() && n.role.frozen != Frozen::Nothing)
            .any(|n| matcher_overlaps_glob(&n.matcher, root, &segs, n.fold && fold, true))
    })
}

fn normalize_glob_forms(path: &str, home: Option<&str>, fold: bool) -> Vec<String> {
    let rewritten = if path == "$HOME" || path == "${HOME}" {
        "~".to_string()
    } else if let Some(rest) = path.strip_prefix("$HOME/").or_else(|| path.strip_prefix("${HOME}/")) {
        format!("~/{rest}")
    } else {
        path.to_string()
    };
    if rewritten.starts_with("~/") || rewritten == "~" {
        return vec![collapse_glob_segments(&rewritten, Some('~'))];
    }
    if rewritten.starts_with('/') {
        let abs = collapse_glob_abs(&rewritten, fold);
        let mut forms = vec![abs.clone()];
        if let Some(h) = home.map(|h| h.trim_end_matches('/')).filter(|h| !h.is_empty()) {
            let matches_home = if fold { ci_starts_with(&abs, h) } else { abs.starts_with(h) };
            let boundary = abs.len() == h.len() || abs.as_bytes().get(h.len()) == Some(&b'/');
            if matches_home && boundary {
                forms.push(format!("~{}", &abs[h.len()..]));
            }
        }
        return forms;
    }
    vec![collapse_glob_segments(&rewritten, None)]
}

fn collapse_glob_abs(path: &str, fold: bool) -> String {
    let collapsed = collapse_glob_segments(path, Some('/'));
    let mut out = if fold {
        let lowered = collapsed.to_ascii_lowercase();
        if lowered == "/system/volumes/data" {
            "/".to_string()
        } else if let Some(rest) = lowered.strip_prefix("/system/volumes/data/") {
            format!("/{rest}")
        } else {
            collapsed
        }
    } else if collapsed == "/System/Volumes/Data" {
        "/".to_string()
    } else if let Some(rest) = collapsed.strip_prefix("/System/Volumes/Data/") {
        format!("/{rest}")
    } else {
        collapsed
    };
    for firm in ["/etc", "/var", "/tmp"] {
        let private = format!("/private{firm}");
        let matches = if fold {
            out.eq_ignore_ascii_case(&private) || ci_starts_with(&out, &format!("{private}/"))
        } else {
            out == private || out.starts_with(&format!("{private}/"))
        };
        if matches {
            out = out["/private".len()..].to_string();
            break;
        }
    }
    out
}

fn collapse_glob_segments(path: &str, anchor: Option<char>) -> String {
    let mut out: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            "~" if anchor == Some('~') && out.is_empty() => {}
            ".." => {
                if let Some(prev) = out.last()
                    && *prev != ".."
                    && !prev.contains(['*', '?', '['])
                {
                    out.pop();
                } else if anchor.is_none() {
                    out.push("..");
                }
            }
            s => out.push(s),
        }
    }
    match anchor {
        Some('/') => format!("/{}", out.join("/")),
        Some('~') => {
            if out.is_empty() {
                "~".to_string()
            } else {
                format!("~/{}", out.join("/"))
            }
        }
        _ => out.join("/"),
    }
}

fn split_anchored(path: &str) -> Option<(Option<char>, Vec<&str>)> {
    if path == "~" {
        return Some((Some('~'), Vec::new()));
    }
    if let Some(rest) = path.strip_prefix("~/") {
        let segs = rest.split('/').filter(|s| !s.is_empty()).collect();
        return Some((Some('~'), segs));
    }
    if let Some(rest) = path.strip_prefix('/') {
        let segs = rest.split('/').filter(|s| !s.is_empty()).collect();
        return Some((Some('/'), segs));
    }
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    (!segs.is_empty()).then_some((None, segs))
}

fn matcher_overlaps_glob(matcher: &Matcher, g_root: Option<char>, g_segs: &[&str], fold: bool, include_writes: bool) -> bool {
    match matcher {
        Matcher::Segment(seg) => g_segs.iter().any(|c| metadata::component_may_name(c, seg, fold)),
        Matcher::Exact(target) => {
            let Some((t_root, t_segs)) = split_anchored(target) else {
                return false;
            };
            g_root == t_root && (glob_segs_match(g_segs, &t_segs) || (include_writes && glob_segs_match_prefix(g_segs, &t_segs)))
        }
        Matcher::Prefix(prefix) => {
            let Some((t_root, t_segs)) = split_anchored(prefix.trim_end_matches('/')) else {
                return false;
            };
            g_root == t_root
                && (glob_segs_match(g_segs, &t_segs)
                    || glob_segs_enters_prefix(g_segs, &t_segs)
                    || (include_writes && glob_segs_match_prefix(g_segs, &t_segs)))
        }
        Matcher::StringPrefix(prefix) => string_prefix_overlaps_glob(prefix, g_root, g_segs, include_writes),
        Matcher::Glob(pat_segs) => {
            if g_root != Some('/') {
                return false;
            }
            let p_segs: Vec<&str> = pat_segs.iter().map(String::as_str).skip_while(|s| s.is_empty()).collect();
            glob_patterns_overlap(g_segs, &p_segs, include_writes)
        }
    }
}

fn string_prefix_overlaps_glob(prefix: &str, g_root: Option<char>, g_segs: &[&str], include_writes: bool) -> bool {
    let p_root = if prefix.starts_with('~') {
        Some('~')
    } else if prefix.starts_with('/') {
        Some('/')
    } else {
        None
    };
    if g_root != p_root {
        return false;
    }
    let trimmed = prefix.trim_start_matches('/').trim_start_matches("~/");
    if let Some((dir_part, stem)) = trimmed.rsplit_once('/') {
        let dir_segs: Vec<&str> = dir_part.split('/').filter(|s| !s.is_empty()).collect();
        if include_writes && glob_segs_match_prefix(g_segs, &dir_segs) {
            return true;
        }
        if let Some(tail_glob) = glob_tail_after_dir(g_segs, &dir_segs) {
            return tail_glob == "**" || glob_can_extend_prefix(tail_glob, stem);
        }
        false
    } else if g_segs.len() == 1 {
        glob_can_extend_prefix(g_segs[0], trimmed)
    } else {
        g_segs.first().copied() == Some("**")
    }
}

fn glob_tail_after_dir<'a>(g_segs: &'a [&'a str], dir_segs: &[&str]) -> Option<&'a str> {
    if let Some(first) = g_segs.first().copied()
        && first == "**"
    {
        return g_segs.last().copied();
    }
    if g_segs.len() != dir_segs.len() + 1 {
        return None;
    }
    dir_segs
        .iter()
        .zip(g_segs)
        .all(|(d, g)| metadata::glob_may_match(g, d))
        .then_some(g_segs[dir_segs.len()])
}

fn glob_can_extend_prefix(pattern: &str, stem: &str) -> bool {
    if stem.is_empty() {
        return !pattern.is_empty();
    }
    if stem.starts_with('.') && !pattern.starts_with('.') {
        return false;
    }
    let p: Vec<char> = pattern.to_ascii_lowercase().chars().collect();
    let s: Vec<char> = stem.to_ascii_lowercase().chars().collect();
    glob_chars_extend_prefix(&p, &s)
}

fn glob_chars_extend_prefix(p: &[char], s: &[char]) -> bool {
    if s.is_empty() {
        return true;
    }
    let Some(&pc) = p.first() else {
        return false;
    };
    match pc {
        '*' => true,
        '?' => glob_chars_extend_prefix(&p[1..], &s[1..]),
        '[' => {
            let body = 1 + usize::from(matches!(p.get(1), Some('!' | '^')));
            if let Some(rel_close) = p.get(body + 1..).and_then(|tail| tail.iter().position(|c| *c == ']')) {
                glob_chars_extend_prefix(&p[body + 1 + rel_close + 1..], &s[1..])
            } else {
                p[0] == s[0] && glob_chars_extend_prefix(&p[1..], &s[1..])
            }
        }
        c => c == s[0] && glob_chars_extend_prefix(&p[1..], &s[1..]),
    }
}

fn glob_segs_match(pat: &[&str], tgt: &[&str]) -> bool {
    match (pat.first(), tgt.first()) {
        (None, None) => true,
        (Some(&"**"), _) => glob_segs_match(&pat[1..], tgt) || (!tgt.is_empty() && glob_segs_match(pat, &tgt[1..])),
        (Some(p), Some(t)) => metadata::glob_may_match(p, t) && glob_segs_match(&pat[1..], &tgt[1..]),
        _ => false,
    }
}

fn glob_segs_match_prefix(pat: &[&str], tgt: &[&str]) -> bool {
    if pat.is_empty() {
        return !tgt.is_empty();
    }
    match (pat.first(), tgt.first()) {
        (Some(&"**"), _) => {
            (!pat[1..].is_empty() && glob_segs_match_prefix(&pat[1..], tgt))
                || (!tgt.is_empty() && glob_segs_match_prefix(pat, &tgt[1..]))
                || pat.len() == 1
        }
        (Some(p), Some(t)) => metadata::glob_may_match(p, t) && glob_segs_match_prefix(&pat[1..], &tgt[1..]),
        _ => false,
    }
}

fn glob_segs_enters_prefix(g: &[&str], dir: &[&str]) -> bool {
    match (g.first(), dir.first()) {
        (_, None) => !g.is_empty(),
        (Some(&"**"), _) => glob_segs_enters_prefix(&g[1..], dir) || glob_segs_enters_prefix(g, &dir[1..]),
        (Some(gp), Some(dp)) => metadata::glob_may_match(gp, dp) && glob_segs_enters_prefix(&g[1..], &dir[1..]),
        _ => false,
    }
}

fn glob_patterns_overlap(g: &[&str], p: &[&str], include_writes: bool) -> bool {
    match (g.first(), p.first()) {
        (None, None) => true,
        (None, Some(_)) => include_writes && !g.is_empty(),
        (Some(&"**"), _) => {
            glob_patterns_overlap(&g[1..], p, include_writes) || (!p.is_empty() && glob_patterns_overlap(g, &p[1..], include_writes))
        }
        (Some(gp), Some(pp)) => {
            let eq = if *pp == "*" { !gp.is_empty() } else { metadata::glob_may_match(gp, pp) };
            eq && glob_patterns_overlap(&g[1..], &p[1..], include_writes)
        }
        _ => false,
    }
}
