//! A `deny` stops its command inside everything that runs commands, and nothing else that shares
//! its name.

use proptest::prelude::*;

use super::deny_reach::is_denied;
use crate::parse::Token;
use crate::registry::{with_test_commands, with_test_layers};

const ANY_WORDS: &str = "tolerate_unknown_short = true\ntolerate_unknown_long = true\n";

fn entry(name: &str) -> String {
    format!("[[command]]\nname = \"{name}\"\n{ANY_WORDS}\n")
}

fn deny(name: &str) -> String {
    format!("[[command]]\nname = \"{name}\"\ndeny = true\n\n")
}

fn approved(rules: &str, line: &str) -> bool {
    with_test_commands(rules, || crate::is_safe_command(line))
}

fn denied(rules: &str, line: &str) -> bool {
    let tokens: Vec<Token> = shell_words::split(line).expect("a line of plain words").into_iter().map(Token::from_raw).collect();
    with_test_commands(rules, || is_denied(&tokens))
}

/// Lines that reach `rm x` through code that hands words on, under the file holding that code.
const HANDLERS: &[(&str, &[&str])] = &[
    ("handlers/mod.rs", &["leaks --atExit -- rm x", "gotestsum --raw-command -- rm x"]),
    ("handlers/fd.rs", &["fd -x rm x", "fd . -X rm x", "fd --made-up -x rm x"]),
    (
        "handlers/shell.rs",
        &[
            "bash -c 'rm x'", "sh -c 'ls; rm x'", "zsh -lc 'ls && rm x'", "dash -c 'ls | rm x'", "ksh -c 'echo $(rm x)'",
            "bash --rcfile y -c 'rm x'", "bash -o errexit -c 'rm x'", "bash -c 'rm x' name word", "fish --command='rm x'", "xargs rm",
            "xargs -0 -n 1 rm x", "xargs -I{} rm {}", "xargs --made-up rm x",
        ],
    ),
    (
        "handlers/coreutils/find.rs",
        &[
            "find . -exec rm x ';'", "find . -execdir rm x +", "find . -ok rm x ';'", "find . -okdir rm x ';'",
            "find . -made-up -exec rm x ';'", "find . -exec ls ';' -exec rm x ';'", "find . -exec cat ../{} ';' -exec rm x ';'",
            "find . -name -exec -exec rm x ';'",
        ],
    ),
    ("handlers/perl/alarm.rs", &["perl -e 'alarm 5; exec @ARGV' rm x"]),
    ("handlers/system/tmux.rs", &["tmux new-session -d 'rm x'", "tmux run-shell 'rm x'", "tmux if-shell true 'rm x'"]),
    ("handlers/system/tmux_keys.rs", &["tmux send-keys 'rm x' Enter"]),
    ("handlers/node/mod.rs", &["npx rm x", "npx rm@1 x"]),
    ("handlers/ruby/bundle.rs", &["bundle exec rm x"]),
    (
        "handlers/wrappers.rs",
        &[
            "env rm x", "env -i A=b rm x", "env -u A rm x", "env -S 'rm x'", "env --made-up rm x", "command rm x", "command -p rm x",
            "hyperfine 'rm x'", "hyperfine --prepare 'rm x' ls",
        ],
    ),
    (
        "engine/resolve.rs",
        &[
            "sudo rm x", "sudo -u root rm x", "sudo -n -- rm x", "/usr/bin/sudo rm x", "sudo A=b rm x", "sudo --made-up rm x",
            "sudo -s rm x", "doas rm x", "doas -u root rm x",
        ],
    ),
    ("cst/deny_reach.rs", &["eval rm x", "eval 'ls; rm x'"]),
];

/// Files whose call judges a line of the tool's own instead of one it was given.
const JUDGES_ITS_OWN_LINE: &[(&str, &str)] = &[("handlers/magick.rs", "`magick a b` is `convert a b`")];

fn first_word(line: &str) -> &str {
    let word = line.split(' ').next().unwrap_or(line);
    word.rsplit('/').next().unwrap_or(word)
}

fn every_wrapper() -> Vec<(String, String)> {
    let by_hand = HANDLERS
        .iter()
        .flat_map(|(_, lines)| lines.iter().map(|line| (first_word(line).to_string(), line.to_string())));
    crate::registry::wrapped_samples("rm x").into_iter().chain(by_hand).collect()
}

