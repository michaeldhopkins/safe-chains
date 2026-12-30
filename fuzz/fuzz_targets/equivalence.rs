#![no_main]

//! METAMORPHIC target: a semantics-preserving respelling must not change the verdict, and a word
//! the classifier cannot read must not be approved where a flag it could be is refused.
//!
//! The `parse` target discards the verdict, so it can only find availability bugs. This one asserts
//! a property OF the verdict, which is what makes it able to find a FAIL-OPEN. It needs no oracle:
//! the two sides of each pair are the same command written two ways, so any disagreement is a bug
//! in us regardless of which side is right.
//!
//! Every gap found in the 2026-07-29 review was exactly this shape — one spelling gated and another
//! not. `borg --rsh /tmp/evil` denied while `BORG_RSH=/tmp/evil borg` was approved; a flag gated in
//! the space form had to be checked separately in the `=` form. Those were all found by hand.
//!
//! The fuzzer mutates the VALUE, which is where the classification actually happens — paths,
//! traversals, `~` forms, encodings, unicode. The templates are fixed and hand-verified equivalent,
//! so the transform is sound by construction rather than by rewriting arbitrary text (a textual
//! rewrite would break inside quotes or a heredoc body and report false crashes, which is worse
//! than no target at all: a nightly that cries wolf gets ignored).

use libfuzzer_sys::fuzz_target;

/// Pairs that denote the SAME operation. Both sides must always agree.
const EQUIVALENT: &[(&str, &str)] = &[
    // Long vs short vs `=`: the same flag, three spellings.
    ("rsync -e {v} ./src/ ./dst/", "rsync --rsh {v} ./src/ ./dst/"),
    ("rsync --rsh {v} ./src/ ./dst/", "rsync --rsh={v} ./src/ ./dst/"),
    ("webpack -c {v}", "webpack --config {v}"),
    ("webpack --config {v}", "webpack --config={v}"),
    ("eslint -c {v} ./src", "eslint --config {v} ./src"),
    ("eslint --config {v} ./src", "eslint --config={v} ./src"),
    ("nox -f {v}", "nox --noxfile {v}"),
    ("nox --noxfile {v}", "nox --noxfile={v}"),
    ("mkdocs build -f {v}", "mkdocs build --config-file {v}"),
    ("marp -c {v} ./s.md", "marp --config-file {v} ./s.md"),
    ("sphinx-build -c {v} ./d ./o", "sphinx-build --conf-dir {v} ./d ./o"),
    ("mypy --python-executable {v} ./src", "mypy --python-executable={v} ./src"),
    // Environment twin vs flag: the same thing said two ways, and the pairing the
    // `twin_flag`/`twin_base` tag exists to hold.
    ("borg --rsh {v} check repo", "BORG_RSH={v} borg check repo"),
    ("borg --remote-path {v} list repo", "BORG_REMOTE_PATH={v} borg list repo"),
    ("restic --password-command {v} snapshots", "RESTIC_PASSWORD_COMMAND={v} restic snapshots"),
    ("rsync --rsh {v} ./src/ ./dst/", "RSYNC_RSH={v} rsync ./src/ ./dst/"),
    // Quoting that changes nothing: a value with no metacharacters means the same bare, single- or
    // double-quoted. This is where a classifier that inspects the raw token rather than the parsed
    // word gets caught.
    ("cat {v}", "cat '{v}'"),
    ("cat {v}", "cat \"{v}\""),
    ("cp {v} ./dst", "cp '{v}' ./dst"),
    ("echo hi > {v}", "echo hi > '{v}'"),
];

/// A value safe to splice into every template above without changing what the shell does.
///
/// Anything the shell would treat as structure — whitespace, quotes, redirects, expansion — is
/// rejected, because with it the two sides stop denoting the same command and a mismatch would say
/// nothing. Keeping the filter strict is what keeps a failure meaningful.
/// INTERIOR WHITESPACE IS ALLOWED, and that is the point of this filter's most recent widening. A
/// value with a space is a command LINE, and the executor-slot gates read one as a path — which is
/// how `borg --rsh 'sh -c evil'` and `restic --password-command 'sh -c evil'` were auto-approved on
/// BOTH spellings. Excluding whitespace made that entire class unreachable: the run that caught the
/// pair could only report a single-token lookalike (`fiLe:~`), and the real defect was found by hand
/// afterwards. Multi-word values are spliced QUOTED so both sides still denote one value.
///
/// Leading/trailing whitespace is still rejected (`v.trim() == v`): it would be swallowed by the
/// shell on one side and preserved inside quotes on the other, so the two forms would stop denoting
/// the same operation and every run would report a mismatch that means nothing.
///
/// A leading `-` is excluded deliberately. Whether `--rsh -x` passes `-x` as the VALUE or starts a
/// new flag is a getopt convention, not a shell one, and tools differ — real rsync takes it as the
/// value while we read it as an unknown flag and refuse. That divergence is fail-CLOSED and worth
/// its own look, but inside this target it would report a modelling nuance as a fail-open on every
/// run and drown the signal the target exists for.
fn is_transparent(v: &str) -> bool {
    !v.is_empty()
        && !v.starts_with('-')
        && v.len() <= 200
        && v.trim() == v
        && !v.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    '\'' | '"'
                        | '`'
                        | '\\'
                        | '$'
                        | '('
                        | ')'
                        | ';'
                        | '&'
                        | '|'
                        | '<'
                        | '>'
                        | '*'
                        | '?'
                        | '['
                        | ']'
                        | '{'
                        | '}'
                        | '!'
                        | '#'
                        | '='
                )
        })
}

