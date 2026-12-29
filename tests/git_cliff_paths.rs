#[path = "support/isolate_home.rs"]
mod isolate_home;

use proptest::prelude::*;
use safe_chains::pathctx::{PathCtx, Root};

fn verdict_in_project(command: &str) -> bool {
    let home = isolate_home::home().to_string_lossy().into_owned();
    let project = format!("{home}/projects/app");
    let ctx = PathCtx::new(Some(project.clone()), Root::Known(project), None);
    safe_chains::command_verdict_in(command, ctx).is_allowed()
}

#[test]
fn git_cliff_and_git_cliff_subcommand_gate_file_and_folder_options() {
    assert!(verdict_in_project("git-cliff --no-exec -c cliff.toml"));
    for prefix in ["git-cliff", "git cliff"] {
        for safe in [
            format!("{prefix} --no-exec"),
            format!("{prefix} --no-exec --bump"),
            format!("{prefix} --no-exec --bump major"),
            format!("{prefix} --no-exec --config ./cliff.toml"),
            format!("{prefix} --no-exec --from-context ./ctx.json"),
            format!("{prefix} --no-exec -r . -w ."),
            format!("{prefix} --no-exec --repository ./sub --workdir ./sub"),
            format!("{prefix} --no-exec --include-path 'src/**' --exclude-path 'docs/**'"),
            format!("{prefix} --no-exec v0.1.0..v0.2.0"),
        ] {
            assert!(verdict_in_project(&safe), "expected allowed: `{safe}`");
        }

        for denied in [
            format!("{prefix} --no-exec --config ~/.ssh/id_rsa"),
            format!("{prefix} --no-exec --config=~/.ssh/id_rsa"),
            format!("{prefix} --no-exec -c ~/.ssh/id_rsa"),
            format!("{prefix} --no-exec -c~/.ssh/id_rsa"),
            format!("{prefix} --no-exec -vc ~/.ssh/id_rsa"),
            format!("{prefix} --no-exec --from-context ~/.ssh/id_rsa"),
            format!("{prefix} --no-exec --from-context=~/.ssh/id_rsa"),
            format!("{prefix} --no-exec --from-context /etc/shadow"),
            format!("{prefix} --no-exec --repository ~"),
            format!("{prefix} --no-exec --repository=~"),
            format!("{prefix} --no-exec -r ~"),
            format!("{prefix} --no-exec -r~"),
            format!("{prefix} --no-exec -vr ~"),
            format!("{prefix} --no-exec -r . ~"),
            format!("{prefix} --no-exec -r . ~/.ssh"),
            format!("{prefix} --no-exec -r . /etc"),
            format!("{prefix} --no-exec --workdir ~"),
            format!("{prefix} --no-exec --workdir=~"),
            format!("{prefix} --no-exec -w ~"),
            format!("{prefix} --no-exec -w~"),
            format!("{prefix} --no-exec -vw ~"),
            format!("{prefix} --no-exec --workdir ~/.ssh"),
            format!("{prefix} --no-exec --workdir /etc"),
        ] {
            assert!(!verdict_in_project(&denied), "expected denied: `{denied}`");
        }
    }
}

proptest! {
    #[test]
    fn git_cliff_file_options_are_never_more_permissive_than_cat(
        prefix in prop::sample::select(&["git-cliff", "git cliff"][..]),
        flag in prop::sample::select(&["--config", "-c", "--from-context"][..]),
        path in prop::sample::select(&[
            "~/.ssh/id_rsa",
            "~/.aws/credentials",
            "~/.gnupg/secring.gpg",
            "/etc/shadow",
            "/dev/mem",
            "/Users/other/cliff.toml",
            "~/notes/cliff.toml",
            "./cliff.toml",
        ][..]),
        attached in any::<bool>(),
    ) {
        let opt = if attached {
            if flag.starts_with("--") { format!("{flag}={path}") } else { format!("{flag}{path}") }
        } else {
            format!("{flag} {path}")
        };
        let cliff_cmd = format!("{prefix} --no-exec {opt}");
        let cat_cmd = format!("cat {path}");
        if !verdict_in_project(&cat_cmd) {
            prop_assert!(!verdict_in_project(&cliff_cmd), "`{}` allowed while `{}` denied", cliff_cmd, cat_cmd);
        }
    }

    #[test]
    fn git_cliff_folder_options_are_never_more_permissive_than_rg(
        prefix in prop::sample::select(&["git-cliff", "git cliff"][..]),
        flag in prop::sample::select(&["--repository", "-r", "--workdir", "-w"][..]),
        path in prop::sample::select(&[
            "~",
            "/",
            "~/.ssh",
            "/etc",
            "/Users/other/repo",
            "~/other-repo",
            ".",
            "./sub",
        ][..]),
        attached in any::<bool>(),
    ) {
        let opt = if attached {
            if flag.starts_with("--") { format!("{flag}={path}") } else { format!("{flag}{path}") }
        } else {
            format!("{flag} {path}")
        };
        let cliff_cmd = format!("{prefix} --no-exec {opt}");
        let rg_cmd = format!("rg needle {path}");
        if !verdict_in_project(&rg_cmd) {
            prop_assert!(!verdict_in_project(&cliff_cmd), "`{}` allowed while `{}` denied", cliff_cmd, rg_cmd);
        }
    }
}
