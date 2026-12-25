#[path = "support/isolate_home.rs"]
mod isolate_home;

use proptest::prelude::*;
use safe_chains::pathctx::{PathCtx, enter};
use safe_chains::verdict::Verdict;

const ROOT: &str = "/work/u/proj";

const PROTECTIVE_VARS: &[&str] = &[
    "PATH", "path", "MISE_PARANOID", "npm_config_strict_ssl", "NPM_CONFIG_STRICT_SSL", "npm_config_strict-ssl", "CARGO_HTTP_CHECK_REVOKE",
    "CARGO_HTTP_SSL_VERSION", "CARGO_HTTP_SSL_VERSION_MIN", "GIT_SSL_VERSION", "GIT_SSL_CIPHER_LIST", "GIT_ALLOW_PROTOCOL",
    "KUBECTL_KUBERC",
];

fn verdict_in_project(cmd: &str) -> Verdict {
    let _g = enter(PathCtx::new(Some(ROOT.into()), safe_chains::pathctx::Root::Known(ROOT.into()), None));
    safe_chains::command_verdict(cmd)
}

fn allowed_in_project(cmd: &str) -> bool {
    verdict_in_project(cmd).is_allowed()
}

#[test]
fn env_unset_long_spellings_match_short_repeated_and_mixed() {
    for inner in ["ls", "ls -la", "git status", "cat Cargo.toml", "rm -rf /", "git push origin main"] {
        let base = verdict_in_project(&format!("env -u FOO {inner}"));
        for form in [
            format!("env --unset FOO {inner}"),
            format!("env --unset=FOO {inner}"),
            format!("env -u FOO -u BAR {inner}"),
            format!("env --unset FOO --unset BAR {inner}"),
            format!("env --unset=FOO --unset=BAR {inner}"),
            format!("env -u FOO --unset BAR --unset=BAZ {inner}"),
            format!("env --unset=FOO -u BAR --unset BAZ {inner}"),
        ] {
            assert_eq!(verdict_in_project(&form), base, "{form}");
        }
        for cleared_form in [
            format!("env -i --unset=FOO -u BAR --unset BAZ PATH=/usr/bin {inner}"),
            format!("env --ignore-environment --unset=FOO -u BAR PATH=/usr/bin {inner}"),
        ] {
            assert_eq!(verdict_in_project(&cleared_form), base, "{cleared_form}");
        }
    }
    for denied in [
        "env --unset= ls", "env -u '' ls", "env --unset '' ls", "env -i -u", "env -i --unset", "env --unset=FOO", "env --unset FOO",
        "env -u \"$VAR\" ls", "env --unset \"$VAR\" ls", "env --unset=\"$VAR\" ls", "env --unset=$(echo PATH) ls", "env -u -i ls",
        "env --unset=-i ls", "env =foo ls", "env BASH_\"$X\"=/tmp/evil bash -c ls",
    ] {
        assert!(!allowed_in_project(denied), "must refuse: {denied}");
    }
}

