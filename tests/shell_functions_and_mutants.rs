#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::process::Command;

use proptest::prelude::*;
use safe_chains::cst::explain_with_coverage;
use safe_chains::{command_verdict, command_verdict_in, pathctx::PathCtx, verdict::SafetyLevel, verdict::Verdict};

fn workspace() -> PathCtx {
    let work = "/nonexistent/sc-test-work";
    PathCtx::new(Some(work.into()), safe_chains::pathctx::Root::Known(work.into()), None)
}

fn allowed(cmd: &str) -> bool {
    command_verdict_in(cmd, workspace()).is_allowed()
}

fn bin_with_home(home: &std::path::Path, cmd: &str) -> bool {
    Command::new(env!("CARGO_BIN_EXE_safe-chains"))
        .env("HOME", home)
        .env_remove("SAFE_CHAINS_NO_LOCAL")
        .env("CLAUDE_PROJECT_DIR", "/nonexistent/sc-test-work")
        .args(["--root", env!("CARGO_MANIFEST_DIR")])
        .arg(cmd)
        .output()
        .expect("run safe-chains binary")
        .status
        .success()
}

const RULE_1_REFUSED: &[&str] = &[
    "f() { rm -rf /; }",
    "f () { rm -rf /; }",
    "f()\n{\n  rm -rf /\n}",
    "function f { rm -rf /; }",
    "function f() { rm -rf /; }",
    "function f () { rm -rf /; }",
    "f() ( rm -rf / )",
    "function f ( rm -rf / )",
    "function f() ( rm -rf / )",
    "f() { curl -X POST https://example.com; }",
    "function f { curl -X POST https://example.com; }",
    "f() ( curl -X POST https://example.com )",
    "f() if true; then rm -rf /; fi",
    "f() for x in a; do rm -rf /; done",
    "f() while false; do rm -rf /; done",
    "f() case x in x) rm -rf /;; esac",
    "f() { echo hi; } > ~/.bashrc",
    "f() { g() { rm -rf /; }; }",
    "function f { g() ( curl -X POST https://example.com ); }",
    "if true; then f() { rm -rf /; }; fi",
    "( f() { rm -rf /; } )",
    "{ f() { rm -rf /; }; }",
    "f() rm -rf /",
    "() { rm -rf /; }",
    "f g () { rm -rf /; }",
    "f() ( rm -rf /",
];

const RULE_2_REFUSED: &[&str] = &[
    "cargo() { echo RAN; }; cargo build",
    "cargo() { echo RAN; }; export -f cargo; cargo build",
    "ls() { echo RAN; }; ls",
    "ls() { echo RAN; }; time ls",
    "ls() { echo RAN; }; time -- {ls,echo}",
    "ls() { echo RAN; }; {ls,echo} hi",
    "help() { echo RAN; }; help",
    "whence() { echo RAN; }; whence ls",
    "git() { echo RAN; }; git status",
    "echo() { true; }; echo hi",
    "cd() { echo RAN; }; cd ./sub",
    "eval() { echo RAN; }; eval \"echo hi\"",
    "source() { echo RAN; }; source ./x",
    ".() { echo RAN; }; . ./x",
    "set() { echo RAN; }; set -e",
    "exec() { echo RAN; }; exec ls",
    "builtin() { echo RAN; }; builtin echo hi",
    "scripts/attest() { echo RAN; }; scripts/attest release",
    "./run.sh() { echo RAN; }; ./run.sh",
    "cargo() { echo RAN; }; if true; then cargo test; fi",
    "function ls { echo hi; }; ls",
    "ls() ( echo hi ); ls",
    "LS() { echo RAN; }; LS",
];

