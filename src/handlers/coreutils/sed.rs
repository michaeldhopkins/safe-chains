use crate::parse::Token;

/// What scanning sed's inline script(s) found. `exec` = an `e` command/flag (executes a shell
/// command — RCE). `unknown` = a command letter we don't model (fail closed). `writes`/`reads` are
/// the filenames the script's file commands touch — `w`/`W`/`s///w` write, `r`/`R` read — which the
/// caller path-gates by locus (a local write is fine; `/etc/cron.d/x` is not).
// Independent findings of one scan — not mutually exclusive (a `-f` invocation can also carry an
// inline `-e 'e'`), so they stay separate flags rather than an enum.
#[allow(clippy::struct_excessive_bools)]
#[derive(Default)]
pub(crate) struct SedScan {
    pub exec: bool,
    pub unknown: bool,
    /// A `-f`/`--file` script came from a file we can't read — its `e`/`w`/`r` commands are invisible,
    /// so the whole invocation is not auto-approved (like `awk -f`, `bash script.sh`, mlr `--load`).
    pub script_file: bool,
    /// A script word whose text is only known when the line runs.
    pub opaque: bool,
    /// BSD's reading took a word holding `/` for the backup suffix, which is GNU's script as a
    /// person writes one.
    pub slashed_suffix: bool,
    pub writes: Vec<String>,
    pub reads: Vec<String>,
}

/// Scan every inline script of a `sed` invocation: each `-e`/`--expression` value (in ALL forms —
/// separate `-e S`, glued `-eS`, cluster `-neS`, and `--expression=S`), plus the first positional
/// when neither `-e` nor `-f` supplied the script. It must recognise every script-supplying form the
/// engine's flag parser does, so it neither misses a script nor mistakes an input FILE for one (a
/// file scanned as a script trips the unknown-command deny — the `sed -eS file` regression this
/// replaced). `-f FILE` scripts live in a file we can't see; the caller reads it as an operand.
///
/// A word after a bare `-i` is read both ways: GNU sed takes it as the script (or a file), BSD sed
/// as the backup suffix, which makes a later word the script. What either reading would write or
/// read counts. GNU's reading alone can run a command, BSD sed having no `e`. A reading that does not
/// compile runs nothing, so the line is unmodeled only when neither reading compiles.
pub(crate) fn scan_sed(tokens: &[Token]) -> SedScan {
    let mut gnu = walk_scripts(tokens, false);
    let bsd = walk_scripts(tokens, true);
    // After `-i s/a/b/` the word BSD would run is the file a person means to edit, so its text
    // being decided later (`"$f"`) says nothing about the script.
    gnu.unknown = gnu.opaque || (bsd.opaque && !bsd.slashed_suffix) || (gnu.unknown && (bsd.unknown || bsd.exec));
    gnu.script_file |= bsd.script_file;
    for (found, more) in [(&mut gnu.writes, bsd.writes), (&mut gnu.reads, bsd.reads)] {
        let new: Vec<String> = more.into_iter().filter(|file| !found.contains(file)).collect();
        found.extend(new);
    }
    gnu
}

