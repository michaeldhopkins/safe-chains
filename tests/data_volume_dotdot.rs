//! A path with the macOS data-volume prefix and a `..` component anywhere in it names no known
//! folder. Every surface — reads, writes, deletes, running code, variables, `cd` and `git -C` —
//! must refuse it, while plain `..` without the data-volume prefix keeps its normal verdicts.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::pathctx::{PathCtx, Root};
use safe_chains::{Verdict, command_verdict_in};

const HOME: &str = "/Users/sc-rev";
const ROOT: &str = "/Users/sc-rev/projects/app";

fn in_project(cmd: &str) -> Verdict {
    command_verdict_in(cmd, PathCtx::new(Some(ROOT.to_string()), Root::Known(ROOT.to_string()), None))
}

fn in_dir(cwd: &str, cmd: &str) -> Verdict {
    command_verdict_in(cmd, PathCtx::new(Some(cwd.to_string()), Root::Known(ROOT.to_string()), None))
}

#[test]
fn data_volume_with_dotdot_is_refused_for_reads_writes_deletes_code_and_variables() {
    let prefixes = [
        "/System/Volumes/Data/Users/../../..",
        "/system/volumes/data/Users/../../..",
        "/SYSTEM/Volumes/DATA/Users/../../..",
        "/\u{17F}ystem/Volumes/Data/Users/../../..",
        "/System/Volume\u{17F}/Data/Users/../../..",
        "//System//Volumes///Data/Users/../../..",
        "/./System/./Volumes/./Data/Users/../../..",
        "/private/System/Volumes/Data/Users/../../..",
        "/PRIVATE/System/Volumes/Data/Users/../../..",
        "/.nofollow/System/Volumes/Data/Users/../../..",
        "/.resolve/0/System/Volumes/Data/Users/../../..",
        "/System/Volumes/Data/private/../../..",
        "/System/Library/../Volumes/Data/Users/../../..",
        "/System/Volumes/VM/../Data/Users/../../..",
        "/Users/sc-rev/projects/app/../../../../System/Volumes/Data/Users/../../..",
        "../../../../System/Volumes/Data/Users/../../..",
    ];
    for prefix in prefixes {
        let cred = format!("{prefix}/Users/sc-rev/.claude/.credentials.json");
        let vol_app = format!("{prefix}/Volumes/Data/Users/sc-rev/projects/app");
        for cmd in [
            format!("cat {cred}"),
            format!("cat < {cred}"),
            format!("cat file://{cred}"),
            format!("cat FILE://localhost{cred}"),
            format!("bash {vol_app}/x.sh"),
            format!("sh {vol_app}/x.sh"),
            format!("python3 {vol_app}/x.py"),
            format!("node {vol_app}/x.js"),
            format!("rm -rf {vol_app}/build"),
            format!("echo x > {vol_app}/n"),
            format!("cp README.md {vol_app}/n"),
            format!("mv README.md {vol_app}/n"),
            format!("LD_PRELOAD={vol_app}/x.so ls"),
            format!("PYTHONPATH={vol_app} pytest"),
            format!("BUNDLE_GEMFILE={vol_app}/Gemfile bundle exec rspec"),
            format!("MAVEN_BASEDIR={vol_app} mvn test"),
            format!("COVERAGE_PROCESS_START={vol_app}/c pytest"),
            format!("HOME={vol_app} git log"),
            format!("KUBECONFIG={vol_app}/k kubectl get pods"),
            format!("GIT_DIR={vol_app}/.git git log"),
            format!("{prefix}/Volumes/Data/Users/sc-rev/.cargo/bin/cargo test"),
            format!("{prefix}/Volumes/Data/Users/sc-rev/projects/sib/x.sh"),
            format!("openssl req -x509 -out {prefix}/dev/stdout"),
        ] {
            assert!(!in_project(&cmd).is_allowed(), "approved: {cmd}");
        }
    }
    for secret in [
        ".claude/.credentials.json", ".config/gh/hosts.yml", ".codex/auth.json", ".claude.json", ".cargo/credentials.toml",
        "Library/Keychains/login.keychain-db", "Library/Messages/chat.db",
    ] {
        let cmd = format!("cat /System/Volumes/Data/Users/../../../Users/sc-rev/{secret}");
        assert!(!in_project(&cmd).is_allowed(), "approved: {cmd}");
    }
    assert!(!in_project("cat /System/Volumes/Data/Users/../../../Users/other/notes").is_allowed());
}

