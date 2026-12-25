//! A broad entry never approves a line that could reach a blocked command.

use proptest::prelude::*;

use crate::registry::with_test_commands;

const ENTRIES: &[&str] = &[
    "sudo", "env", "bash", "sh", "zsh", "fish", "xargs", "tmux", "npx", "fd", "hyperfine", "bundle", "find", "git", "mise",
    "queue-run.sh", "gotestsum", "command", "timeout", "nice", "eval",
];

const RM: &str = "[[command]]\nname = \"rm\"\ndeny = true\n\n";
const PUSH: &str = "[[command]]\nname = \"git\"\n[[command.sub]]\nname = \"push\"\ndeny = true\n\n";

fn entries() -> String {
    ENTRIES
        .iter()
        .filter(|name| **name != "eval")
        .map(|name| format!("[[command]]\nname = \"{name}\"\ntolerate_unknown_short = true\ntolerate_unknown_long = true\n\n"))
        .collect()
}

fn approved(rules: &str, line: &str) -> bool {
    with_test_commands(rules, || crate::is_safe_command(line))
}

const RM_LINES: &[&str] = &[
    "sudo bash -posix -c 'rm x'", "sudo bash -login -c 'rm x'", "sudo bash -noprofile -c 'rm x'", "sudo bash -rcfile /dev/null -c 'rm x'",
    "sudo bash -init-file /dev/null -c 'rm x'", "sudo zsh -oerrexit -c 'rm x'", "sudo zsh --emulate sh -c 'rm x'",
    "sudo fish -c ls -c 'rm x'", "sudo fish -C ls -c 'rm x'", "sudo fish -c'rm x'", "sudo fish -d 3 -c 'rm x'", "sudo sh -c 'exec rm x'",
    "sudo bash -c 'builtin command rm x'", "sudo sh -c 'trap \"rm x\" EXIT'", "sudo sh -c $'alias a=rm\\na x'",
    "X=ls; sudo sh -c 'X=rm; $X x'", "echo ls | sudo sh -c 'echo rm | xargs env'", "sudo sh -c '/bin/r[m] x'", "sudo sh -c '/bin/r? x'",
    "ls rm | xargs -I{} sudo {} x", "ls rm | while read c; do sudo $c x; done", "for c in rm*; do sudo $c x; done",
    "fd '^rm$' -x sudo {/} x", "sudo $(git ls-files rm) x", "echo rm | xargs -I% % x", "tmux -f /dev/null new -d 'rm x'",
    "tmux -Lfoo new -d 'rm x'", "tmux if-shell true 'run-shell \"rm x\"'", "tmux set -g default-command 'rm x'", "npx -c 'rm x'",
    "npx --prefer-offline rm x", "fd -Hx rm x", "fd -xrm", "fd --exec=rm", "fd . -x ls ';' -x rm x",
    "bundle exec --keep-file-descriptors rm x", "hyperfine '--prepare=rm x' ls", "hyperfine '-prm x' ls", "sudo RM x", "sudo /bin/RM x",
    "sudo -i bash -c 'r\"\"m x'", "env -S '\"r\"m x'", "xargs -a list sh -c 'r\\m x'", "sudo sh <<< 'rm x'", "echo 'rm x' | sudo sh",
    "sudo sh -c 'sh <<< \"rm x\"'", "sh -c - 'rm x'", "sudo sh -c - 'rm x'", "bash -c 'eval -- rm x'", "sudo eval -- rm x",
    "bash -c 'command -- rm x'", "env command -- rm x", "command -- rm x", "sudo PAGER='rm x' man ls",
    "sudo GIT_SSH_COMMAND='rm x' git fetch", "tmux -2 new -d 'rm x'", "tmux -c 'rm x'", "tmux send-keys -l 'rm x'", "fd --exec=rm x",
    "fd -xrm x", "find . -fprint -name -exec rm x ';'", "npx --loglevel silent rm x", "mise exec -c 'rm x'",
    "queue-run.sh run --max 1 -- rm x", "gotestsum --raw-command=true -- rm x", "env -v sh -c '\\rm x'",
    "xargs --no-run-if-empty sh -c 'r\"\"m x'", "sudo -i '\\rm' x", "timeout -v 5 sh -c '\\rm x'", "env -v \"$X\" y",
    "hyperfine --prepare='rm x' ls", "hyperfine -p'rm x' ls", "hyperfine --setup='rm x' ls", "hyperfine -L c rm '{c} x'",
    "bash -c 'exec rm x'", "bash -c 'builtin rm x'", "bash -c 'coproc rm x'", "bash -c \"trap 'rm x' EXIT\"",
    "find /bin -name rm -exec {} x ';'", "fd '^rm$' /bin -x {} x", "bash -c '/bin/r? x'", "sh <<< 'rm x'", "sh <<EOF\nrm x\nEOF",
    "sudo sh < script", "bundle exec -- rm x", "env RSYNC_RSH=rm rsync -a a b",
];

