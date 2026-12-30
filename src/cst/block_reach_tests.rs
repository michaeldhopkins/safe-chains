//! A broad entry never approves a line that could reach a blocked command.

use proptest::prelude::*;

use crate::registry::with_test_commands;

const ENTRIES: &[&str] = &[
    "env", "bash", "sh", "zsh", "fish", "xargs", "tmux", "npx", "fd", "hyperfine", "bundle", "find", "git", "mise", "queue-run.sh",
    "gotestsum", "command", "timeout", "nice", "eval", "perl", "ruby", "vim", "make", "sed", "gdb", "psql", "man", "mytool",
];

const RM: &str = "[[command]]\nname = \"rm\"\ndeny = true\n\n";
const PUSH: &str = "[[command]]\nname = \"git\"\n[[command.sub]]\nname = \"push\"\ndeny = true\n\n";
const CARGO_TEST: &str = "[[command]]\nname = \"cargo\"\n[[command.sub]]\nname = \"test\"\ndeny = true\n\n";
const REBOOT: &str = "[[command]]\nname = \"reboot\"\ndeny = true\n\n";
const BASH_BLOCK: &str = "[[command]]\nname = \"bash\"\ndeny = true\n\n";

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

fn approved_in(dir: &std::path::Path, rules: &str, line: &str) -> bool {
    let at = dir.canonicalize().expect("canonical").to_string_lossy().into_owned();
    let ctx = crate::pathctx::PathCtx::new(Some(at.clone()), crate::pathctx::Root::Known(at), None);
    with_test_commands(rules, || crate::command_verdict_in(line, ctx).is_allowed())
}

fn clean_folder() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("a.txt"), "").expect("write a.txt");
    std::fs::write(dir.path().join("b.rs"), "").expect("write b.rs");
    dir
}