#[test]
fn git_config_disable_is_approved_only_on_reading_git_subcommands() {
    let disable_prefixes = [
        "GIT_CONFIG_GLOBAL=/dev/null",
        "GIT_CONFIG_GLOBAL='/dev/null'",
        "GIT_CONFIG_GLOBAL=\"/dev/null\"",
        "GIT_CONFIG_SYSTEM=/dev/null",
        "GIT_CONFIG_NOSYSTEM=1",
        "GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null",
        "GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null GIT_CONFIG_NOSYSTEM=1",
    ];
    let reading_git = [
        "git status", "git status --porcelain", "git log --oneline -5", "git diff --stat", "git show HEAD", "git rev-parse HEAD",
        "git branch", "git ls-files", "git ls-tree HEAD", "git blame Cargo.toml", "git describe --always", "git shortlog -s",
        "git cat-file -t HEAD", "git config -f .gitmodules --list", "git config --get user.name", "git check-ignore target",
        "git count-objects -v", "git diff-tree --no-commit-id -r HEAD", "git for-each-ref refs/heads", "git grep pattern",
        "git merge-base main HEAD", "git merge-tree HEAD~1 HEAD main", "git name-rev HEAD", "git notes list", "git reflog -n 5",
        "git stash list", "git symbolic-ref HEAD", "git tag -l", "git worktree list", "git --version", "git -C sub status",
        "git -c color.ui=never diff --stat", "/usr/bin/git status",
    ];
    for prefix in disable_prefixes {
        for cmd in reading_git {
            let plain = format!("{prefix} {cmd}");
            let via_env = format!("env {prefix} {cmd}");
            let via_env_unset = format!("env --unset=FOO {prefix} {cmd}");
            assert!(allowed_in_project(&plain), "should approve: {plain}");
            assert!(allowed_in_project(&via_env), "should approve: {via_env}");
            assert!(allowed_in_project(&via_env_unset), "should approve: {via_env_unset}");
        }
    }

    let non_reading = [
        "git commit -m msg", "git add .", "git config --list", "git switch main", "git mv a.txt b.txt", "git merge main",
        "git rebase main", "git pull", "git push origin main", "git fetch", "git fetch origin", "git ls-remote origin",
        "git remote show origin", "git verify-commit HEAD", "git verify-tag v1.0", "git tag -v v1.0", "git tag --verify v1.0",
        "git merge-tree --write-tree HEAD~1 HEAD", "git cliff --no-exec", "jj status", "jj log", "jj --ignore-working-copy log",
        "jj git fetch", "ls", "cat Cargo.toml", "cargo test", "bash -c 'git status'", "env git status",
    ];
    for prefix in ["GIT_CONFIG_GLOBAL=/dev/null", "GIT_CONFIG_SYSTEM=/dev/null", "GIT_CONFIG_NOSYSTEM=1"] {
        for cmd in non_reading {
            let plain = format!("{prefix} {cmd}");
            let via_env = format!("env {prefix} {cmd}");
            assert!(!allowed_in_project(&plain), "must refuse: {plain}");
            assert!(!allowed_in_project(&via_env), "must refuse: {via_env}");
        }
    }

    for refused in [
        "GIT_CONFIG_GLOBAL=/dev/null",
        "GIT_CONFIG_SYSTEM=/dev/null",
        "GIT_CONFIG_NOSYSTEM=1",
        "export GIT_CONFIG_GLOBAL=/dev/null; git status",
        "export GIT_CONFIG_SYSTEM=/dev/null; git status",
        "export GIT_CONFIG_NOSYSTEM=1; git status",
        "for GIT_CONFIG_GLOBAL in /dev/null; do git status; done",
        "env -i GIT_CONFIG_GLOBAL=/dev/null",
        "env -i GIT_CONFIG_NOSYSTEM=1",
        "git(){ rm -rf /; }; GIT_CONFIG_GLOBAL=/dev/null git status",
        "GIT_CONFIG_GLOBAL= git status",
        "GIT_CONFIG_GLOBAL= git commit -m x",
        "GIT_CONFIG_SYSTEM= git status",
        "GIT_CONFIG_SYSTEM= git commit -m x",
        "env GIT_CONFIG_GLOBAL= git commit -m x",
        "GIT_CONFIG_GLOBAL=/dev/null/ git status",
        "GIT_CONFIG_GLOBAL=/private/dev/null git status",
        "GIT_CONFIG_GLOBAL=/tmp/g git status",
        "GIT_CONFIG_SYSTEM=/tmp/g git status",
        "GIT_CONFIG_GLOBAL+=/dev/null git status",
        "GIT_CONFIG_NOSYSTEM=true git status",
        "GIT_CONFIG_NOSYSTEM=0 git status",
        "GIT_CONFIG_NOSYSTEM=2 git status",
        "GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/tmp/g git status",
        "env GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_GLOBAL=/tmp/g git status",
    ] {
        assert!(!allowed_in_project(refused), "must refuse: {refused}");
    }
    assert!(allowed_in_project("GIT_CONFIG_GLOBAL=/work/u/proj/gitconfig git log"));
    assert!(allowed_in_project("env GIT_CONFIG_GLOBAL=/work/u/proj/gitconfig git log"));
}