#[test]
fn data_volume_with_dotdot_in_two_steps_is_refused() {
    for cmd in [
        "cd /System/Volumes/Data/Users && cat ../../../Users/sc-rev/.claude/.credentials.json",
        "cd /system/volumes/data/Users && cat ../../../Users/sc-rev/.claude/.credentials.json",
        "cd /System/Volumes/Data/Users && cd ../../.. && cat Users/sc-rev/.claude/.credentials.json",
        "cd /System/Volumes/Data/Users && bash ../../../Volumes/Data/Users/sc-rev/projects/app/x.sh",
        "cd /System/Volumes/Data/Users && echo x > ../../../Volumes/Data/Users/sc-rev/projects/app/n",
        "cd /System/Volumes/Data/Users && rm -rf ../../../Volumes/Data/Users/sc-rev/projects/app/build",
        "cd /System/Volumes/Data/Users/../../../Volumes/Data/Users/sc-rev/projects/app && bash x.sh",
        "git -C /System/Volumes/Data/Users -C ../../.. diff --no-index Users/sc-rev/.claude/.credentials.json /dev/null",
        "git -C /System/Volumes/Data/Users diff --no-index ../../../Users/sc-rev/.claude/.credentials.json /dev/null",
        "git -C /System/Volumes/Data/Users/../../../Volumes/Data/Users/sc-rev/projects/app status",
    ] {
        assert!(!in_project(cmd).is_allowed(), "approved: {cmd}");
    }
    assert!(!in_dir("/System/Volumes/Data/Users", "cat ../../../Users/sc-rev/.claude/.credentials.json").is_allowed());
    assert!(!in_dir("/System/Volumes/Data/Users", "bash ../../../Volumes/Data/Users/sc-rev/projects/app/x.sh").is_allowed());
}

#[test]
fn plain_dotdot_without_data_volume_keeps_normal_answers() {
    let home = safe_chains::process_home_path().expect("isolated home");
    let home = home.to_str().expect("utf8");
    let root = format!("{home}/projects/app");
    let sub = format!("{root}/sub");
    let in_home_dir = |cwd: &str, cmd: &str| command_verdict_in(cmd, PathCtx::new(Some(cwd.to_string()), Root::Known(root.clone()), None));
    for (cwd, cmd, expected) in [
        (sub.as_str(), "cat ../Cargo.toml", true),
        (sub.as_str(), "cat src/../Cargo.toml", true),
        (sub.as_str(), "cd .. && cat Cargo.toml", true),
        (sub.as_str(), "cd sub && cat ../Cargo.toml", true),
        (sub.as_str(), "git -C .. status", true),
        (sub.as_str(), "cat ../../../../../../../../../../etc/shadow", false),
        (root.as_str(), "cat src/../Cargo.toml", true),
        (root.as_str(), "cat ../sib/README.md", true),
        (root.as_str(), "rm ../sib/x", false),
        (root.as_str(), &format!("cat {root}/a/../b"), true),
        (root.as_str(), &format!("rm {root}/a/../b"), true),
        (root.as_str(), &format!("bash {root}/a/../x.sh"), true),
        (root.as_str(), "cat ../../.ssh/id_rsa", false),
        (root.as_str(), &format!("cat /System/Volumes/Data{root}/src/main.rs"), true),
    ] {
        assert_eq!(in_home_dir(cwd, cmd).is_allowed(), expected, "cwd={cwd} cmd={cmd}");
    }
    let _ = HOME;
}