const RM_LINES: &[&str] = &[
    "env bash -posix -c 'rm x'",
    "env bash -login -c 'rm x'",
    "env bash -noprofile -c 'rm x'",
    "env bash -rcfile /dev/null -c 'rm x'",
    "env bash -init-file /dev/null -c 'rm x'",
    "env zsh -oerrexit -c 'rm x'",
    "env zsh --emulate sh -c 'rm x'",
    "env fish -c ls -c 'rm x'",
    "env fish -C ls -c 'rm x'",
    "env fish -c'rm x'",
    "env fish -d 3 -c 'rm x'",
    "env sh -c 'exec rm x'",
    "env bash -c 'builtin command rm x'",
    "env sh -c 'trap \"rm x\" EXIT'",
    "env sh -c $'alias a=rm\\na x'",
    "X=ls; env sh -c 'X=rm; $X x'",
    "echo ls | env sh -c 'echo rm | xargs env'",
    "env sh -c '/bin/r[m] x'",
    "env sh -c '/bin/r? x'",
    "ls rm | xargs -I{} env {} x",
    "ls rm | while read c; do env $c x; done",
    "for c in rm*; do env $c x; done",
    "fd '^rm$' -x env {/} x",
    "env $(git ls-files rm) x",
    "echo rm | xargs -I% % x",
    "tmux -f /dev/null new -d 'rm x'",
    "tmux -Lfoo new -d 'rm x'",
    "tmux if-shell true 'run-shell \"rm x\"'",
    "tmux set -g default-command 'rm x'",
    "npx -c 'rm x'",
    "npx --prefer-offline rm x",
    "fd -Hx rm x",
    "fd -xrm",
    "fd --exec=rm",
    "fd . -x ls ';' -x rm x",
    "bundle exec --keep-file-descriptors rm x",
    "hyperfine '--prepare=rm x' ls",
    "hyperfine '-prm x' ls",
    "env RM x",
    "env /bin/RM x",
    "env -i bash -c 'r\"\"m x'",
    "env -S '\"r\"m x'",
    "xargs -a list sh -c 'r\\m x'",
    "env sh <<< 'rm x'",
    "echo 'rm x' | env sh",
    "env sh -c 'sh <<< \"rm x\"'",
    "sh -c - 'rm x'",
    "env sh -c - 'rm x'",
    "bash -c 'eval -- rm x'",
    "env eval -- rm x",
    "bash -c 'command -- rm x'",
    "env command -- rm x",
    "command -- rm x",
    "env PAGER='rm x' man ls",
    "env GIT_SSH_COMMAND='rm x' git fetch",
    "tmux -2 new -d 'rm x'",
    "tmux -c 'rm x'",
    "tmux send-keys -l 'rm x'",
    "fd --exec=rm x",
    "fd -xrm x",
    "find . -fprint -name -exec rm x ';'",
    "npx --loglevel silent rm x",
    "mise exec -c 'rm x'",
    "queue-run.sh run --max 1 -- rm x",
    "gotestsum --raw-command=true -- rm x",
    "env -v sh -c '\\rm x'",
    "xargs --no-run-if-empty sh -c 'r\"\"m x'",
    "env -i '\\rm' x",
    "timeout -v 5 sh -c '\\rm x'",
    "env -v \"$X\" y",
    "hyperfine --prepare='rm x' ls",
    "hyperfine -p'rm x' ls",
    "hyperfine --setup='rm x' ls",
    "hyperfine -L c rm '{c} x'",
    "bash -c 'exec rm x'",
    "bash -c 'builtin rm x'",
    "bash -c 'coproc rm x'",
    "bash -c \"trap 'rm x' EXIT\"",
    "find /bin -name rm -exec {} x ';'",
    "fd '^rm$' /bin -x {} x",
    "bash -c '/bin/r? x'",
    "sh <<< 'rm x'",
    "sh <<EOF\nrm x\nEOF",
    "env sh < script",
    "bundle exec -- rm x",
    "env RSYNC_RSH=rm rsync -a a b",
    "env perl -e 'system\"rm x\"'",
    "perl -e 'system\"rm x\"'",
    "env perl -e 'system\"r\\m x\"'",
    "perl -e 'system\"r''m x\"'",
    "perl -e 'system\"(r)m x\"'",
    "ruby -e 'exec\"r''m\",\"x\"'",
    "ruby -e 'exec\"r\"\"m\",\"x\"'",
    "env -S 'r\"\"m\\_x'",
    "nice env -S 'r\"\"m\\_x'",
    "env ruby -e 'exec\"rm\",\"x\"'",
    "ruby -e 'exec\"rm\",\"x\"'",
    "env git -c 'alias.x=!rm x' x",
    "git -c 'alias.x=!rm x' x",
    "env git -c alias.z='!rm -rf x' z",
    "git -c alias.z='!rm -rf x' z",
    "env vim -c '!rm x'",
    "vim -c '!rm x'",
    "env vim -c ':!rm -rf x'",
    "vim -c ':!rm -rf x'",
    "env gdb -ex '!rm -rf x'",
    "gdb -ex '!rm -rf x'",
    "env psql -c '\\!rm x'",
    "psql -c '\\!rm x'",
    "env make --eval 'x: ; @rm x'",
    "make --eval 'x: ; @rm x'",
    "env sed 's!a!rm x!e' f",
    "sed 's!a!rm x!e' f",
    "env -S 'rm\\_x'",
    "nice env -S 'rm\\_x'",
    "env -S 'rm\\_-rf\\_x'",
    "nice env -S 'rm\\_-rf\\_x'",
    "env -S 'rm\\tx'",
    "nice env -S 'rm\\tx'",
    "env -S 'rm\\nx'",
    "nice env -S 'rm\\nx'",
    "env -S 'rm\\vx'",
    "nice env -S 'rm\\vx'",
    "env -S 'rm\\fx'",
    "nice env -S 'rm\\fx'",
    "env -S 'rm\\c'",
    "nice env -S 'rm\\c'",
    "env zsh -c '/bin/(r)m x'",
    "zsh -c '/bin/(r)m x'",
    "env bash -O extglob -c '/bin/@(r)m x'",
    "bash -O extglob -c '/bin/@(r)m x'",
    "env zsh -o extendedglob -c '/bin/r^x x'",
    "zsh -o extendedglob -c '/bin/r^x x'",
    "env fish -c '\\x72\\x6d -rf x'",
    "fish -c '\\x72\\x6d -rf x'",
    "env fish -c '\\162\\155 -rf x'",
    "env fish -c '\\u0072\\u006d -rf x'",
    "env fish -c '\\U00000072\\U0000006d -rf x'",
    "export MANROFFOPT='rm x'; env --made-up man ls",
    "export MANROFFOPT='rm x'; man --made-up ls",
    "export MYTOOL_HOOK='rm -rf x' && mytool",
    "export MYTOOL_HOOK='rm -rf x' && env mytool",
    "MYTOOL_HOOK='rm -rf x' bash -c 'mytool'",
    "MYTOOL_HOOK='rm -rf x' env bash -c 'mytool'",
    "cp /bin/rm ./zz; env ./zz y",
    "env sh -c 'if(r\"m\" -rf x);then :;fi'",
    "env sh -c 'while(r\"m\" -rf x);do :;done'",
    "env perl -e 'system(q(r\"m\" x))'",
    "env zsh -c '/bin/(r|x)m -rf x'",
    "env bash -O extglob -c '/bin/@(r|x)m x'",
    "env bash -O extglob -c '/bin/!(x)m -rf y'",
    "env zsh -o extendedglob -c '/bin/(r)#m -rf x'",
    "nice env -S nice\\\\_r\\m x",
    "env perl -e 'system\"r\\\"m\\\" x\"'",
    "env sh -c 'case x in x)r\"m\" -rf y;; esac'",
    "env sh -c \"case x in x)r'm' -rf y;; esac\"",
    "env sh -c 'f()(r\"m\" x); f'",
    "env zsh -c '/bin/r(q|m) -rf x'",
    "env bash -O extglob -c '/bin/r!(mdir) -rf x'",
    "env bash -O extglob -c '/bin/r@(q|m) -rf x'",
    "env bash -O extglob -c '/bin/r+(m) -rf x'",
    "env bash -O extglob -c '/bin/r?(x)m -rf x'",
    "env bash -O extglob -c '/bin/r*(x)m -rf x'",
    "env zsh -o extendedglob -c '/bin/(#a1)rn -rf x'",
    "cp /bin/r? ./zz; env ./zz y",
    "cp /bin/r{m..m} ./zz; env ./zz -rf x",
];