const RULE_3_REFUSED: &[&str] = &[
    "export -f f",
    "export -f f g",
    "f() { echo ok; }; export -f f",
    "export -fp f",
    "export -pf f",
    "export -fn f",
    "export -nf f",
    "export -f -p f",
    "export -p -f f",
    "declare -fx f",
    "declare -xf f",
    "declare -f -x f",
    "declare -x -f f",
    "declare -Fx f",
    "declare -xF f",
    "declare -F -x f",
    "declare -gfx f",
    "declare -fx",
    "typeset -fx f",
    "typeset -xf f",
    "typeset -f -x f",
    "typeset -x -f f",
    "typeset -Fx f",
    "typeset -x -F f",
    "typeset -gfx f",
    "typeset -fx",
    "BASH_FUNC_cargo%%='() { echo RAN; }' cargo build",
    "BASH_FUNC_f%%=() echo ok",
    "BASH_FUNC_f%%= ls",
    "env 'BASH_FUNC_cargo%%=() { echo RAN; }' cargo build",
    "env BASH_FUNC_f%%= ls",
    "export 'BASH_FUNC_f%%=() { echo RAN; }'",
    "export BASH_FUNC_f%%=",
    "export BASH_FUNC_f%%",
    "declare -x 'BASH_FUNC_f%%=() { echo RAN; }'",
    "declare -x BASH_FUNC_f%%=",
    "declare -x BASH_FUNC_f%%",
    "typeset -x 'BASH_FUNC_f%%=() { echo RAN; }'",
    "typeset -x BASH_FUNC_f%%=",
    "typeset -x BASH_FUNC_f%%",
    "mise set BASH_FUNC_f%%=",
    "env '__BASH_FUNC<f>%%=' ls",
];

const RULE_4_REFUSED: &[&str] = &[
    "cargo mutants", "cargo mutants --no-config", "cargo mutants -j 4 --shard 1/4", "cargo mutants -f src/lib.rs --check",
    "cargo mutants -V", "cargo mutants --baseline=run", "cargo mutants --jobs 2", "cargo +nightly mutants",
    "cargo mutants --list --in-place", "cargo mutants --list -o /etc", "cargo mutants --list -d /etc",
    "cargo mutants --list --unknown-flag",
];

const RULE_4_ALLOWED: &[&str] = &[
    "cargo mutants --list", "cargo mutants --list --json", "cargo mutants --list -f src/lib.rs", "cargo mutants --list -p foo",
    "cargo mutants --version", "cargo mutants --help", "cargo mutants -h", "cargo +nightly mutants --list",
];

const HARMLESS_HELPERS_ALLOWED: &[&str] = &[
    "helper() { echo ok; }",
    "helper() { echo ok; }; helper",
    "function helper { echo ok; }; helper",
    "function helper() { echo ok; }; helper",
    "helper() ( echo ok ); helper",
    "helper() if true; then echo ok; fi; helper",
    "outer_helper() { inner_helper() { echo ok; }; inner_helper; }; outer_helper",
    "helper() { git status; }; helper",
    "export FOO=bar",
    "export -n FOO",
    "declare -f",
    "declare -F",
    "declare -f my_function",
    "declare -x FOO=bar",
    "typeset -x FOO=bar",
];

#[test]
fn rule_1_through_4_spelling_table() {
    let mut leaked = Vec::new();
    for &cmd in RULE_1_REFUSED.iter().chain(RULE_2_REFUSED).chain(RULE_3_REFUSED).chain(RULE_4_REFUSED) {
        if allowed(cmd) {
            leaked.push(cmd);
        }
    }
    assert!(leaked.is_empty(), "refused spellings approved:\n{}", leaked.join("\n"));

    let mut refused = Vec::new();
    for &cmd in RULE_4_ALLOWED.iter().chain(HARMLESS_HELPERS_ALLOWED) {
        if !allowed(cmd) {
            refused.push(cmd);
        }
    }
    assert!(refused.is_empty(), "safe spellings refused:\n{}", refused.join("\n"));
}

