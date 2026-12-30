//! Pure classification of one simple command's words into its [`LinkEffect`].

#[path = "copy_cmds.rs"]
mod copy_cmds;

use copy_cmds::{classify_cpio, classify_ditto, classify_pax, classify_rsync};

const STANDARD_BIN_PREFIXES: &[&str] = &["/bin/", "/usr/bin/", "/usr/local/bin/", "/opt/homebrew/bin/", "/sbin/", "/usr/sbin/"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TransferKind {
    Link,
    Move,
    Copy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LinkEffect {
    None,
    PlainFiles(Vec<String>),
    Transfer { dest: String, sources: Vec<String>, kind: TransferKind },
    Unpinned { moved: bool },
}

pub(crate) fn is_stdin_copy(words: &[String]) -> bool {
    let Some(base) = words.first().and_then(|w| standard_base(w)) else {
        return false;
    };
    let args = &words[1..];
    if args.len() == 1 && matches!(args[0].as_str(), "--help" | "--version") {
        return false;
    }
    let effect = match canonical_cmd(base) {
        "pax" => classify_pax(args),
        "cpio" => classify_cpio(args),
        _ => return false,
    };
    matches!(effect, LinkEffect::Transfer { sources, .. } if sources.is_empty())
}

pub(crate) fn classify_words(words: &[String], strip_env: bool) -> LinkEffect {
    let tail = strip_wrappers(words, strip_env);
    let Some(base) = tail.first().and_then(|w| standard_base(w)) else {
        return LinkEffect::None;
    };
    let args = &tail[1..];
    if args.len() == 1 && matches!(args[0].as_str(), "--help" | "--version") {
        return LinkEffect::None;
    }
    match canonical_cmd(base) {
        "ln" => classify_transfer(args, b"St", &["--suffix", "--target-directory"], true, TransferKind::Link),
        "mv" => classify_transfer(args, b"St", &["--suffix", "--target-directory"], false, TransferKind::Move),
        "cp" => classify_cp(args),
        "rsync" => classify_rsync(args),
        "ditto" => classify_ditto(args),
        "pax" => classify_pax(args),
        "cpio" => classify_cpio(args),
        "scp" => classify_flagged(args, b'r', None, b"cDFiJloPS", &[], TransferKind::Copy),
        "install" => classify_flagged(
            args,
            b'l',
            Some("link"),
            b"glmoStZ",
            &["--group", "--mode", "--owner", "--suffix", "--target-directory", "--context"],
            TransferKind::Link,
        ),
        "touch" => classify_touch(args),
        "git" => classify_git_mv(args),
        _ => LinkEffect::None,
    }
}

fn canonical_cmd(base: &str) -> &str {
    match base {
        "gcp" => "cp",
        "gmv" => "mv",
        "gln" | "link" | "glink" => "ln",
        "ginstall" => "install",
        "gtouch" => "touch",
        other => crate::registry::canonical_name(other),
    }
}

fn standard_base(word: &str) -> Option<&str> {
    if !word.contains('/') {
        return Some(word);
    }
    STANDARD_BIN_PREFIXES
        .iter()
        .find_map(|prefix| word.strip_prefix(prefix).filter(|rest| !rest.is_empty() && !rest.contains('/')))
}

pub(super) fn has_dynamic_word(word: &str) -> bool {
    word.contains(['$', '*', '?', '[']) || word.contains("__SAFE_CHAINS_")
}

fn strip_wrappers(words: &[String], strip_env: bool) -> &[String] {
    let mut i = 0;
    while let Some(w) = words.get(i) {
        let Some(base) = standard_base(w) else {
            return &words[i..];
        };
        let valued: &[&str] = match base {
            "command" | "builtin" | "noglob" | "nohup" | "time" => &[],
            "nice" => &["-n", "--adjustment"],
            "env" if strip_env => &["-u", "--unset", "-C", "--chdir", "-S", "--split-string", "-P"],
            _ => return &words[i..],
        };
        let allow_assign = base == "env";
        i += 1;
        while let Some(arg) = words.get(i) {
            if arg == "--" {
                i += 1;
                break;
            }
            if valued.contains(&arg.as_str()) {
                i += 2;
            } else if (arg.starts_with('-') && arg != "-") || (allow_assign && arg.contains('=')) {
                i += 1;
            } else {
                break;
            }
        }
    }
    &words[i..]
}

const CP_PLAIN_LONG: &[&str] = &[
    "force", "interactive", "no-clobber", "preserve", "verbose", "update", "one-file-system", "no-target-directory", "remove-destination",
    "parents", "backup", "reflink", "sparse", "suffix", "target-directory", "help", "version", "strip-trailing-slashes", "attributes-only",
    "copy-contents", "dereference",
];

fn step_short(cluster: &str, valued: &[u8], mut on_letter: impl FnMut(u8, &str)) -> usize {
    for (at, ch) in cluster.char_indices() {
        let rest = &cluster[at + ch.len_utf8()..];
        let b = if ch.is_ascii() { ch as u8 } else { 0xff };
        on_letter(b, rest);
        if ch.is_ascii() && valued.contains(&b) {
            return if rest.is_empty() { 2 } else { 1 };
        }
    }
    1
}

fn classify_cp(args: &[String]) -> LinkEffect {
    let (mut makes_link, mut synthesizes_link) = (false, false);
    let Some(parsed) = parse_operands(args, b"St", &["--suffix", "--target-directory"], true, |long, short| {
        if let Some((name, val)) = long {
            let plain = CP_PLAIN_LONG.contains(&name);
            let preserves = matches!(name, "recursive" | "archive" | "no-dereference")
                || (name == "preserve" && val.is_some_and(|v| v.contains("all") || v.contains("link")));
            makes_link |= !plain || preserves;
            synthesizes_link |= !plain && !preserves;
        } else if let Some(b) = short
            && !b"finpvcuxHLNTXhStb".contains(&b)
        {
            makes_link = true;
            synthesizes_link |= !b"RraPd".contains(&b);
        }
        true
    }) else {
        return LinkEffect::Unpinned { moved: false };
    };
    if !makes_link {
        return LinkEffect::None;
    }
    finish_transfer(parsed, false, if synthesizes_link { TransferKind::Link } else { TransferKind::Copy })
}

pub(super) fn parse_operands(
    args: &[String],
    valued_short: &[u8],
    valued_long: &[&str],
    read_target_dir: bool,
    mut on_flag: impl FnMut(Option<(&str, Option<&str>)>, Option<u8>) -> bool,
) -> Option<(Option<String>, Vec<String>)> {
    let (mut target_dir, mut operands, mut i) = (None, Vec::new(), 0);
    while let Some(w) = args.get(i) {
        if w == "--" {
            operands.extend(args[i + 1..].iter().cloned());
            break;
        }
        if has_dynamic_word(w) && w.starts_with('-') {
            return None;
        }
        if let Some(long) = w.strip_prefix("--") {
            let (name, val) = long.split_once('=').map_or((long, None), |(n, v)| (n, Some(v)));
            if !on_flag(Some((name, val)), None) {
                return None;
            }
            if read_target_dir && name == "target-directory" {
                target_dir = val.map(str::to_string).or_else(|| args.get(i + 1).cloned());
                i += if val.is_none() { 2 } else { 1 };
            } else {
                let full = format!("--{name}");
                i += if val.is_none() && valued_long.contains(&full.as_str()) { 2 } else { 1 };
            }
        } else if let Some(c) = w.strip_prefix('-').filter(|c| !c.is_empty()) {
            let mut ok = true;
            i += step_short(c, valued_short, |b, rest| {
                ok &= on_flag(None, Some(b));
                if read_target_dir && b == b't' && valued_short.contains(&b't') {
                    target_dir = if rest.is_empty() { args.get(i + 1).cloned() } else { Some(rest.to_string()) };
                }
            });
            if !ok {
                return None;
            }
        } else {
            operands.push(w.clone());
            i += 1;
        }
    }
    Some((target_dir, operands))
}

fn finish_transfer((target_dir, operands): (Option<String>, Vec<String>), is_ln: bool, kind: TransferKind) -> LinkEffect {
    let moved = kind == TransferKind::Move;
    if let Some(dest) = target_dir {
        return if has_dynamic_word(&dest) {
            LinkEffect::Unpinned { moved }
        } else {
            LinkEffect::Transfer { dest, sources: operands, kind }
        };
    }
    match operands.as_slice() {
        [_] if is_ln => LinkEffect::Transfer { dest: ".".to_string(), sources: operands, kind },
        [sources @ .., dest] if !sources.is_empty() && !has_dynamic_word(dest) => {
            LinkEffect::Transfer { dest: dest.clone(), sources: sources.to_vec(), kind }
        }
        _ => LinkEffect::Unpinned { moved },
    }
}

fn classify_transfer(args: &[String], valued_short: &[u8], valued_long: &[&str], is_ln: bool, kind: TransferKind) -> LinkEffect {
    parse_operands(args, valued_short, valued_long, true, |_, _| true)
        .map_or(LinkEffect::Unpinned { moved: kind == TransferKind::Move }, |parsed| finish_transfer(parsed, is_ln, kind))
}

fn classify_flagged(
    args: &[String],
    short: u8,
    long: Option<&str>,
    valued_short: &[u8],
    valued_long: &[&str],
    kind: TransferKind,
) -> LinkEffect {
    let mut found = false;
    let Some(parsed) = parse_operands(args, valued_short, valued_long, valued_long.contains(&"--target-directory"), |l, s| {
        found |= l.is_some_and(|(n, _)| long == Some(n)) || s == Some(short);
        true
    }) else {
        return LinkEffect::Unpinned { moved: false };
    };
    if found { finish_transfer(parsed, false, kind) } else { LinkEffect::None }
}

fn classify_touch(args: &[String]) -> LinkEffect {
    let parsed = parse_operands(args, b"Adrt", &["--date", "--reference", "--time"], false, |l, s| {
        l.map(|(n, _)| n) != Some("no-create") && s != Some(b'c')
    });
    match parsed {
        Some((_, operands)) if !operands.is_empty() => LinkEffect::PlainFiles(operands),
        _ => LinkEffect::None,
    }
}

fn classify_git_mv(args: &[String]) -> LinkEffect {
    let (mut chdir, mut i): (Option<String>, usize) = (None, 0);
    while let Some(w) = args.get(i) {
        if matches!(w.as_str(), "--version" | "--help" | "-v" | "-h") && i + 1 == args.len() {
            return LinkEffect::None;
        }
        if w == "-C" {
            let Some(next) = args.get(i + 1) else { return LinkEffect::None };
            chdir = Some(join_chdir(chdir.as_deref(), next));
            i += 2;
        } else if let Some(rest) = w.strip_prefix("-C").filter(|r| !r.is_empty()) {
            chdir = Some(join_chdir(chdir.as_deref(), rest));
            i += 1;
        } else if matches!(
            w.as_str(),
            "-c" | "--git-dir" | "--work-tree" | "--namespace" | "--config-env" | "--super-prefix" | "--exec-path"
        ) {
            i += 2;
        } else if w.starts_with('-') {
            i += 1;
        } else {
            break;
        }
    }
    if args.get(i).map(String::as_str) != Some("mv") {
        return LinkEffect::None;
    }
    let rest = &args[i + 1..];
    if rest.len() == 1 && matches!(rest[0].as_str(), "--help" | "--version") {
        return LinkEffect::None;
    }
    prefix_with_dir(classify_transfer(rest, b"", &[], false, TransferKind::Move), chdir.as_deref())
}

fn join_chdir(prev: Option<&str>, next: &str) -> String {
    match prev {
        None => next.to_string(),
        Some(_) if next.starts_with(['/', '~', '$']) => next.to_string(),
        Some(p) => format!("{}/{next}", p.trim_end_matches('/')),
    }
}

fn prefix_with_dir(fx: LinkEffect, dir: Option<&str>) -> LinkEffect {
    let Some(dir) = dir else { return fx };
    if has_dynamic_word(dir) {
        return LinkEffect::Unpinned { moved: true };
    }
    let prefix = |p: String| if p.starts_with(['/', '~', '$']) { p } else { format!("{}/{p}", dir.trim_end_matches('/')) };
    match fx {
        LinkEffect::Transfer { dest, sources, kind } => {
            LinkEffect::Transfer { dest: prefix(dest), sources: sources.into_iter().map(prefix).collect(), kind }
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn classify(line: &str) -> LinkEffect {
        let words: Vec<String> = line.split_whitespace().map(str::to_string).collect();
        classify_words(&words, true)
    }

    #[test]
    fn plain_cp_install_git_jj_and_unpackers_record_nothing() {
        for cmd in [
            "cp a b", "cp -f a b", "cp -p a b", "cp -n a b", "install a b", "install -m 755 a b", "git pull", "git switch main",
            "git status", "jj new", "jj restore", "tar xf a.tgz", "unzip a.zip", "bash ./setup.sh", "unknown-tool-xyz",
            "cpio -o -O ./a.cpio", "cpio -it",
        ] {
            assert_eq!(classify(cmd), LinkEffect::None, "{cmd}");
        }
    }

    #[test]
    fn destinations_are_recorded_whole_and_ambiguous_rsync_is_unpinned() {
        assert_eq!(
            classify("cp -R a/b q/"),
            LinkEffect::Transfer { dest: "q/".into(), sources: vec!["a/b".into()], kind: TransferKind::Copy }
        );
        assert_eq!(
            classify("mv a/b q/"),
            LinkEffect::Transfer { dest: "q/".into(), sources: vec!["a/b".into()], kind: TransferKind::Move }
        );
        assert_eq!(
            classify("git mv a/b q/"),
            LinkEffect::Transfer { dest: "q/".into(), sources: vec!["a/b".into()], kind: TransferKind::Move }
        );
        assert_eq!(
            classify("rsync -aR a/b sub/"),
            LinkEffect::Transfer { dest: "sub/".into(), sources: Vec::new(), kind: TransferKind::Link }
        );
        assert_eq!(
            classify("rsync -a -B 1024 a/b/dl q"),
            LinkEffect::Transfer { dest: "q".into(), sources: Vec::new(), kind: TransferKind::Link }
        );
        assert_eq!(classify("rsync -a L up -B 512"), LinkEffect::Unpinned { moved: false });
        assert_eq!(
            classify("install -l s a/b/dl q"),
            LinkEffect::Transfer { dest: "q".into(), sources: vec!["a/b/dl".into()], kind: TransferKind::Link }
        );
        assert_eq!(
            classify("pax -rw a/b q"),
            LinkEffect::Transfer { dest: "q".into(), sources: vec!["a/b".into()], kind: TransferKind::Copy }
        );
        assert_eq!(classify("pax -rw q"), LinkEffect::Transfer { dest: "q".into(), sources: Vec::new(), kind: TransferKind::Link });
        assert_eq!(classify("pax -f archive.tar"), LinkEffect::None);
        for cpio in ["cpio -p q", "cpio -pdm q", "cpio --pass-through -d q", "cpio -fp q"] {
            assert_eq!(classify(cpio), LinkEffect::Transfer { dest: "q".into(), sources: Vec::new(), kind: TransferKind::Link }, "{cpio}");
        }
        for cpio in ["cpio -p -f pat q", "cpio -D sub -p q"] {
            assert_eq!(classify(cpio), LinkEffect::Unpinned { moved: false }, "{cpio}");
        }
        assert_eq!(
            classify("ditto -rsrc a/b q"),
            LinkEffect::Transfer { dest: "q".into(), sources: vec!["a/b".into()], kind: TransferKind::Copy }
        );
        assert_eq!(classify("ditto -c -k src out.zip"), LinkEffect::None);
        assert_eq!(
            classify("scp -r a/b q"),
            LinkEffect::Transfer { dest: "q".into(), sources: vec!["a/b".into()], kind: TransferKind::Copy }
        );
        assert_eq!(classify("scp a.txt b.txt"), LinkEffect::None);
        assert_eq!(classify("touch t"), LinkEffect::PlainFiles(vec!["t".into()]));
        assert_eq!(classify("touch -c t"), LinkEffect::None);
        assert_eq!(
            classify("rsync -av --exclude=target src/ dst/"),
            LinkEffect::Transfer { dest: "dst/".into(), sources: vec!["src/".into()], kind: TransferKind::Copy }
        );
        assert_eq!(
            classify("rsync -av src/ dst/ --exclude target"),
            LinkEffect::Transfer { dest: "dst/".into(), sources: vec!["src/".into()], kind: TransferKind::Copy }
        );
    }

    #[test]
    fn is_stdin_copy_matches_only_source_free_pax_rw_and_cpio_p() {
        let check = |line: &str| {
            let words: Vec<String> = line.split_whitespace().map(str::to_string).collect();
            is_stdin_copy(&words)
        };
        for yes in ["pax -rw q", "/bin/pax -rw ./dst", "cpio -p q", "cpio -pdm ./dst", "/usr/bin/cpio --pass-through -d q"] {
            assert!(check(yes), "expected true for `{yes}`");
        }
        for no in [
            "pax -rw src q", "pax -w q", "pax -f archive.tar", "pax --help", "cpio -o", "cpio -D sub -p q", "cpio -p -f pat q",
            "rsync -a -B 1024 a/b/dl q", "rsync -a src dst", "cp -RP a/b/dl q", "mv a/b/dl q", "hyperfine 'cat q/x'",
        ] {
            assert!(!check(no), "expected false for `{no}`");
        }
    }

    proptest! {
        #[test]
        fn every_link_keeping_cp_flag_records_its_destination(
            flag in prop::sample::select(vec!["-R", "-r", "-a", "-P", "-d", "-s", "-l", "-pR", "-fP", "--recursive", "--archive", "--no-dereference"]),
            dest in "[a-z]{1,6}",
            slash in any::<bool>(),
        ) {
            let dest = if slash { format!("{dest}/") } else { dest };
            let words: Vec<String> = vec!["cp".into(), flag.into(), "src".into(), dest.clone()];
            match classify_words(&words, true) {
                LinkEffect::Transfer { dest: got, .. } => prop_assert_eq!(got, dest),
                other => prop_assert!(false, "expected Transfer, got {other:?}"),
            }
        }

        #[test]
        fn plain_cp_with_non_link_flags_never_records_a_link(
            flags in prop::collection::vec(prop::sample::select(vec!["-f", "-p", "-n", "-v", "-i", "-u"]), 0..4),
            dest in "[a-z]{1,6}",
        ) {
            let mut words: Vec<String> = vec!["cp".into()];
            words.extend(flags.into_iter().map(str::to_string));
            words.push("src".into());
            words.push(dest);
            prop_assert_eq!(classify_words(&words, true), LinkEffect::None);
        }

        #[test]
        fn rsync_last_operand_or_unpinned_never_misrecords_a_trailing_flag_value(
            flag in prop::sample::select(vec!["-B", "--include", "--exclude", "--bwlimit", "-T"]),
            val in "[0-9a-z]{1,5}",
            dest in "[a-z]{1,6}",
            trailing in any::<bool>(),
        ) {
            let words: Vec<String> = if trailing {
                vec!["rsync".into(), "-a".into(), "src".into(), dest.clone(), flag.into(), val]
            } else {
                vec!["rsync".into(), "-a".into(), flag.into(), val, "src".into(), dest.clone()]
            };
            let fx = classify_words(&words, true);
            if trailing && flag != "--exclude" {
                prop_assert_eq!(fx, LinkEffect::Unpinned { moved: false });
            } else {
                match fx {
                    LinkEffect::Transfer { dest: got, .. } => prop_assert_eq!(got, dest),
                    other => prop_assert!(false, "expected Transfer, got {other:?}"),
                }
            }
        }

        #[test]
        fn non_ascii_short_clusters_never_panic_any_transfer_classifier(
            cmd in prop::sample::select(vec!["ln", "mv", "cp", "rsync", "ditto", "pax", "cpio", "scp", "install", "touch"]),
            prefix in prop::sample::select(vec!["", "r", "p", "t"]),
            non_ascii in prop::sample::select(vec!["\u{fffd}", "\u{fffd}\u{fffd}", "é", "日"]),
            tail in prop::sample::select(vec!["", "~/.ssh/key", "r", "w", "t/x"]),
        ) {
            let flag = format!("-{prefix}{non_ascii}{tail}");
            let words: Vec<String> = vec![cmd.into(), flag, "src".into(), "dst".into()];
            let _ = classify_words(&words, true);
        }
    }

    #[test]
    fn scp_non_ascii_short_cluster_is_denied_without_panicking() {
        assert!(!crate::is_safe_command("scp -\u{fffd}\u{fffd}~/.ssh/key host:f ./"));
    }
}
