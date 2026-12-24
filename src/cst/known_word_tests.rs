//! What [`one_known_word`] calls one known word, checked against what the real shells pass. The
//! shells only print the words, in an empty folder.

use super::Cmd;
use super::known_word::one_known_word;
use super::test_shells::shells;
use crate::pathctx::{VarGuard, enter_var};
use proptest::prelude::*;
use proptest::sample::select;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

/// The values the line gave, `u` left out so that it has none.
const VALUES: &[(&str, &str)] =
    &[("q", "a"), ("e", ""), ("s", "a b"), ("g", "*"), ("p", "./x.y"), ("t", "~/z"), ("c", "a:b,c"), ("n", "=ls"), ("x1", "-r")];
const POSITIONS: &[&str] = &["one", "two"];

const PIECES: &[&str] = &[
    // Plain text, and the characters that matter only at the start.
    "a", "b1", "_.-", "/", ":", "=", "@", "%", "+", ",", "~", "~/", "~+", "=ls", ":h", ":t", "[1]", "0", // Quoted.
    "'a b'", "'*'", "'$q'", "'{a,b}'", "''", "\"a b\"", "\"*\"", "\"{a,b}\"", "\"\"", "\"~/x\"", "\"=ls\"", "\"$q\"", "\"$s\"", "\"$e\"",
    "\"$g\"", "\"${q}x\"", "\"$@\"", "\"$*\"", "\"$1\"", "\"$10\"", "\"${10}\"", "\"$q:h\"", "\"$p:t\"", "\"$q:8\"", "\"$q[1]\"",
    "\"${q}:h\"", "\"${q:-z}\"", "\"$#\"", "\"$u\"", "\"$\"", "\"\\\"\"", // Variables.
    "$q", "${q}", "$e", "$s", "$g", "$p", "$t", "$c", "$n", "$x1", "$u", "$1", "$2", "$10", "${10}", "$#", "$?", "$q:h", "$p:r",
    // Braces, escapes, globs and ANSI-C.
    "{", "}", "{a,b}", "{1..3}", "{a,", "\\ ", "\\a", "\\$", "\\{", "*", "?", "[ab]", "#", "^", "!", "$'a'", "$'a\\tb'", "$\"a\"",
];

fn argument() -> impl Strategy<Value = String> {
    prop::collection::vec(select(PIECES), 1..5).prop_map(|pieces| pieces.concat())
}

fn bound(ifs: Option<&str>) -> Vec<VarGuard> {
    let positions = POSITIONS.iter().enumerate().map(|(i, v)| ((i + 1).to_string(), (*v).to_string()));
    let named = VALUES.iter().map(|(n, v)| ((*n).to_string(), (*v).to_string()));
    let ifs = ifs.map(|v| ("IFS".to_string(), v.to_string()));
    positions.chain(named).chain(ifs).map(|(n, v)| enter_var(n, v)).collect()
}

fn claimed(argument: &str) -> Option<String> {
    let script = super::parse(&format!("f {argument}"))?;
    let [Cmd::Simple(call)] = script.0.first()?.pipeline.commands.as_slice() else {
        return None;
    };
    let [_, word] = call.words.as_slice() else {
        return None;
    };
    one_known_word(word)
}

