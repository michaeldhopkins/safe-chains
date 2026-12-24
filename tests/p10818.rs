#[path = "support/isolate_home.rs"]
mod isolate_home;

use proptest::prelude::*;
use safe_chains::pathctx::{self, PathCtx, Root};
use safe_chains::verdict::{SafetyLevel, Verdict};
use safe_chains::{command_verdict, is_safe_command};

#[test]
fn nm_accepts_macos_flags_and_gates_sensitive_paths() {
    for line in [
        "nm -gU /usr/lib/system/libsystem_malloc.dylib", "nm -gU ./target/libfoo.a", "nm --arch arm64 ./foo.o", "nm --size-sort -n a.out",
        "nm -WX any ./foo.o",
    ] {
        assert!(is_safe_command(line), "{line} must approve");
    }
    for line in ["nm ~/.ssh/id_ed25519", "nm -gU ~/.ssh/id_rsa", "nm -gU /etc/shadow"] {
        assert!(!is_safe_command(line), "{line} must not approve");
    }
}

#[test]
fn swiftc_allows_version_parse_typecheck_and_refuses_code_loaders_and_response_files() {
    for line in [
        "swiftc --version",
        "swiftc -version",
        "xcrun swiftc --version",
        "swiftc -parse Sources/App.swift",
        "xcrun swiftc -parse ios/App/Sources/Sync.swift ios/App/Sources/Upload.swift",
        "swiftc -typecheck -swift-version 6 Sources/App.swift",
        "xcrun --sdk macosx swiftc -typecheck -module-name App -target arm64-apple-macosx15.0 Sources/App.swift",
        "swiftc -parse -I ./Sources -F ./Frameworks Sources/App.swift",
    ] {
        assert!(is_safe_command(line), "{line} must approve");
    }
    for line in [
        "swiftc Sources/App.swift",
        "swiftc -o /tmp/a.out Sources/App.swift",
        "swiftc -emit-executable Sources/App.swift",
        "swiftc -parse @args.txt Sources/App.swift",
        "xcrun swiftc -parse @~/.ssh/id_rsa Sources/App.swift",
        "swiftc -typecheck @./flags.txt Sources/App.swift",
        "swiftc -parse -load-plugin-executable /tmp/plugin#Mod Sources/App.swift",
        "swiftc -typecheck -load-plugin-library /tmp/lib.dylib Sources/App.swift",
        "swiftc -typecheck -plugin-path /tmp/plugins Sources/App.swift",
        "swiftc -typecheck -external-plugin-path /tmp/plugins#/tmp/server Sources/App.swift",
        "swiftc -parse -Xfrontend -load-plugin-library -Xfrontend /tmp/lib.dylib Sources/App.swift",
        "swiftc -typecheck -Xcc -fplugin=/tmp/p.so Sources/App.swift",
        "swiftc -parse ~/.ssh/id_rsa",
        "swiftc -typecheck -I /tmp/evil Sources/App.swift",
        "swiftc -typecheck -sdk /tmp/evil.sdk Sources/App.swift",
    ] {
        assert!(!is_safe_command(line), "{line} must not approve");
    }
}

#[test]
fn xcrun_swift_format_format_in_place_and_xcrun_env_sdkroot() {
    for line in [
        "xcrun swift-format format --in-place ios/WeirPodcasts/Tests/ScrollInsetLayoutTests.swift",
        "xcrun swift-format format --in-place --recursive ios/WeirPodcasts/Sources ios/WeirPodcasts/Tests ios/WeirPodcasts/UITests",
        "xcrun swift-format format -i ios/WeirPodcasts/Sources/ShowEpisodeRowView.swift ios/WeirPodcasts/Sources/QueueView.swift",
        "swift-format format --in-place --configuration .swift-format.json Sources/App.swift",
        "SDKROOT=macosx xcrun swift-format lint Sources/",
        "DEVELOPER_DIR=./Developer xcrun swift-format lint Sources/",
        "TOOLCHAINS=default xcrun swift-format lint Sources/",
        "xcrun --sdk macosx swift-format format -i Sources/App.swift",
    ] {
        assert!(is_safe_command(line), "{line} must approve");
    }
    assert_eq!(command_verdict("xcrun swift-format format -i Sources/App.swift"), Verdict::Allowed(SafetyLevel::SafeWrite));
    for line in [
        "xcrun swift-format format -i ~/.ssh/id_rsa",
        "xcrun swift-format format --in-place /etc/hosts",
        "xcrun swift-format format -i Sources/App.swift ~/.zshrc",
        "xcrun swift-format format --in-place --follow-symlinks -r Sources/",
        "xcrun swift-format format -i --configuration ~/.ssh/id_rsa Sources/App.swift",
        "xcrun --sdk /tmp/evil.sdk swift-format lint Sources/",
        "xcrun --sdk=/tmp/evil.sdk swift-format lint Sources/",
        "SDKROOT=/tmp/evil.sdk xcrun swift-format lint Sources/",
        "DEVELOPER_DIR=/tmp/evil xcrun swift-format lint Sources/",
        "TOOLCHAINS=/tmp/evil xcrun swift-format lint Sources/",
    ] {
        assert!(!is_safe_command(line), "{line} must not approve");
    }
}

