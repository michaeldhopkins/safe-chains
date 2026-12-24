//! The shell and safe-chains must split a text into the same commands. The texts here are raw
//! tokens put together at random, not the shapes already known to go wrong: whenever a real shell
//! runs a program, that program must be a command in what was parsed, or the text refused.
//!
//! `SAFE_CHAINS_SPLIT_SEED` and `SAFE_CHAINS_SPLIT_CASES` run it longer or elsewhere.

use super::test_shells::shells;
use super::{Cmd, Redir, Script, SimpleCmd, Word, WordPart};
use std::path::Path;
use std::process::{Command, Stdio};

const CANARY: &str = "zz";

/// No `>` and no `/`: nothing built from these writes a file or names one outside the test folder.
const TOKENS: &[&str] = &[
    "$", "$", "$$", "$$", "$#", "(", ")", "[", "]", "{", "}", "'", "\"", "\\", "`", "<<", "<<x", "<<x", "<<-x", "<< x", "<<'x'", "<<<",
    "#", ";", "\n", "\n", " ", " ", " ", "a", "x", "1", "=", ":", "-", "?", "!", "|", "&", "echo ", "cat ", "case ", " in ", "esac",
];

/// The openers and closers that nest, so that a construct is often whole around random contents.
const PAIRS: &[(&str, &str)] = &[
    ("((", "))"),
    ("$((", "))"),
    ("(", ")"),
    ("$(", ")"),
    ("$$(", ")"),
    ("$[", "]"),
    ("[", "]"),
    ("a[", "]=1"),
    ("${a", "}"),
    ("${a[", "]}"),
    ("$${a:-", "}"),
    ("{ ", "; }"),
    ("'", "'"),
    ("$'", "'"),
    ("$$'", "'"),
    ("\"", "\""),
    ("`", "`"),
    ("<<x\n", "\nx\n"),
];

struct Draw(u64);

impl Draw {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }
}

fn run(draw: &mut Draw, depth: usize, canaries: &mut usize, out: &mut String) {
    for _ in 0..1 + draw.below(4) {
        match draw.below(10) {
            0..=2 if depth < 4 => {
                let (open, close) = PAIRS[draw.below(PAIRS.len())];
                out.push_str(open);
                run(draw, depth + 1, canaries, out);
                out.push_str(close);
            }
            3..=4 if *canaries < 8 => {
                *canaries += 1;
                out.push_str(&format!("{CANARY}{canaries}"));
            }
            _ => out.push_str(TOKENS[draw.below(TOKENS.len())]),
        }
    }
}

/// A random text whose canaries are numbered apart, and how many it holds.
fn text(draw: &mut Draw) -> (String, usize) {
    let mut out = String::from(["", "", "echo ", "echo \"", "cat <<x\n", "a="][draw.below(6)]);
    let mut canaries = 0;
    run(draw, 0, &mut canaries, &mut out);
    canaries += 1;
    out.push_str(&format!("\n{CANARY}0\nx\n"));
    (out, canaries)
}

fn spelled(word: &Word) -> String {
    word.0
        .iter()
        .map(|part| match part {
            WordPart::Lit(s) | WordPart::SQuote(s) => s.clone(),
            WordPart::Escape(c) => c.to_string(),
            WordPart::DQuote(inner) => spelled(inner),
            _ => "$".to_string(),
        })
        .collect()
}

/// The command names of everything parsed, or `None` when part of it would be refused.
struct Names(Vec<String>);

impl Names {
    fn script(&mut self, script: &Script) -> Option<()> {
        script.0.iter().flat_map(|stmt| &stmt.pipeline.commands).try_for_each(|cmd| self.cmd(cmd))
    }

    fn cmd(&mut self, cmd: &Cmd) -> Option<()> {
        match cmd {
            Cmd::Simple(SimpleCmd { env, words, redirs }) => {
                self.0.extend(words.first().map(spelled));
                env.iter().try_for_each(|(_, value)| self.word(value))?;
                self.words(words)?;
                self.redirs(redirs)
            }
            Cmd::Subshell { body, redirs } | Cmd::BraceGroup { body, redirs } => {
                self.script(body)?;
                self.redirs(redirs)
            }
            Cmd::For { items, body, redirs, .. } => {
                self.words(items)?;
                self.script(body)?;
                self.redirs(redirs)
            }
            Cmd::While { cond, body, redirs } | Cmd::Until { cond, body, redirs } => {
                self.script(cond)?;
                self.script(body)?;
                self.redirs(redirs)
            }
            Cmd::If { branches, else_body, redirs } => {
                for branch in branches {
                    self.script(&branch.cond)?;
                    self.script(&branch.body)?;
                }
                else_body.iter().try_for_each(|body| self.script(body))?;
                self.redirs(redirs)
            }
            Cmd::DoubleBracket { words, redirs } => {
                self.words(words)?;
                self.redirs(redirs)
            }
            Cmd::Case { subject, arms, redirs } => {
                self.word(subject)?;
                arms.iter().try_for_each(|arm| self.script(&arm.body))?;
                self.redirs(redirs)
            }
            Cmd::FunctionDef { body, .. } => self.script(body),
        }
    }

