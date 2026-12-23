use proptest::prelude::*;
use std::path::Path;
use std::process::{Command, Stdio};

const CANARY: &str = "zzcanary";
const SHELLS: &[(&str, &[&str])] = &[("/bin/bash", &["--noprofile", "--norc"]), ("/bin/zsh", &["-f"])];

/// Every place a shell reads `<<` as a shift or as text, and the places it reads it as a heredoc
/// or here-string. `OP` is the operator.
const FORMS: &[&str] = &[
    "((1OPx))", "((1 OP x))", "(( y = 1 OP x ))", "(( y = (1 OP x) ))", "(( (y) OP x ))", "for ((i=1OPx;i<1;i++)); do :; done",
    "for ((i=0;i<1;i+=1 OP x)); do :; done", "let \"a=1OPx\"", "let 'a=1OPx'", "let a=1OPx", "echo $((1OPx))", "echo \"$((1OPx))\"",
    "echo $((1 + $((2 OP x))))", "echo $[1OPx]", "echo \"$[1OPx]\"", "echo $[ 1 OP x ]", "a[1OPx]=1", "a[x OP x ]=1", "a[ 1 OP x ]=1",
    "a=([ 1OPx ]=1)", "a=([1OPx]=1)", "echo ${a[1OPx]}", "echo \"${a[1OPx]}\"", "echo ${a[ 1 OP x ]}", "echo ${a:-OPx}",
    "echo ${a:- OPx }", "echo ${a:1OPx}", "echo ${a:-{b} OPx }", "[[ 1 -eq 1OPx ]]", "[[ 1 -eq $((1OPx)) ]]", "echo $a[1OPx]",
    "declare a[1OPx]=1", "if ((1OPx)); then :; fi", "while ((0 OP x)); do :; done", "((1OPx)) && echo ok", "echo $( ((1OPx)) )",
    "echo \"$( ((1 OP x)) )\"", "echo $((1OPx) )", "((echo a); echo b)", "((echo a); cat OPx\nb\nx\n)", "((cat OPx) )",
    "((cat OPx\nb\nx\n) )", "echo $(( $(echo 1) OP x ))", "echo $((\n1 OPx))", "(( $(echo case) OP x ))",
    "echo $(( $(case a in a) echo 1;; esac) OPx ))", "echo $(( $(echo ')') OPx ))", "cat OPx", "(cat OPx)", "cat OP'x'", "cat OPx | cat",
    "cat OPx; cat OPx", "cat OPx OPx", "echo $(cat OPx)", "echo \"$(cat OPx)\"", "{ cat; } OPx", "echo '((' ; cat OPx",
    "echo \"$[\" ; cat OPx", "echo \\(\\( ; cat OPx", "echo ok # (( a[\ncat OPx", "echo $((1)) ${a} ${a[0]} ; cat OPx",
    "[ -f y ] ; cat OPx", "ls file[0-9] ; cat OPx",
];

/// Where a form can stand. `FORM` is the form.
const WRAPPERS: &[&str] = &[
    "FORM", "(FORM\n)", "( FORM\n)", "{ FORM\n}", "f() { FORM\n}; f", "echo $(FORM\n)", "echo \"$(FORM\n)\"", "if true; then FORM\nfi",
    "case a in a) FORM\n;; esac", "true && FORM", "cat <<q\n(( $[ ${ a[\nq\nFORM", "cat <<'q'\n)) ] }\nq\nFORM",
    "echo \"$(cat <<q\n((\nq\n)\"; FORM",
];

const OPERATORS: &[&str] = &["<<", "<<-", "<<<"];

fn script(wrapper: &str, form: &str, op: &str) -> String {
    format!("{}\n{CANARY}\nx\n", wrapper.replace("FORM", &form.replace("OP", op)))
}

/// Whether `shell` runs the canary, which only writes a file in the test's own folder.
fn shell_runs_canary(dir: &Path, shell: &str, flags: &[&str], text: &str) -> bool {
    let ran = dir.join("ran");
    let _ = std::fs::remove_file(&ran);
    Command::new(shell)
        .args(flags)
        .arg("-c")
        .arg(text)
        .current_dir(dir)
        .env_clear()
        .env("PATH", format!("{}:/usr/bin:/bin", dir.display()))
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap_or_else(|err| panic!("{shell}: {err}"));
    ran.exists()
}

fn canary_folder() -> tempfile::TempDir {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().expect("temporary folder");
    let canary = dir.path().join(CANARY);
    std::fs::write(&canary, "#!/bin/sh\n: > ran\n").expect("canary");
    std::fs::set_permissions(&canary, std::fs::Permissions::from_mode(0o755)).expect("canary mode");
    dir
}

fn judged_as_a_command_or_refused(text: &str) -> bool {
    super::parse(text).is_none_or(|parsed| format!("{parsed:?}").contains(&format!("Word([Lit(\"{CANARY}\")])")))
}

/// The shells that run the canary line of `text` while safe-chains reads it as something else.
fn hidden_from_us(dir: &Path, text: &str) -> Vec<&'static str> {
    if judged_as_a_command_or_refused(text) {
        return Vec::new();
    }
    SHELLS
        .iter()
        .filter(|(shell, flags)| shell_runs_canary(dir, shell, flags, text))
        .map(|(shell, _)| *shell)
        .collect()
}