#[test]
fn git_fsck_config_and_init_inside_project() {
    for line in [
        "git fsck",
        "git fsck --unreachable --no-reflogs",
        "git fsck --connectivity-only --strict",
        "git config --get user.name",
        "git config --get --local user.name",
        "git config --local --get user.name",
        "git config get user.name",
        "git config get --local user.name",
        "git config --get-all remote.origin.fetch",
        "git config -f .gitmodules --list",
        "git config --list -f .gitmodules",
        "git config --blob HEAD:.gitmodules --get submodule.foo.url",
        "git config -h",
        "git config --help",
        "git init",
        "git init -b main .scratch/vcs/git-main",
        "git -C .scratch/explore/plain init -q",
    ] {
        assert!(is_safe_command(line), "{line} must approve");
    }
    for line in [
        "git fsck --lost-found",
        "git config --list",
        "git config -l",
        "git config --list --local",
        "git config --local --list",
        "git config --global --list",
        "git config --name-only --list",
        "git config list",
        "git config --get http.extraheader",
        "git config --get http.https://github.com/.extraheader",
        "git config --get url.https://example.com/.insteadOf",
        "git config --get credential.helper",
        "git config --get-regexp '.*'",
        "git config --get-regexp '^user\\.'",
        "git config --get-regexp '^user\\.[](]|http'",
        "git config --get-regexp '^user\\.[\\]|http'",
        "git config --get-regexp '^remote\\.'",
        "git config get --regexp '^branch\\.'",
        "git config --get-regexp 'http.*'",
        "git config --get-regexp 'remote.*'",
        "git config -f .gitmodules --includes --list",
        "git config -f .gitconfig --list",
        "git config -f ~/.aws/credentials --list",
        "git init --template=/tmp/tmpl .scratch/repo",
        "git init --separate-git-dir=/tmp/g .scratch/repo",
        "git init --separate-git-dir=./hooks-dir .scratch/repo",
        "git init /tmp/repo",
        "git -C /tmp/repo init -q",
        "git init ~/.ssh",
        "git init .git",
        "git init sub/.git",
        "git -c init.templateDir=/tmp/tmpl init .scratch/repo",
    ] {
        assert!(!is_safe_command(line), "{line} must not approve");
    }
}

#[test]
fn git_init_stays_inside_known_project_root() {
    let _ctx = pathctx::enter(PathCtx::new(Some("/work/u/proj".to_string()), Root::Known("/work/u/proj".to_string()), None));
    assert!(is_safe_command("git init"));
    assert!(is_safe_command("git init -b main .scratch/vcs/git-main"));
    assert!(is_safe_command("git -C .scratch/explore/plain init -q"));
    assert!(!is_safe_command("git init /tmp/repo"));
    assert!(!is_safe_command("git init ../sibling"));
    assert!(!is_safe_command("git -C /tmp/repo init -q"));
    assert!(!is_safe_command("git -C .. init -q"));
}

proptest! {
    #[test]
    fn swiftc_response_file_refused_in_every_position(
        prefix in proptest::sample::select(vec!["", "-parse ", "-typecheck ", "-parse -suppress-warnings "]),
        path in "[a-zA-Z0-9_./~-]{1,20}",
    ) {
        let cmd = format!("swiftc {prefix}@{path} Sources/App.swift");
        prop_assert!(!is_safe_command(&cmd), "response file must be refused: {cmd}");
    }

    #[test]
    fn git_config_token_sections_never_approve_in_any_case_or_form(
        section in proptest::sample::select(vec!["url", "URL", "http", "HTTP", "https", "credential", "Credential", "sendemail"]),
        key_tail in proptest::sample::select(vec!["extraheader", "insteadOf", "pushInsteadOf", "helper", "smtppass"]),
        action in proptest::sample::select(vec!["--get", "--get-all", "get"]),
        scope in proptest::sample::select(vec!["", "--local ", "--global ", "--worktree "]),
        order_after in any::<bool>(),
    ) {
        let key = format!("{section}.https://example.com/.{key_tail}");
        let cmd = if order_after {
            format!("git config {action} {scope}{key}")
        } else {
            format!("git config {scope}{action} {key}")
        };
        prop_assert!(!is_safe_command(&cmd), "token config key must not approve: {cmd}");
    }
}

