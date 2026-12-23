use super::{resolve, resolve_chdir};
use crate::pathctx::macos_links::FIRMLINKS as SYSTEM_LINKS;
use std::os::unix::fs::symlink;

fn tree() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let base = super::system_spelling(dir.path().canonicalize().unwrap().to_str().unwrap().to_string());
    std::fs::create_dir_all(format!("{base}/p/src")).unwrap();
    std::fs::create_dir_all(format!("{base}/o/deep")).unwrap();
    std::fs::write(format!("{base}/o/f"), "").unwrap();
    std::fs::write(format!("{base}/p/src/a"), "").unwrap();
    (dir, base)
}

#[test]
fn a_path_without_links_is_left_to_the_lexical_rules() {
    let (_dir, base) = tree();
    assert_eq!(resolve(&format!("{base}/p/src/a"), true), None);
    assert_eq!(resolve(&format!("{base}/p/src/missing/x"), true), None);
    assert_eq!(resolve("relative/path", true), None);
}

#[test]
fn a_link_is_replaced_by_its_target_and_dotdot_climbs_from_the_target() {
    let (_dir, base) = tree();
    symlink(format!("{base}/o/f"), format!("{base}/p/abs")).unwrap();
    symlink("../o/deep", format!("{base}/p/rel")).unwrap();
    assert_eq!(resolve(&format!("{base}/p/abs"), true), Some(format!("{base}/o/f")));
    assert_eq!(resolve(&format!("{base}/p/rel/new"), true), Some(format!("{base}/o/deep/new")));
    assert_eq!(resolve(&format!("{base}/p/rel/../f"), true), Some(format!("{base}/o/f")));
}

#[test]
fn a_rebind_keeps_the_last_link_unless_the_path_ends_in_a_slash() {
    let (_dir, base) = tree();
    symlink(format!("{base}/o/deep"), format!("{base}/p/d")).unwrap();
    assert_eq!(resolve(&format!("{base}/p/d"), false), None);
    assert_eq!(resolve(&format!("{base}/p/d/"), false), Some(format!("{base}/o/deep")));
    assert_eq!(resolve(&format!("{base}/p/d/x"), false), Some(format!("{base}/o/deep/x")));
}

#[test]
fn a_dangling_link_still_leads_to_its_target() {
    let (_dir, base) = tree();
    symlink(format!("{base}/o/not-yet"), format!("{base}/p/w")).unwrap();
    assert_eq!(resolve(&format!("{base}/p/w"), true), Some(format!("{base}/o/not-yet")));
}

#[test]
fn a_loop_is_unresolvable() {
    let (_dir, base) = tree();
    symlink(format!("{base}/p/b"), format!("{base}/p/a2")).unwrap();
    symlink(format!("{base}/p/a2"), format!("{base}/p/b")).unwrap();
    assert_eq!(resolve(&format!("{base}/p/a2"), true).as_deref(), Some(crate::pathctx::UNRESOLVED_CWD));
}

#[test]
fn a_symlink_whose_name_looks_like_a_glob_is_followed() {
    let (_dir, base) = tree();
    symlink(format!("{base}/o/f"), format!("{base}/p/foo[bar]")).unwrap();
    assert_eq!(resolve(&format!("{base}/p/foo[bar]"), true), Some(format!("{base}/o/f")));
    assert_eq!(resolve(&format!("{base}/p/foo[bar]/"), false), Some(format!("{base}/o/f")));
    assert_eq!(resolve(&format!("{base}/p/foo[bar]"), false), None);
}

#[test]
fn conflicting_plain_and_glob_link_readings_are_unresolvable() {
    let (_dir, base) = tree();
    symlink(format!("{base}/o/f"), format!("{base}/p/foo[bar]")).unwrap();
    symlink(format!("{base}/p/src/a"), format!("{base}/p/foob")).unwrap();
    assert_eq!(resolve(&format!("{base}/p/foo[bar]"), true).as_deref(), Some(crate::pathctx::UNRESOLVED_CWD));
    assert_eq!(resolve(&format!("{base}/p/foo[bar]/"), false).as_deref(), Some(crate::pathctx::UNRESOLVED_CWD));
}

#[test]
fn a_glob_through_a_link_reaches_the_link_target() {
    let (_dir, base) = tree();
    symlink(format!("{base}/o/f"), format!("{base}/p/rc")).unwrap();
    assert_eq!(resolve(&format!("{base}/p/r[c]"), true), Some(format!("{base}/o/f")));
    assert_eq!(resolve(&format!("{base}/p/s*/a"), true), None);
    assert_eq!(resolve(&format!("{base}/p/*"), true).as_deref(), Some(crate::pathctx::UNRESOLVED_CWD));
}