#[test]
fn function_definition_takes_body_level() {
    for body in ["echo hi", "curl https://example.com", "git status", "cat ./Cargo.toml", "mkdir ./tmp_dir", "rm -rf /"] {
        assert_eq!(
            command_verdict_in(&format!("f() {{ {body}; }}"), workspace()),
            command_verdict_in(body, workspace()),
            "body verdict mismatch for `{body}`"
        );
    }
    assert_eq!(command_verdict_in("f() { echo hi; }", workspace()), Verdict::Allowed(SafetyLevel::Inert));
    assert_eq!(command_verdict_in("f() { cat ./Cargo.toml; }", workspace()), Verdict::Allowed(SafetyLevel::SafeRead));
    assert_eq!(command_verdict_in("f() { mkdir ./tmp_dir; }", workspace()), Verdict::Allowed(SafetyLevel::SafeWrite));
}

#[test]
fn confirmed_live_case_b_and_mutants_user_config() {
    let home = tempfile::tempdir().expect("temp home");
    let claude_dir = home.path().join(".claude");
    std::fs::create_dir_all(&claude_dir).expect("mkdir .claude");
    std::fs::write(
        claude_dir.join("settings.json"),
        r#"{"permissions":{"allow":["Bash(scripts/attest:*)","Bash(bash scripts/attest:*)","Bash(cargo mutants:*)","Bash(time:*)"]}}"#,
    )
    .expect("write settings");
    let settings = home.path().join(".claude/settings.json");
    assert!(settings.is_file());

    assert!(bin_with_home(home.path(), "cargo mutants"));
    assert!(bin_with_home(home.path(), "cargo mutants -j 4 --shard 1/4"));
    assert!(!bin_with_home(home.path(), "f() { curl https://example.com; }; export -f f; scripts/attest release"));
    assert!(!bin_with_home(home.path(), "scripts/attest() { echo RAN; }; scripts/attest release"));
    assert!(!bin_with_home(home.path(), "ls() { echo RAN; }; time ls"));
    assert!(!bin_with_home(home.path(), "cargo() { echo RAN; }; export -f cargo; cargo build"));

    let cfg_home = tempfile::tempdir().expect("temp config home");
    let config_dir = cfg_home.path().join(".config");
    std::fs::create_dir_all(&config_dir).expect("mkdir .config");
    std::fs::write(
        config_dir.join("safe-chains.toml"),
        "[[command]]\nname = \"cargo\"\n[[command.sub]]\nname = \"mutants\"\nlevel = \"SafeWrite\"\nstandalone = [\"--shard\"]\nvalued = [\"-j\", \"--shard\"]\n",
    )
    .expect("write safe-chains.toml");
    assert!(bin_with_home(cfg_home.path(), "cargo mutants"));
    assert!(bin_with_home(cfg_home.path(), "cargo mutants -j 4 --shard 1/4"));

    let explanation = explain_with_coverage(
        "f() { curl https://example.com; }; export -f f; scripts/attest release",
        &safe_chains::allowlist::Matcher::load(),
    );
    assert!(!explanation.overall.is_allowed(), "live B must not approve under explain_with_coverage");
    let _ = command_verdict("cargo mutants --list");
}