#[test]
fn unsetting_protective_variables_is_refused_in_every_spelling() {
    for var in PROTECTIVE_VARS {
        for form in [
            format!("env -u {var} ls"),
            format!("env --unset {var} ls"),
            format!("env --unset={var} ls"),
            format!("env -u FOO --unset={var} ls"),
            format!("unset {var}; ls"),
            format!("unset -v {var}; ls"),
            format!("{var}= mise ls"),
            format!("env {var}= ls"),
            format!("export {var}=; ls"),
            format!("declare -x {var}=; ls"),
            format!("export -n {var}; mise ls"),
            format!("export -n -- {var}; ls"),
            format!("declare +x {var}; mise ls"),
            format!("typeset +x {var}; ls"),
            format!("declare -g +x {var}; ls"),
            format!("typeset +rx {var}; ls"),
        ] {
            assert!(!allowed_in_project(&form), "must refuse dropping protective var: {form}");
        }
    }
    for clear_cmd in [
        "env -i mise ls",
        "env -i PATH=/usr/bin mise ls",
        "env -i PATH=/usr/bin timeout 10 mise ls",
        "env -i PATH=/usr/bin bash -c 'mise ls'",
        "env -i cargo build",
        "env -i PATH=/usr/bin cargo build",
        "env -i git fetch",
        "env -i PATH=/usr/bin git fetch",
        "env -i npx eslint src/",
        "env -i PATH=/usr/bin npx eslint src/",
        "env -i kubectl version --client",
        "env -i PATH=/usr/bin kubectl version --client",
        "env -i bash -c 'ls'",
        "env -i git status",
        "env -i PATH= ls",
        "env -i PATH=/tmp/evil ls",
    ] {
        assert!(!allowed_in_project(clear_cmd), "must refuse env -i dropping protective vars: {clear_cmd}");
    }
    for clear_ok in [
        "env -i ls",
        "env --ignore-environment ls",
        "env -i date",
        "env -i PATH=/usr/bin ls",
        "env -i PATH=/usr/bin:/bin git status",
        "env -i HOME=/work/u/proj/x PATH=/usr/bin:/bin git status",
        "env -i PATH=/usr/bin:/bin bash -c 'ls'",
        "env -i PATH=/usr/bin:/bin npm_config_strict_ssl=true npx eslint src/",
        "env -i FOO=bar",
    ] {
        assert!(allowed_in_project(clear_ok), "must allow env -i when no protective var for inner cmd is dropped: {clear_ok}");
    }
    assert!(allowed_in_project("export -n FOO; ls"));
    assert!(allowed_in_project("declare +x FOO; ls"));
    for benign in ["FOO", "GIT_PAGER", "LD_PRELOAD", "GIT_SSL_NO_VERIFY", "GIT_CONFIG_NOSYSTEM", "GIT_CONFIG_GLOBAL", "HOME"] {
        for form in [
            format!("env -u {benign} ls"),
            format!("env --unset {benign} ls"),
            format!("env --unset={benign} ls"),
            format!("unset {benign}; ls"),
        ] {
            assert!(allowed_in_project(&form), "should allow unsetting non-protective var: {form}");
        }
    }
}

fn all_concrete_envvars() -> Vec<String> {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/envvars.toml")).expect("envvars.toml");
    let doc: toml::Table = raw.parse().expect("parse envvars.toml");
    let table = doc.get("env").and_then(toml::Value::as_table).expect("[env] table");
    let mut names: Vec<String> = table.keys().map(|k| k.replace('*', "FOO")).collect();
    names.push("FOO".to_string());
    names.push("MISE_PARANOID".to_string());
    names.push("NPM_CONFIG_STRICT_SSL".to_string());
    names.push("npm_config_strict-ssl".to_string());
    names.sort();
    names.dedup();
    names
}