#[test]
fn a_link_target_and_dir_listing_are_never_expanded_as_patterns() {
    let (_dir, base) = tree();
    std::fs::create_dir_all(format!("{base}/o/[ab]")).unwrap();
    symlink(format!("{base}/o/f"), format!("{base}/o/a")).unwrap();
    symlink(format!("{base}/o/[ab]"), format!("{base}/p/via_bracket")).unwrap();
    symlink(format!("{base}/o/*"), format!("{base}/p/star")).unwrap();
    assert_eq!(resolve(&format!("{base}/p/star"), true), Some(format!("{base}/o/*")));
    assert_eq!(resolve(&format!("{base}/p/via_bracket"), true), Some(format!("{base}/o/[ab]")));
}

#[test]
fn the_macos_system_links_are_written_back_short() {
    crate::engine::resolve::regions::with_os("macos", || {
        for long in SYSTEM_LINKS {
            assert_eq!(super::system_spelling(format!("{long}/x")), format!("{}/x", &long["/private".len()..]));
        }
        assert_eq!(super::system_spelling("/private/etcetera".into()), "/private/etcetera");
        assert_eq!(super::system_spelling("/System/Volumes/Data/home/u".into()), "/home/u");
        assert_eq!(super::system_spelling("/System/Volumes/Data/private/tmp/x".into()), "/tmp/x");
        assert_eq!(super::system_spelling("/System/Volumes/Dataless".into()), "/System/Volumes/Dataless");
    });
}

#[test]
fn macos_system_links_system_spelling_folds_only_on_macos() {
    crate::engine::resolve::regions::with_os("macos", || {
        assert_eq!(super::system_spelling("/System/Volumes/Data/home/u/projects/app".into()), "/home/u/projects/app");
        assert_eq!(super::system_spelling("/private/tmp/app".into()), "/tmp/app");
    });
    crate::engine::resolve::regions::with_os("linux", || {
        assert_eq!(super::system_spelling("/System/Volumes/Data/home/u/projects/app".into()), "/System/Volumes/Data/home/u/projects/app");
        assert_eq!(super::system_spelling("/private/tmp/app".into()), "/private/tmp/app");
        assert_eq!(super::system_spelling("/System/Volumes/Data/private/tmp/x".into()), "/System/Volumes/Data/private/tmp/x");
        assert_eq!(super::system_spelling("/private/etc/passwd".into()), "/private/etc/passwd");
        assert_eq!(super::system_spelling("/private/var/log/x".into()), "/private/var/log/x");
    });
}

#[test]
fn macos_host_links_do_not_redirect_pretend_linux() {
    for os in ["macos", "linux"] {
        crate::engine::resolve::regions::with_os(os, || {
            for path in [
                "/tmp/sc-missing", "/var/tmp/sc-missing", "/etc/hosts", "/home/sc-missing/x", "/tmp/../etc/hosts",
                "/private/tmp/sc-missing",
            ] {
                assert_eq!(resolve(path, true), None, "{os}: {path} follow");
                assert_eq!(resolve(path, false), None, "{os}: {path} rebind");
            }
        });
    }
    crate::engine::resolve::regions::with_os("linux", || {
        assert_eq!(resolve("/TMP/sc-missing", true), None);
        assert_eq!(resolve("/TMP/sc-missing", false), None);
    });
    let _ctx = crate::pathctx::enter(crate::pathctx::PathCtx::no_context());
    crate::engine::resolve::regions::with_os("macos", || {
        assert_eq!(resolve("/tmp/sc-missing", true), None);
    });
    crate::engine::resolve::regions::with_os("linux", || {
        assert_eq!(resolve("/tmp/sc-missing", true), None);
        assert_eq!(resolve("/tmp/../etc/hosts", true), None);
    });
    crate::engine::resolve::regions::with_os("macos", || {
        assert_eq!(resolve("/tmp/sc-missing", true), None);
    });
}

