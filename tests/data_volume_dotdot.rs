//! A path with the macOS data-volume prefix and a `..` component anywhere in it names no known
//! folder. Every surface — reads, writes, deletes, running code, variables, `cd` and `git -C` —
//! must refuse it, while plain `..` without the data-volume prefix keeps its normal verdicts.

#[path = "support/isolate_home.rs"]
mod isolate_home;
#[path = "support/outside_dir.rs"]
mod outside_dir;

#[path = "support/hooks.rs"]
mod hooks;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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
        ".claude/.credentials.json", ".config/gh/hosts.yml", ".codex/auth.json", ".claude.json", ".cargo/credentials.toml",
        "Library/Keychains/login.keychain-db", "Library/Messages/chat.db",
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
        r#"cd "/Volumes/Macintosh HD/home" && cat ../../Data/Users/sc-rev/.claude/.credentials.json"#,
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
        ("cat /tmp/../../Users/sc-rev/.claude/.credentials.json", "cat /private/tmp/../../Users/sc-rev/.claude/.credentials.json", false),
        ("cat /var/../../Users/sc-rev/.claude/.credentials.json", "cat /private/var/../../Users/sc-rev/.claude/.credentials.json", false),
        ("cat /etc/../../Users/sc-rev/.claude/.credentials.json", "cat /private/etc/../../Users/sc-rev/.claude/.credentials.json", false),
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
    let dv_prefix =
        if root.starts_with("/var/") || root.starts_with("/tmp/") { "/System/Volumes/Data/private" } else { "/System/Volumes/Data" };
    let dv_root = format!("{dv_prefix}{root}");
    let dv_sub = format!("{dv_prefix}{sub}");
    let run_dv = |cwd: &str, cmd: &str| command_verdict_in(cmd, PathCtx::new(Some(cwd.to_string()), Root::Known(dv_root.clone()), None));
    let run_plain = |cwd: &str, cmd: &str| command_verdict_in(cmd, PathCtx::new(Some(cwd.to_string()), Root::Known(root.clone()), None));

    for (plain_cwd, dv_cwd, cmd, expected) in [
        (root.as_str(), dv_root.as_str(), "cat ../sib/README.md", true),
        (root.as_str(), dv_root.as_str(), "cd sub && cat ../Cargo.toml", true),
        (root.as_str(), dv_root.as_str(), "cd .. && cat sib/README.md", true),
        (root.as_str(), dv_root.as_str(), "git -C .. status", false),
        (sub.as_str(), dv_sub.as_str(), "git -C .. status", true),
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
    assert!(run_users_dv("cat src/../a").is_allowed());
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

struct ModeGuard(PathBuf);

impl Drop for ModeGuard {
    fn drop(&mut self) {
        if let Ok(meta) = std::fs::metadata(&self.0) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = std::fs::set_permissions(&self.0, perms);
        }
    }
}

struct LinkFixture {
    _tmp: tempfile::TempDir,
    home: PathBuf,
    root: String,
    #[cfg(target_os = "macos")]
    unknown_root: String,
    parent_linked_root: String,
    _locked_guard: ModeGuard,
}