proptest! {
    #[test]
    fn jq_never_runs_a_filter_it_has_not_read(
        others in "[nrcsSaejMCR]{0,3}",
        long in any::<bool>(),
        attached in any::<bool>(),
        file in "\\./[a-z]{1,8}\\.jq",
    ) {
        let option = if long { "--from-file".to_string() } else { format!("-{others}f") };
        let joint = match (attached, long) {
            (true, true) => "=",
            (true, false) => "",
            (false, _) => " ",
        };
        let line = format!("jq {option}{joint}{file} ./data.json");
        prop_assert!(!is_safe_command(&line), "a filter file can read the environment: {line}");
    }
}

proptest! {
    #[test]
    fn git_config_never_matches_keys_by_pattern(
        pattern in "\\^?[a-z]{2,8}(\\\\\\.)?[a-z\\[\\]\\(\\)\\\\|.*]{0,10}",
        form in proptest::sample::select(vec!["--get-regexp", "get --regexp", "--get --regexp", "--regexp --get"]),
        scope in proptest::sample::select(vec!["", "--local ", "--global "]),
    ) {
        let line = format!("git config {scope}{form} '{pattern}'");
        prop_assert!(!is_safe_command(&line), "a pattern reaches withheld keys: {line}");
    }
}

proptest! {
    #[test]
    fn a_swift_tool_override_never_runs_a_file_outside_the_project(
        tool in "[A-Z]{1,6}(_[A-Z]{1,8})?",
        form in proptest::sample::select(vec![("SWIFT_DRIVER_", "_EXEC"), ("SWIFT_DRIVER_", "_LIB"), ("SWIFT_EXEC_", ""), ("SWIFT_EXEC_", "_EXEC")]),
        run in proptest::sample::select(vec!["swiftc -parse Sources/App.swift", "swiftc -typecheck Sources/App.swift", "swift build"]),
        file in "/tmp/[a-z]{1,8}",
    ) {
        let line = format!("{}{tool}{}={file} {run}", form.0, form.1);
        prop_assert!(!is_safe_command(&line), "{line}");
    }
}

#[test]
fn a_response_file_is_refused_by_every_tool_that_expands_one() {
    let mut names: Vec<String> = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/commands/compile"))
        .unwrap()
        .filter_map(|entry| entry.unwrap().path().file_stem()?.to_str().map(String::from))
        .filter(|n| n.starts_with("llvm-"))
        .collect();
    names.extend(
        "nm objdump size strip strings readelf dwarfdump otool ar libtool dsymutil lipo ld lld ld.lld llc opt clang-format clang-tidy javap jdeps kotlinc scalac"
            .split(' ')
            .map(String::from),
    );
    let mut approved = Vec::new();
    for name in &names {
        for line in [format!("{name} @/etc/passwd"), format!("xcrun {name} @/etc/passwd"), format!("env {name} @/etc/passwd")] {
            if is_safe_command(&line) {
                approved.push(line);
            }
        }
    }
    assert!(approved.is_empty(), "{approved:#?}");
}

/// GNU ld and lld expand every argument that starts with `@` before they read their options, the
/// value of `-rpath` included, so a file in the project can hand them further options there.
#[test]
fn a_linker_expands_a_dyld_anchored_word_like_any_response_file() {
    for linker in ["ld", "lld", "ld.lld", "ld64.lld", "wasm-ld"] {
        for flag in ["-rpath", "--rpath", "-install_name"] {
            for word in ["@loader_path/x", "@executable_path/../lib", "@rpath/libfoo.dylib", "@rpath"] {
                let line = format!("{linker} {flag} {word} -o out a.o");
                assert!(!is_safe_command(&line), "{line}");
            }
        }
    }
    assert!(!is_safe_command("ld -r -o out.o @rpath/x"));
    assert!(is_safe_command("ld -rpath /usr/local/lib -o out a.o"));
}

proptest! {
    #[test]
    fn git_init_never_changes_who_can_write_the_repository(
        value in proptest::sample::select(vec!["", "=0666", "=0777", "=world", "=all", "=everybody", "=group", "=true", "=umask"]),
        before in proptest::sample::select(vec!["", "-q ", "--bare ", "-b main "]),
        directory in proptest::sample::select(vec!["", " repo", " .scratch/r"]),
    ) {
        let line = format!("git init {before}--shared{value}{directory}");
        prop_assert!(!is_safe_command(&line), "{line}");
    }
}

proptest! {
    #[test]
    fn unlink_is_judged_as_rm_of_the_one_file(
        path in proptest::sample::select(vec![
            "./a.txt", "build/out.txt", ".git/config", ".envrc", "/etc/hosts", "~/notes.txt", "~/.ssh/id_rsa", "../sibling", "/tmp/x", "$HOME/x", ".",
        ]),
        other in "\\./[a-z]{1,8}",
    ) {
        prop_assert_eq!(command_verdict(&format!("unlink {path}")).is_allowed(), command_verdict(&format!("rm {path}")).is_allowed(), "{}", path);
        let two = format!("unlink {other} {path}");
        prop_assert!(!is_safe_command(&two), "{two}");
    }
}