/// One reading of the command line. An empty word after a bare `-i` is BSD's "no backup" in both.
fn walk_scripts(tokens: &[Token], bsd: bool) -> SedScan {
    let mut scan = SedScan::default();
    let mut have_script = false; // a script came from -e/-f → positionals are input files
    let mut i = 1;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        if let Some(long) = t.strip_prefix("--") {
            let (name, glued) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (long, None),
            };
            match name {
                "expression" => {
                    have_script = true;
                    match glued {
                        Some(v) => {
                            scan_script(v.as_bytes(), &mut scan);
                            i += 1;
                        }
                        None => {
                            if let Some(v) = tokens.get(i + 1) {
                                scan_script(v.as_bytes(), &mut scan);
                            }
                            i += 2;
                        }
                    }
                }
                "file" => {
                    have_script = true;
                    scan.script_file = true;
                    i += if glued.is_some() { 1 } else { 2 };
                }
                "line-length" => i += if glued.is_some() { 1 } else { 2 },
                _ => i += 1, // other long flags are validated by the flag parser
            }
        } else if t.starts_with('-') && t != "-" {
            let bytes = t.as_bytes();
            let mut k = 1;
            let mut consumes_next = false;
            while k < bytes.len() {
                if !bytes[k].is_ascii() {
                    break; // a non-ASCII byte isn't a flag; the flag parser worst-cases it
                }
                match bytes[k] {
                    // -e/-f/-l take the rest of the cluster as the value, else the next token.
                    b'e' => {
                        have_script = true;
                        let glued = &t[k + 1..];
                        if glued.is_empty() {
                            if let Some(v) = tokens.get(i + 1) {
                                scan_script(v.as_bytes(), &mut scan);
                            }
                            consumes_next = true;
                        } else {
                            scan_script(glued.as_bytes(), &mut scan);
                        }
                        break;
                    }
                    b'f' => {
                        have_script = true;
                        scan.script_file = true;
                        consumes_next = t[k + 1..].is_empty();
                        break;
                    }
                    b'l' => {
                        // GNU's `-l N` takes a numeric line-wrap length; BSD's `-l` takes none
                        // (line-buffered output). A non-digit next word is never a valid N — it is
                        // sed's real script, not swallowed as this flag's value (the hole a bare
                        // `-l` before a script left open).
                        consumes_next = t[k + 1..].is_empty() && tokens.get(i + 1).is_some_and(|w| is_sed_length(w.as_str()));
                        break;
                    }
                    b'i' => {
                        consumes_next = k + 1 == bytes.len() && tokens.get(i + 1).is_some_and(|w| bsd || w.as_str().is_empty());
                        scan.slashed_suffix |= consumes_next && tokens[i + 1].as_str().contains('/');
                        break;
                    }
                    _ => k += 1, // a bool short flag (or one the flag parser will reject)
                }
            }
            i += 1 + usize::from(consumes_next);
        } else {
            if !have_script {
                scan_script(tokens[i].as_bytes(), &mut scan);
                have_script = true;
            }
            i += 1;
        }
    }
    scan
}