impl LinkFixture {
    fn new() -> Self {
        // On Linux a link out of the project would land in a temporary root, and the build folder can be
        // inside the real home, which is another user's beside this fixture's made-up one.
        let tmp = if cfg!(target_os = "macos") {
            hooks::canonical_tempdir()
        } else {
            outside_dir::writable_outside().unwrap_or_else(|| outside_dir::uncovered())
        };
        let base = tmp.path().to_str().expect("utf-8").to_string();
        let base_short = base.strip_prefix("/private").unwrap_or(&base).to_string();
        let home = PathBuf::from(format!("{base_short}/fake-home"));
        let root = format!("{base_short}/fake-home/projects/app");
        let unknown_root = format!("{base_short}/loose-app");
        let outside = format!("{base_short}/outside/evil");
        let real_parent = format!("{base_short}/real-parent");
        let link_parent = format!("{base_short}/link-parent");

        for dir in [
            format!("{root}/a/b"),
            format!("{root}/sub/deep"),
            format!("{root}/other"),
            format!("{root}/locked/sub"),
            format!("{unknown_root}/a/b"),
            format!("{unknown_root}/sub"),
            format!("{unknown_root}/other"),
            outside.clone(),
            format!("{base_short}/fake-home/.claude"),
            format!("{real_parent}/app/sub"),
            format!("{real_parent}/app/other"),
        ] {
            std::fs::create_dir_all(&dir).expect("mkdir");
        }
        std::fs::write(format!("{root}/other/a.txt"), "ok\n").expect("write");
        std::fs::write(format!("{root}/other/x.sh"), "echo ok\n").expect("write");
        std::fs::write(format!("{root}/x.sh"), "echo ok\n").expect("write");
        std::fs::write(format!("{outside}/x.sh"), "echo evil\n").expect("write");
        std::fs::write(format!("{base_short}/fake-home/.claude/.credentials.json"), "{}\n").expect("write");

        std::os::unix::fs::symlink(&outside, format!("{root}/a/b/ol")).expect("symlink ol");
        std::os::unix::fs::symlink(&outside, format!("{unknown_root}/a/b/ol")).expect("symlink unknown ol");
        std::os::unix::fs::symlink("sub", format!("{root}/same_link")).expect("symlink same_link");
        std::os::unix::fs::symlink("sub/deep", format!("{root}/deep_link")).expect("symlink deep_link");
        std::os::unix::fs::symlink("loop_b", format!("{root}/loop_a")).expect("symlink loop_a");
        std::os::unix::fs::symlink("loop_a", format!("{root}/loop_b")).expect("symlink loop_b");
        std::os::unix::fs::symlink(&real_parent, &link_parent).expect("symlink link_parent");

        #[cfg(target_os = "macos")]
        {
            for dir in [&root, &unknown_root] {
                std::os::unix::fs::symlink("/home", format!("{dir}/a/b/hl")).expect("symlink hl");
                std::os::unix::fs::symlink("/System/Volumes/Data/Users", format!("{dir}/a/b/dl")).expect("symlink dl");
            }
        }

        let locked = PathBuf::from(format!("{root}/locked"));
        let mut perms = std::fs::metadata(&locked).expect("meta").permissions();
        perms.set_mode(0o000);
        std::fs::set_permissions(&locked, perms).expect("chmod 000");

        Self {
            _tmp: tmp,
            home,
            root,
            #[cfg(target_os = "macos")]
            unknown_root,
            parent_linked_root: format!("{link_parent}/app"),
            _locked_guard: ModeGuard(locked),
        }
    }

    fn cli_allows(&self, root: &str, cmd: &str) -> bool {
        Command::new(hooks::binary())
            .args(["--cwd", root, "--root", root, cmd])
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("run safe-chains cli")
            .code()
            == Some(0)
    }

    fn hook_allows(&self, cwd: &str, cmd: &str) -> bool {
        let envelope = serde_json::json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "Bash",
            "cwd": cwd,
            "tool_input": { "command": cmd },
        });
        let (stdout, _, code) = hooks::run_hook_in(&[], &envelope.to_string(), Some(Path::new(cwd)), Some(&self.home));
        assert_eq!(code, 0, "hook failed for cwd={cwd} cmd={cmd}");
        stdout.contains(r#""permissionDecision":"allow""#)
    }
}

#[cfg(target_os = "macos")]
#[test]
fn six_reported_lines_ask_in_cli_and_claude_hook_json() {
    let f = LinkFixture::new();
    assert!(f.hook_allows(&f.root, "bash x.sh"), "precondition: known-root hook allows plain bash x.sh");
    let six = [
        "cd a/b/hl/../../Data/Users/sc-rev/.claude && cat .credentials.json",
        "cd a/b/hl/../../Data/Users/sc-rev && echo x > .zshrc",
        "cd a/b/dl/../Users/sc-rev/.claude && cat .credentials.json",
        "cd a/b/hl/../../Data/Users/sc-rev && rm -rf Documents",
        "cd a/b/hl/../../Data/private/tmp/evil && bash x.sh",
        "cd a/b/dl/../private/tmp/evil && bash x.sh",
    ];
    for cmd in six {
        assert!(!f.cli_allows(&f.root, cmd), "CLI approved: {cmd}");
        assert!(!f.hook_allows(&f.root, cmd), "known-root hook approved: {cmd}");
        assert!(!f.hook_allows(&f.unknown_root, cmd), "unknown-folder hook approved: {cmd}");
    }
    for cmd in [
        "cd a/b/hl && cd ../../Data/Users/sc-rev/.claude && cat .credentials.json",
        "cd a/b/dl && cd ../Users/sc-rev/.claude && cat .credentials.json",
        "cd a/b/hl && cat ../../Data/Users/sc-rev/.claude/.credentials.json",
        "pushd a/b/hl/../../Data/Users/sc-rev/.claude && cat .credentials.json",
    ] {
        assert!(!f.cli_allows(&f.root, cmd), "CLI approved: {cmd}");
        assert!(!f.hook_allows(&f.root, cmd), "hook approved: {cmd}");
    }
}