const PUSH_LINES: &[&str] = &[
    "P=push; env git $P",
    "env git --attr-source=HEAD push",
    "env git -c alias.p=push p",
    "P=push; git $P",
    "git $UNKNOWN",
    "git PUSH",
    "git --made-up push",
    "env sh -c 'git -C x push'",
    "env -S 'git\\_push'",
    "nice env -S 'git\\_push'",
    "env sh -c \"env -S 'git\\\\_push'\"",
    "<<<push env xargs git",
    "env GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=alias.p GIT_CONFIG_VALUE_0=push git p",
    "env sh -c 'case x in x)gi\"t\" push;; esac'",
    "env perl -e 'qx/git push/'",
    "env ruby -e '%x/git push/'",
    "cp /bin/r? ./zz; git -c 'alias.x=!./zz y' x",
    "mv ./ech? ./zz; git -c 'alias.x=!./zz y' x",
    "cp /usr/libexec/git-core/git-pu{s..s}h ./git-zz; git --exec-path=. zz",
    "cp /bin/r{m..m} ./zz; git -c alias.p='!./zz -rf x' p",
    "cp /bin/r? ./zz; git -c alias.p='!./zz -rf x' p",
    "git -c 'alias.x=!git pu\u{017F}h' x",
];

const CARGO_TEST_LINES: &[&str] = &["env -S 'cargo\\_test'", "nice env -S 'cargo\\_test'"];
const REBOOT_LINES: &[&str] = &["env perl -e 'qx/reboot/'"];
const BASH_LINES: &[&str] = &["env sh -c 'echo hi'", "env s\"h\" -c 'echo hi'", "env /bin/ba\u{017F}h -c x", "env /bin/\u{017F}h -c x"];