#[test]
fn unlink_removes_one_project_file_and_takes_no_option() {
    assert!(is_safe_command("unlink ./build/out.txt"));
    assert!(is_safe_command("unlink -- ./build/out.txt"));
    for line in ["unlink", "unlink -f ./a", "unlink -r ./a", "unlink ./a ./b", "unlink /etc/hosts"] {
        assert!(!is_safe_command(line), "{line}");
    }
}

#[test]
fn cargo_doc_takes_rustdoc_flags_through_config_and_nothing_else() {
    for line in [
        "cargo doc --config 'build.rustdocflags=[\"-D\", \"warnings\"]'",
        "cargo doc --config 'build.rustdocflags=\"-Dwarnings\"' --no-deps",
        "cargo doc --no-deps --config='build.rustdocflags=[\"--document-private-items\"]'",
    ] {
        assert!(is_safe_command(line), "{line} must approve");
    }
    for line in [
        "cargo doc --config 'build.rustc-wrapper=\"/tmp/x\"'",
        "cargo doc --config 'build.rustdoc=\"/tmp/x\"'",
        "cargo doc --config 'target.x86_64-apple-darwin.runner=\"/tmp/x\"'",
        "cargo doc --config ./config.toml",
        "cargo doc --config 'build.rustdocflags=\"--test-runtool=/tmp/x\"'",
        "cargo doc --config 'build.rustdocflags=[\"-D warnings\"]'",
        "cargo doc --config 'build.rustdocflags=\"-Dwarnings\"' --config 'build.jobs=1'",
        "cargo doc --config",
        "cargo doc --config=",
        "cargo --config 'build.rustdocflags=\"-Dwarnings\"' doc",
        "cargo build --config 'build.rustdocflags=\"-Dwarnings\"'",
    ] {
        assert!(!is_safe_command(line), "{line} must not approve");
    }
}

#[test]
fn git_worktree_add_makes_a_new_folder_inside_the_project() {
    let _ctx = pathctx::enter(PathCtx::new(Some("/work/u/proj".to_string()), Root::Known("/work/u/proj".to_string()), None));
    for line in [
        "git worktree add .scratch/wt",
        "git worktree add -b topic .scratch/wt HEAD~1",
        "git worktree add wt main~3",
        "git worktree add wt HEAD^",
        "git worktree add -- wt",
        "git -C sub worktree add wt",
        "git worktree add --detach --no-checkout wt origin/main",
        "git worktree add --lock --reason busy -q wt main",
    ] {
        assert_eq!(command_verdict(line), Verdict::Allowed(SafetyLevel::SafeWrite), "{line}");
    }
    for line in [
        "git worktree add", "git worktree add -f wt", "git worktree add -qf wt", "git worktree add --force wt",
        "git worktree add -B main wt", "git worktree add --orphan wt", "git worktree add --guess-remote wt",
        "git worktree add --track -b t wt origin/main", "git worktree add ../wt", "git worktree add /tmp/wt",
        "git worktree add -- /tmp/wt", "git worktree add -b topic /tmp/wt", "git worktree add --reason x --lock /tmp/wt",
        "env git worktree add /tmp/wt", "command git worktree add ~/wt", "git worktree add wt/../../x", "git -C .. worktree add wt",
        "git worktree add -b topic", "git worktree add .git/wt", "git worktree add ~/wt", "git worktree add $DIR",
        "git -C /tmp/repo worktree add wt", "git worktree add wt main extra", "git worktree remove wt", "git worktree prune",
        "git worktree move wt other", "git worktree repair",
    ] {
        assert!(!is_safe_command(line), "{line} must not approve");
    }
}

#[test]
fn git_worktree_add_refuses_a_folder_that_holds_files() {
    let folder = tempfile::tempdir().unwrap();
    let repository = folder.path();
    let taken = repository.join("taken");
    std::fs::create_dir_all(&taken).unwrap();
    std::fs::write(taken.join("kept.txt"), "kept\n").unwrap();
    let git = |arguments: &[&str]| {
        std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"])
            .args(arguments)
            .current_dir(repository)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .output()
            .unwrap()
            .status
            .success()
    };
    assert!(git(&["init", "-q"]));
    assert!(git(&["commit", "-q", "--allow-empty", "-m", "first"]));
    let added = git(&["worktree", "add", "-q", "--detach", "taken"]);
    let kept = std::fs::read_to_string(taken.join("kept.txt")).unwrap();
    assert!(!added, "git wrote into a folder that held a file");
    assert_eq!(kept, "kept\n");
}
