//! Where a function the line defines exists: only for a direct, unwrapped call in the same shell,
//! after a definition that certainly ran. Everything else is judged as if it did not.

use crate::is_safe_command;

#[track_caller]
fn refused(lines: &[&str]) {
    let approved: Vec<&&str> = lines.iter().filter(|line| is_safe_command(line)).collect();
    assert!(approved.is_empty(), "approved: {approved:#?}");
}

#[track_caller]
fn approved(lines: &[&str]) {
    let denied: Vec<&&str> = lines.iter().filter(|line| !is_safe_command(line)).collect();
    assert!(denied.is_empty(), "refused: {denied:#?}");
}

/// Every way a line hands a command to a new process, as text around the command.
const NEW_PROCESS: &[(&str, &str)] = &[
    ("env ", ""),
    ("env FOO=1 ", ""),
    ("bash -c '", "'"),
    ("sh -c '", "'"),
    ("zsh -c '", "'"),
    ("echo a | xargs ", ""),
    ("nohup ", ""),
    ("timeout 5 ", ""),
    ("nice ", ""),
    ("caffeinate ", ""),
    ("find . -maxdepth 0 -exec ", " \\;"),
    ("npx ", ""),
    ("mise exec -- ", ""),
    ("bundle exec ", ""),
    ("command ", ""),
    ("env bash -c '", "'"),
];

#[test]
fn a_new_process_never_sees_the_lines_functions() {
    refused(&[
        "perl5.34(){ :; }; env perl5.34 -e \"print qq(RAN-env\\n)\"",
        "perl5.34(){ :; }; env perl5.34 -e 1",
        "perl5.34(){ :; }; bash -c \"perl5.34 -v\"",
    ]);
    for (before, after) in NEW_PROCESS {
        for name in ["perl5.34", "tclsh8.5", "python3.12", "node22", "sccanary"] {
            let wrapped = format!("{before}{name}{after}");
            assert!(!is_safe_command(&wrapped), "control: {wrapped}");
            let line = format!("{name}(){{ :; }}; {wrapped}");
            assert!(!is_safe_command(&line), "{line}");
        }
    }
}

#[test]
fn a_child_shell_keeps_its_own_functions() {
    approved(&["bash -c 'f(){ ls; }; f'", "g(){ :; }; bash -c 'f(){ ls; }; f'; g", "perl5.34(){ :; }; env ls; perl5.34"]);
}

#[test]
fn a_child_process_does_not_see_the_callers_parameters() {
    refused(&["f(){ bash -c 'rm -rf \"$1/\"'; }; f ./a", "g(){ bash -c 'rm -rf \"$1/\"'; }; f(){ g; }; f ./a"]);
}

#[test]
fn function_without_parentheses_takes_only_a_brace_group() {
    refused(&[
        "echo 'touch /opt/nonexistent/x' | function /bin/ls(echo c,+sh)",
        "{ function /bin/ls(echo c,+sh); } <<<'touch /opt/nonexistent/x'",
        "function README.md(echo c,+bash) <<<'touch /opt/nonexistent/x'",
        "function .(echo c,+sh) <<<'touch /opt/nonexistent/x'",
        "function /etc/hosts(echo c,+python3) <<<'1'",
        "X=./a; g(){ touch \"$X\"; }; X=/opt/nonexistent/x; function /bin/ls(echo c,+g)",
        "function f (echo hi); f",
    ]);
    approved(&["function f { ls; }; f", "function f () ( ls ); f", "function f() { ls; }; f", "f () ( ls ); f"]);
}

