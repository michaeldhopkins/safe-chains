//! How the engine reads `sed`: its own flag walk, and the files its script names.

use super::{Capability, Profile, Scale, backup, breadth_scale, classify_locus, mutates, observes_path, reads_to_model, worst};
use crate::handlers::coreutils::sed::is_sed_length;
use crate::parse::Token;

/// `sed` — the read-becomes-WRITE breaker: `sed 's/…/…/' FILE` reads FILE and prints to the
/// model, but `sed -i` edits the SAME file operands **in place** (a mutate), so a single
/// flag flips the operation on the same slots. Two more wrinkles: `-i` takes an OPTIONAL
/// glued suffix (`-i.bak`) the getopt walker can't express, and — like `grep` — the first
/// positional is the SCRIPT unless `-e`/`-f` supplied it (`-f` also reads a script file).
/// So `sed` parses its own flags.
pub(super) fn resolve_sed(tokens: &[Token]) -> Profile {
    // HP-7: sed is a mini-language. Its `e` command/modifier executes text as a shell command
    // (RCE), and its `w`/`W`/`r`/`R` commands write/read arbitrary files EMBEDDED in the script —
    // both invisible to flag parsing. Scan the script(s): an `e`/unknown command worst-cases; the
    // file commands' filenames get gated by locus below (a local write is fine, `/etc/cron.d/x` is
    // not), exactly like the operand files.
    let script = crate::handlers::coreutils::sed::scan_sed(tokens);
    if script.exec || script.unknown {
        return worst("sed: script has an `e` exec or unmodeled command — worst-cased (§0, HP-7)");
    }
    // A `-f`/`--file` script comes from a file we can't read — its `e`/`w`/`r` commands are invisible,
    // so we can't verify it (like `awk -f`, `bash script.sh`, mlr `--load`). Worst-case it.
    if script.script_file {
        return worst("sed: -f runs a script file we can't inspect — worst-cased (§0)");
    }
    const BOOL: &[u8] = b"nrEsuz"; // no-value short flags
    let mut in_place = false;
    let mut script_from_flag = false;
    let mut script_files: Vec<&str> = Vec::new(); // -f FILE — sed reads these
    let mut files: Vec<&str> = Vec::new();
    let mut flags_done = false;
    let mut i = 1;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        let next = tokens.get(i + 1).map(Token::as_str);
        if !flags_done && t == "--" {
            flags_done = true;
            i += 1;
        } else if flags_done || t == "-" || !t.starts_with('-') {
            files.push(t);
            i += 1;
        } else if let Some(long) = t.strip_prefix("--") {
            match sed_long(long, next, &mut in_place, &mut script_from_flag, &mut script_files) {
                Some(consumed) => i += consumed,
                None => return worst("sed: unrecognized flag — worst-cased (§0)"),
            }
        } else {
            match sed_cluster(&t[1..], next, BOOL) {
                SedShort::Bad => return worst("sed: unrecognized flag — worst-cased (§0)"),
                SedShort::InPlace { consumes_next } => {
                    in_place = true;
                    i += usize::from(consumes_next) + 1;
                }
                SedShort::Standalone => i += 1,
                SedShort::Script { consumes_next } => {
                    script_from_flag = true;
                    i += usize::from(consumes_next) + 1;
                }
                SedShort::ScriptFile { file, consumes_next } => {
                    script_from_flag = true;
                    script_files.extend(file);
                    i += usize::from(consumes_next) + 1;
                }
                SedShort::SkipValue { consumes_next } => i += usize::from(consumes_next) + 1,
            }
        }
    }
    // Without -e/-f, the first positional is the SCRIPT, not a file.
    if !script_from_flag && !files.is_empty() {
        files.remove(0);
    }
    // Blast radius: a glob (`sed -i … *`) or several operands is bounded, not single — so a
    // sweeping in-place edit is scored honestly (still worktree-bound by locus; a system or
    // home path denies whatever the scale).
    let scale = breadth_scale(&files, false);
    let mut caps: Vec<Capability> = script_files
        .iter()
        .map(|f| observes_path(f, Scale::Single, "sed reads an -f script file"))
        .collect();
    // Script-embedded file commands (`w`/`W` write, `r`/`R` read, `s///w` write) — gate each target
    // by its locus, just like an operand file.
    caps.extend(script.writes.iter().map(|f| mutates(classify_locus(f), Scale::Single, "sed w/W writes a file")));
    caps.extend(script.reads.iter().map(|f| observes_path(f, Scale::Single, "sed r/R reads a file")));
    if in_place {
        caps.extend(files.iter().map(|f| mutates(classify_locus(f), scale, "sed -i edits the file in place")));
        caps.extend(
            backup::in_place_backups(tokens, &files, true)
                .iter()
                .map(|b| mutates(classify_locus(b), scale, "sed -i writes a backup")),
        );
    } else {
        caps.extend(reads_to_model(&files, scale));
    }
    Profile::of(caps)
}