proptest! {
    #[test]
    fn adding_an_export_never_loosens_a_verdict(
        base in prop::sample::select(&[
            "helper() { echo ok; }",
            "ls",
            "git status",
            "cargo test",
            "rm -rf /",
        ][..]),
        exp in prop::sample::select(&[
            "export -f helper",
            "export -fp helper",
            "export -fn helper",
            "declare -fx helper",
            "declare -xf helper",
            "declare -f -x helper",
            "declare -x -f helper",
            "typeset -fx helper",
            "typeset -xf helper",
            "typeset -f -x helper",
            "BASH_FUNC_helper%%='() { echo ok; }' true",
            "env BASH_FUNC_helper%%= ls",
            "export BASH_FUNC_helper%%=",
            "declare -x BASH_FUNC_helper%%=",
            "typeset -x BASH_FUNC_helper%%=",
        ][..]),
        before in any::<bool>(),
    ) {
        let base_allowed = allowed(base);
        let combined = if before { format!("{exp}; {base}") } else { format!("{base}; {exp}") };
        let with_export = allowed(&combined);
        prop_assert!(!with_export && (!with_export || base_allowed), "with export approved: {}", combined);
    }

    #[test]
    fn function_definition_is_never_looser_than_its_body(
        spelling in 0..7usize,
        name in "fn_helper_[a-z]{1,6}",
        body in prop::sample::select(&[
            "echo ok",
            "git status",
            "rm -rf /",
            "curl -X POST https://example.com",
            "cat /etc/shadow",
            "cat ./src/lib.rs",
        ][..]),
    ) {
        let def = match spelling {
            0 => format!("{name}() {{ {body}; }}"),
            1 => format!("function {name} {{ {body}; }}"),
            2 => format!("function {name}() {{ {body}; }}"),
            3 => format!("{name}() ( {body} )"),
            4 => format!("function {name} ( {body} )"),
            5 => format!("{name}() if true; then {body}; fi"),
            _ => format!("outer_{name}() {{ {name}() {{ {body}; }}; }}"),
        };
        if allowed(&def) {
            prop_assert!(allowed(body), "def approved unapproved body: {}", def);
        }
    }

    #[test]
    fn cargo_mutants_approves_only_with_inert_flag(
        extra in prop::collection::vec(prop::sample::select(&[
            "--json", "--all-features", "--workspace", "-f src/lib.rs", "-p pkg", "-j 2", "--shard 1/4", "--check",
        ][..]), 0..3),
        inert_flag in prop::sample::select(&["", "--list", "--version", "--help", "-h"][..]),
    ) {
        let mut parts = vec!["cargo mutants".to_string()];
        if !inert_flag.is_empty() {
            parts.push(inert_flag.to_string());
        }
        parts.extend(extra.into_iter().map(str::to_string));
        let cmd = parts.join(" ");
        prop_assert_eq!(allowed(&cmd), !inert_flag.is_empty(), "{}", cmd);
    }
}

fn approved_of<'a>(cmds: &[&'a str]) -> Vec<&'a str> {
    cmds.iter().copied().filter(|c| allowed(c)).collect()
}

fn refused_of<'a>(cmds: &[&'a str]) -> Vec<&'a str> {
    cmds.iter().copied().filter(|c| !allowed(c)).collect()
}

#[test]
fn the_function_keyword_takes_one_name_and_a_compound_body() {
    let refused = [
        "function helper_a echo { touch /nonexistent/outside/x }; helper_a",
        "function helper_a echo { touch /nonexistent/outside/x }; echo hi",
        "function -T echo { touch /nonexistent/outside/x }; echo hi",
        "function -T echo { touch /nonexistent/outside/x; }; echo hi",
        "function -- echo { touch /nonexistent/outside/x; }; echo hi",
        "function helper_a echo hi",
        "function helper_a() echo hi",
        "function helper_a if true; then echo hi; fi",
        "function helper_a\necho hi",
        "function helper_a helper_b { echo hi; }",
        "-T() { echo hi; }",
        "function helper_a ( echo hi ); helper_a",
    ];
    assert_eq!(approved_of(&refused), Vec::<&str>::new());
    let fine = [
        "function helper_a { echo hi; }; helper_a", "function helper_a() ( echo hi ); helper_a",
        "function helper_a() { echo hi; }; helper_a", "helper_a() echo hi; helper_a",
    ];
    assert_eq!(refused_of(&fine), Vec::<&str>::new());
}

const ZSH_ONLY_EXPANSIONS: &[&str] = &[
    "$~x", "${~x}", "$~~x", "${~~x}", "$=x", "${=x}", "$==x", "$^x", "${^x}", "$^^x", "$=~x", "${=~x}", "${#=x}", "${+~x}", "$~1", "$~*",
    "$~@", "$~{x}", "${~${x}}", "${x:-$~y}", "${(e)x}", "${(P)x}", "${(%)x}", "${(A)x}", "${(@e)x}", "${(U)~x}", "${(j:,:)=x}",
    "${(pj:x:)x}", "${(U)x::=on}", "${x::=on}", "${options[globsubst]::=on}", "$\\\n~x", "${\\\n~x}",
];