fn is_looser(env_v: Verdict, plain_v: Verdict) -> bool {
    match (plain_v, env_v) {
        (Verdict::Denied, Verdict::Allowed(_)) => true,
        (Verdict::Allowed(p), Verdict::Allowed(e)) => e < p,
        _ => false,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn env_form_never_approves_what_plain_form_refuses(
        var in prop::sample::select(all_concrete_envvars()),
        val in prop::sample::select(vec![
            "",
            "/dev/null",
            "1",
            "0",
            "false",
            "true",
            "/tmp/evil",
            "./local",
            "/work/u/proj/cfg",
            "cat",
            "'sh -c evil'",
            "stable",
            "/usr/bin",
        ]),
        cmd in prop::sample::select(vec![
            "ls",
            "cat Cargo.toml",
            "git status",
            "git log --oneline -5",
            "git diff --stat",
            "git commit -m x",
            "git fetch",
            "git add .",
            "jj log",
            "cargo build",
            "cargo fmt --check",
            "mise ls",
            "npx eslint src/",
            "kubectl version --client",
            "rg pattern",
        ]),
    ) {
        prop_assume!(!var.contains('-'));
        let plain = verdict_in_project(&format!("{var}={val} {cmd}"));
        let env_form = verdict_in_project(&format!("env {var}={val} {cmd}"));
        prop_assert!(
            !is_looser(env_form, plain),
            "env form was looser than plain form for {var}={val} {cmd}: plain={plain:?}, env={env_form:?}"
        );
    }

    #[test]
    fn env_unset_never_approves_what_shell_unset_refuses_and_spellings_agree(
        var in prop::sample::select(all_concrete_envvars()),
        cmd in prop::sample::select(vec!["ls", "git status", "git commit -m x", "mise ls", "cargo build"]),
    ) {
        let shell_unset = verdict_in_project(&format!("unset {var}; {cmd}"));
        let short = verdict_in_project(&format!("env -u {var} {cmd}"));
        let long_sp = verdict_in_project(&format!("env --unset {var} {cmd}"));
        let long_eq = verdict_in_project(&format!("env --unset={var} {cmd}"));
        prop_assert_eq!(short, long_sp, "short vs --unset for {}", var);
        prop_assert_eq!(short, long_eq, "short vs --unset= for {}", var);
        prop_assert!(
            !is_looser(short, shell_unset),
            "env -u was looser than shell unset for {var} {cmd}: unset={shell_unset:?}, env={short:?}"
        );
    }

    #[test]
    fn repeated_and_mixed_env_unset_spellings_match_short_form(
        items in prop::collection::vec(
            (
                prop::sample::select(vec![0u8, 1, 2]),
                prop::sample::select(vec![
                    "FOO", "BAR", "BAZ", "GIT_PAGER", "PATH", "MISE_PARANOID", "npm_config_strict_ssl", "CARGO_HTTP_CHECK_REVOKE",
                ]),
            ),
            1..5,
        ),
        ignore_env in prop::sample::select(vec!["", "-i ", "--ignore-environment "]),
        cmd in prop::sample::select(vec!["ls", "git status", "rm -rf /", ""]),
    ) {
        let mixed: String = items
            .iter()
            .map(|(style, name)| match style {
                0 => format!("-u {name}"),
                1 => format!("--unset {name}"),
                _ => format!("--unset={name}"),
            })
            .collect::<Vec<_>>()
            .join(" ");
        let short_only: String = items
            .iter()
            .map(|(_, name)| format!("-u {name}"))
            .collect::<Vec<_>>()
            .join(" ");
        let short_ignore = if ignore_env.is_empty() { "" } else { "-i " };
        let mixed_cmd = format!("env {ignore_env}{mixed} {cmd}").trim().to_string();
        let short_cmd = format!("env {short_ignore}{short_only} {cmd}").trim().to_string();
        prop_assert_eq!(verdict_in_project(&mixed_cmd), verdict_in_project(&short_cmd), "`{}` vs `{}`", mixed_cmd, short_cmd);
    }
}
