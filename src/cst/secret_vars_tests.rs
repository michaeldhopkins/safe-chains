use proptest::prelude::*;

use super::looks_like_secret;
use crate::pathctx::{PathCtx, enter};

fn is_safe_command(cmd: &str) -> bool {
    let _g = enter(PathCtx::new(Some("/work/u/proj".into()), crate::pathctx::Root::Known("/work/u/proj".into()), None));
    crate::command_verdict(cmd).is_allowed()
}

const SECRET_NAMES: &[&str] = &[
    "OPENAI_API_KEY", "ANTHROPIC_API_KEY", "GITHUB_TOKEN", "GH_TOKEN", "GITHUB_PAT", "MYSQL_PWD", "NPM_TOKEN", "NODE_AUTH_TOKEN",
    "AWS_SECRET_ACCESS_KEY", "AWS_SESSION_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN", "CURSOR_API_KEY", "OPENCODE_API_KEY",
    "OPENCODE_SERVER_PASSWORD", "DB_PASS", "PGPASSWORD", "MYSQL_PWD_PASSWD", "GPG_PASSPHRASE", "STRIPE_SECRET", "client_secret",
    "githubToken", "OPENAI_APIKEY", "GOOGLE_APPLICATION_CREDENTIALS", "DOCKER_CREDS", "SESSION_COOKIE", "OPENAI_API_KEY2", "PASSWORD1",
    "GITHUB_TOKEN_2", "apiKey2",
];

const PLAIN_NAMES: &[&str] = &[
    "HOME", "PATH", "PAT", "PWD", "OLDPWD", "SHELL", "TERM", "USER", "LANG", "SSH_AUTH_SOCK", "GPG_TTY", "TOKENIZERS_PARALLELISM",
    "KEYTIMEOUT", "BYPASS_CACHE", "PUBLIC_KEY", "SSH_PUBLIC_KEY", "publicKey", "XDG_CONFIG_HOME", "EDITOR", "x", "SHA256", "IPV6",
    "KEY_ID2", "PUBLIC_KEY1",
];

#[test]
fn secret_shaped_names_are_recognised() {
    for name in SECRET_NAMES {
        assert!(looks_like_secret(name), "{name} should look like a secret");
    }
}

#[test]
fn ordinary_names_are_not_taken_for_secrets() {
    for name in PLAIN_NAMES {
        assert!(!looks_like_secret(name), "{name} should not look like a secret");
    }
}