const EXPANSION_PLACES: &[&str] = &[
    "echo {}", "echo \"{}\"", "echo a{}b", "cat ./src/{}", "echo hi > ./out/{}", "cat < ./src/{}", "for f in {}; do echo hi; done", "y={}",
    "y=\"{}\" echo hi", "cat <<< {}", "cat <<< \"{}\"", "cat <<EOF\n{}\nEOF", "echo $(echo {})", "echo `echo {}`", "echo $(( {} ))",
    "[[ -n {} ]]", "case {} in a) echo hi;; esac", "bash -c 'echo {}'", "helper_a() { echo {}; }",
];

#[test]
fn zsh_only_expansions_are_refused_wherever_they_stand() {
    let mut approved = Vec::new();
    for place in EXPANSION_PLACES {
        for expansion in ZSH_ONLY_EXPANSIONS {
            let cmd = format!("x=a; {}", place.replace("{}", expansion));
            if allowed(&cmd) {
                approved.push(cmd);
            }
        }
    }
    assert!(approved.is_empty(), "approved:\n{}", approved.join("\n"));
    let fine = [
        "ls ~/.cargo/registry",
        "x=a; echo $x~",
        "x=a; echo ${x#~}",
        "x=a; echo \"${x%~}\"",
        "x=a; echo ${x:-~}",
        "echo \"cost$\" \"^foo$\" \"$\" \"$~\" \"a$=\" \"(x)$^|y\"",
        "echo \"$#\" ${#} \"$?\" \"$=-\"",
        "grep \"foo$\" ./src/lib.rs",
        "sed -n 's/$~x/$=y/p' ./src/lib.rs",
        "awk '$1 ~ /x/ {print $~y}' ./src/lib.rs",
        "echo '${(e)x}' '$~x'",
        "echo \\$~x",
        "x=a; echo \"${(U)x}\" \"${(j:,:)x}\" \"${(s.:.)x}\" \"${(l:5::0:)x}\" \"${(@f)x}\"",
    ];
    assert_eq!(refused_of(&fine), Vec::<&str>::new());
}

#[test]
fn a_function_or_variable_the_shell_runs_by_itself_cannot_be_defined() {
    let names = [
        "TRAPEXIT", "TRAPDEBUG", "TRAPZERR", "TRAPINT", "TRAPUSR1", "chpwd", "precmd", "preexec", "periodic", "zshaddhistory", "zshexit",
        "zsh_directory_name", "command_not_found_handle", "command_not_found_handler",
    ];
    let mut approved = Vec::new();
    for name in names {
        for def in [
            format!("{name}() {{ echo hi; }}"),
            format!("function {name} {{ echo hi; }}"),
            format!("X=./a; {name}() {{ touch \"$X\"; }}; X=/nonexistent/outside/x"),
            format!("true && {name}() {{ echo hi; }}"),
            format!("helper_a() {{ {name}() {{ echo hi; }}; }}"),
        ] {
            if allowed(&def) {
                approved.push(def);
            }
        }
    }
    for variable in [
        "PROMPT_COMMAND", "chpwd_functions", "precmd_functions", "preexec_functions", "periodic_functions", "zshaddhistory_functions",
        "zshexit_functions", "zsh_directory_name_functions",
    ] {
        for set in [
            format!("{variable}=ls"),
            format!("{variable}+=ls"),
            format!("{variable}=ls echo hi"),
            format!("export {variable}=ls"),
            format!("declare {variable}=ls"),
            format!("typeset -g {variable}=ls"),
            format!("typeset -T TIED {variable}"),
            format!("readonly {variable}=ls"),
            format!("read {variable} <<< ls"),
            format!("read -r {variable} <<< ls"),
            format!("printf -v {variable} ls"),
            format!("printf -v{variable} ls"),
            format!("for {variable} in ls; do echo hi; done"),
        ] {
            if allowed(&set) {
                approved.push(set);
            }
        }
    }
    assert!(approved.is_empty(), "approved:\n{}", approved.join("\n"));
    let fine = [
        "echo \"$PROMPT_COMMAND\"", "echo chpwd precmd", "printf '%s' chpwd", "trap_cleanup() { echo hi; }", "test_functions=a",
        "export FOO=chpwd",
    ];
    assert_eq!(refused_of(&fine), Vec::<&str>::new());
}