    fn words(&mut self, words: &[Word]) -> Option<()> {
        words.iter().try_for_each(|word| self.word(word))
    }

    fn redirs(&mut self, redirs: &[Redir]) -> Option<()> {
        redirs.iter().try_for_each(|redir| match redir {
            Redir::Write { target, .. } | Redir::Read { target, .. } | Redir::ReadWrite { target, .. } => self.word(target),
            Redir::HereStr(word) | Redir::HereDoc { body: word, .. } => self.word(word),
            Redir::DupFd { .. } => Some(()),
        })
    }

    fn word(&mut self, word: &Word) -> Option<()> {
        word.0.iter().try_for_each(|part| match part {
            WordPart::DQuote(inner) | WordPart::Arith(inner) => self.word(inner),
            WordPart::CmdSub(script) | WordPart::ProcSub(script) => self.script(script),
            WordPart::Backtick(raw) => super::escape::parse_backtick(raw).and_then(|script| self.script(&script)),
            WordPart::Lit(_) | WordPart::Escape(_) | WordPart::SQuote(_) | WordPart::AnsiC(_) => Some(()),
        })
    }
}

/// A name the shell builds or looks up when it runs, which safe-chains cannot know is safe.
fn is_no_fixed_program(name: &str) -> bool {
    name.starts_with(['=', '-', '{']) || name.contains(['$', '?', '['])
}

/// The programs each shell runs in `dir` that are no command of the parsed text.
fn unseen(dir: &Path, text: &str, canaries: usize) -> Vec<String> {
    let Some(script) = super::parse(text) else {
        return Vec::new();
    };
    let mut names = Names(Vec::new());
    if names.script(&script).is_none() || names.0.iter().any(|name| is_no_fixed_program(name)) {
        return Vec::new();
    }
    let missing: Vec<String> = (0..canaries).map(|n| format!("{CANARY}{n}")).filter(|c| !names.0.contains(c)).collect();
    if missing.is_empty() {
        return Vec::new();
    }
    let mut found = Vec::new();
    for (shell, flags) in shells() {
        for canary in &missing {
            let _ = std::fs::remove_file(dir.join(format!("ran.{canary}")));
        }
        Command::new(shell)
            .args(flags)
            .arg("-c")
            .arg(text)
            .current_dir(dir)
            .env_clear()
            .env("PATH", dir)
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            // Piped, so this waits for background jobs too: a late one would mark the next case.
            .output()
            .unwrap_or_else(|err| panic!("{shell}: {err}"));
        found.extend(
            missing
                .iter()
                .filter(|c| dir.join(format!("ran.{c}")).exists())
                .map(|c| format!("{shell} runs {c}")),
        );
    }
    found
}

fn folder() -> tempfile::TempDir {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().expect("temporary folder");
    for n in 0..10 {
        let canary = dir.path().join(format!("{CANARY}{n}"));
        std::fs::write(&canary, "#!/bin/sh\n: > \"ran.${0##*/}\"\n").expect("canary");
        std::fs::set_permissions(&canary, std::fs::Permissions::from_mode(0o755)).expect("canary mode");
    }
    std::os::unix::fs::symlink("/bin/cat", dir.path().join("cat")).expect("cat");
    dir
}