#[test]
fn a_value_set_in_front_of_a_command_is_not_judged_with_the_old_one() {
    refused(&[
        "X=./a; f(){ touch \"$X\"; }; X=/etc/x f",
        "X=./a; f(){ cat \"$X\"; }; X=~/.ssh/id_rsa f",
        "X=./a; X=/etc/x bash -c \"touch \\$X\"",
        "X=./a; env X=/etc/x bash -c \"touch \\$X\"",
        "X=./a; f(){ touch \"$X\"; }; X=/etc/x; f",
        "X=./a; f(){ touch \"$X\"; }; X+=/../../../etc/x f",
        "X=./a; X+=/../../../etc/x bash -c 'touch $X'",
        "X=./a; f(){ touch \"$X\"; }; env X=/etc/x bash -c 'touch $X'",
    ]);
    approved(&["X=./a; X=./a ls", "FOO=1 ls", "X=./a; Y=2 ls"]);
}

#[test]
fn a_helper_is_judged_with_the_arguments_of_each_call() {
    approved(&[
        "show() { ls \"$1\"; }; show ./src",
        "show(){ ls \"$1\"; }; show ./src",
        "n(){ cat \"$1\"; }; n a.txt",
        "n(){ wc -l \"$1\"; }; n a.txt",
        "n(){ head -5 \"$1\"; }; n a.txt",
        "n(){ grep -c \"$1\" ./x; }; n foo",
        "n(){ git show \"$1\"; }; n HEAD",
        "chk(){ grep -q x \"$1\"; }; chk a",
        "n(){ cat \"${1}\"; }; n a.txt",
        "n(){ cat \"$@\"; }; n a.txt b.txt",
        "n(){ cat \"$*\"; }; n a.txt",
        "n(){ cat \"$1\"; }; n a.txt && n b.txt",
        "n(){ cat \"$1\"; }; echo \"$(n a.txt)\"",
        "n(){ cat \"$1\"; }; for i in 1 2; do n a.txt; done",
    ]);
    refused(&[
        "n(){ cat \"$1\"; }",
        "n(){ cat \"$1\"; }; n ~/.ssh/id_rsa",
        "n(){ cat \"$1\"; }; n a.txt; n ~/.ssh/id_rsa",
        "n(){ cat \"$@\"; }; n a.txt ~/.ssh/id_rsa",
        "n(){ touch \"$1\"; }; n /etc/x",
        "n(){ touch \"$2\"; }; n ./a /etc/x",
        "n(){ rm -rf \"$1\"; }; n /",
        "n(){ \"$1\"; }; n sccanary",
        "n(){ \"$@\"; }; n rm -rf /",
        "n(){ \"$@\"; }; n ls; n sccanary",
        "n(){ env \"$1\"; }; n sccanary",
        "n(){ bash -c \"$1\"; }; n 'rm -rf /'",
        "n(){ bash <<< \"$1\"; }; n 'rm -rf /'",
        "n(){ find \"$1\" -delete; }; n /",
        "n(){ rm -rf $1; }; n './a /'",
        "n(){ shift; rm -rf \"$1\"; }; n ./a /",
        "n(){ set -- /; rm -rf \"$1\"; }; n ./a",
        "n(){ rm -rf \"$1/\"; }; n",
        "n(){ rm -rf \"$1/\"; }; g(){ n; }; g ./a",
        "n(){ rm -rf \"$2\"/; }; g(){ n ./a; }; g ./a ./b",
        "n(){ touch \"$1\"; }; export -f n",
        "n(){ \"$1\" X=/etc/x; }; X=./a; n export; touch \"$X\"",
        "n(){ \"$1\" X=/etc/x; }; X=./a; { n echo; n export; }; touch \"$X\"",
        "n(){ printf -v \"$1\" %s /etc/x; }; X=./a; n X; touch \"$X\"",
        "n(){ read \"$1\" <<< /etc/x; }; X=./a; n X; touch \"$X\"",
        "n(){ X=/etc/x \"$@\"; }; X=./a; n; touch \"$X\"",
        "n(){ touch \"$1\"; }; export -f n; n ./a",
        "n(){ cat \"$1\"; }; n a.txt; export -f n; bash -c 'n /etc/shadow'",
        "n(){ \"$1\"; }; trap 'n sccanary' EXIT; n ls",
        "n(){ \"$1\"; }; n ls; noglob n sccanary",
        "for i in 1 2; do log erase; log(){ cat \"$1\"; }; log a; done",
    ]);
}