/// The outcome of parsing one `sed` short-option cluster.
enum SedShort<'a> {
    Bad,
    Standalone,
    InPlace { consumes_next: bool },                           // -i[SUFFIX], or BSD's separate `-i ''`
    Script { consumes_next: bool },                            // -e SCRIPT
    ScriptFile { file: Option<&'a str>, consumes_next: bool }, // -f FILE
    SkipValue { consumes_next: bool },                         // -l N
}

fn sed_cluster<'a>(cluster: &'a str, next: Option<&'a str>, boolset: &[u8]) -> SedShort<'a> {
    let bytes = cluster.as_bytes();
    let mut k = 0;
    while k < bytes.len() {
        // A flag byte is ASCII; a non-ASCII lead/continuation byte is not a flag, and slicing
        // `cluster[k + 1..]` at it would land mid-char and panic. Bail as unrecognized.
        if !bytes[k].is_ascii() {
            return SedShort::Bad;
        }
        let glued = &cluster[k + 1..]; // safe: bytes[k] is ASCII → k+1 is a char boundary
        let has = !glued.is_empty();
        match bytes[k] {
            // `-i[SUFFIX]` glued is the GNU spelling. BSD (macOS) requires the suffix as a SEPARATE
            // word, empty for "no backup", so `sed -i '' 's/a/b/' f` is the standard macOS form.
            //
            // Modelled GNU-only, `-i` consumed nothing, so `''` landed in the first positional —
            // which for sed is the SCRIPT. Everything shifted one: the real script became a FILE
            // operand, and since operands are word-split, any absolute-looking token inside it
            // decided the locus. A JS comment did it in practice — the `//` in
            // `s|…|// TEMP: no-op|` read as the filesystem root and the edit denied at `machine`.
            //
            // Consuming EVERY non-empty next word would mistake a real GNU script with no `/`
            // (`sed -i y,a,b, f`, rare but legal) for a suffix — but leaving every non-empty word
            // UNCONSUMED mistook BSD's suffix for the script, so `sed -i bak 'w FILE' f` ran `bak`
            // (harmless) as the script and never scanned the real one. A word holding `/` is read
            // as the script instead: sed's own delimiter convention almost always uses one, and
            // `backup::in_place_backups` already applies the identical rule to this ambiguity.
            b'i' => return SedShort::InPlace { consumes_next: !has && next.is_some_and(|w| !w.contains('/')) },
            b'e' => return SedShort::Script { consumes_next: !has },
            b'f' => {
                let file = if has { Some(glued) } else { next };
                return SedShort::ScriptFile { file, consumes_next: !has };
            }
            // GNU's `-l N` takes a numeric line-wrap length; BSD's `-l` takes none (line-buffered
            // output). Consuming any non-empty next word as `N` — numeric or not — swallowed a
            // real script or file standing there (`sed -l 'w FILE' f` ran `f` as the script and
            // never scanned the real one); only a genuinely numeric word is GNU's value.
            b'l' if has => return SedShort::SkipValue { consumes_next: false },
            b'l' if next.is_none() => return SedShort::Bad,
            b'l' if next.is_some_and(is_sed_length) => return SedShort::SkipValue { consumes_next: true },
            b'l' => k += 1, // BSD's standalone flag: no value at all
            b if boolset.contains(&b) => k += 1,
            _ => return SedShort::Bad,
        }
    }
    SedShort::Standalone
}

/// Parse a `sed` long option, returning how many tokens it consumed, or `None` if unknown.
fn sed_long<'a>(
    long: &'a str,
    next: Option<&'a str>,
    in_place: &mut bool,
    script_from_flag: &mut bool,
    script_files: &mut Vec<&'a str>,
) -> Option<usize> {
    let name = long.split('=').next().unwrap_or(long);
    match name {
        "in-place" => *in_place = true, // --in-place[=SUFFIX] (glued only)
        "expression" => {
            *script_from_flag = true;
            return Some(if long.contains('=') { 1 } else { 2 });
        }
        "file" => {
            *script_from_flag = true;
            match long.split_once('=') {
                Some((_, v)) => script_files.push(v),
                None => {
                    script_files.extend(next);
                    return Some(2);
                }
            }
        }
        "quiet" | "silent" | "regexp-extended" | "null-data" | "separate" | "unbuffered" | "posix" | "help" | "version" | "debug"
        | "follow-symlinks" | "sandbox" | "zero-terminated" | "line-length" => {}
        _ => return None,
    }
    Some(1)
}

#[cfg(test)]
mod tests {
    use super::{SedShort, sed_cluster};
    use proptest::prelude::*;

    proptest! {
        /// GNU's `-l` takes a number and BSD's takes nothing, so only a number is its value.
        #[test]
        fn a_bare_l_takes_the_next_word_only_when_it_is_a_number(next in "[0-9a-z/ ]{0,8}") {
            let consumed = matches!(sed_cluster("l", Some(&next), b"n"), SedShort::SkipValue { consumes_next: true });
            prop_assert_eq!(consumed, !next.is_empty() && next.bytes().all(|b| b.is_ascii_digit()));
        }
    }
}