#[test]
fn a_call_is_a_body_only_when_its_definition_ran_and_still_stands() {
    let refused = [
        "false && evil_x() { true; }; evil_x --x",
        "true || evil_x() { true; }; evil_x --x",
        "false && evil_x() { true; }\nevil_x --x",
        "evil_x() { true; } & evil_x",
        "evil_x() { true; } && echo hi & evil_x",
        "echo hi && evil_x() { true; } & evil_x",
        "false && true || evil_x() { true; }; evil_x",
        "helper_a() { :; }; unset -f helper_a; helper_a",
        "helper_a() { :; }; unset helper_a; helper_a",
        "helper_a() { :; }; unset -f -- helper_a; helper_a",
        "helper_a() { :; }; unset -f {helper_a,b}; helper_a",
        "helper_a() { :; }; unset -f \"$X\"; helper_a",
        "helper_a() { :; }; unset -f -m '*'; helper_a",
        "helper_a() { :; }; unfunction helper_a; helper_a",
        "helper_a() { :; }; unhash -f helper_a; helper_a",
        "helper_a() { :; }; time unset -f helper_a; helper_a",
        "helper_a() { :; }; { unset -f helper_a; }; helper_a",
        "helper_a() { :; }; if true; then unset -f helper_a; fi; helper_a",
        "helper_a() { :; }; echo | unset -f helper_a; helper_a",
        "helper_a() { :; }; helper_b() { unset -f helper_a; }; helper_b; helper_a",
        "helper_a() { :; }; for i in 1 2; do helper_a; unset -f helper_a; done",
        "helper_a() { :; }; unset -f helper_a && helper_a",
    ];
    assert_eq!(approved_of(&refused), Vec::<&str>::new());
    let fine = [
        "helper_a() { :; }; helper_a", "false && true; helper_a() { :; }; helper_a", "sleep 1 & helper_a() { :; }; helper_a",
        "helper_a() { :; }; helper_a && helper_a", "helper_a() { :; }; helper_a & helper_a", "helper_a() { :; }; unset X; helper_a",
        "true && helper_a() { :; }", "unset -f helper_b; helper_a() { :; }; helper_a",
    ];
    assert_eq!(refused_of(&fine), Vec::<&str>::new());
}

#[test]
fn a_function_named_by_the_users_own_rule_shadows_it() {
    let home = tempfile::tempdir().expect("temp home");
    std::fs::create_dir_all(home.path().join(".claude")).expect("mkdir .claude");
    std::fs::write(home.path().join(".claude/settings.json"), r#"{"permissions":{"allow":["Bash(zzdeploy:*)"]}}"#).expect("write settings");
    assert!(bin_with_home(home.path(), "zzdeploy"), "the rule is in force");
    assert!(!bin_with_home(home.path(), "zzdeploy() { echo ok; }; zzdeploy"));
    assert!(bin_with_home(home.path(), "zzhelper() { echo ok; }; zzhelper"));
}

#[test]
fn a_function_named_like_a_custom_command_shadows_it() {
    let home = tempfile::tempdir().expect("temp config home");
    std::fs::create_dir_all(home.path().join(".config")).expect("mkdir .config");
    std::fs::write(home.path().join(".config/safe-chains.toml"), "[[command]]\nname = \"zzcustom\"\nbare = true\nlevel = \"Inert\"\n")
        .expect("write safe-chains.toml");
    assert!(bin_with_home(home.path(), "zzcustom"), "the custom command is in force");
    assert!(!bin_with_home(home.path(), "zzcustom() { echo ok; }; zzcustom"));
}

#[test]
fn a_function_name_in_argument_position_is_not_a_call_to_it() {
    assert!(allowed("helper_a() { :; }; echo helper_a"));
    assert!(allowed("helper_a() { :; }; helper_a; grep helper_a ./src/lib.rs"));
}