#[test]
fn cd_through_outside_or_divergent_link_asks_while_same_place_keeps_answer() {
    let f = LinkFixture::new();
    let abs_ol = format!("{}/a/b/ol/../evil", f.root);
    let abs_plain = format!("{}/sub/../other", f.root);
    for cmd in [
        "cd a/b/ol/../evil && bash x.sh".to_string(),
        "cd ./a/b/ol/../evil && bash x.sh".to_string(),
        format!("cd {abs_ol} && bash x.sh"),
        "cd a/b/ol && cd ../evil && bash x.sh".to_string(),
        "cd a/b/ol && cd .. && echo x > a.txt".to_string(),
        "cd a/b/ol && cd .. && git status".to_string(),
        "pushd a/b/ol/../evil && bash x.sh".to_string(),
        "cd a/b/ol && cat ../../fake-home/.claude/.credentials.json".to_string(),
        "cd a/b/ol && bash ../evil/x.sh".to_string(),
        "cd deep_link/.. && echo x > .git/config".to_string(),
        "cd deep_link/../.. && git status".to_string(),
        "cd deep_link/../../.. && echo x > a.txt".to_string(),
        "cd locked/sub/.. && echo x > a.txt".to_string(),
        "cd locked/sub/.. && bash x.sh".to_string(),
        "cd loop_a/.. && echo x > a.txt".to_string(),
    ] {
        assert!(!f.cli_allows(&f.root, &cmd), "CLI approved: {cmd}");
        assert!(!f.hook_allows(&f.root, &cmd), "hook approved: {cmd}");
    }
    for cmd in [
        "cd sub/../other && cat a.txt".to_string(),
        "cd sub/../other && echo x > a.txt".to_string(),
        "cd sub/../other && bash x.sh".to_string(),
        format!("cd {abs_plain} && echo x > a.txt"),
        "cd sub && cd ../other && echo x > a.txt".to_string(),
        "cd same_link/.. && echo x > a.txt".to_string(),
        "cd same_link/../other && echo x > a.txt".to_string(),
        "cd same_link/../other && bash x.sh".to_string(),
        "cd same_link && cd ../other && echo x > a.txt".to_string(),
        "cd deep_link/.. && echo x > a.txt".to_string(),
        "cd deep_link && cd .. && git status".to_string(),
    ] {
        assert!(f.cli_allows(&f.root, &cmd), "CLI refused ordinary/same-place cd: {cmd}");
        assert!(f.hook_allows(&f.root, &cmd), "hook refused ordinary/same-place cd: {cmd}");
    }
    assert!(
        f.cli_allows(&f.parent_linked_root, "cd sub/../other && echo x > a.txt"),
        "symlinked parent ancestor with plain sub/../other keeps its answer"
    );
}

#[test]
fn external_volume_home_folder_keeps_released_dotdot_answers() {
    let ext_root = "/Volumes/Ext/home/me/app";
    let in_ext = |cmd: &str| command_verdict_in(cmd, PathCtx::new(Some(ext_root.to_string()), Root::Known(ext_root.to_string()), None));
    for cmd in ["cat ../sib/a", "cat src/../a", "bash src/../x.sh", "cd sub && cat ../a"] {
        assert!(in_ext(cmd).is_allowed(), "external volume refused: {cmd}");
    }
    assert!(in_project("cat /Volumes/usb/home/../a").is_allowed(), "external usb volume home refused");
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(32))]
    #[test]
    fn cd_dotdot_asks_whenever_spelled_and_followed_places_differ(
        kind in 0usize..5,
        form in 0usize..4,
    ) {
        let f = LinkFixture::new();
        let (first, tail, both_inside_root) = match kind {
            0 => ("sub", "../other", true),
            1 => ("same_link", "../other", true),
            2 => ("deep_link", "..", true),
            3 => ("a/b/ol", "../evil", false),
            _ => ("deep_link", "../../..", false),
        };
        let cmd = match form {
            0 => format!("cd {first}/{tail} && echo x > a.txt"),
            1 => format!("cd ./{first}/{tail} && echo x > a.txt"),
            2 => format!("cd {}/{first}/{tail} && echo x > a.txt", f.root),
            _ => format!("cd {first} && cd {tail} && echo x > a.txt"),
        };
        let verdict = command_verdict_in(&cmd, PathCtx::new(Some(f.root.clone()), Root::Known(f.root.clone()), None));
        proptest::prop_assert_eq!(verdict.is_allowed(), both_inside_root, "cmd={}", cmd);
    }
}
