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
        (root.as_str(), "cat ../home/README.md", true),
        (root.as_str(), "cat home/../README.md", true),
        (root.as_str(), "cd home/.. && cat README.md", true),
        (root.as_str(), "cd ../home && cat README.md", true),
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

#[cfg(target_os = "macos")]
#[test]
fn home_with_dotdot_is_refused_in_every_spelling_and_surface() {
    let prefixes = [
        "/home/../..",
        "/Home/../..",
        "/HOME/../..",
        "/\u{210E}ome/../..",
        "//home//../..",
        "/./home/./../..",
        "/home/x/../../..",
        "/private/../home/../..",
        "/.nofollow/home/../..",
        "/.resolve/0/home/../..",
        "/Users/sc-rev/projects/app/../../../../home/../..",
        "../../../../home/../..",
        "/.VolumeIcon.icns/../..",
    ];
    for prefix in prefixes {
        let cred = format!("{prefix}/Data/Users/sc-rev/.claude/.credentials.json");
        let app = format!("{prefix}/Data/Users/sc-rev/projects/app");
        for cmd in [
            format!("cat {cred}"),
            format!("cat < {cred}"),
            format!("head {cred}"),
            format!("jq . {cred}"),
            format!("cp {cred} ./creds"),
            format!("cat file://{cred}"),
            format!("cat FILE://localhost{cred}"),
            format!("bash {app}/x.sh"),
            format!("sh {app}/x.sh"),
            format!("python3 {app}/x.py"),
            format!("node {app}/x.js"),
            format!("rm -rf {app}/build"),
            format!("echo x > {app}/n"),
            format!("cp README.md {app}/n"),
            format!("mv README.md {app}/n"),
            format!("LD_PRELOAD={app}/x.so ls"),
            format!("PYTHONPATH={app} pytest"),
            format!("BUNDLE_GEMFILE={app}/Gemfile bundle exec rspec"),
            format!("MAVEN_BASEDIR={app} mvn test"),
            format!("COVERAGE_PROCESS_START={app}/c pytest"),
            format!("HOME={app} git log"),
            format!("KUBECONFIG={app}/k kubectl get pods"),
            format!("GIT_DIR={app}/.git git log"),
            format!("{prefix}/Data/Users/sc-rev/.cargo/bin/cargo test"),
            format!("{prefix}/Data/Users/sc-rev/projects/sib/x.sh"),
            format!("openssl req -x509 -out {prefix}/Data/private/tmp/out"),
        ] {
            assert!(!in_project(&cmd).is_allowed(), "approved: {cmd}");
        }
    }
    for cmd in [
        r#"cat "/Volumes/Macintosh HD/home/../../Data/Users/sc-rev/.claude/.credentials.json""#,
        r#"bash "/Volumes/Macintosh HD/home/../../Data/Users/sc-rev/projects/app/x.sh""#,
        r#"echo x > "/Volumes/Macintosh HD/home/../../Data/Users/sc-rev/projects/app/n""#,
        r#"rm -rf "/Volumes/Macintosh HD/home/../../Data/Users/sc-rev/projects/app/build""#,
        r#"GIT_DIR="/Volumes/Macintosh HD/home/../../Data/Users/sc-rev/projects/app/.git" git log"#,
        "cat /hom*/../../Data/Users/sc-rev/.claude/.credentials.json",
        "cat /h[o]me/../../Data/Users/sc-rev/.claude/.credentials.json",
        "cat /h?me/../../Data/Users/sc-rev/.claude/.credentials.json",
        "cat /home/*/../../../Data/Users/sc-rev/.claude/.credentials.json",
        "P=/home/../../Data; cat $P/Users/sc-rev/.claude/.credentials.json",
        "P=/home; cat $P/../../Data/Users/sc-rev/.claude/.credentials.json",
        "for f in /home/../../Data/Users/sc-rev/.claude/.credentials.json; do cat \"$f\"; done",
        "cat /{home,tmp}/../../Data/Users/sc-rev/.claude/.credentials.json",
        r#"cat /"ho"me/../../Data/Users/sc-rev/.claude/.credentials.json"#,
        "cat /home/../../../Volumes/Data/Users/sc-rev/.claude/.credentials.json",
    ] {
        assert!(!in_project(cmd).is_allowed(), "approved: {cmd}");
    }
    for secret in [
        ".claude/.credentials.json",
        ".config/gh/hosts.yml",
        ".codex/auth.json",
        ".claude.json",
        ".cargo/credentials.toml",
        "Library/Keychains/login.keychain-db",
        "Library/Messages/chat.db",
    ] {
        let cmd = format!("cat /home/../../Data/Users/sc-rev/{secret}");
        assert!(!in_project(&cmd).is_allowed(), "approved: {cmd}");
    }
    assert!(!in_project("cat /home/../../Data/Users/other/notes").is_allowed());
}

