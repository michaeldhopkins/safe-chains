//! Pure classification of one simple command's words into its [`LinkEffect`].

use super::opaque_cmds::{
    classify_cpio, classify_ditto, classify_git, classify_jj, classify_other_archive, classify_rsync, classify_shell, classify_tar,
    classify_unzip,
};

const STANDARD_BIN_PREFIXES: &[&str] = &["/bin/", "/usr/bin/", "/usr/local/bin/", "/opt/homebrew/bin/", "/sbin/", "/usr/sbin/"];

const SAFE_BUILTINS: &[&str] = &[
    "cd", "pwd", "echo", "printf", "true", "false", ":", "test", "[", "[[", "export", "local", "declare", "typeset", "readonly", "unset",
    "shift", "set", "return", "exit", "break", "continue", "read", "wait", "sleep", "umask", "ulimit", "hash", "alias", "unalias", "type",
    "which", "pushd", "popd", "dirs", "jobs", "fg", "bg", "disown", "times", "getopts", "shopt", "setopt", "unsetopt", "let", "history",
    "fc",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LinkEffect {
    None,
    Named(Vec<String>),
    UnpinnedNamed,
    OpaqueIn(Option<String>),
    OpaqueAnywhere,
}

pub(crate) fn inline_shell_script(words: &[String]) -> Option<String> {
    let tail = strip_wrappers(words);
    let base = standard_base(tail.first()?)?;
    if !matches!(base, "bash" | "sh" | "zsh" | "dash" | "ksh") {
        return None;
    }
    let mut i = 1;
    let mut saw_c = false;
    while let Some(w) = tail.get(i) {
        if w == "--" || w == "-" {
            i += 1;
            break;
        }
        if w.starts_with("--") {
            i += 1;
            continue;
        }
        if w.len() > 1 && (w.starts_with('-') || w.starts_with('+')) {
            if w.starts_with('-') && w[1..].contains('c') {
                saw_c = true;
            }
            i += if w[1..].ends_with('o') { 2 } else { 1 };
            continue;
        }
        break;
    }
    saw_c.then(|| tail.get(i).cloned()).flatten()
}

pub(crate) fn classify_words(words: &[String]) -> LinkEffect {
    let tail = strip_wrappers(words);
    let Some(first) = tail.first() else {
        return LinkEffect::None;
    };
    if has_dynamic_word(first) {
        return LinkEffect::OpaqueAnywhere;
    }
    let Some(base) = standard_base(first) else {
        return LinkEffect::OpaqueAnywhere;
    };
    let args = &tail[1..];
    match canonical_cmd(base) {
        "ln" => classify_transfer(args, b"St", &["--suffix", "--target-directory"], true, false),
        "mv" => classify_transfer(args, b"St", &["--suffix", "--target-directory"], false, false),
        "cp" => classify_cp(args),
        "rsync" => classify_rsync(args),
        "install" => classify_transfer(
            args,
            b"gmoStZ",
            &["--group", "--mode", "--owner", "--suffix", "--target-directory", "--context"],
            false,
            false,
        ),
        "ditto" => classify_ditto(args),
        "tar" => classify_tar(args),
        "unzip" => classify_unzip(args),
        "cpio" => classify_cpio(base, args),
        "patch" => {
            if args.iter().any(|w| matches!(w.as_str(), "--dry-run" | "--help" | "--version")) {
                LinkEffect::None
            } else {
                LinkEffect::OpaqueAnywhere
            }
        }
        "pax" | "7z" | "xar" | "xip" | "ptar" | "ptargrep" => classify_other_archive(base, args),
        "git" => classify_git(args),
        "jj" => classify_jj(args),
        "bash" | "sh" | "zsh" | "dash" | "ksh" => classify_shell(args),
        _ if SAFE_BUILTINS.contains(&base) || crate::handlers::is_built_in(base) => LinkEffect::None,
        _ => LinkEffect::OpaqueAnywhere,
    }
}

fn canonical_cmd(base: &str) -> &str {
    match base {
        "gcp" => "cp",
        "gmv" => "mv",
        "gln" | "link" | "glink" => "ln",
        "ginstall" => "install",
        "gtar" | "bsdtar" => "tar",
        "7za" | "7zz" => "7z",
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

pub(super) fn is_help_or_version(args: &[String]) -> bool {
    args.len() == 1 && matches!(args[0].as_str(), "--help" | "--version")
}

fn strip_wrappers(words: &[String]) -> &[String] {
    let mut i = 0;
    while let Some(w) = words.get(i) {
        let Some(base) = standard_base(w) else {
            return &words[i..];
        };
        let valued: &[&str] = match base {
            "command" | "builtin" | "noglob" | "nohup" | "time" => &[],
            "nice" => &["-n", "--adjustment"],
            "env" => &["-u", "--unset", "-C", "--chdir", "-S", "--split-string", "-P"],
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
    if is_help_or_version(args) {
        return LinkEffect::None;
    }
    let mut makes_link = false;
    let mut has_parents = false;
    let mut i = 0;
    while let Some(w) = args.get(i) {
        if w == "--" {
            break;
        }
        if has_dynamic_word(w) && w.starts_with('-') {
            makes_link = true;
            i += 1;
            continue;
        }
        if let Some(long) = w.strip_prefix("--") {
            let (name, val) = long.split_once('=').map_or((long, None), |(n, v)| (n, Some(v)));
            has_parents |= name == "parents";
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
            if !known_plain || (name == "preserve" && val.is_some_and(|v| v.contains("all") || v.contains("link"))) {
                makes_link = true;
            }
            i += if val.is_none() && matches!(name, "suffix" | "target-directory") { 2 } else { 1 };
            continue;
        }
        if let Some(cluster) = w.strip_prefix('-').filter(|c| !c.is_empty()) {
            let mut consume_next = false;
            for (at, b) in cluster.bytes().enumerate() {
                if !matches!(
                    b,
                    b'f' | b'i' | b'n' | b'p' | b'v' | b'c' | b'u' | b'x' | b'H' | b'L' | b'N' | b'T' | b'X' | b'h' | b'S' | b't' | b'b'
                ) {
                    makes_link = true;
                }
                if matches!(b, b'S' | b't') {
                    consume_next = at + 1 == cluster.len();
                    break;
                }
            }
            i += if consume_next { 2 } else { 1 };
            continue;
        }
        i += 1;
    }
    if !makes_link {
        return LinkEffect::None;
    }
    classify_transfer(args, b"St", &["--suffix", "--target-directory"], false, has_parents)
}

pub(super) fn classify_transfer(
    args: &[String],
    valued_short: &[u8],
    valued_long: &[&str],
    is_ln: bool,
    force_dest_only: bool,
) -> LinkEffect {
    if is_help_or_version(args) {
        return LinkEffect::None;
    }
    let mut target_dir: Option<String> = None;
    let mut no_target_dir = false;
    let mut operands: Vec<&str> = Vec::new();
    let mut i = 0;
    while let Some(w) = args.get(i) {
        if w == "--" {
            operands.extend(args[i + 1..].iter().map(String::as_str));
            break;
        }
        if let Some(long) = w.strip_prefix("--") {
            let (name, val) = long.split_once('=').map_or((long, None), |(n, v)| (n, Some(v)));
            no_target_dir |= name == "no-target-directory" || (is_ln && name == "no-dereference");
            if name == "target-directory" {
                target_dir = val.map(str::to_string).or_else(|| args.get(i + 1).cloned());
                i += if val.is_none() { 2 } else { 1 };
                continue;
            }
            let full = format!("--{name}");
            i += if val.is_none() && valued_long.contains(&full.as_str()) { 2 } else { 1 };
            continue;
        }
        if let Some(cluster) = w.strip_prefix('-').filter(|c| !c.is_empty()) {
            let mut consume_next = false;
            for (at, b) in cluster.bytes().enumerate() {
                no_target_dir |= b == b'T' || (is_ln && matches!(b, b'n' | b'h'));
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
            continue;
        }
        operands.push(w.as_str());
        i += 1;
    }
    if let Some(dir) = target_dir {
        return container_dests(&dir, &operands, force_dest_only);
    }
    match operands.as_slice() {
        [] => LinkEffect::UnpinnedNamed,
        [_] if is_ln => container_dests(".", &operands, false),
        [_] => LinkEffect::UnpinnedNamed,
        [sources @ .., dest] => {
            if force_dest_only || no_target_dir {
                LinkEffect::Named(vec![(*dest).to_string()])
            } else if sources.len() >= 2 || *dest == "." || dest.ends_with('/') {
                container_dests(dest, sources, false)
            } else {
                LinkEffect::Named(vec![(*dest).to_string()])
            }
        }
    }
}

pub(super) fn container_dests(dir: &str, sources: &[&str], force_dir_only: bool) -> LinkEffect {
    if has_dynamic_word(dir) {
        return LinkEffect::UnpinnedNamed;
    }
    if force_dir_only || sources.is_empty() {
        return LinkEffect::Named(vec![dir.to_string()]);
    }
    let mut dests = Vec::new();
    for src in sources {
        let Some(base) = plain_entry_basename(src) else {
            return LinkEffect::Named(vec![dir.to_string()]);
        };
        dests.push(if dir == "." { base.to_string() } else { format!("{}/{base}", dir.trim_end_matches('/')) });
    }
    LinkEffect::Named(dests)
}

fn plain_entry_basename(src: &str) -> Option<&str> {
    if src.is_empty() || src.ends_with('/') || has_dynamic_word(src) {
        return None;
    }
    let base = src.rsplit('/').next()?;
    (!base.is_empty() && base != "." && base != "..").then_some(base)
}

pub(super) fn prefix_with_dir(fx: LinkEffect, dir: Option<&str>) -> LinkEffect {
    let Some(dir) = dir else {
        return fx;
    };
    if has_dynamic_word(dir) {
        return LinkEffect::UnpinnedNamed;
    }
    match fx {
        LinkEffect::Named(dests) => LinkEffect::Named(
            dests
                .into_iter()
                .map(|d| if d.starts_with(['/', '~', '$']) { d } else { format!("{}/{d}", dir.trim_end_matches('/')) })
                .collect(),
        ),
        other => other,
    }
}

pub(super) fn collect_operands<'a>(args: &'a [String], valued_short: &[u8], valued_long: &[&str]) -> Vec<&'a str> {
    let mut operands = Vec::new();
    let mut i = 0;
    while let Some(w) = args.get(i) {
        if w == "--" {
            operands.extend(args[i + 1..].iter().map(String::as_str));
            break;
        }
        if let Some(long) = w.strip_prefix("--") {
            let (name, glued) = long.split_once('=').map_or((long, false), |(n, _)| (n, true));
            let full = format!("--{name}");
            i += if !glued && valued_long.contains(&full.as_str()) { 2 } else { 1 };
            continue;
        }
        if let Some(cluster) = w.strip_prefix('-').filter(|c| !c.is_empty()) {
            let mut consume_next = false;
            for (at, b) in cluster.bytes().enumerate() {
                if valued_short.contains(&b) {
                    consume_next = at + 1 == cluster.len();
                    break;
                }
            }
            i += if consume_next { 2 } else { 1 };
            continue;
        }
        operands.push(w.as_str());
        i += 1;
    }
    operands
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn classify(line: &str) -> LinkEffect {
        let words: Vec<String> = line.split_whitespace().map(str::to_string).collect();
        classify_words(&words)
    }

    #[test]
    fn plain_cp_makes_no_link_while_recursive_or_link_keeping_cp_records_dest() {
        for plain in ["cp a b", "cp -f a b", "cp -p a b", "cp -n a b"] {
            assert_eq!(classify(plain), LinkEffect::None, "{plain}");
        }
        for flag in ["-R", "-r", "-a", "-P", "-d", "-s", "-l", "--recursive", "--archive", "--no-dereference"] {
            assert_eq!(classify(&format!("cp {flag} a/b/dl q")), LinkEffect::Named(vec!["q".to_string()]), "{flag}");
        }
    }

    #[test]
    fn named_and_opaque_commands_classify_as_specified() {
        assert_eq!(classify("ln -s .. a/up"), LinkEffect::Named(vec!["a/up".to_string()]));
        assert_eq!(classify("mv a/b/dl q"), LinkEffect::Named(vec!["q".to_string()]));
        assert_eq!(classify("git mv a/b/dl q"), LinkEffect::Named(vec!["q".to_string()]));
        assert_eq!(classify("rsync -a a/b/dl q"), LinkEffect::Named(vec!["q".to_string()]));
        assert_eq!(classify("install a/b/dl q"), LinkEffect::Named(vec!["q".to_string()]));
        assert_eq!(classify("ditto a/b/dl q"), LinkEffect::Named(vec!["q".to_string()]));
        assert_eq!(classify("tar xf a.tgz"), LinkEffect::OpaqueAnywhere);
        assert_eq!(classify("tar cf a.tar src"), LinkEffect::None);
        assert_eq!(classify("tar tf a.tar"), LinkEffect::None);
        assert_eq!(classify("unzip a.zip"), LinkEffect::OpaqueAnywhere);
        assert_eq!(classify("unzip -l a.zip"), LinkEffect::None);
        assert_eq!(classify("git switch x"), LinkEffect::OpaqueIn(None));
        assert_eq!(classify("git pull"), LinkEffect::OpaqueIn(None));
        assert_eq!(classify("git status"), LinkEffect::None);
        assert_eq!(classify("jj restore"), LinkEffect::OpaqueIn(None));
        assert_eq!(classify("jj status"), LinkEffect::None);
        assert_eq!(classify("unknown-tool-xyz"), LinkEffect::OpaqueAnywhere);
        assert_eq!(classify("mkdir -p a"), LinkEffect::None);
        assert_eq!(classify("touch a"), LinkEffect::None);
        assert_eq!(classify("bash -o pipefail -c ls"), LinkEffect::None);
        assert_eq!(classify("bash ./setup.sh"), LinkEffect::OpaqueAnywhere);
    }

    proptest! {
        #[test]
        fn every_link_keeping_cp_flag_records_its_destination(
            flag in prop::sample::select(vec!["-R", "-r", "-a", "-P", "-d", "-s", "-l", "-pR", "-fP", "--recursive", "--archive", "--no-dereference"]),
            dest in "[a-z]{1,6}",
        ) {
            let words: Vec<String> = vec!["cp".into(), flag.into(), "src".into(), dest.clone()];
            prop_assert_eq!(classify_words(&words), LinkEffect::Named(vec![dest]));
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
            prop_assert_eq!(classify_words(&words), LinkEffect::None);
        }

        #[test]
        fn git_and_jj_safe_subs_never_record_links_while_tree_mutators_do(
            safe_git in prop::sample::select(vec!["status", "diff", "log", "show", "branch", "fetch"]),
            tree_git in prop::sample::select(vec!["checkout", "switch", "pull", "merge", "rebase", "reset", "apply", "restore"]),
            safe_jj in prop::sample::select(vec!["status", "st", "log", "diff", "show", "root"]),
            tree_jj in prop::sample::select(vec!["new", "edit", "restore", "rebase", "undo", "abandon"]),
        ) {
            prop_assert_eq!(classify_words(&["git".into(), safe_git.into()]), LinkEffect::None);
            prop_assert_eq!(classify_words(&["git".into(), tree_git.into()]), LinkEffect::OpaqueIn(None));
            prop_assert_eq!(classify_words(&["jj".into(), safe_jj.into()]), LinkEffect::None);
            prop_assert_eq!(classify_words(&["jj".into(), tree_jj.into()]), LinkEffect::OpaqueIn(None));
        }
    }
}
