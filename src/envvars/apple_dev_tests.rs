use proptest::prelude::*;

use super::apple_dev_path_verdict;

#[test]
fn admits_plain_names_worktree_xcode_and_clt_while_denying_elsewhere() {
    for ok in [
        "",
        "macosx",
        "iphoneos",
        "iphonesimulator",
        "appletvos",
        "watchos",
        "xros",
        "macosx27.3",
        "iphoneos18.2",
        "default",
        "com.apple.dt.toolchain.XcodeDefault",
        "./Local.sdk",
        "./Developer",
        "/Applications/Xcode.app",
        "/Applications/Xcode.app/Contents/Developer",
        "/Applications/Xcode-beta.app/Contents/Developer",
        "/Applications/Xcode-16.2.app/Contents/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk",
        "/Applications/Xcode_16.app/Contents/Developer/Toolchains/XcodeDefault.xctoolchain",
        "/Library/Developer/CommandLineTools",
        "/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk",
    ] {
        assert!(apple_dev_path_verdict(ok).is_allowed(), "expected allowed: {ok:?}");
    }

    for evil in [
        "../evil",
        "a/../../evil",
        "/tmp/evil",
        "~/evil",
        "~/Applications/Xcode.app/Contents/Developer",
        "/etc/evil",
        "/Applications/Evil.app/Contents/Developer",
        "/Applications/XcodeEvil.app/Contents/Developer",
        "/Applications/Xcode.app/../Evil.app",
        "/Applications/Xcode.app/..",
        "/Applications/Xcode.app/Contents/../../tmp/evil",
        "/Library/Developer/CommandLineTools/..",
        "/Library/Developer/EvilTools/SDKs/MacOSX.sdk",
        "/Applications/Xcode.app /tmp/evil",
        "default /tmp/evil",
        "$(id)",
        "`id`",
    ] {
        assert!(!apple_dev_path_verdict(evil).is_allowed(), "expected denied: {evil:?}");
    }
}

#[cfg(unix)]
#[test]
fn worktree_symlinks_follow_their_resolved_destination() {
    let dir = tempfile::tempdir().expect("tempdir");
    let work = dir.path();
    std::os::unix::fs::symlink(
        "/Applications/Xcode.app/Contents/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk",
        work.join("good-sdk"),
    )
    .expect("symlink good-sdk");
    std::os::unix::fs::symlink("/tmp/evil-sdk", work.join("evil-sdk")).expect("symlink evil-sdk");
    let work_str = work.to_string_lossy().into_owned();
    let _ctx = crate::pathctx::enter(crate::pathctx::PathCtx::new(Some(work_str.clone()), crate::pathctx::Root::Known(work_str), None));
    assert!(apple_dev_path_verdict("./good-sdk").is_allowed());
    assert!(!apple_dev_path_verdict("./evil-sdk").is_allowed());
}

proptest! {
    #[test]
    fn equivalent_spellings_of_xcode_and_clt_keep_same_verdict(
        use_clt in any::<bool>(),
        use_data_volume in any::<bool>(),
        lowercase in any::<bool>(),
        extra_slashes in 1usize..=3,
        dot_segments in 0usize..=2,
        inner_hop in any::<bool>(),
        trailing_slash in any::<bool>(),
        xcode_suffix in "(-beta|-16\\.2|_16|)",
    ) {
        let s = "/".repeat(extra_slashes);
        let dots = "/.".repeat(dot_segments);
        let tail = if trailing_slash { "/" } else { "" };
        let is_macos = crate::engine::resolve::regions::current_os() == "macos";
        let vol = if use_data_volume && is_macos { "/System/Volumes/Data" } else { "" };
        let mut path = if use_clt {
            let hop = if inner_hop { "/usr/../SDKs" } else { "/SDKs" };
            format!("{vol}{s}Library{dots}{s}Developer{s}CommandLineTools{hop}/MacOSX.sdk{tail}")
        } else {
            let hop = if inner_hop { "/Contents/Developer/../Developer" } else { "/Contents/Developer" };
            format!("{vol}{s}Applications{dots}{s}Xcode{xcode_suffix}.app{hop}/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk{tail}")
        };
        if lowercase && is_macos {
            path = path.to_ascii_lowercase();
        }
        let expected = !(use_data_volume && is_macos && inner_hop);
        prop_assert_eq!(apple_dev_path_verdict(&path).is_allowed(), expected, "{}", path);
    }

    #[test]
    fn escaping_xcode_or_clt_is_never_allowed(
        use_clt in any::<bool>(),
        hops in 1usize..=4,
        leaf in "(evil|tmp/evil|Other\\.app|Users/x)",
    ) {
        let root = if use_clt { "/Library/Developer/CommandLineTools" } else { "/Applications/Xcode.app" };
        let path = format!("{root}/{}{leaf}", "../".repeat(hops));
        prop_assert!(!apple_dev_path_verdict(&path).is_allowed(), "{}", path);
    }

    #[test]
    fn a_bundle_name_of_any_characters_is_judged_without_a_panic(
        name in "[a-zX.日本é🦀]{1,8}",
        root in prop_oneof![Just("/Applications/"), Just("Applications/")],
    ) {
        let _ = apple_dev_path_verdict(&format!("{root}{name}"));
    }

    #[test]
    fn a_multibyte_bundle_name_is_refused(name in prop::sample::select(vec!["日本", "é日", "🦀a", "ab日"])) {
        let path = format!("/Applications/{name}");
        prop_assert!(!apple_dev_path_verdict(&path).is_allowed(), "{}", path);
    }
}