#[test]
fn symlinks_to_macos_system_prefixes_fold_only_on_macos() {
    let (_dir, base) = tree();
    symlink("/tmp/sc-target", format!("{base}/p/to_tmp")).unwrap();
    symlink("/private/tmp/sc-target", format!("{base}/p/to_private_tmp")).unwrap();
    symlink("/System/Volumes/Data/tmp/sc-target", format!("{base}/p/to_data_tmp")).unwrap();
    crate::engine::resolve::regions::with_os("macos", || {
        assert_eq!(resolve(&format!("{base}/p/to_tmp"), true), Some("/tmp/sc-target".into()));
        assert_eq!(resolve(&format!("{base}/p/to_private_tmp"), true), Some("/tmp/sc-target".into()));
        assert_eq!(resolve(&format!("{base}/p/to_data_tmp"), true), Some("/tmp/sc-target".into()));
    });
    crate::engine::resolve::regions::with_os("linux", || {
        assert_eq!(resolve(&format!("{base}/p/to_tmp"), true), Some("/tmp/sc-target".into()));
        assert_eq!(resolve(&format!("{base}/p/to_private_tmp"), true), Some("/private/tmp/sc-target".into()));
        assert_eq!(resolve(&format!("{base}/p/to_data_tmp"), true), Some("/System/Volumes/Data/tmp/sc-target".into()));
    });
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(32))]

    #[test]
    fn pretend_linux_preserves_root_and_private_paths_without_host_redirect(
        name in "sc-prop-[a-z0-9]{1,8}",
        follow_last in proptest::bool::ANY,
    ) {
        let (_dir, base) = tree();
        let to_tmp = format!("{base}/p/to_tmp");
        let to_private = format!("{base}/p/to_private");
        symlink(format!("/tmp/{name}"), &to_tmp).unwrap();
        symlink(format!("/private/tmp/{name}"), &to_private).unwrap();

        crate::engine::resolve::regions::with_os("linux", || {
            for prefix in ["/tmp", "/var/tmp", "/etc", "/home", "/private/tmp", "/System/Volumes/Data/tmp"] {
                proptest::prop_assert_eq!(resolve(&format!("{prefix}/{name}"), follow_last), None);
            }
            proptest::prop_assert_eq!(resolve(&to_tmp, true), Some(format!("/tmp/{name}")));
            proptest::prop_assert_eq!(resolve(&to_private, true), Some(format!("/private/tmp/{name}")));
            Ok(())
        })?;

        crate::engine::resolve::regions::with_os("macos", || {
            proptest::prop_assert_eq!(resolve(&to_tmp, true), Some(format!("/tmp/{name}")));
            proptest::prop_assert_eq!(resolve(&to_private, true), Some(format!("/tmp/{name}")));
            Ok(())
        })?;
    }
}

#[test]
fn a_glob_budget_counts_entries_across_nested_directories() {
    let (_dir, base) = tree();
    for d in 0..5 {
        let sub = format!("{base}/p/d{d}");
        std::fs::create_dir_all(&sub).unwrap();
        for f in 0..900 {
            std::fs::write(format!("{sub}/file-{f}-long-enough-to-expose-backtracking"), "").unwrap();
        }
    }
    let over_budget = format!("{base}/p/d*/******.");
    assert_eq!(resolve(&over_budget, true).as_deref(), Some(crate::pathctx::UNRESOLVED_CWD));
    let flag = format!("--output-dir={over_budget}");
    let tokens: Vec<_> = ["cargo", "--target-dir", flag.as_str()]
        .into_iter()
        .map(|s| crate::parse::Token::from_raw(s.to_string()))
        .collect();
    assert!(crate::pathgate::should_deny("cargo", &tokens));
}

#[test]
fn chdir_with_nonexistent_pattern_is_unresolvable_unless_canceled_by_parent() {
    let (_dir, base) = tree();
    std::fs::create_dir_all(format!("{base}/p/[id]")).unwrap();
    assert_eq!(resolve_chdir(&format!("{base}/p/missing*")).as_deref(), Some(crate::pathctx::UNRESOLVED_CWD));
    assert_eq!(resolve_chdir(&format!("{base}/p/missing*/../src")), None);
    assert_eq!(resolve_chdir(&format!("{base}/p/[id]")), None);
    assert_eq!(resolve(&format!("{base}/p/missing*"), true), None);
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(96))]

    #[test]
    fn a_tree_with_no_links_leaves_every_path_as_written(
        folders in proptest::collection::vec(proptest::collection::vec(proptest::sample::select(vec!["a", "b", "[ab]", "*", "a?", ".h", "[id]", "(g)"]), 1..3), 0..6),
        asked in proptest::collection::vec(proptest::sample::select(vec!["a", "b", "[ab]", "*", "a?", ".h", ".*", "..", "[id]", "(g)", "none*"]), 1..4),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let base = super::system_spelling(dir.path().canonicalize().unwrap().to_str().unwrap().to_string());
        for folder in &folders {
            std::fs::create_dir_all(format!("{base}/p/q/r/{}", folder.join("/"))).unwrap();
        }
        let path = format!("{base}/p/q/r/{}", asked.join("/"));
        proptest::prop_assert_eq!(resolve(&path, true), None);
        proptest::prop_assert_eq!(resolve(&path, false), None);
        if !asked.iter().any(|part| part.contains(['*', '?', '['])) {
            proptest::prop_assert_eq!(resolve_chdir(&path), None);
        }
    }
}