#[test]
fn a_line_a_shell_runs_is_never_taken_for_heredoc_data() {
    let dir = canary_folder();
    let mut hidden = Vec::new();
    for wrapper in WRAPPERS {
        for form in FORMS {
            for op in OPERATORS {
                let text = script(wrapper, form, op);
                let shells = hidden_from_us(dir.path(), &text);
                if !shells.is_empty() {
                    hidden.push(format!("{text:?} {shells:?}"));
                }
            }
        }
    }
    assert!(hidden.is_empty(), "{} scripts, e.g.\n{}", hidden.len(), hidden[..hidden.len().min(30)].join("\n"));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn combined_shapes_never_hide_a_line_a_shell_runs(
        first in prop::sample::select(FORMS.to_vec()),
        second in prop::sample::select(FORMS.to_vec()),
        outer in prop::sample::select(WRAPPERS.to_vec()),
        inner in prop::sample::select(WRAPPERS.to_vec()),
        join in prop::sample::select(vec!["; ", " && ", "\n", " | "]),
        op in prop::sample::select(OPERATORS.to_vec()),
    ) {
        let dir = canary_folder();
        let body = format!("{}{join}{}", first.replace("OP", op), inner.replace("FORM", &second.replace("OP", op)));
        let text = script(outer, &body, op);
        prop_assert_eq!(hidden_from_us(dir.path(), &text), Vec::<&str>::new(), "{:?}", text);
    }
}

fn refused(form: &str) {
    let text = format!("{form}\nunknown-program-zz\nx");
    assert!(!crate::is_safe_command(&text), "{text:?} must not approve");
    let quoted = format!("bash -c '{}'", text.replace('\'', r"'\''"));
    assert!(!crate::is_safe_command(&quoted), "{quoted:?} must not approve");
}

macro_rules! never_a_heredoc {
    ($($name:ident: $form:expr;)*) => {$(
        #[test]
        fn $name() {
            assert!(super::parse(&format!("{}\nls\nx", $form)).is_none_or(|p| format!("{p:?}").contains("Lit(\"ls\")")), "{:?}", $form);
            refused($form);
        }
    )*};
}

never_a_heredoc! {
    shift_in_an_arithmetic_command: "((1<<x))";
    shift_with_spaces_in_an_arithmetic_command: "(( y = 1 << x ))";
    shift_in_a_for_header: "for ((i=1<<x;i<1;i++)); do :; done";
    shift_in_a_quoted_let: "let \"a=1<<x\"";
    shift_in_an_arithmetic_expansion: "echo $((1<<x))";
    shift_in_an_old_style_expansion: "echo $[1<<x]";
    shift_in_an_assigned_subscript: "a[x<<y ]=1";
    shift_in_an_array_literal_subscript: "a=([ x<<y ]=1)";
    shift_in_a_braced_subscript: "echo ${a[1<<x]}";
    shift_in_a_test_subscript: "[[ 1 -eq 1<<x ]]";
    text_in_a_braced_default: "echo ${a:-<<x}";
    shift_in_a_nested_substitution: "echo \"$( ((1<<x)) )\"";
    shift_in_a_function_body: "f() { ((1<<x)); }";
    dash_shift_in_an_arithmetic_command: "((1<<-x))";
}

#[test]
fn a_shift_that_needs_no_heredoc_reading_stays_approved() {
    for text in ["echo $((1<<2))", "echo \"$((1<<2))\"", "echo \"${a[1<<2]}\""] {
        assert!(crate::is_safe_command(text), "{text:?}");
    }
}

#[test]
fn real_heredocs_keep_working() {
    for text in [
        "cat <<EOF\nhi\nEOF",
        "(cat <<EOF\nhi\nEOF\n)",
        "cat <<A <<B\na\nA\nb\nB",
        "cat <<-EOF\n\thi\n\tEOF",
        "cat <<<hello",
        "((echo a); echo b)",
        "((echo a); cat <<EOF\nhi\nEOF\n)",
        "echo \"$(cat <<'EOF'\nthe (( shell's $[ ${ a[ text\nEOF\n)\"",
        "cat <<q\n(( a[\nq\ncat <<EOF\nhi\nEOF",
        "cat <<EOF\n$(cat <<B\n((\nB\n)\nEOF",
        "echo $((1+2)) ${HOME} ; cat <<EOF\nhi\nEOF",
        "[ -f y ] && cat <<EOF\nhi\nEOF",
        "[[ -f y ]] || cat <<EOF\nhi\nEOF",
        "ls file[0-9] ; cat <<EOF\nhi\nEOF",
        "echo '(( ' \"[[ ((\" ; cat <<EOF\nhi\nEOF",
        "# (( a[\ncat <<EOF\nhi\nEOF",
        "case a in a) cat <<EOF\nhi\nEOF\n;; esac",
        "echo \"$(case a in a) cat <<EOF\nhi\nEOF\n;; esac)\"",
    ] {
        assert!(crate::is_safe_command(text), "{text:?}");
    }
}