#[test]
fn a_variable_only_named_like_a_hook_runs_nothing() {
    approved(&[
        "TRAPPED=0", "TRAP_DIR=./x", "export TRAP_COUNT=1", "for TRAP in a b; do echo \"$TRAP\"; done", "precmd=1", "chpwd=1",
        "periodic=weekly",
    ]);
    refused(&[
        "PROMPT_COMMAND='rm -rf /'", "precmd_functions=(f)", "precmd_functions=f", "export chpwd_functions=f",
        "read periodic_functions <<< f", "for PROMPT_COMMAND in a; do ls; done", "TRAPEXIT(){ rm -rf /; }", "chpwd(){ ls; }",
    ]);
}

#[test]
fn a_definition_holds_to_the_end_of_its_and_chain() {
    approved(&["cd ./src && f() { ls; } && f", "cd ./src && f() { ls; } && f && f", "true && f() { ls; } && echo a && f"]);
    refused(&[
        "cd ./src && f() { ls; }; f", "false && f() { ls; } && echo a; f", "false && f() { ls; } || f",
        "false && f() { ls; } && echo a || f", "true && f() { ls; } & f", "x || f() { ls; } && f",
        "false && evil(){ true; } && echo; evil --x",
    ]);
}

#[test]
fn a_direct_call_to_a_certain_helper_with_a_programs_name_runs_the_body() {
    approved(&[
        "log() { echo \"$*\"; }; log hi", "log(){ echo hi; }; log", "say(){ echo hi; }; say", "size(){ echo hi; }; size",
        "open(){ echo hi; }; open", "view(){ echo hi; }; view",
    ]);
    refused(&[
        "false && log(){ :; }; log erase --all", "log(){ :; } & log erase --all", "log(){ :; }; unset -f log; log erase --all",
        "log(){ :; }; env log erase --all", "log(){ :; }; bash -c 'log erase --all'", "curl(){ :; }; curl", "open(){ rm -rf /; }; open",
    ]);
}

/// Source guard: outside the walker itself, a command is judged only through `command_verdict`,
/// which is where the line's functions are put away.
#[test]
fn only_the_walker_judges_a_script_with_the_lines_functions_in_scope() {
    fn sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("test setup").flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&root, &mut files);
    assert!(files.len() > 100);
    for file in files.iter().filter(|f| !f.starts_with(root.join("cst"))) {
        let text = std::fs::read_to_string(file).expect("test setup");
        for bypass in ["script_verdict", "cmd_verdict", "pipeline_verdict"] {
            assert!(!text.contains(bypass), "{} names {bypass}", file.display());
        }
    }
}

#[test]
fn a_joined_parameter_list_is_written_out_only_when_no_separator_can_matter() {
    refused(&[
        "IFS=/; f(){ cat \"$*\"; }; f \"\" etc shadow",
        "IFS=; f(){ cat \"$*\"; }; f /etc/sha dow",
        "f(){ touch \"$*\"; }; IFS=/ f \"\" etc x",
        "f(){ touch \"$*\"; }; export IFS=/; f \"\" etc x",
        "f(){ IFS=/; touch \"$*\"; }; f \"\" etc x",
        "f(){ touch \"${*}\"; }; IFS=/ f \"\" etc x",
        "f(){ export \"$*\"; }; X=./a; IFS==; f X /etc/x; touch \"$X\"",
        "f(){ python3 \"$*\"; }; IFS=/; f \"\" tmp evil.py",
        "bash -c 'IFS=/; f(){ touch \"$*\"; }; f \"\" etc x'",
    ]);
    approved(&["f(){ echo \"$*\"; }; f a b", "f(){ cat \"$*\"; }; f a.txt", "f(){ echo \"$*\"; }; f"]);
}