/// Bash decodes `$'…'` byte for byte, so a value with every byte spelled `\xHH` is the same word
/// as the value single-quoted. Any value at all, which is what makes this a test of the decoder:
/// the two spellings share no character.
const ANSI_C: &[&str] = &["cat {v}", "find / {v}", "git {v} log", "rm ./a {v}"];

fn ansi_c_spellings_agree(value: &str) {
    if value.contains(['\'', '\0']) || value.len() > 200 {
        return;
    }
    let hex: String = value.bytes().map(|b| format!("\\x{b:02x}")).collect();
    for template in ANSI_C {
        let quoted = template.replace("{v}", &format!("'{value}'"));
        let ansi = template.replace("{v}", &format!("$'{hex}'"));
        let (vq, va) = (safe_chains::is_safe_command(&quoted), safe_chains::is_safe_command(&ansi));
        assert_eq!(vq, va, "one word, two verdicts:\n  `{quoted}` -> {vq}\n  `{ansi}` -> {va}");
    }
}

/// Positions where a word is read as a flag or an operand, never as the value of a flag.
const FLAG_SLOTS: &[&str] = &["find / {v}", "rm ./a {v}", "sort {v} ./f", "git log {v}", "cat {v}", "grep foo {v}", "sed s/a/b/ {v}"];

/// Words whose value the classifier cannot read. Each could be the flag, so none may be approved
/// where the flag is refused. Globs only match names, which hold no `/`.
const UNKNOWN: &[&str] = &["$X", "\"$X\"", "${X}", "$(cat ./x)", "\"$(cat ./x)\"", "`cat ./x`", "$X-x", "\"$@\""];
const GLOBS: &[&str] = &["*", "?", "[ab]"];

/// MONOTONIC, not an equivalence: an unknown word is never more permissive than a flag it could
/// be. The fuzzer mutates the flag.
fn unknown_words_are_no_looser_than_a_flag(value: &str) {
    let shell_special = |c: char| c.is_control() || c.is_whitespace() || "'\"`\\$();&|<>*?[]{}!#~".contains(c);
    if !value.starts_with('-') || value.len() > 64 || value.chars().any(shell_special) {
        return;
    }
    let number = value.len() > 1 && value[1..].bytes().all(|b| b.is_ascii_digit());
    let globs = GLOBS.iter().filter(|_| !value.contains('/'));
    for slot in FLAG_SLOTS {
        if safe_chains::is_safe_command(&slot.replace("{v}", value)) {
            continue;
        }
        for unknown in UNKNOWN.iter().chain(globs.clone()).chain(number.then_some(&"$(($N))")) {
            let cmd = slot.replace("{v}", unknown);
            assert!(!safe_chains::is_safe_command(&cmd), "`{cmd}` approved where `{}` is refused", slot.replace("{v}", value));
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let Ok(value) = std::str::from_utf8(data) else {
        return;
    };
    ansi_c_spellings_agree(value);
    unknown_words_are_no_looser_than_a_flag(value);
    if !is_transparent(value) {
        return;
    }
    let multiword = value.chars().any(char::is_whitespace);
    let zsh_extended_glob = value.char_indices().any(|(i, c)| c == '^' || (c == '~' && i > 0 && i + c.len_utf8() < value.len()));
    for (left, right) in EQUIVALENT {
        // The pairs that differ only by SHELL QUOTING (`cat {v}` vs `cat '{v}'`) are about quoting
        // itself: a space splits an unquoted value into two words, and under zsh `EXTENDED_GLOB` an
        // unquoted `^` (negation) or interior `~` (exclusion) expands as a glob whereas quoting
        // makes it literal. Skipping only those quoting pairs keeps flag and env-twin comparisons
        // running on `^` and `~` without reporting a real shell difference as a mismatch.
        if (multiword || zsh_extended_glob) && [left, right].iter().any(|t| t.contains('\'') || t.contains('"')) {
            continue;
        }
        let spliced = if multiword { format!("'{value}'") } else { value.to_string() };
        let a = left.replace("{v}", &spliced);
        let b = right.replace("{v}", &spliced);
        let va = safe_chains::is_safe_command(&a);
        let vb = safe_chains::is_safe_command(&b);
        assert_eq!(va, vb, "same operation, different verdict:\n  `{a}` -> {va}\n  `{b}` -> {vb}");
    }
});