const REVEALING: &[&str] = &[
    "echo $N", "echo \"$N\"", "echo ${N}", "echo \"${N}\"", "echo x$N", "echo \"key=$N\"", "echo ${N:-unset}", "echo ${N:=x}",
    "echo ${N:?unset}", "echo ${N:0:8}", "echo ${N%%x}", "echo ${N#sk-}", "echo ${N/a/b}", "echo ${N^^}", "echo ${N@Q}", "echo ${!N}",
    "echo -n $N", "echo -e \"$N\"", "echo $N | wc -c", "cat <<< $N", "cat <<< \"$N\"", "cat <<EOF\n$N\nEOF", "cat <<EOF\n${N}\nEOF",
    "k=$N; echo $k", "k=\"$N\"; echo \"$k\"", "k=$N; j=$k; echo $j", "export k=$N; echo $k", "for k in $N; do echo $k; done", "ls $N",
    "basename $N", "f() { echo \"$1\"; }; f \"$N\"", "echo $((N))", "{ cat; } <<< \"$N\"", "( cat ) <<< \"$N\"",
    "while read l; do echo $l; done <<< \"$N\"", "until false; do cat; break; done <<< \"$N\"", "if true; then cat; fi <<< $N",
    "for x in 1; do cat; done <<< $N", "case x in *) cat;; esac <<< \"$N\"", "f() { cat; } <<< \"$N\"; f", "{ cat; } <<EOF\n$N\nEOF",
    "while read l; do echo $l; done <<EOF\n$N\nEOF", "[ \"$N\" -eq 0 ]", "test \"$N\" -gt 0", "[ 1 -le \"$N\" ]",
    "[ \"$N\" -ne 1 ] 2>&1 | cat", "[ -t \"$N\" ]", "[ \"$N\" x ]", "test \"$N\" x", "[ -n \"$N\" x ]", "test -n \"$N\" -a \"$N\" -eq 1",
    "k=$N; [ \"$k\" -eq 0 ]", "for k in $N; do [ \"$k\" -eq 0 ]; done", "[ \"$N\"", "[ ! \"$N\" -lt 2 ]", "echo ${=N}", "echo \"${~N}\"",
    "echo ${^N}", "echo $=N", "echo $~N", "echo $^N", "echo ${~=N}", "echo \"${(U)=N}\"", "echo \"${${=N}}\"", "echo ${${N}}",
    "env echo ${=N}", "xargs echo <<< ${=N}", "cat <<< ${~N}", "cat <<EOF\n${~N}\nEOF", "k=${=N}; echo \"$k\"",
    "k=${~N}; [ \"$k\" -eq 0 ]", "test -n \"$N\"; echo \"$_\"", "test -n \"$N\" && echo \"${_}\"", "test \"$N\"; echo $_",
    "test -n \"$N\"; [ \"$_\" -eq 0 ]", "test -n \"$N\"; cat <<< \"$_\"", "test -n \"$N\"; k=$_; echo \"$k\"",
    "test -n \"$N\"; sh -c 'echo \"$_\"'", "declare k=\"$N\"; echo \"$_\"", "[[ -n $N ]]; echo $_", "echo $[ N ]", "echo $[ 1 + N ]",
    "echo $[ N+0 ]", "cat <<< $[ N ]", "echo \"$[ N ]\"", "echo $[N]", "echo ${HOME: N}", "echo ${HOME:0: N}", "echo ${HOME: -N}",
    "echo ${HOME:  N }", "echo ${HOME:\tN}", "echo ${HOME:0 :N}", "echo ${HOME: 0 + N}", "echo ${x[ N ]}", "echo ${#x[ N ]}",
    "cat <<< ${HOME: N}", "[[ -n ${HOME: N} ]]", "for x in ${HOME: N}; do :; done", "k=$N; echo ${HOME: k}", "echo ${HOME:N}",
    "echo ${HOME:0:N}", "echo ${x[N]}", "echo ${#x[N]}", "echo \"${HOME: N}\"", "echo ${HOME:\nN}", "typeset -T N x; echo $x",
    "declare -T N x; echo $x", "typeset -xT N x; echo $x", "X=$N; typeset -T X x; echo $x", "typeset -T x N; echo $x",
    "typeset -T N x :; echo \"${x[1]}\"", "typeset -T N x; k=$x; echo $k",
];

const QUIET: &[&str] = &[
    "test -n \"$N\"", "[ -n \"$N\" ]", "[[ -n $N ]]", "echo ${#N}", "echo ${N:+set}", "echo ${N+set}", "echo '$N'", "echo \\$N", "echo N",
    "cat <<'EOF'\n$N\nEOF", "[ -z \"$N\" ]", "[ \"$N\" ]", "[ \"${#N}\" -gt 20 ]", "test \"$N\" = x", "[ \"$N\" != \"$HOME\" ]",
    "[ ! -n \"$N\" ]", "[ -n \"$N\" -a -z \"$N\" ]", "[ -f x -o -n \"$N\" ]", "[ \"$N\" == x ]", "echo ${+N}", "echo ${HOME:-N}",
    "echo ${HOME:+N}",
];

#[test]
fn printing_a_secret_named_variable_is_refused() {
    for name in SECRET_NAMES {
        for form in REVEALING {
            let line = form.replace('N', name);
            assert!(!is_safe_command(&line), "expected refused: {line}");
        }
    }
}

#[test]
fn the_same_forms_pass_for_an_ordinary_name() {
    for name in ["HOME", "TERM", "LANG"] {
        for form in ["echo $N", "echo \"${N}\"", "cat <<< $N", "k=$N; echo $k", "echo ${N:-x}"] {
            let line = form.replace('N', name);
            assert!(is_safe_command(&line), "expected approved: {line}");
        }
    }
    for line in [
        "echo $[1+2]", "echo hi; echo \"$_\"", "test -n \"$HOME\"; echo $_", "[ -f x ] && echo \"${_}\"", "echo ${HOME:1}",
        "echo ${HOME: 1}", "echo \"${HOME: -2}\"", "echo ${HOME:0: 3}", "echo ${x[ 1 ]}", "echo ${x:-a b}", "[[ -n ${HOME: 1} ]]",
        "typeset -T DIRS dirs; echo $dirs", "typeset -T MY_DIRS d; echo \"${d[1]}\"",
    ] {
        assert!(is_safe_command(line), "expected approved: {line}");
    }
}