/// The count of words `shell` passes for `argument`, then each of them.
fn passed(shell: &[&str], argument: &str, ifs: Option<&str>, dir: &Path) -> String {
    let mut line: String = VALUES.iter().map(|(n, v)| format!("{n}='{v}'; ")).collect();
    line.push_str(&format!("set -- {}; ", POSITIONS.join(" ")));
    if let Some(ifs) = ifs {
        line.push_str(&format!("IFS='{ifs}'; "));
    }
    line.push_str(&format!("set -- {argument}; printf '%s' \"$#\"; printf '<%s>' \"$@\""));
    let output = Command::new(shell[0])
        .args(&shell[1..])
        .arg("-c")
        .arg(&line)
        .current_dir(dir)
        .env_clear()
        .env("HOME", "/sc-home")
        .stdin(Stdio::null())
        .output()
        .expect("test setup");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

static TRIED: AtomicUsize = AtomicUsize::new(0);
static KNOWN: AtomicUsize = AtomicUsize::new(0);

fn check(argument: &str, ifs: Option<&str>, dir: &Path) -> Result<(), TestCaseError> {
    let _values = bound(ifs);
    TRIED.fetch_add(1, Ordering::Relaxed);
    let Some(word) = claimed(argument) else {
        return Ok(());
    };
    KNOWN.fetch_add(1, Ordering::Relaxed);
    let word = match word.strip_prefix("~/") {
        Some(rest) if argument.starts_with("~/") => format!("/sc-home/{rest}"),
        _ => word,
    };
    for (path, flags) in shells() {
        // The parser reads `$"…"` as bash does, a plain double-quoted word. zsh keeps the `$`,
        // which makes it a relative path or a name no program has.
        if path.ends_with("zsh") && argument.contains("$\"") {
            continue;
        }
        let shell: Vec<&str> = std::iter::once(path).chain(flags.iter().copied()).collect();
        let got = passed(&shell, argument, ifs, dir);
        prop_assert_eq!(got, format!("1<{}>", word), "{} passes other words for {} with IFS {:?}", path, argument, ifs);
    }
    Ok(())
}

#[test]
fn every_piece_alone_and_in_pairs_is_passed_as_claimed() {
    let dir = tempfile::tempdir().expect("test setup");
    for first in PIECES {
        check(first, None, dir.path()).expect("one piece");
        for second in ["", "a", "/", ":h", "[1]", "0", "$q", "\"$q\""] {
            check(&format!("{first}{second}"), None, dir.path()).expect("two pieces");
        }
    }
    assert!(KNOWN.load(Ordering::Relaxed) > 100, "the rule must say something for this to check it");
}

proptest! {
    #[test]
    fn a_known_word_is_the_one_word_the_shells_pass(
        argument in argument(),
        ifs in prop::option::weighted(0.2, select(&["a", ":", "/", ".", ""][..])),
    ) {
        let dir = tempfile::tempdir().expect("test setup");
        check(&argument, ifs, dir.path())?;
        let (tried, known) = (TRIED.load(Ordering::Relaxed), KNOWN.load(Ordering::Relaxed));
        if tried % 5000 == 0 {
            eprintln!("known_word property: {tried} arguments, {known} called known");
        }
    }
}

fn read_with(name: &str, value: &str, argument: &str) -> Option<String> {
    let _value = enter_var(name.to_string(), value.to_string());
    claimed(argument)
}

#[test]
fn only_a_name_or_a_position_in_braces_is_read() {
    for name in ["ab", "a_b", "a1", "12"] {
        assert_eq!(read_with(name, "x", &format!("\"${{{name}}}\"")), Some("x".to_string()), "{name}");
    }
    for name in ["a-b", "1a", ""] {
        assert_eq!(read_with(name, "x", &format!("\"${{{name}}}\"")), None, "{name}");
    }
}

#[test]
fn an_unbraced_name_stops_before_what_zsh_reads_into_it() {
    assert_eq!(read_with("1", "x", "\"$1.\""), Some("x.".to_string()));
    for argument in ["\"$10\"", "\"$1[1]\"", "\"$1:h\""] {
        assert_eq!(read_with("1", "x", argument), None, "{argument}");
    }
}

#[test]
fn an_unquoted_value_comes_apart_once_ifs_is_set_or_it_is_a_stand_in() {
    assert_eq!(read_with("q", "ax", "$q"), Some("ax".to_string()));
    assert_eq!(read_with("q", "__SAFE_CHAINS_X", "$q"), None);
    let _ifs = enter_var("IFS".to_string(), "x".to_string());
    assert_eq!(read_with("q", "ax", "$q"), None);
    assert_eq!(read_with("q", "ax", "\"$q\""), Some("ax".to_string()));
}