// A sed script is a sequence of `[addr[,addr]][!] command [args]`, separated by `;`/newline/blocks.
// We walk command by command, skipping addresses and the delimited bodies of `s///`/`y///` and
// `/regex/` addresses (so a `w`/`r`/`e` inside a regex or replacement is NOT mistaken for a command),
// and record the file/exec commands. Unknown command letters fail closed.
/// Whether `s` is a plausible GNU `-l` line-wrap length: digits only, and at least one.
pub(crate) fn is_sed_length(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn scan_script(b: &[u8], scan: &mut SedScan) {
    scan_reading(b, false, scan);
    if b.contains(&b'[') {
        scan_reading(b, true, scan);
    }
}

// GNU sed ends a regex at the first unescaped delimiter; BSD sed lets a bracket expression hold one.
// Both readings are scanned, and whatever either would run, write or read counts.
fn scan_reading(b: &[u8], brackets: bool, scan: &mut SedScan) {
    if b.windows(crate::parse::UNKNOWN_CONTENT.len())
        .any(|w| w == crate::parse::UNKNOWN_CONTENT.as_bytes())
    {
        scan.opaque = true;
        scan.unknown = true;
        return;
    }
    let n = b.len();
    let mut i = 0;
    while i < n {
        while i < n && matches!(b[i], b' ' | b'\t' | b'\n' | b';' | b'{' | b'}') {
            i += 1;
        }
        if i >= n {
            break;
        }
        if b[i] == b'#' {
            while i < n && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        i = skip_addresses(b, i, brackets);
        while i < n && matches!(b[i], b'!' | b' ' | b'\t') {
            i += 1;
        }
        if i >= n {
            break;
        }
        let cmd = b[i];
        i += 1;
        match cmd {
            b's' => i = scan_s_command(b, i, brackets, scan),
            b'y' => i = skip_two_delims(b, i),
            b'w' | b'W' => {
                let (f, ni) = read_filename(b, i);
                scan.writes.push(f);
                i = ni;
            }
            b'r' | b'R' => {
                let (f, ni) = read_filename(b, i);
                scan.reads.push(f);
                i = ni;
            }
            b'e' => {
                scan.exec = true;
                while i < n && b[i] != b'\n' {
                    i += 1;
                }
            }
            // a/i/c take text to end of line, continued onto the next line by a trailing `\` (the
            // classic `a\` form, and the one-line GNU form `a text\` alike) — so appended text that
            // happens to read like a command (an `s///`, a `w`) is never scanned as one. l/L/q/Q
            // take an optional number; v a version string. None can hide a file/exec command.
            b'a' | b'i' | b'c' => loop {
                while i < n && b[i] != b'\n' {
                    i += 1;
                }
                let continues = i > 0 && b[i - 1] == b'\\';
                if i < n {
                    i += 1;
                }
                if !continues || i >= n {
                    break;
                }
            },
            // GNU sed ends a branch target or label at the first BLANK, not just `;`/newline: a
            // word after one is the next command, not part of the name (`bx w FILE` branches to
            // `x`, then runs `w FILE`). `v`'s version argument has no such rule and keeps reading
            // to `;`/newline.
            b'b' | b't' | b'T' | b':' => {
                while i < n && !matches!(b[i], b';' | b'\n' | b' ' | b'\t') {
                    i += 1;
                }
            }
            b'v' => {
                while i < n && !matches!(b[i], b';' | b'\n') {
                    i += 1;
                }
            }
            b'l' | b'L' | b'q' | b'Q' => {
                while i < n && b[i].is_ascii_digit() {
                    i += 1;
                }
            }
            b'p' | b'P' | b'd' | b'D' | b'n' | b'N' | b'g' | b'G' | b'h' | b'H' | b'x' | b'=' | b'z' | b'F' | b'{' | b'}' => {}
            _ => {
                scan.unknown = true;
                return;
            }
        }
    }
}

fn skip_addresses(b: &[u8], mut i: usize, brackets: bool) -> usize {
    i = skip_one_address(b, i, brackets);
    while i < b.len() && matches!(b[i], b' ' | b'\t') {
        i += 1;
    }
    if i < b.len() && b[i] == b',' {
        i += 1;
        while i < b.len() && matches!(b[i], b' ' | b'\t') {
            i += 1;
        }
        i = skip_one_address(b, i, brackets);
    }
    i
}

fn skip_one_address(b: &[u8], mut i: usize, brackets: bool) -> usize {
    let n = b.len();
    if i >= n {
        return i;
    }
    match b[i] {
        b'$' => i + 1,
        b'0'..=b'9' => {
            while i < n && (b[i].is_ascii_digit() || b[i] == b'~') {
                i += 1;
            }
            i
        }
        b'+' | b'~' => {
            i += 1;
            while i < n && b[i].is_ascii_digit() {
                i += 1;
            }
            i
        }
        b'/' => skip_regex(b, i + 1, b'/', brackets),
        b'\\' if i + 1 < n => skip_regex(b, i + 2, b[i + 1], brackets),
        _ => i,
    }
}

fn skip_regex(b: &[u8], i: usize, delim: u8, brackets: bool) -> usize {
    let mut i = body_end(b, i, delim, brackets);
    while i < b.len() && matches!(b[i], b'I' | b'M') {
        i += 1;
    }
    i
}

fn scan_s_command(b: &[u8], i: usize, brackets: bool, scan: &mut SedScan) -> usize {
    let n = b.len();
    if i >= n {
        return i;
    }
    let delim = b[i];
    let mut j = body_end(b, i + 1, delim, brackets); // past the regex's closing delim
    j = body_end(b, j, delim, false); // past the replacement's closing delim
    while j < n {
        match b[j] {
            b'e' => {
                scan.exec = true;
                j += 1;
            }
            b'w' => {
                // The `w filename` flag is greedy to end of line — it must be the last flag.
                let (f, nj) = read_filename(b, j + 1);
                scan.writes.push(f);
                return nj;
            }
            b'g' | b'p' | b'i' | b'I' | b'm' | b'M' | b'0'..=b'9' => j += 1,
            _ => break,
        }
    }
    j
}

/// Just past the delimiter closing a regex or replacement, or the end of the script. With
/// `brackets`, a delimiter inside a bracket expression does not close it.
fn body_end(b: &[u8], mut i: usize, delim: u8, brackets: bool) -> usize {
    let n = b.len();
    while i < n {
        match b[i] {
            b'\\' => i += 2,
            c if c == delim => return i + 1,
            b'[' if brackets => match bracket_close(b, i + 1) {
                Some(next) => i = next,
                None => return n,
            },
            _ => i += 1,
        }
    }
    n
}

/// Just past the `]` closing the bracket expression whose `[` precedes `i`. A `]` first (after an
/// optional `^`) is literal, a backslash is literal, and `[:class:]`, `[.x.]` and `[=x=]` nest.
fn bracket_close(b: &[u8], mut i: usize) -> Option<usize> {
    if b.get(i) == Some(&b'^') {
        i += 1;
    }
    if b.get(i) == Some(&b']') {
        i += 1;
    }
    while i < b.len() {
        match (b[i], b.get(i + 1)) {
            (b']', _) => return Some(i + 1),
            (b'[', Some(&kind @ (b':' | b'.' | b'='))) => {
                let close = b.get(i + 2..)?.windows(2).position(|w| w == [kind, b']'])?;
                i += close + 4;
            }
            _ => i += 1,
        }
    }
    None
}

fn skip_two_delims(b: &[u8], i: usize) -> usize {
    let n = b.len();
    if i >= n {
        return i;
    }
    let delim = b[i];
    let j = body_end(b, i + 1, delim, false);
    body_end(b, j, delim, false)
}

fn read_filename(b: &[u8], mut i: usize) -> (String, usize) {
    let n = b.len();
    while i < n && matches!(b[i], b' ' | b'\t') {
        i += 1;
    }
    let start = i;
    while i < n && b[i] != b'\n' {
        i += 1;
    }
    (String::from_utf8_lossy(&b[start..i]).into_owned(), i)
}

#[cfg(test)]
mod tests {
    use crate::is_safe_command;
    fn check(cmd: &str) -> bool {
        is_safe_command(cmd)
    }

    #[test]
    fn a_bracket_expression_ends_at_its_own_closing_bracket() {
        for (rest, end) in [
            ("a]x", Some(2)),
            ("]a]x", Some(3)),
            ("^]a]x", Some(4)),
            ("^a]x", Some(3)),
            ("\\]x", Some(2)),
            ("[a]x", Some(3)),
            ("[:alpha:]/]x", Some(11)),
            ("[.].]/]x", Some(7)),
            ("[=]=]/]x", Some(7)),
            ("abc[:alpha:]]x", Some(13)),
            ("", None),
            ("]", None),
            ("abc", None),
            ("a[", None),
            ("[:", None),
            ("[:alpha]", None),
            ("[:alpha:]", None),
        ] {
            assert_eq!(super::bracket_close(rest.as_bytes(), 0), end, "[{rest}");
        }
        assert_eq!(super::bracket_close(b"x[ab]y", 2), Some(5));
    }

    #[test]
    fn a_body_ends_just_past_its_delimiter() {
        for (script, brackets, end) in [
            ("a/b", false, 2),
            ("abc", false, 3),
            ("\\/a/b", false, 4),
            ("[/]/x", false, 2),
            ("[/]/x", true, 4),
            ("[]/]/x", true, 5),
            ("[/", true, 2),
            ("a\\", false, 2),
        ] {
            assert_eq!(super::body_end(script.as_bytes(), 0, b'/', brackets), end, "{script}");
        }
    }

    safe! {
        sed_substitute: "sed 's/foo/bar/'",
        sed_n_flag: "sed -n 's/foo/bar/p'",
        sed_e_flag: "sed -e 's/foo/bar/' -e 's/baz/qux/'",
        sed_extended: "sed -E 's/[0-9]+/NUM/g'",
        sed_filename_starting_with_e_allowed: "sed 's/foo/bar/' error.log",
        sed_filename_ending_with_e_allowed: "sed 's/foo/bar/' Makefile",
        sed_no_exec_allowed: "sed 's/foo/bar/g'",
        sed_no_exec_print_allowed: "sed 's/foo/bar/gp'",
        sed_filename_1e_after_script: "sed 's/foo/bar/' 1e",
        sed_expression_flag_with_filename: "sed -e 's/foo/bar/' filename",
        sed_expression_flag_then_safe_filename: "sed -e 's/foo/bar/' 1e 2e",
        // engine-authoritative: sed -i editing a WORKTREE file in place is admitted at
        // write-local (a recoverable, bounded mutation). Editing a system/home file still
        // denies by locus; the exec-modifier RCE vector below still denies.
        sed_inplace: "sed -i 's/foo/bar/' file.txt",
        sed_in_place_long: "sed --in-place 's/foo/bar/' file.txt",
        sed_inplace_backup: "sed -i.bak 's/foo/bar/' file.txt",
        sed_ni_combined: "sed -ni 's/foo/bar/p' file.txt",
        sed_in_combined: "sed -in 's/foo/bar/' file.txt",
        sed_in_place_eq: "sed --in-place=.bak 's/foo/bar/' file.txt",
        sed_inplace_trailing_help: "sed -i 's/foo/bar/' file --help",
        sed_inplace_trailing_version: "sed -i 's/foo/bar/' file --version",
        // A `w`/`r` command targeting a LOCAL (worktree) file is a bounded write/read.
        sed_w_local_file_allowed: "sed 'w out.txt' input.txt",
        sed_r_local_file_allowed: "sed 'r data.txt' input.txt",
        sed_s_w_local_file_allowed: "sed 's/a/b/w out.txt' input.txt",
        // False-positive guards: `w`/`r`/`e` inside a regex/replacement are NOT commands.
        sed_w_inside_address_regex_allowed: "sed '/w /d' input.txt",
        sed_r_inside_replacement_allowed: "sed 's/x/r /' input.txt",
        sed_transliterate_allowed: "sed 'y/abcde/wxyzr/' input.txt",
        // GNU's `I` and `M` after an address regex modify the regex; neither is a command.
        sed_address_ignore_case_flag_allowed: "sed -n '/foo/Ip' input.txt",
        sed_address_multiline_flag_allowed: "sed '/foo/Md' input.txt",
        // Every -e form must recognize the SCRIPT (and not scan the input file as one).
        sed_glued_e_allowed: "sed -es/a/b/ input.txt",
        sed_glued_e_quoted_allowed: "sed -e's/a/b/' input.txt",
        sed_cluster_ne_allowed: "sed -nes/a/b/p input.txt",
        sed_expression_equals_allowed: "sed --expression=s/a/b/ input.txt",
        sed_label_loop_allowed: "sed ':a;N;$!ba;s/x/ /g' input.txt",
        // The suffix reading BSD gives `-i` must not turn an ordinary file name into a command.
        sed_inplace_file_named_like_a_command: "sed -i 's/a/b/' example.txt",
        sed_inplace_file_named_like_a_write: "sed -i 's/a/b/' web.txt",
        // One sed edits the file and the other fails to compile `src/a.txt`, writing nothing.
        sed_inplace_script_without_a_slash: "sed -i s#a#b# src/a.txt",
        sed_inplace_bsd_suffix: "sed -i .bak 's/a/b/' file.txt",
        sed_inplace_bsd_suffix_comment_script: "sed -i .bak 's|x|// gone|' file.txt",
        sed_inplace_bsd_no_backup_comment_script: "sed -i '' 's|x|// gone|' file.txt",
    }

    denied! {
        sed_exec_modifier_denied: "sed 's/test/touch \\/tmp\\/pwned/e'",
        sed_exec_with_global_denied: "sed 's/foo/bar/ge'",
        sed_exec_alternate_delim_denied: "sed 's|test|touch /tmp/pwned|e'",
        sed_exec_via_e_flag_denied: "sed -e 's/test/touch tmp/e'",
        sed_standalone_e_command_denied: "sed e",
        sed_address_e_command_denied: "sed 1e",
        sed_regex_address_e_denied: "sed '/pattern/e'",
        sed_range_address_e_denied: "sed '1,5e'",
        sed_dollar_address_e_denied: "sed '$e'",
        sed_e_command_with_argument_denied: "sed '1e id'",
        sed_e_after_separator_denied: "sed 'p;e cat /etc/passwd'",
        sed_e_via_flag_denied: "sed -e e",
        sed_expression_flag_exec_denied: "sed -e 's/foo/bar/e'",
        sed_multiple_expressions_exec_denied: "sed -e 's/foo/bar/' -e 's/x/y/e'",
        // Script file commands writing/reading OUTSIDE the workspace.
        sed_w_system_file_denied: "sed 'w /etc/passwd' input.txt",
        sed_w_cron_file_denied: "sed '1w /etc/cron.d/x' input.txt",
        sed_r_secret_denied: "sed 'r /etc/shadow' input.txt",
        sed_s_w_system_file_denied: "sed 's/a/b/w /etc/passwd' input.txt",
        sed_w_home_file_denied: "sed 'w ~/.bashrc' input.txt",
        // The exec/file vectors must be caught in the glued and equals -e forms too.
        sed_glued_e_write_denied: "sed -e'w /etc/passwd' input.txt",
        sed_equals_expression_exec_denied: "sed --expression=e input.txt",
        sed_cluster_e_write_denied: "sed -ne'w /etc/passwd' input.txt",
        // -f runs a script file we can't inspect (its e/w/r commands are invisible) → denied,
        // in every form, like awk -f / bash script.sh / mlr --load.
        sed_f_script_file_denied: "sed -f script.sed input.txt",
        sed_file_long_denied: "sed --file script.sed input.txt",
        sed_f_glued_denied: "sed -fscript.sed input.txt",
        sed_file_equals_denied: "sed --file=script.sed input.txt",
        // GNU sed ends a label at a blank, so what follows it is the next command.
        sed_write_after_a_branch_label_denied: "sed 'bx w /etc/passwd\n:x' input.txt",
        sed_write_after_a_test_label_denied: "sed 't w /etc/passwd' input.txt",
        // Text appended by `a\` is text, however much it looks like the start of an `s` command.
        sed_write_behind_appended_text_denied: "sed 'a\\\ns/\nw /etc/passwd' input.txt",
        sed_write_behind_inserted_text_denied: "sed 'i\\\ny/\nw /etc/passwd' input.txt",
        // BSD sed gives `-l` no value and takes the word after a bare `-i` as the suffix.
        sed_bsd_line_buffered_write_denied: "sed -l 's/a/b/w /etc/passwd' p",
        sed_bsd_suffix_write_denied: "sed -i bak 'w /etc/passwd' input.txt",
        sed_bsd_capital_suffix_write_denied: "sed -I bak 's/a/b/w /etc/passwd' input.txt",
        // GNU sed reads the word after a bare `-i` as the script, whatever BSD makes of it.
        sed_gnu_script_after_bare_i_exec_denied: "sed -i 's#a#id#e' src/a.txt x.txt",
        sed_gnu_script_after_bare_i_cluster_exec_denied: "sed -ni 's#a#id#e' src/a.txt x.txt",
        sed_gnu_file_after_bare_i_script_denied: "sed -i s#a#b# /etc/passwd x.txt",
        sed_gnu_script_after_bare_i_write_denied: "sed -i 's#a#b#w /etc/passwd' src/a.txt x.txt",
        sed_bsd_write_after_a_suffix_with_a_slash_denied: "sed -i s/a 'w/etc/passwd' input.txt",
    }
}