#[test]
fn checking_a_secret_without_printing_it_passes() {
    for name in SECRET_NAMES {
        for form in QUIET {
            let line = form.replace('N', name);
            assert!(is_safe_command(&line), "expected approved: {line}");
        }
    }
}

#[test]
fn an_indirect_expansion_is_refused_whatever_its_name() {
    for line in ["echo ${!x}", "x=OPENAI_API_KEY; echo ${!x}", "x=$y; echo ${!x}", "echo ${(P)x}"] {
        assert!(!is_safe_command(line), "expected refused: {line}");
    }
    for line in ["echo ${!OPENAI*}", "echo ${!GH@}", "x=HOME; echo ${!x}"] {
        assert!(is_safe_command(line), "expected approved: {line}");
    }
}

#[test]
fn reading_the_environment_through_an_interpreter_is_refused() {
    for line in [
        "jq -n env",
        "jq -n env.OPENAI_API_KEY",
        "jq -n '[env | keys]'",
        "gojq -n env",
        "jaq -n env",
        "awk 'BEGIN{print ENVIRON[\"OPENAI_API_KEY\"]}'",
        "awk 'BEGIN{for(k in ENVIRON) print k, ENVIRON[k]}'",
        "perl -e 'print %ENV'",
        "perl -e 'print $ENV{HOME}'",
        "perl -le 'print for values %ENV'",
        "perl -MEnv -e 'print $OPENAI_API_KEY'",
        "perl -MEnv=OPENAI_API_KEY -e 'print $OPENAI_API_KEY'",
        "perl -mEnv -e 'print 1'",
        "perl -M Env -e 'print 1'",
    ] {
        assert!(!is_safe_command(line), "expected refused: {line}");
    }
    for line in ["jq .env x.json", "jq '.a.env' x.json", "awk '{print $1}' x.txt", "perl -e 'print 1'"] {
        assert!(is_safe_command(line), "expected approved: {line}");
    }
}

#[test]
fn an_interpreter_reading_a_variable_that_holds_a_secret_is_refused() {
    for secret in ["OPENAI_API_KEY", "GITHUB_TOKEN"] {
        for form in [
            "X=$@S awk 'BEGIN{print ENVIRON[\"X\"]}'",
            "export X=\"$@S\"; awk 'BEGIN{print ENVIRON[\"X\"]}'",
            "X=$@S gawk 'BEGIN{print ENVIRON[\"X\"]}'",
            "for k in $@S; do export X=$k; awk 'BEGIN{print ENVIRON[\"X\"]}'; done",
            "X=${=@S} awk 'BEGIN{print ENVIRON[\"X\"]}'",
            "X=$@S jq -n 'env.X'",
            "export X=\"$@S\"; jq -n 'env.X'",
            "X=$@S jq -n '$ENV.X'",
        ] {
            let line = form.replace("@S", secret);
            assert!(!is_safe_command(&line), "expected refused: {line}");
        }
    }
    for line in
        ["awk 'BEGIN{print ENVIRON[\"HOME\"]}'", "jq -n env.HOME", "X=$HOME awk 'BEGIN{print ENVIRON[\"X\"]}'", "X=$HOME jq -n 'env.X'"]
    {
        assert!(is_safe_command(line), "expected approved: {line}");
    }
}

fn secret_name() -> impl Strategy<Value = String> {
    let stems = prop::sample::select(vec!["TOKEN", "SECRET", "PASSWORD", "API_KEY", "KEY", "PASSPHRASE", "APIKEY", "PAT"]);
    ("[A-Z]{1,6}", stems, prop::option::of("[A-Z]{1,4}")).prop_map(|(head, stem, tail)| match tail {
        Some(tail) if !stem.ends_with("KEY") && stem != "PAT" => format!("{head}_{stem}_{tail}"),
        _ => format!("{head}_{stem}"),
    })
}

proptest! {
    #[test]
    fn no_revealing_form_of_a_secret_name_is_approved(name in secret_name(), form in prop::sample::select(REVEALING.to_vec())) {
        prop_assume!(looks_like_secret(&name));
        let line = form.replace('N', &name);
        prop_assert!(!is_safe_command(&line), "approved: {}", line);
    }

    #[test]
    fn a_quiet_form_stays_approved_for_any_secret_name(name in secret_name(), form in prop::sample::select(QUIET.to_vec())) {
        prop_assume!(looks_like_secret(&name));
        let line = form.replace('N', &name);
        prop_assert!(is_safe_command(&line), "refused: {}", line);
    }
}