fn setting(name: &str, default: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

#[test]
fn random_tokens_never_hide_a_program_a_shell_runs() {
    let seed = setting("SAFE_CHAINS_SPLIT_SEED", 0x5afe_c4a1);
    let cases = setting("SAFE_CHAINS_SPLIT_CASES", 2_000);
    println!("seed {seed}, {cases} cases");
    let dir = folder();
    let mut draw = Draw(seed.max(1));
    let mut found = Vec::new();
    for _ in 0..cases {
        let (text, canaries) = text(&mut draw);
        let shells = unseen(dir.path(), &text, canaries);
        if !shells.is_empty() {
            let approved = if crate::is_safe_command(&text) { "APPROVED " } else { "" };
            found.push(format!("{approved}{text:?} {shells:?}"));
        }
    }
    found.sort_by_key(|f| (!f.starts_with("APPROVED"), f.len()));
    assert!(found.is_empty(), "seed {seed}: {} texts split differently, e.g.\n{}", found.len(), found[..found.len().min(40)].join("\n"));
}

#[test]
fn a_special_parameter_takes_the_character_after_its_dollar() {
    for text in [
        r#"echo "$$(echo '$(unknown-program-zz)')""#, r#"echo "$$(echo '`unknown-program-zz`')""#,
        "cat <<x\n$$(echo '$(unknown-program-zz)')\nx", "cat <<x\n$$(echo '`unknown-program-zz`')\nx",
        r"echo $$'a\' ; unknown-program-zz #'", "echo $${a:-'}'; unknown-program-zz #'}",
    ] {
        assert!(!crate::is_safe_command(text), "{text:?}");
        let quoted = format!("bash -c '{}'", text.replace('\'', r"'\''"));
        assert!(!crate::is_safe_command(&quoted), "{quoted:?}");
    }
}

#[test]
fn a_delimiter_is_the_whole_word_the_shell_reads() {
    for text in [
        "cat <<'x'y\nxy\nunknown-program-zz\nx",
        "a=<<'x'echo unknown-program-zz\nx",
        "cat <<x-y\nx-y\nunknown-program-zz\nx",
        "cat <<\"a\\\\b\"\na\\b\nunknown-program-zz\na\\\\b",
    ] {
        assert!(!crate::is_safe_command(text), "{text:?}");
    }
    for text in ["cat <<'x'y\nhi\nxy", "cat <<'END-OF'\nhi\nEND-OF", "cat <<E\"O\"F\nhi\nEOF", "cat <<''\n\n"] {
        assert!(crate::is_safe_command(text), "{text:?}");
    }
}

#[test]
fn arithmetic_that_a_shell_reads_otherwise_is_not_approved() {
    for text in [
        "echo $((unknown-program-zz ]))", "echo \"$((unknown-program-zz ']'))\"", "echo $((unknown-program-zz [))",
        "echo $((x=')' y='$(unknown-program-zz)'))", "((x='$(unknown-program-zz)'))", "((x=\")\" , y='$(unknown-program-zz)'))",
        "x='a[$(unknown-program-zz)]'; ((y=x))", "x='a[$(unknown-program-zz)]'; ((y=x+1))", "((y=$x))",
    ] {
        assert!(!crate::is_safe_command(text), "{text:?}");
    }
    for text in ["((x=1))", "((echo hello))", "((echo \"$HOME\") )", "((echo hi); echo bye)", "echo $((1 + 2))", "echo $(( (1) * 2 ))"] {
        assert!(crate::is_safe_command(text), "{text:?}");
    }
}

#[test]
fn an_expansion_the_grammar_would_cut_apart_is_not_approved() {
    for text in [
        "a=${x:- ls } unknown-program-zz", "a=${a[ ls ]} unknown-program-zz", "a=$[ ls + 0 ] unknown-program-zz",
        "echo ${x:- #}; unknown-program-zz", "echo ${x// #/}; unknown-program-zz", "echo ${a[ '$(unknown-program-zz)' ]}",
        "echo $[ '$(unknown-program-zz)' ]", "a=${x:-a b} ls", "a=${x:-a b}", "a=${x:- } ls", "a=x${x:-a\tb} ls", "a+=${x:-a b} ls",
        "ls && a=${x:-a b} ls", "cat <<< ${x:-a b}", "for i in 1; do ls; done <<< ${x:-a b}", "case ${x:-a b} in a) ls;; esac",
        "case x in ${x:-a b}) ls;; esac", "case x in a|${x:-a b}) ls;; esac",
    ] {
        assert!(!crate::is_safe_command(text), "{text:?}");
    }
    for text in ["echo ${x:-a b}", "echo ${PATH//:/ }", "echo ${x// /_}", "echo ${#x} ${x#*/}", "a=${x:-\"b c\"} ls", "a=${x:-b} ls"] {
        assert!(crate::is_safe_command(text), "{text:?}");
    }
}

#[test]
fn plain_special_parameters_stay_approved() {
    for text in [
        "echo $$", "echo \"pid $$\"", "ls /tmp/x.$$", "echo $$ $# $? $! $- $@ $* $0 $1 $9 $_", "echo \"$$: $?\"", "echo $#; echo $?",
        "echo \"'$$'\"", "echo \"$$(x)\"",
    ] {
        assert!(crate::is_safe_command(text), "{text:?}");
    }
}

proptest::proptest! {
    #[test]
    fn a_substitution_after_a_special_parameter_is_judged(special in "[$#?!@*0-9-]", before in "[a-z ]{0,6}") {
        let text = format!("echo \"{before}${special}$(unknown-program-zz)\"");
        proptest::prop_assert!(!crate::is_safe_command(&text), "{:?}", text);
    }

    #[test]
    fn a_substitution_quoted_inside_double_parens_is_never_approved(name in "[a-z]{1,6}", op in "(=|\\+=| = |-)") {
        let text = format!("(({name}{op}'$(unknown-program-zz)'))");
        proptest::prop_assert!(!crate::is_safe_command(&text), "{:?}", text);
    }
}

/// A default with blanks splits into the words the shell will run, so a path inside one is judged.
#[test]
fn a_default_with_blanks_never_creates_a_directory_outside() {
    for text in ["mkdir ${X:- /etc/p }", "mkdir ${X:-/etc/p}", "mkdir -p ${X- /etc/p }", "mkdir a${X:- /etc/p }"] {
        assert!(!crate::is_safe_command(text), "{text:?}");
    }
}