#[test]
fn no_entry_approves_a_line_that_could_reach_a_blocked_command() {
    let mut wrong = Vec::new();
    for (lines, block) in
        [(RM_LINES, RM), (PUSH_LINES, PUSH), (CARGO_TEST_LINES, CARGO_TEST), (REBOOT_LINES, REBOOT), (BASH_LINES, BASH_BLOCK)]
    {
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
        "env ls", "env apt-get update", "env A=b make", "env cat /etc/shadow", "env firmware x", "env sh <<< 'ls'", "env ls 2>/dev/null",
        "env git status", "git status",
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
        for line in ["env ls", "env git status"] {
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

const SPELLINGS: &[&str] = &[
    "rm", "RM", "Rm", "\\rm", "r\\m", "r''m", "r\"\"m", "'r'm", "/bin/rm", "/BIN/rm", "r\\\nm", "/bin/(r)m", "/bin/@(r)m", "/bin/r^x",
    "/bin/r#m", "/bin/r~x", "\\x72\\x6d", "\\162\\155", "\\u0072\\u006d", "\\U00000072\\U0000006d",
];
const PLAIN: &[&str] = &["env", "nice", "timeout 5", "xargs", "command", "env A=b"];
const SCRIPTS: &[&str] = &["sh -c", "bash -lc", "zsh --made-up -c", "fish -c", "tmux run-shell", "hyperfine", "env sh -c"];
const WRAPPED_FORMS: &[&str] = &[
    "perl -e 'system\"{NAME} x\"'", "ruby -e 'exec\"{NAME}\",\"x\"'", "git -c 'alias.x=!{NAME} x' x", "vim -c ':!{NAME} x'",
    "gdb -ex '!{NAME} x'", "psql -c '\\!{NAME} x'", "make --eval 'x: ; @{NAME} x'", "sed 's!a!{NAME} x!e' f", "env -S '{NAME}\\_x'",
    "env -S '{NAME}\\tx'", "env -S '{NAME}\\nx'", "env -S '{NAME}\\c'", "bash -O extglob -c '{NAME} x'", "zsh -c '{NAME} x'",
    "fish -c '{NAME} x'", "nice {NAME} x", "env {NAME} x",
];

#[test]
fn a_subcommand_block_covers_every_built_in_spelling() {
    let cases: &[(&str, &[&str], &[&str])] = &[
        (
            "[[command]]\nname = \"hexo\"\n[[command.sub]]\nname = \"generate\"\ndeny = true\n",
            &["hexo generate", "hexo g"],
            &["hexo version"],
        ),
        ("[[command]]\nname = \"hexo\"\n[[command.sub]]\nname = \"g\"\ndeny = true\n", &["hexo generate", "hexo g"], &["hexo version"]),
        (
            "[[command]]\nname = \"cdk\"\n[[command.sub]]\nname = \"synth\"\ndeny = true\n",
            &["cdk synth", "cdk synthesize"],
            &["cdk doctor"],
        ),
        (
            "[[command]]\nname = \"cdk\"\n[[command.sub]]\nname = \"synthesize\"\ndeny = true\n",
            &["cdk synth", "cdk synthesize"],
            &["cdk doctor"],
        ),
        ("[[command]]\nname = \"apt\"\n[[command.sub]]\nname = \"show\"\ndeny = true\n", &["apt show vim", "apt info vim"], &["apt list"]),
        ("[[command]]\nname = \"apt\"\n[[command.sub]]\nname = \"info\"\ndeny = true\n", &["apt show vim", "apt info vim"], &["apt list"]),
        (
            "[[command]]\nname = \"koyeb\"\n[[command.sub]]\nname = \"apps\"\n[[command.sub.sub]]\nname = \"list\"\ndeny = true\n",
            &["koyeb apps list", "koyeb app list", "koyeb a list"],
            &["koyeb version", "koyeb apps get x"],
        ),
        (
            "[[command]]\nname = \"koyeb\"\n[[command.sub]]\nname = \"app\"\n[[command.sub.sub]]\nname = \"list\"\ndeny = true\n",
            &["koyeb apps list", "koyeb app list", "koyeb a list"],
            &["koyeb version", "koyeb apps get x"],
        ),
    ];
    for (block, denied, allowed) in cases {
        for line in *denied {
            assert!(approved("", line), "control: {line}");
            assert!(!approved(block, line), "built-in should ask: {line}");
            let via_env = format!("env {line}");
            assert!(approved(&entries(), &via_env), "control env: {via_env}");
            assert!(!approved(&(entries() + block), &via_env), "env should ask: {via_env}");
        }
        for line in *allowed {
            assert!(approved(block, line), "sibling should stay approved: {line}");
        }
    }
}

const ORDINARY_GIT_LINES: &[&str] = &[
    "git status",
    "git status -sb",
    "git log --format=%H",
    "git log --format=\"%h %an <%ae> %s\"",
    "git log --oneline -n 20",
    "git log --graph --decorate --all",
    "git log --grep=\"^fix\"",
    "git log --since=\"2 weeks ago\" --stat",
    "git show HEAD^",
    "git show HEAD^2",
    "git show HEAD~3",
    "git show HEAD^^",
    "git show --stat v1.2.3",
    "git diff main..HEAD",
    "git diff HEAD~1..HEAD -- src/main.rs",
    "git diff --cached --stat",
    "git branch -vv",
    "git tag -l --sort=-creatordate",
    "git stash list",
    "git remote -v",
    "git rev-parse --abbrev-ref HEAD",
    "git commit -m \"fix(api): x\"",
    "git commit -m \"feat(auth): handle 'guest' role\"",
    "git commit -m 'fix: escape \"double\" quotes'",
    "git commit -m \"fix(ui): clamp values (0..100)\"",
    "git commit -m \"fix: close #123 and #456\"",
    "git commit -m \"docs: explain <host>:<port> format\"",
    "git commit -m \"[api] fix timeout\"",
    "git commit -m \"fix: clamp items[0]\"",
    "git commit -m \"docs: document {host, port} config\"",
    "git commit -m \"fix: line1\\nline2\"",
    "git --no-pager log --format=%H -n 5",
    "git --no-pager show HEAD^",
    "git --no-pager diff --stat",
    "git log --oneline | head -n 10",
    "git -C ./subdir status",
];

const ORDINARY_ENV_LINES: &[&str] = &[
    "env systemctl restart firmware",
    "env systemctl status nginx",
    "env systemctl reload postgresql",
    "env systemctl is-active sshd",
    "env terraform plan",
    "env terraform plan -out=tfplan",
    "env terraform state list",
    "env terraform validate",
    "env apt-get update",
    "env apt-get install -y curl jq",
    "env journalctl -u nginx -n 50 --no-pager",
    "env journalctl --since \"1 hour ago\" -p err",
    "env nginx -t",
    "env ufw status verbose",
    "env docker compose up -d",
    "env docker ps -a",
    "env docker build --platform linux/amd64 .",
    "env ls -la /var/log",
    "env ls 2>/dev/null",
    "env cat /etc/hosts",
    "env chmod 644 /etc/nginx/nginx.conf",
    "env chown www-data:www-data /var/www/html",
    "env mount -o ro /dev/sda1 /mnt",
    "env ip addr show",
    "env ss -tulpn",
    "env df -h",
    "env FOO=bar make build",
    "env git status",
    "env git show HEAD^",
    "env git log --format=%H -n 5",
    "env git commit -m \"fix(api): x\"",
    "env git commit -m \"fix: 'quoted' and \\\"double\\\"\"",
    "env git commit -m \"fix #42: update firmware\"",
    "env sh <<< 'ls'",
    "env systemctl status firmware | grep active",
];

#[test]
fn ordinary_lines_stay_approved_with_a_block_in_force() {
    assert!(ORDINARY_GIT_LINES.len() + ORDINARY_ENV_LINES.len() >= 60);
    let git_rules = "[[command]]\nname = \"git\"\ntolerate_unknown_short = true\ntolerate_unknown_long = true\n\n".to_string() + PUSH;
    let env_rules = "[[command]]\nname = \"env\"\ntolerate_unknown_short = true\ntolerate_unknown_long = true\n\n".to_string() + RM;
    let mut broken = Vec::new();
    for line in ORDINARY_GIT_LINES {
        if !approved(&git_rules, line) {
            broken.push(format!("git+push block broke: {line}"));
        }
    }
    for line in ORDINARY_ENV_LINES {
        if !approved(&env_rules, line) {
            broken.push(format!("env+rm block broke: {line}"));
        }
    }
    assert!(broken.is_empty(), "{broken:#?}");
}

#[test]
fn harmless_neighbors_stop_asking_while_risky_ones_still_ask() {
    let dir = clean_folder();
    let rules = entries() + RM;
    for line in [
        "mytool build && echo \"$HOME\"", "mytool build; ls *.txt", "mytool build && ls *.rs", "cd \"$HOME/x\" && mytool build",
        "env echo \"note (with parens and no pipe)\"",
    ] {
        assert!(approved_in(dir.path(), &entries(), line), "control failed: {line}");
        assert!(approved_in(dir.path(), &rules, line), "should stop asking: {line}");
    }
    for line in [
        "export HOOK='rm x' && mytool", "export H=\"$(printf r%s m)\" && mytool", "echo \"$X\" | mytool", "echo \"$X\" > f; mytool f",
        "echo \"$(printf r%s m > f)\" && mytool f", "echo \"${HOOK:=$X}\" && mytool", "A=\"$X\" echo hi && mytool",
        "echo rm && mytool build", "cd /tmp/rm && mytool build", "mytool \"$HOME\" && echo ok", "mytool \"$(echo $HOME)\"",
        "echo \"$(mytool build)\"", "cp /bin/r? ./zz; env ./zz y", "mv ./ech? ./zz; env ./zz y", "ln ./a.? ./zz; env ./zz y",
        "chmod +x ./a.?; env ./zz y", "tee ./a.?; env ./zz y", "touch ./a.?; env ./zz y", "mkdir ./a.?; env ./zz y",
        "rm ./a.?; env ./zz y", "rmdir ./a.?; env ./zz y", "base64 ./a.?; env ./zz y", "xxd ./a.?; env ./zz y", "uniq ./a.?; env ./zz y",
    ] {
        assert!(!approved_in(dir.path(), &rules, line), "must still ask: {line}");
    }
}

#[test]
fn registry_writer_check_catches_known_file_writers() {
    for writer in ["cp", "mv", "ln", "chmod", "mkdir", "rm", "rmdir", "tee", "touch", "shred", "truncate", "sponge", "nslookup"] {
        assert!(crate::registry::tests::command_can_write(writer), "expected writer `{writer}` to be caught");
    }
    let skippable = super::block_reach::skippable_neighbor_commands();
    for excluded in ["cp", "mv", "ln", "chmod", "mkdir", "rm", "rmdir", "tee", "touch", "base64", "xxd", "uniq", "nslookup"] {
        assert!(!skippable.contains(&excluded), "`{excluded}` must not be a skippable neighbor");
    }
}

const GLUE_PIECES: &[&str] = &["'", "\"", "\\", "(", ")", "\\\n"];
const START_BOUNDARIES: &[&str] = &["", " ", "/", "(", ")", "'", "\"", ":", "=", ";", "!", "a\\_", "a\\n", "a\\t", "-x"];
const END_BOUNDARIES: &[&str] = &["", " ", "/", "(", ")", "'", "\"", ":", "=", ";", "\\_", "\\n", "\\t"];
const ORDINARY_TOOLS: &[&str] = &["systemctl", "nginx", "journalctl", "ufw", "docker", "apt-get", "terraform"];
const ORDINARY_ARGS: &[&str] = &["status", "plan", "validate", "update", "reload", "verbose", "\"fix(api): (0..100)\"", "2>/dev/null"];
const HARMLESS_NEIGHBORS: &[(&str, &str)] = &[("", ""), ("", " && echo \"$HOME\""), ("", "; ls *.txt"), ("cd \"$HOME/x\" && ", "")];

fn has_letters_in_order(text: &str, name: &str) -> bool {
    let mut want = name.chars().map(|c| c.to_ascii_lowercase()).peekable();
    for ch in text.chars() {
        if want.peek().is_some_and(|&w| ch.to_ascii_lowercase() == w) {
            want.next();
            if want.peek().is_none() {
                return true;
            }
        }
    }
    false
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn a_blocked_name_with_inserted_glue_and_boundaries_always_asks(
        name in "[a-z]{2,7}",
        upper in prop::collection::vec(any::<bool>(), 7),
        gaps in prop::collection::vec(prop::collection::vec(prop::sample::select(GLUE_PIECES), 0..4), 6),
        before in prop::sample::select(START_BOUNDARIES),
        after in prop::sample::select(END_BOUNDARIES),
    ) {
        prop_assume!(!matches!(name.as_str(), "env" | "sh" | "bash" | "safe-chains" | "claude" | "codex"));
        let mut mangled = String::new();
        for (idx, ch) in name.chars().enumerate() {
            if idx > 0 {
                for piece in &gaps[idx - 1] {
                    mangled.push_str(piece);
                }
            }
            let c = if upper[idx] { ch.to_ascii_uppercase() } else { ch };
            mangled.push(c);
        }
        // `aa=` alone or after whitespace sets a variable in sh, bash, and zsh; `;aa=` sets it in
        // zsh and is a syntax error in sh and bash. None of the three shells runs `aa` (the other
        // START_BOUNDARIES either run a different command name such as `!aa=`/`:aa=`/`/aa=` or fail
        // to parse as an unclosed quote/subshell, so safe-chains asks on all of them).
        let joined = mangled.replace("\\\n", "");
        let sets_a_variable = after == "="
            && matches!(before, "" | " " | ";")
            && joined.chars().all(|c| c.is_ascii_alphabetic());
        prop_assume!(!sets_a_variable);
        // `a()a=`, ` a()a=`, `;a()a=`, `:a()a=`, and `/a()a=` define a function whose body is the
        // assignment `a=` in zsh and are syntax errors in sh and bash. The blocked name is split
        // between the function's name and its body, so no shell ever runs it.
        let defines_a_function = matches!(before, "" | " " | ";" | ":" | "/")
            && after == "="
            && joined.split_once("()").is_some_and(|(head, body)| {
                !head.is_empty() && head.chars().chain(body.chars()).all(|c| c.is_ascii_alphabetic())
            });
        prop_assume!(!defines_a_function);
        let inner = format!("{before}{mangled}{after}");
        let line = format!("env sh -c {}", shell_words::quote(&inner));
        let block = format!("[[command]]\nname = \"{name}\"\ndeny = true\n\n");
        prop_assert!(approved(&entries(), &line), "control failed for {line:?}");
        prop_assert!(!approved(&(entries() + &block), &line), "approved blocked {name:?} in {line:?}");
    }

    #[test]
    fn ordinary_lines_without_the_blocked_letters_in_order_never_ask_for_the_block(
        name in "[a-z]{3,6}",
        tool in prop::sample::select(ORDINARY_TOOLS),
        arg1 in prop::sample::select(ORDINARY_ARGS),
        arg2 in prop::sample::select(ORDINARY_ARGS),
        (prefix, suffix) in prop::sample::select(HARMLESS_NEIGHBORS),
    ) {
        prop_assume!(crate::registry::spec_by_name(&name).is_none());
        let dir = clean_folder();
        let line = format!("{prefix}env {tool} {arg1} {arg2}{suffix}");
        prop_assume!(!has_letters_in_order(&line, &name));
        let block = format!("[[command]]\nname = \"{name}\"\ndeny = true\n\n");
        prop_assert!(approved_in(dir.path(), &entries(), &line), "control failed for {line:?}");
        prop_assert!(approved_in(dir.path(), &(entries() + &block), &line), "blocked {name:?} made ordinary line ask: {line:?}");
    }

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

    #[test]
    fn wrapped_punctuation_quoting_and_escapes_never_reach_a_blocked_name(
        wrapper in prop::sample::select(WRAPPED_FORMS),
        prefix in prop::sample::select(&["", "nice ", "env ", "nice env "]),
        spelled in prop::sample::select(SPELLINGS),
    ) {
        prop_assume!(!(wrapper.starts_with("env -S") && matches!(spelled, "\\rm" | "r\\m" | "r\\\nm")));
        let line = format!("{prefix}{}", wrapper.replace("{NAME}", spelled));
        prop_assert!(!approved(&(entries() + RM), &line), "{line:?}");
    }

    #[test]
    fn every_skippable_neighbor_has_no_way_to_write_a_file_in_the_registry(idx in 0usize..1024) {
        let list = super::block_reach::skippable_neighbor_commands();
        prop_assert!(!list.is_empty());
        let name = list[idx % list.len()];
        prop_assert!(
            !crate::registry::tests::command_can_write(name),
            "skippable neighbor `{name}` can write a file according to the registry"
        );
    }

    #[test]
    fn apfs_folded_spellings_of_a_blocked_name_always_ask(
        name in "[a-z]{1,3}(s|k|fi)[a-z]{1,2}",
        use_path in any::<bool>(),
    ) {
        prop_assume!(crate::registry::spec_by_name(&name).is_none());
        let folded = name
            .replacen("fi", "\u{FB01}", 1)
            .replacen('s', "\u{017F}", 1)
            .replacen('k', "\u{212A}", 1);
        let cmd = if use_path { format!("/bin/{folded}") } else { folded };
        let line = format!("env {cmd} x");
        let block = format!("[[command]]\nname = \"{name}\"\ndeny = true\n\n");
        prop_assert!(approved(&entries(), &line), "control failed for {line:?}");
        prop_assert!(!approved(&(entries() + &block), &line), "approved folded {name:?} in {line:?}");
    }
}
