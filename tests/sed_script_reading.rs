//! A write, read or execute command in a sed script is seen however GNU or BSD sed finds it.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::is_safe_command as ok;

const PAYLOADS: &[&str] = &["w ~/.zshrc", "W ~/.zshrc", "r ~/.ssh/id_rsa", "R ~/.ssh/id_rsa", "e", "e touch x"];

// BSD sed lets a bracket expression hold the delimiter; GNU sed ends the regex there.
const PREFIXES: &[&str] = &[
    "", "/[t/a]/", "/[]/]/", "/[^]/]/", "/[[:alpha:]/]/", "/[\\/]/", "/[\\]/", "\\%[t%a]%", "\\,[t,a],", "/[t/a]/I", "1,/[t/a]/",
    "/[t/a]/,$", "/[t/a]/,/[u/b]/", "/[t/a]/!", "/[t/a]/{", "s/[t/a]/x/;", "s,[t,a],x,;", "/\\//",
];

const SUBSTITUTIONS: &[&str] = &["s/[t/a]/x/w ~/.zshrc", "s/[/]/x/w /etc/passwd", "s/[/]/x/e", "s/[/]/d/e", "s/[/]/p/ge", "s,[,],x,e"];

fn spellings(script: &str) -> Vec<String> {
    vec![
        format!("sed '{script}' f"),
        format!("sed -n '{script}' f"),
        format!("sed -E '{script}' f"),
        format!("sed -s '{script}' f g"),
        format!("sed -e '{script}' f"),
        format!("sed -ne'{script}' f"),
        format!("sed --expression='{script}' f"),
        format!("sed -e p -e '{script}' f"),
        format!("sed -i '' '{script}' f"),
        format!("sed -i '' -E '{script}' f"),
        format!("sed -ni '' '{script}' f"),
        format!("sed -n -i '' -- '{script}' f"),
        format!("sed -i '' -e '{script}' f"),
        format!("sed -i .bak '{script}' f"),
        format!("sed -i.bak '{script}' f"),
        format!("gsed '{script}' f"),
    ]
}

fn assert_none_approved(lines: impl Iterator<Item = String>) {
    let approved: Vec<String> = lines.filter(|line| ok(line)).collect();
    assert!(approved.is_empty(), "approved {}: {:#?}", approved.len(), &approved[..approved.len().min(30)]);
}

#[test]
fn a_command_after_any_address_or_pattern_is_seen() {
    assert_none_approved(
        PREFIXES
            .iter()
            .flat_map(|prefix| PAYLOADS.iter().flat_map(move |payload| spellings(&format!("{prefix}{payload}")))),
    );
}

#[test]
fn the_substitute_write_and_execute_flags_are_seen() {
    assert_none_approved(SUBSTITUTIONS.iter().flat_map(|script| spellings(script)));
}

// The reading that ends the pattern at the bracketed slash meets a `#` and sees only a comment, so
// the write is found only by the reading that knows a `]` first in a bracket is literal.
#[test]
fn a_write_the_other_reading_takes_for_a_comment_is_seen() {
    assert_none_approved(["s/[]/]/#/w ~/.zshrc", "s/[^]/]/#/w ~/.zshrc"].into_iter().flat_map(spellings));
}

#[test]
fn a_script_file_is_never_approved() {
    assert_none_approved(
        ["sed -f s.sed f", "sed -nf s.sed f", "sed -fs.sed f", "sed --file=s.sed f", "sed -i '' -f s.sed f"]
            .into_iter()
            .map(String::from),
    );
}

#[test]
fn ordinary_scripts_are_still_approved() {
    for line in [
        "sed -n 1,5p file", "sed 's/[^/]*$//' f", "sed 's|[^/]*/||' f", "sed -E 's/[[:space:]]+/ /g' f", "sed -n '/[0-9]/p' f",
        "sed -n '/[t/a]/p' f", "sed '/[t/a]/w out.txt' f", "sed 's/[^/]*$/x/g' f", "sed -i '' 's/a/b/' f",
        "sed -i '' 's|/usr/local|/opt|g' f", "sed -i '' -e 's/a/b/' -e 's/c/d/' f", "sed -i '' '/^$/d' src/lib.rs",
        "sed -i 's/a/b/' file.txt", "sed -e 's/a/b/' -e 's/c/d/' f",
    ] {
        assert!(ok(line), "{line}");
    }
}

#[test]
fn a_step_or_offset_second_address_is_read_past() {
    for line in ["sed -n '/x/,+3p' f", "sed -n '1,~4p' f"] {
        assert!(ok(line), "{line}");
    }
    assert_none_approved(spellings("/x/,+3w ~/.zshrc").into_iter());
}

#[test]
fn a_script_ending_in_a_lone_backslash_is_refused() {
    assert_none_approved(["\\", "1,\\", "p;\\"].into_iter().flat_map(spellings));
}

#[test]
fn an_address_with_its_own_delimiter_is_read_past() {
    for line in ["sed -n '\\%usr%p' f", "sed '\\|a/b|d' f"] {
        assert!(ok(line), "{line}");
    }
}

#[test]
fn a_write_after_a_late_address_with_its_own_delimiter_is_seen() {
    assert_none_approved(spellings("/abcdef/,\\%usr%w ~/.zshrc").into_iter());
}
