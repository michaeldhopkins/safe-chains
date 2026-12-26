//! Pure classification of `rsync`, `ditto`, `pax -rw`, and `cpio -p` into [`LinkEffect`].

use super::{LinkEffect, TransferKind, has_dynamic_word, step_short};

const RSYNC_SIMPLE_LONG: &[&str] = &[
    "archive", "recursive", "verbose", "compress", "delete", "progress", "human-readable", "times", "perms", "links", "update", "checksum",
    "quiet", "stats", "dry-run",
];
const DITTO_VALUED: &[&str] = &[
    "--arch", "-arch", "--bom", "-bom", "--keepBinariesList", "--keepBinariesPattern", "--lang", "--option", "--outBom",
    "--zlibCompressionLevel",
];

pub(super) fn classify_rsync(args: &[String]) -> LinkEffect {
    let (mut filtered, mut i, mut prev_unknown_flag) = (Vec::with_capacity(args.len()), 0, false);
    while let Some(w) = args.get(i) {
        if w == "--" {
            filtered.extend(args[i..].iter().cloned());
            break;
        }
        if w == "--exclude" || w.starts_with("--exclude=") {
            if prev_unknown_flag || (w == "--exclude" && !args.get(i + 1).is_some_and(|v| v != "--")) {
                return LinkEffect::Unpinned { moved: false };
            }
            i += if w == "--exclude" { 2 } else { 1 };
            prev_unknown_flag = false;
            continue;
        }
        prev_unknown_flag = w.starts_with('-') && w != "-" && !w.contains('=') && !is_simple_rsync_bool(w);
        filtered.push(w.clone());
        i += 1;
    }
    classify_last_operand(&filtered, true)
}

pub(super) fn classify_ditto(args: &[String]) -> LinkEffect {
    let mut i = 0;
    while let Some(w) = args.get(i).filter(|w| w.starts_with('-') && w.as_str() != "-" && w.as_str() != "--") {
        if DITTO_VALUED.contains(&w.as_str()) {
            i += 2;
            continue;
        }
        if w.strip_prefix('-')
            .filter(|c| !c.is_empty() && !c.starts_with('-'))
            .is_some_and(|c| c.bytes().all(|b| b"VXchjkvxz".contains(&b)) && c.contains('c'))
        {
            return LinkEffect::None;
        }
        i += 1;
    }
    classify_last_operand(args, false)
}

pub(super) fn classify_pax(args: &[String]) -> LinkEffect {
    let (mut has_r, mut has_w, mut has_l, mut i, mut after_dd) = (false, false, false, 0, false);
    while let Some(w) = args.get(i).filter(|w| w.starts_with('-') && w.as_str() != "-") {
        if w == "--" {
            after_dd = true;
            i += 1;
            break;
        }
        if has_dynamic_word(w) {
            return LinkEffect::Unpinned { moved: false };
        }
        i += w.strip_prefix('-').filter(|c| !c.is_empty() && !c.starts_with('-')).map_or(1, |c| {
            step_short(c, b"BEGTUbfopsx", |b, _| {
                has_r |= b == b'r';
                has_w |= b == b'w';
                has_l |= b == b'l';
            })
        });
    }
    if !(has_r && has_w) {
        return LinkEffect::None;
    }
    let operands = &args[i..];
    if !after_dd && operands.iter().any(|w| w.starts_with('-') && w != "-") {
        return LinkEffect::Unpinned { moved: false };
    }
    match operands {
        [dest] if !has_dynamic_word(dest) => LinkEffect::Transfer { dest: dest.clone(), sources: Vec::new(), kind: TransferKind::Link },
        [sources @ .., dest] if !sources.is_empty() && !has_dynamic_word(dest) => LinkEffect::Transfer {
            dest: dest.clone(),
            sources: sources.to_vec(),
            kind: if has_l { TransferKind::Link } else { TransferKind::Copy },
        },
        _ => LinkEffect::Unpinned { moved: false },
    }
}

pub(super) fn classify_cpio(args: &[String]) -> LinkEffect {
    let mut dest = None;
    for valued in [&b"CDEFHIMORW"[..], b"CDEFHIMORWf"] {
        let (mut has_p, mut bad) = (false, false);
        let parsed =
            super::parse_operands(args, valued, &["--file", "--format", "--owner", "--passphrase", "--directory"], false, |l, s| {
                let name = l.map(|(n, _)| n);
                has_p |= name == Some("pass-through") || matches!(s, Some(b'p' | b'W'));
                bad |= name == Some("directory") || matches!(s, Some(b'D' | b'W'));
                true
            });
        let Some((_, ops)) = parsed else { return LinkEffect::Unpinned { moved: false } };
        if !has_p {
            continue;
        }
        match ops.as_slice() {
            [d] if !bad && !has_dynamic_word(d) && dest.as_ref().is_none_or(|prev| prev == d) => dest = Some(d.clone()),
            _ => return LinkEffect::Unpinned { moved: false },
        }
    }
    dest.map_or(LinkEffect::None, |dest| LinkEffect::Transfer { dest, sources: Vec::new(), kind: TransferKind::Link })
}

fn classify_last_operand(args: &[String], is_rsync: bool) -> LinkEffect {
    fn trailing(w: &[String]) -> Option<&str> {
        match w {
            [.., prev, last] if !last.starts_with('-') && (!prev.starts_with('-') || prev.contains('=')) => Some(last.as_str()),
            _ => None,
        }
    }
    let dest = args
        .iter()
        .position(|w| w == "--")
        .map_or_else(|| trailing(args), |pos| args[pos + 1..].last().map(String::as_str).or_else(|| trailing(&args[..pos])));
    let Some(dest) = dest.filter(|d| !has_dynamic_word(d)) else {
        return LinkEffect::Unpinned { moved: false };
    };
    match simple_copy_sources(args, is_rsync) {
        Some(sources) => LinkEffect::Transfer { dest: dest.to_string(), sources, kind: TransferKind::Copy },
        None => LinkEffect::Transfer { dest: dest.to_string(), sources: Vec::new(), kind: TransferKind::Link },
    }
}

fn simple_copy_sources(args: &[String], is_rsync: bool) -> Option<Vec<String>> {
    let mut i = 0;
    while let Some(w) = args.get(i) {
        if w == "--" {
            i += 1;
            break;
        }
        if !w.starts_with('-') || w == "-" {
            break;
        }
        let ok = if is_rsync {
            is_simple_rsync_bool(w)
        } else {
            matches!(w.as_str(), "-v" | "-V" | "-rsrc" | "--rsrc" | "--norsrc" | "--sequesterRsrc" | "--keepParent")
        };
        if !ok {
            return None;
        }
        i += 1;
    }
    let rest = &args[i..];
    (rest.len() >= 2 && !rest.iter().any(|w| w.starts_with('-') || has_dynamic_word(w))).then(|| rest[..rest.len() - 1].to_vec())
}

fn is_simple_rsync_bool(w: &str) -> bool {
    if let Some(long) = w.strip_prefix("--") {
        return RSYNC_SIMPLE_LONG.contains(&long);
    }
    w.strip_prefix('-')
        .filter(|c| !c.is_empty())
        .is_some_and(|c| c.bytes().all(|b| b"avrzhqtpgolucPn".contains(&b)))
}