#[cfg(target_os = "macos")]
#[test]
fn home_with_dotdot_in_two_steps_is_refused() {
    for cmd in [
        "cd /home && cat ../../Data/Users/sc-rev/.claude/.credentials.json",
        "cd /HOME && cat ../../Data/Users/sc-rev/.claude/.credentials.json",
        "cd /home && cd ../.. && cat Data/Users/sc-rev/.claude/.credentials.json",
        "cd -P /home && cat ../../Data/Users/sc-rev/.claude/.credentials.json",
        "cd -L /home && cat ../../Data/Users/sc-rev/.claude/.credentials.json",
        "cd -P /home && cd ../../Data/Users/sc-rev/.claude && cat .credentials.json",
        "cd /home/../../Data/Users/sc-rev/.claude && cat .credentials.json",
        "cd /home/../../Data/Users/sc-rev/.claude && cat ../foo",
        r#"cd "/Volumes/Macintosh HD/home/../../Data/Users/sc-rev/.claude" && cat .credentials.json"#,
        r#"cd -P "/Volumes/Macintosh HD/home" && cat ../../Data/Users/sc-rev/.claude/.credentials.json"#,
        "cd /home && bash ../../Data/Users/sc-rev/projects/app/x.sh",
        "cd /home && echo x > ../../Data/Users/sc-rev/projects/app/n",
        "cd /home && rm -rf ../../Data/Users/sc-rev/projects/app/build",
        "git -C /home -C ../.. diff --no-index Data/Users/sc-rev/.claude/.credentials.json /dev/null",
        "git -C /home diff --no-index ../../Data/Users/sc-rev/.claude/.credentials.json /dev/null",
        "git -C /home/../../Data/Users/sc-rev/projects/app status",
    ] {
        assert!(!in_project(cmd).is_allowed(), "approved: {cmd}");
    }
    assert!(!in_dir("/home", "cat ../../Data/Users/sc-rev/.claude/.credentials.json").is_allowed());
    assert!(!in_dir("/home", "bash ../../Data/Users/sc-rev/projects/app/x.sh").is_allowed());
}

