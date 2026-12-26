//! Pure classification of one simple command's words into its [`LinkEffect`].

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
    Transfer { dest: String, sources: Vec<String>, kind: TransferKind },
    Unpinned { moved: bool },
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
        "rsync" => classify_last_operand(args, true),
        "ditto" => classify_ditto(args),
        "install" => classify_install(args),
        "git" => classify_git_mv(args),
        "cpio" if cpio_pass_through(args) => last_link_effect(args),
        "pax" if pax_copy(args) => last_link_effect(args),
        _ => LinkEffect::None,
    }
}

fn canonical_cmd(base: &str) -> &str {
    match base {
        "gcp" => "cp",
        "gmv" => "mv",
        "gln" | "link" | "glink" => "ln",
        "ginstall" => "install",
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

fn has_dynamic_word(word: &str) -> bool {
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

fn classify_cp(args: &[String]) -> LinkEffect {
    let (mut makes_link, mut synthesizes_link, mut i) = (false, false, 0);
    while let Some(w) = args.get(i) {
        if w == "--" {
            break;
        }
        if has_dynamic_word(w) && w.starts_with('-') {
            return LinkEffect::Unpinned { moved: false };
        }
        if let Some(long) = w.strip_prefix("--") {
            let (name, val) = long.split_once('=').map_or((long, None), |(n, v)| (n, Some(v)));
            let known_plain = matches!(
                name,
                "force"
                    | "interactive"
                    | "no-clobber"
                    | "preserve"
                    | "verbose"
                    | "update"
                    | "one-file-system"
                    | "no-target-directory"
                    | "remove-destination"
                    | "parents"
                    | "backup"
                    | "reflink"
                    | "sparse"
                    | "suffix"
                    | "target-directory"
                    | "help"
                    | "version"
                    | "strip-trailing-slashes"
                    | "attributes-only"
                    | "copy-contents"
                    | "dereference"
            );
            let preserves = matches!(name, "recursive" | "archive" | "no-dereference")
                || (name == "preserve" && val.is_some_and(|v| v.contains("all") || v.contains("link")));
            makes_link |= !known_plain || preserves;
            synthesizes_link |= !known_plain && !preserves;
            i += if val.is_none() && matches!(name, "suffix" | "target-directory") { 2 } else { 1 };
        } else if let Some(cluster) = w.strip_prefix('-').filter(|c| !c.is_empty()) {
            let mut consume_next = false;
            for (at, b) in cluster.bytes().enumerate() {
                if !b"finpvcuxHLNTXhStb".contains(&b) {
                    makes_link = true;
                    synthesizes_link |= !b"RraPd".contains(&b);
                }
                if matches!(b, b'S' | b't') {
                    consume_next = at + 1 == cluster.len();
                    break;
                }
            }
            i += if consume_next { 2 } else { 1 };
        } else {
            i += 1;
        }
    }
    if !makes_link {
        return LinkEffect::None;
    }
    let kind = if synthesizes_link { TransferKind::Link } else { TransferKind::Copy };
    classify_transfer(args, b"St", &["--suffix", "--target-directory"], false, kind)
}

fn classify_transfer(args: &[String], valued_short: &[u8], valued_long: &[&str], is_ln: bool, kind: TransferKind) -> LinkEffect {
    let moved = kind == TransferKind::Move;
    let (mut target_dir, mut operands, mut i) = (None, Vec::new(), 0);
    while let Some(w) = args.get(i) {
        if w == "--" {
            operands.extend(args[i + 1..].iter().cloned());
            break;
        }
        if has_dynamic_word(w) && w.starts_with('-') {
            return LinkEffect::Unpinned { moved };
        }
        if let Some(long) = w.strip_prefix("--") {
            let (name, val) = long.split_once('=').map_or((long, None), |(n, v)| (n, Some(v)));
            if name == "target-directory" {
                target_dir = val.map(str::to_string).or_else(|| args.get(i + 1).cloned());
                i += if val.is_none() { 2 } else { 1 };
            } else {
                let full = format!("--{name}");
                i += if val.is_none() && valued_long.contains(&full.as_str()) { 2 } else { 1 };
            }
        } else if let Some(cluster) = w.strip_prefix('-').filter(|c| !c.is_empty()) {
            let mut consume_next = false;
            for (at, b) in cluster.bytes().enumerate() {
                if valued_short.contains(&b) {
                    let rest = &cluster[at + 1..];
                    if b == b't' {
                        target_dir = if rest.is_empty() { args.get(i + 1).cloned() } else { Some(rest.to_string()) };
                    }
                    consume_next = rest.is_empty();
                    break;
                }
            }
            i += if consume_next { 2 } else { 1 };
        } else {
            operands.push(w.clone());
            i += 1;
        }
    }
    if let Some(dest) = target_dir {
        return if has_dynamic_word(&dest) {
            LinkEffect::Unpinned { moved }
        } else {
            LinkEffect::Transfer { dest, sources: operands, kind }
        };
    }
    match operands.as_slice() {
        [] => LinkEffect::Unpinned { moved },
        [_] if is_ln => LinkEffect::Transfer { dest: ".".to_string(), sources: operands, kind },
        [_] => LinkEffect::Unpinned { moved },
        [sources @ .., dest] if !has_dynamic_word(dest) => LinkEffect::Transfer { dest: dest.clone(), sources: sources.to_vec(), kind },
        _ => LinkEffect::Unpinned { moved },
    }
}

fn classify_last_operand(args: &[String], is_rsync: bool) -> LinkEffect {
    let Some(dest) = last_operand_without_table(args).filter(|d| !has_dynamic_word(d)) else {
        return LinkEffect::Unpinned { moved: false };
    };
    match simple_copy_sources(args, is_rsync) {
        Some(sources) => LinkEffect::Transfer { dest: dest.to_string(), sources, kind: TransferKind::Copy },
        None => LinkEffect::Transfer { dest: dest.to_string(), sources: Vec::new(), kind: TransferKind::Link },
    }
}

fn last_link_effect(args: &[String]) -> LinkEffect {
    match last_operand_without_table(args).filter(|d| !has_dynamic_word(d)) {
        Some(dest) => LinkEffect::Transfer { dest: dest.to_string(), sources: Vec::new(), kind: TransferKind::Link },
        None => LinkEffect::Unpinned { moved: false },
    }
}

fn last_operand_without_table(args: &[String]) -> Option<&str> {
    if let Some(pos) = args.iter().position(|w| w == "--") {
        return args[pos + 1..].last().map(String::as_str).or_else(|| trailing_positional(&args[..pos]));
    }
    trailing_positional(args)
}

fn trailing_positional(words: &[String]) -> Option<&str> {
    if words.len() < 2 {
        return None;
    }
    let (last, prev) = (words.last()?, &words[words.len() - 2]);
    if last.starts_with('-') || (prev.starts_with('-') && !prev.contains('=')) { None } else { Some(last.as_str()) }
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
        if !(if is_rsync { is_simple_rsync_bool(w) } else { is_simple_ditto_bool(w) }) {
            return None;
        }
        i += 1;
    }
    let rest = &args[i..];
    (rest.len() >= 2 && !rest.iter().any(|w| w.starts_with('-') || has_dynamic_word(w))).then(|| rest[..rest.len() - 1].to_vec())
}

fn is_simple_rsync_bool(w: &str) -> bool {
    if let Some(long) = w.strip_prefix("--") {
        return matches!(
            long,
            "archive"
                | "recursive"
                | "verbose"
                | "compress"
                | "delete"
                | "progress"
                | "human-readable"
                | "times"
                | "perms"
                | "links"
                | "update"
                | "checksum"
                | "quiet"
                | "stats"
                | "dry-run"
        );
    }
    w.strip_prefix('-')
        .filter(|c| !c.is_empty())
        .is_some_and(|c| c.bytes().all(|b| b"avrzhqtpgolucPn".contains(&b)))
}

fn is_simple_ditto_bool(w: &str) -> bool {
    matches!(w, "-v" | "-V" | "-rsrc" | "--rsrc" | "--norsrc" | "--sequesterRsrc" | "--keepParent")
}

fn classify_ditto(args: &[String]) -> LinkEffect {
    let archive_mode = args.iter().take_while(|w| w.as_str() != "--").any(|w| {
        w.strip_prefix('-')
            .filter(|c| !c.is_empty() && !c.starts_with('-'))
            .is_some_and(|c| c.contains('c') || c.contains('x'))
    });
    if archive_mode { LinkEffect::None } else { classify_last_operand(args, false) }
}

fn classify_install(args: &[String]) -> LinkEffect {
    let mut makes_link = false;
    for w in args.iter().take_while(|w| w.as_str() != "--") {
        if has_dynamic_word(w) && w.starts_with('-') {
            return LinkEffect::Unpinned { moved: false };
        }
        makes_link |= w == "--link"
            || w.strip_prefix('-')
                .filter(|c| !c.is_empty() && !c.starts_with('-'))
                .is_some_and(|c| c.contains('l'));
    }
    if !makes_link {
        return LinkEffect::None;
    }
    classify_transfer(
        args,
        b"glmoStZ",
        &["--group", "--mode", "--owner", "--suffix", "--target-directory", "--context"],
        false,
        TransferKind::Link,
    )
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

fn cpio_pass_through(args: &[String]) -> bool {
    args.iter()
        .take_while(|w| w.as_str() != "--")
        .any(|w| w == "--pass-through" || w.strip_prefix('-').is_some_and(|c| !c.starts_with('-') && c.contains('p')))
}

fn pax_copy(args: &[String]) -> bool {
    let mut flags = (false, false);
    for c in args
        .iter()
        .take_while(|w| w.as_str() != "--")
        .filter_map(|w| w.strip_prefix('-').filter(|c| !c.starts_with('-')))
    {
        flags = (flags.0 || c.contains('r'), flags.1 || c.contains('w'));
    }
    flags.0 && flags.1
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
            if trailing {
                prop_assert_eq!(fx, LinkEffect::Unpinned { moved: false });
            } else {
                match fx {
                    LinkEffect::Transfer { dest: got, .. } => prop_assert_eq!(got, dest),
                    other => prop_assert!(false, "expected Transfer, got {other:?}"),
                }
            }
        }
    }
}