/// The table: every wrapper safe-chains knows, under an entry that approves any words for it.
#[test]
fn a_denied_command_is_refused_inside_every_wrapper() {
    let wrappers = every_wrapper();
    assert!(wrappers.len() > 60, "only {} wrappers were found", wrappers.len());
    let mut wrong = Vec::new();
    for (name, line) in &wrappers {
        for rules in [entry(name) + &deny("rm"), deny("rm")] {
            if approved(&rules, line) || !denied(&rules, line) {
                wrong.push(format!("not refused: {line}"));
            }
        }
        // The same line without the deny is the entry's to approve, so the deny is what refused it.
        if name != "eval" && !approved(&entry(name), line) {
            wrong.push(format!("no control: {line}"));
        }
        if denied(&(entry(name) + &deny("zzother")), line) {
            wrong.push(format!("refused for another deny: {line}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A new handler that runs a command has to join the table.
#[test]
fn every_handler_that_judges_a_command_is_in_the_table() {
    fn visit(dir: &std::path::Path, root: &std::path::Path, out: &mut Vec<String>) {
        for item in std::fs::read_dir(dir).expect("src is readable") {
            let path = item.expect("entry").path();
            if path.is_dir() {
                visit(&path, root, out);
                continue;
            }
            let shown = path.strip_prefix(root).expect("under src").to_string_lossy().replace('\\', "/");
            let source = std::fs::read_to_string(&path).unwrap_or_default();
            let code = source.split("#[cfg(test)]\nmod ").next().unwrap_or_default();
            if !shown.ends_with("_tests.rs") && (code.contains("argv_verdict(") || code.contains("command_verdict(")) {
                out.push(shown);
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    visit(&root.join("handlers"), &root, &mut found);
    let listed = |file: &String| HANDLERS.iter().any(|(at, _)| at == file) || JUDGES_ITS_OWN_LINE.iter().any(|(at, _)| at == file);
    let missing: Vec<&String> = found.iter().filter(|file| !listed(file)).collect();
    assert!(found.len() > 8, "{found:?}");
    assert!(missing.is_empty(), "add a line for each to HANDLERS: {missing:?}");
}

/// `xcrun actool` is `actool`, unlike `git rm` below.
#[test]
fn a_deny_reaches_a_subcommand_that_runs_the_command_of_its_name() {
    let lines = crate::registry::subcommands_that_run_by_name();
    assert!(lines.len() > 5, "only {} subcommands were found", lines.len());
    let wrong: Vec<String> = lines
        .iter()
        .filter(|(name, sub)| !denied(&(entry(name) + &deny(sub)), &format!("{name} {sub} x")))
        .map(|(name, sub)| format!("{name} {sub} x"))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// `git rm` is git's own command, whatever a deny says about `rm`.
#[test]
fn a_subcommand_that_shares_a_name_with_a_denied_command_is_not_that_command() {
    let mut lines = crate::registry::subcommands_named_like_a_command();
    lines.extend([("git", "rm"), ("docker", "rm"), ("podman", "rm")].map(|(name, sub)| (name.to_string(), sub.to_string())));
    assert!(lines.len() > 40, "only {} subcommands were found", lines.len());
    let mut wrong = Vec::new();
    for (name, sub) in &lines {
        for line in [format!("{name} {sub} x"), format!("sudo {name} {sub} x"), format!("sh -c '{name} {sub} x'")] {
            if denied(&deny(sub), &line) {
                wrong.push(line);
            }
        }
        let rules = entry(name) + &deny(sub);
        if approved(&entry(name), &format!("{name} {sub}")) && !approved(&rules, &format!("{name} {sub}")) {
            wrong.push(format!("{name} {sub} under an entry"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_denied_name_that_no_command_runs_is_not_refused() {
    let rules = ["sudo", "env", "xargs", "find", "bash", "fd"].map(entry).concat() + &deny("rm");
    for line in [
        "sudo echo rm", "sudo cp rm y", "sudo git rm x", "env rm=1 ls", "env A=rm ls", "xargs echo rm", "find . -name rm", "fd rm",
        "bash -c 'echo rm'", "bash rm", "sudo ls # rm", "sudo cat rm", "command -v rm", "echo $(git rm --help)",
    ] {
        assert!(!denied(&rules, line), "{line}");
    }
    for line in ["sudo echo rm", "env A=rm ls", "xargs echo rm", "find . -name rm", "bash -c 'echo rm'"] {
        assert!(approved(&rules, line), "{line}");
    }
}

#[test]
fn a_deny_on_a_subcommand_reaches_through_a_wrapper_too() {
    let rules = entry("sudo") + "[[command]]\nname = \"git\"\n[[command.sub]]\nname = \"push\"\ndeny = true\n";
    for line in ["git push", "sudo git push", "sudo env git push origin", "timeout 5 git push"] {
        assert!(!approved(&rules, line), "{line}");
        assert!(denied(&rules, line), "{line}");
    }
    assert!(approved(&rules, "sudo git status"));
    assert!(!denied(&rules, "sudo git log push"));
}

/// An entry that is itself a wrapper is read as it says.
#[test]
fn a_deny_reaches_into_a_wrapper_an_entry_describes() {
    let rules = "[[command]]\nname = \"zzrun\"\n[command.wrapper]\nstandalone = [\"--quiet\"]\n\n".to_string() + &deny("rm");
    assert!(approved(&rules, "zzrun --quiet ls"));
    for line in ["zzrun rm x", "zzrun --quiet rm x", "sudo zzrun rm x"] {
        assert!(denied(&rules, line), "{line}");
    }
}

/// A command whose name is only known when it runs may be the denied one.
#[test]
fn a_wrapped_command_nobody_can_name_is_refused_beside_a_deny() {
    let rules = entry("sudo") + &deny("rm");
    for line in ["sudo $UNKNOWN x", "sudo $(cat y) x", "sudo sh -c \"$UNKNOWN x\"", "sudo sh -c 'ls ('"] {
        assert!(!approved(&rules, line), "{line}");
        if !line.contains('(') {
            assert!(approved(&entry("sudo"), line), "control: {line}");
        }
    }
}

fn last_command(line: &str) -> &str {
    line.trim_start_matches("ls | ")
}

/// Whether the person's agent settings, allowing every command, approve this one.
fn covered_by_settings(line: &str) -> bool {
    let script = super::parse(line).expect("parses");
    crate::allowlist::is_cmd_covered(&script.0[0].pipeline.commands[0], &crate::allowlist::Matcher::from_allow_patterns(&["*"]))
}

/// Everything that can say yes to a line, asked about one that holds a denied command.
#[test]
fn a_deny_beats_every_allow() {
    for line in ["rm x", "sudo rm x", "env rm x", "ls | xargs rm", "sh -c 'rm x'"] {
        for (person, project) in [
            (["rm", "sudo", "env", "xargs", "sh"].map(entry).concat() + &deny("rm"), String::new()),
            (deny("rm"), ["rm", "sudo", "env", "xargs", "sh"].map(entry).concat()),
            (["rm", "sudo", "env", "xargs", "sh"].map(entry).concat(), deny("rm")),
        ] {
            with_test_layers(&person, &project, || {
                assert!(!crate::is_safe_command(line), "{line}");
                let last = last_command(line);
                let words: Vec<Token> = shell_words::split(last).expect("words").into_iter().map(Token::from_raw).collect();
                assert!(!crate::registry::is_eval_safe_invocation(&words), "{line}");
                assert!(crate::engine::bridge::explain_profile(&words).is_none(), "{line}");
                assert!(!covered_by_settings(last), "{line} under a settings rule");
            });
            assert!(covered_by_settings(last_command(line)), "control: {line} under a settings rule");
        }
    }
}

const STACK: &[&str] = &["sudo", "env", "timeout 5", "nice", "nohup", "command", "xargs", "sudo -u root", "env A=b"];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn a_deny_reaches_through_any_stack_of_wrappers(
        stack in prop::collection::vec(prop::sample::select(STACK), 1..4),
        covered in prop::sample::select(vec!["sudo", "env", "timeout", "nice", "nohup", "xargs"]),
        shell in any::<bool>(),
    ) {
        let inner = |command: &str| if shell { format!("sh -c '{command}'") } else { command.to_string() };
        let rules = entry(covered) + &deny("rm");
        let line = format!("{} {}", stack.join(" "), inner("rm x"));
        prop_assert!(!approved(&rules, &line), "{line}");
        prop_assert!(denied(&rules, &line), "{line}");
        let other = format!("{} {}", stack.join(" "), inner("git rm x"));
        prop_assert!(!denied(&rules, &other), "{other}");
    }
}