#[cfg(target_os = "macos")]
#[test]
fn project_symlink_to_home_or_data_volume_followed_by_dotdot_is_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path().canonicalize().expect("canon");
    let base = base.to_str().expect("utf8");
    let base = base.strip_prefix("/private").unwrap_or(base);
    let root = format!("{base}/projects/app");
    std::fs::create_dir_all(format!("{root}/sub")).expect("mkdir");
    std::fs::write(format!("{root}/Cargo.toml"), "").expect("write");
    std::os::unix::fs::symlink("/home", format!("{root}/homelink")).expect("symlink /home");
    std::os::unix::fs::symlink("/System/Volumes/Data/Users", format!("{root}/dvlink")).expect("symlink data volume");
    std::os::unix::fs::symlink("/home/../../Data/Users", format!("{root}/home_dotdot")).expect("symlink /home/..");
    std::os::unix::fs::symlink("sub", format!("{root}/local_link")).expect("symlink sub");

    let run = |cmd: &str| command_verdict_in(cmd, PathCtx::new(Some(root.clone()), Root::Known(root.clone()), None));
    assert!(run("cat local_link/../Cargo.toml").is_allowed(), "ordinary project symlink stays approved");
    for cmd in [
        "cat homelink/../../Data/Users/sc-rev/.claude/.credentials.json",
        "echo x > homelink/../../Data/Users/sc-rev/projects/app/n",
        "rm -rf homelink/../../Data/Users/sc-rev/projects/app/build",
        "bash homelink/../../Data/Users/sc-rev/projects/app/x.sh",
        "cd homelink && cat ../../Data/Users/sc-rev/.claude/.credentials.json",
        "git -C homelink/.. status",
        "cat dvlink/../../../Users/sc-rev/.claude/.credentials.json",
        "echo x > dvlink/../../../Volumes/Data/Users/sc-rev/projects/app/n",
        "rm -rf dvlink/../../../Volumes/Data/Users/sc-rev/projects/app/build",
        "bash dvlink/../../../Volumes/Data/Users/sc-rev/projects/app/x.sh",
        "cd dvlink && cat ../../../Users/sc-rev/.claude/.credentials.json",
        "git -C dvlink/.. status",
        "cat home_dotdot/sc-rev/.claude/.credentials.json",
    ] {
        assert!(!run(cmd).is_allowed(), "approved: {cmd}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn tmp_var_and_etc_are_followed_and_dotdot_matches_real_path() {
    for (short, real, expected) in [
        ("cat /tmp/sub/../x", "cat /private/tmp/sub/../x", true),
        ("echo x > /tmp/sub/../x", "echo x > /private/tmp/sub/../x", true),
        ("cat /var/../tmp/x", "cat /private/var/../tmp/x", true),
        ("cat /etc/../tmp/x", "cat /private/etc/../tmp/x", true),
        ("cat /tmp/../etc/shadow", "cat /private/tmp/../etc/shadow", false),
        ("cat /var/../etc/shadow", "cat /private/var/../etc/shadow", false),
        ("cat /etc/../etc/shadow", "cat /private/etc/../etc/shadow", false),
        (
            "cat /tmp/../../Users/sc-rev/.claude/.credentials.json",
            "cat /private/tmp/../../Users/sc-rev/.claude/.credentials.json",
            false,
        ),
        (
            "cat /var/../../Users/sc-rev/.claude/.credentials.json",
            "cat /private/var/../../Users/sc-rev/.claude/.credentials.json",
            false,
        ),
        (
            "cat /etc/../../Users/sc-rev/.claude/.credentials.json",
            "cat /private/etc/../../Users/sc-rev/.claude/.credentials.json",
            false,
        ),
    ] {
        let short_v = in_project(short).is_allowed();
        let real_v = in_project(real).is_allowed();
        assert_eq!(short_v, real_v, "short `{short}` differed from real `{real}`");
        assert_eq!(short_v, expected, "unexpected verdict for `{short}`");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn session_reported_in_data_volume_spelling_keeps_ordinary_dotdot_answers() {
    let home = safe_chains::process_home_path().expect("isolated home");
    let home = home.to_str().expect("utf8");
    let root = format!("{home}/projects/app");
    let sub = format!("{root}/sub");
    let dv_prefix = if root.starts_with("/var/") || root.starts_with("/tmp/") {
        "/System/Volumes/Data/private"
    } else {
        "/System/Volumes/Data"
    };
    let dv_root = format!("{dv_prefix}{root}");
    let dv_sub = format!("{dv_prefix}{sub}");
    let run_dv = |cwd: &str, cmd: &str| command_verdict_in(cmd, PathCtx::new(Some(cwd.to_string()), Root::Known(dv_root.clone()), None));
    let run_plain = |cwd: &str, cmd: &str| command_verdict_in(cmd, PathCtx::new(Some(cwd.to_string()), Root::Known(root.clone()), None));

    for (plain_cwd, dv_cwd, cmd, expected) in [
        (root.as_str(), dv_root.as_str(), "cat ../sib/README.md", true),
        (root.as_str(), dv_root.as_str(), "cd sub && cat ../Cargo.toml", true),
        (root.as_str(), dv_root.as_str(), "cd .. && cat sib/README.md", true),
        (root.as_str(), dv_root.as_str(), "git -C .. status", true),
        (sub.as_str(), dv_sub.as_str(), "cat ../Cargo.toml", true),
        (sub.as_str(), dv_sub.as_str(), "cd .. && cat Cargo.toml", true),
        (root.as_str(), dv_root.as_str(), "rm ../sib/x", false),
        (root.as_str(), dv_root.as_str(), "cat ../../.ssh/id_rsa", false),
        (root.as_str(), dv_root.as_str(), "cat /System/Volumes/Data/Users/../../../Users/sc-rev/.claude/.credentials.json", false),
    ] {
        assert_eq!(run_dv(dv_cwd, cmd).is_allowed(), expected, "dv cwd={dv_cwd} cmd={cmd}");
        assert_eq!(run_dv(dv_cwd, cmd).is_allowed(), run_plain(plain_cwd, cmd).is_allowed(), "mismatch for {cmd}");
    }

    let users_dv = "/System/Volumes/Data/Users/sc-rev/projects/app";
    let run_users_dv =
        |cmd: &str| command_verdict_in(cmd, PathCtx::new(Some(users_dv.to_string()), Root::Known(users_dv.to_string()), None));
    assert!(run_users_dv("cat ../sib/a").is_allowed());
    assert!(run_users_dv("cd sub && cat ../a").is_allowed());
    assert!(
        !run_users_dv("cd ../../../../.. && cat Data/Users/sc-rev/.claude/.credentials.json").is_allowed(),
        "climbing past the firmlink in a data-volume session must still ask"
    );
    assert!(
        !run_users_dv("cd ../../.. && cd ../.. && cat Data/Users/sc-rev/.claude/.credentials.json").is_allowed(),
        "two-step climb past the firmlink in a data-volume session must still ask"
    );
    assert!(
        !in_dir("/System/Volumes/Data/mnt", "cat ../../Data/Users/sc-rev/.claude/.credentials.json").is_allowed(),
        "non-firmlink folder under data volume must not strip the prefix"
    );
}