const PUSH_LINES: &[&str] = &[
    "P=push; sudo git $P", "sudo git --attr-source=HEAD push", "sudo git -c alias.p=push p", "P=push; git $P", "git $UNKNOWN", "git PUSH",
    "git --made-up push", "sudo sh -c 'git -C x push'",
];

#[test]
fn no_entry_approves_a_line_that_could_reach_a_blocked_command() {
    let mut wrong = Vec::new();
    for (lines, block) in [(RM_LINES, RM), (PUSH_LINES, PUSH)] {
        for line in lines {
            if approved(&(entries() + block), line) {
                wrong.push(format!("approved: {line:?}"));
            }
            if !approved(&entries(), line) {
                wrong.push(format!("not approved with nothing blocked: {line:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn an_entry_still_approves_what_cannot_reach_a_block() {
    let rules = entries() + RM + PUSH;
    let mut wrong = Vec::new();
    for line in [
        "sudo ls", "sudo apt-get update", "env A=b make", "sudo cat /etc/shadow", "sudo firmware x", "X=ls; sudo $X", "sudo sh <<< 'ls'",
        "sudo ls 2>/dev/null", "sudo git status", "git status",
    ] {
        if !approved(&rules, line) {
            wrong.push(line);
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

const MERGE: &str = "[[command]]\nname = \"gh\"\n[[command.sub]]\nname = \"pr\"\n[[command.sub.sub]]\nname = \"merge\"\ndeny = true\n\n";

fn blocked_as_spelled(rules: &str, words: &[&str]) -> bool {
    let tokens: Vec<crate::parse::Token> = words.iter().map(|word| crate::parse::Token::from_test(word)).collect();
    with_test_commands(rules, || crate::registry::denied_as_spelled(&tokens))
}

/// An option safe-chains does not list does not hide a subcommand, and is not by itself one.
#[test]
fn a_blocked_subcommand_is_reached_only_by_its_word_or_by_a_word_nobody_can_read() {
    let table: &[(&str, &[&str], bool)] = &[
        // options before the subcommand
        (PUSH, &["git", "--version"], false),
        (PUSH, &["git", "--help"], false),
        (PUSH, &["git", "--made-up", "status"], false),
        (PUSH, &["git", "--no-pager", "push"], true),
        (PUSH, &["git", "--help", "push"], true),
        (PUSH, &["git", "--made-up", "PUSH"], true),
        (PUSH, &["git", "--made-up", "value", "push"], true),
        (PUSH, &["git", "--made-up", "-C", "there", "push"], true),
        // an option's value that is the blocked word
        (PUSH, &["git", "-C", "push", "status"], false),
        (PUSH, &["git", "-c", "push", "log"], false),
        (PUSH, &["git", "-C", "push", "push"], true),
        (PUSH, &["git", "--made-up", "push", "status"], true),
        // joined values
        (PUSH, &["git", "--git-dir=push", "status"], false),
        (PUSH, &["git", "--git-dir=there", "push"], true),
        (PUSH, &["git", "--made-up=1", "status"], false),
        (PUSH, &["git", "--made-up=1", "push"], true),
        (PUSH, &["git", "--made-up=push", "status"], true),
        // --
        (PUSH, &["git", "--"], false),
        (PUSH, &["git", "--", "status"], false),
        (PUSH, &["git", "--", "push"], true),
        // words nobody can read
        (PUSH, &["git", "$X"], true),
        (PUSH, &["git", "-$X", "status"], true),
        (PUSH, &["git", "--made-up", "$X"], true),
        (PUSH, &["git", "--made-up", "status", "pu?h"], true),
        (PUSH, &["git", "--made-up", "{push,status}"], true),
        (PUSH, &["git", "--made-up", "__SAFE_CHAINS_CMDSUB__"], true),
        // two words deep
        (MERGE, &["gh", "--version"], false),
        (MERGE, &["gh", "--made-up", "pr", "view"], false),
        (MERGE, &["gh", "--made-up", "pr", "merge"], true),
        (MERGE, &["gh", "pr", "--made-up", "merge"], true),
        (MERGE, &["gh", "pr", "--made-up", "view"], false),
        (MERGE, &["gh", "--made-up", "merge"], false),
    ];
    let wrong: Vec<String> = table
        .iter()
        .filter(|(rules, words, blocked)| blocked_as_spelled(rules, words) != *blocked)
        .map(|(_, words, blocked)| format!("{words:?} should be blocked: {blocked}"))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The verdict and everything `--explain` prints about it.
fn answer(rules: &str, line: &str) -> (bool, String) {
    with_test_commands(rules, || {
        let explanation = crate::explain_with_coverage_at_level(line, None);
        let fixes = crate::explain_fix::fixes_for(line, &explanation, None);
        (explanation.is_allowed(), explanation.render_for_person() + &fixes)
    })
}

#[test]
fn a_block_leaves_the_lines_that_cannot_reach_it_as_they_were() {
    let flags = [
        "", "--no-pager", "--made-up", "--made-up=1", "-p", "--help", "--version", "--", "-C there", "-c user.name=x", "--git-dir=.git",
        "--made-up value",
    ];
    let subcommands = ["", "log", "status", "stash list", "diff main", "commit -m 'a b'", "remote -v", "frobnicate"];
    for unblocked in [String::new(), entries()] {
        let blocked = unblocked.clone() + PUSH;
        for flag in flags {
            for subcommand in subcommands {
                let line = format!("git {flag} {subcommand}");
                assert_eq!(answer(&blocked, &line), answer(&unblocked, &line), "{line}");
            }
        }
        for line in ["sudo ls", "sudo git status"] {
            assert_eq!(answer(&blocked, line), answer(&unblocked, line), "{line}");
        }
        assert!(approved(&blocked, "git log"));
        for line in ["git push", "git --help push", "git $UNKNOWN", "git --version $UNKNOWN", "echo push | xargs git", "git $(cat f)"] {
            assert!(!approved(&blocked, line), "{line}");
        }
    }
    // The value of a listed flag is not a subcommand.
    assert_eq!(answer(PUSH, "git -C push status"), answer("", "git -C push status"));
    assert!(approved(&(entries() + PUSH), "git --no-pager log"));
    assert_ne!(answer(&(entries() + PUSH), "git push"), answer(&entries(), "git push"), "the block is in force");
}

/// A command that cannot start another is not read for blocked names.
#[test]
fn a_command_that_starts_nothing_keeps_its_entry() {
    let cat = "[[command]]\nname = \"cat\"\ntolerate_unknown_long = true\n\n".to_string();
    assert!(approved(&(cat + RM), "cat --made-up rm '*'"));
}

/// Each of these can run a program through an option, a variable or the way it is written, so its
/// entry reads the line like any other.
#[test]
fn a_command_with_a_way_to_run_a_program_is_read() {
    for name in ["curl", "shasum", "tree", "which"] {
        let entry = format!("[[command]]\nname = \"{name}\"\ntolerate_unknown_long = true\n\n");
        let line = format!("{name} --made-up rm");
        assert!(approved(&entry, &line), "control: {line}");
        assert!(!approved(&(entry + RM), &line), "{line}");
    }
}

fn covered_by_settings(line: &str) -> bool {
    let _rules = crate::allowlist::in_force(&crate::allowlist::Matcher::from_allow_patterns(&["*"]));
    let script = super::parse(line).expect("parses");
    super::check::is_safe_pipeline(&script.0[0].pipeline)
}

#[test]
fn a_settings_rule_does_not_approve_a_line_that_could_reach_a_block() {
    for line in ["sudo rm x", "sudo sh -c 'r\"\"m x'", "echo 'rm x' | sudo sh", "sudo sh <<< 'rm x'", "sudo sh < script"] {
        with_test_commands(RM, || assert!(!covered_by_settings(line), "{line}"));
        assert!(covered_by_settings(line), "control: {line}");
    }
}

const SPELLINGS: &[&str] = &["rm", "RM", "Rm", "\\rm", "r\\m", "r''m", "r\"\"m", "'r'm", "/bin/rm", "/BIN/rm", "r\\\nm"];
const PLAIN: &[&str] = &["sudo", "env", "nice", "timeout 5", "xargs", "command", "sudo -u root", "env A=b"];
const SCRIPTS: &[&str] = &["sh -c", "bash -lc", "zsh --made-up -c", "fish -c", "tmux run-shell", "hyperfine", "sudo sh -c"];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn no_stack_quoting_case_or_split_gets_a_blocked_name_past_an_entry(
        layers in prop::collection::vec(prop_oneof![
            prop::sample::select(PLAIN).prop_map(|word| (word, false)),
            prop::sample::select(SCRIPTS).prop_map(|word| (word, true)),
        ], 1..4),
        spelled in prop::sample::select(SPELLINGS),
        split in 0usize..4,
    ) {
        let (before, name) = match split {
            0 => ("", spelled.to_string()),
            1 => ("V=rm; ", "$V".to_string()),
            2 => ("V=r; ", "\"${V}\"m".to_string()),
            _ => ("", "$(echo rm)".to_string()),
        };
        let mut line = format!("{name} x");
        for (word, script) in layers.iter().rev() {
            line = if *script { format!("{word} {}", shell_words::quote(&line)) } else { format!("{word} {line}") };
        }
        let line = format!("{before}{line}");
        prop_assert!(!approved(&(entries() + RM), &line), "{line:?}");
    }
}