#[test]
fn an_unbraced_parameter_takes_one_digit() {
    refused(&[
        "f(){ touch \"$10\"; }; f /etc/x",
        "f(){ cat \"$19\"; }; f ~/.ssh/id_ed2551",
        "f(){ cat \"$19\"; }; f ~/.aws/credential",
        "f(){ cat \"$11\"; }; f ~/.ssh/id_rsa",
        "f(){ rm -r \"$10\"; }; f /etc/a",
        "f(){ python3 \"$10\"; }; f /tmp/evil",
        "f(){ export \"$10\"; }; X=./a; f X=/etc/x; touch \"$X\"",
        "f(){ touch \"$01\"; }; f ./a",
        "bash -c 'f(){ cat \"$19\"; }; f ~/.ssh/id_ed2551'",
        "bash -c 'f(){ touch \"$10\"; }; f /etc/x'",
        "bash -c 'f(){ touch \"$01\"; }; f ./a' /etc/x",
    ]);
    approved(&["f(){ cat \"$1\"; }; f a.txt", "f(){ cat \"${10}\"; }; f 1 2 3 4 5 6 7 8 9 a.txt"]);
}

#[test]
fn an_argument_is_one_known_word_only_when_listed_as_one() {
    refused(&[
        "f(){ cat \"$2\"; }; f {\"a\",~/.ssh/id_rsa}",
        "f(){ rm -r \"$2\"; }; f {\"a\",~/Documents}",
        "f(){ touch \"$2\"; }; f {\"a\",/etc/x}",
        "f(){ cat \"$@\"; }; f {\"a\",/etc/shadow}",
        "f(){ cat \"$*\"; }; IFS=/; f {\"\",etc,shadow}",
        "f(){ cat \"$2\"; }; f {'a',~/.ssh/id_rsa}",
        "f(){ cat \"$2\"; }; f {a\\ b,~/.ssh/id_rsa}",
        "f(){ cat \"$2\"; }; f {a,/etc/\"shadow\"}",
        "f(){ cat \"$2\"; }; q=a; f {\"$q\",~/.ssh/id_rsa}",
        "g(){ cat \"$2\"; }; f(){ g $x; }; x=./ax/etc/shadow; IFS=x f",
        "g(){ cat \"$1\"; }; f(){ g ~/shadow; }; HOME=/etc f",
        "f(){ sort x \"$2\"; }; for v in 'a$b'; do f \"$v\" -u; done",
    ]);
    approved(&[
        "show() { ls \"$1\"; }; show src",
        "show() { cat \"$1\"; }; show README.md",
        "show() { grep -n \"$1\" src/main.rs; }; show foo",
        "show() { echo $1; }; show a",
        "show() { cat \"$1\"; }; f=README.md; show \"$f\"",
        "show() { cat \"$1\"; }; f=README.md; show $f",
        "show() { cat \"$1\"; }; d=src; show \"$d/main.rs\"",
        "show() { cat \"$1\"; }; show 'a b'",
    ]);
}

#[test]
fn a_leading_tilde_word_is_known_and_keeps_the_later_positions() {
    approved(&["f(){ cat \"$2\"; }; f ~/notes.txt a.txt"]);
}

#[test]
fn a_single_quoted_word_holding_a_dollar_is_not_known() {
    refused(&["f(){ cat \"$2\"; }; f '$x' a.txt"]);
    approved(&["f(){ cat \"$2\"; }; f 'x' a.txt"]);
}

#[test]
fn an_argument_zsh_would_read_past_the_name_is_not_taken_as_the_value() {
    refused(&["f(){ sort x \"$2\"; }; for v in ./a; do f \"$v:h\" -u; done", "f(){ cat \"$1\"; }; for v in a; do f \"$v:&\"; done"]);
    approved(&["f(){ cat \"$1\"; }; for v in a; do f \"$v\"; done"]);
}

#[test]
fn a_body_that_assigns_a_position_is_judged_with_it_unknown() {
    refused(&["f(){ 1=/etc/shadow; cat \"$1\"; }; f a.txt"]);
    approved(&["f(){ cat \"$1\"; }; f a.txt"]);
}
