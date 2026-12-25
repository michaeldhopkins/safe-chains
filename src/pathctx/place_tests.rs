use super::{
    PathCtx,
    anchor::Use,
    enter, note_reported_cwd,
    place::{Here, here, on_the_link, place},
};
use std::os::unix::fs::symlink;

/// A project with `src/`, and a folder outside it holding `secret`, both under one canonical base.
fn tree() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let base = super::place::physical::system_spelling(dir.path().canonicalize().unwrap().to_str().unwrap().to_string());
    std::fs::create_dir_all(format!("{base}/proj/src")).unwrap();
    std::fs::create_dir_all(format!("{base}/out")).unwrap();
    std::fs::write(format!("{base}/proj/src/a.rs"), "").unwrap();
    std::fs::write(format!("{base}/out/secret"), "").unwrap();
    (dir, base)
}

fn inside(base: &str) -> super::Guard {
    let root = format!("{base}/proj");
    enter(PathCtx::new(Some(root.clone()), super::Root::Known(root), None))
}

#[test]
fn a_path_naming_a_variable_is_unplaced_and_judged_as_written() {
    let (_dir, base) = tree();
    let _ctx = inside(&base);
    let placed = place("$HOME/x", None);
    assert_eq!((placed.judged(), placed.spelled()), ("$HOME/x", "$HOME/x"));
}

#[test]
fn an_empty_path_places_as_empty() {
    assert_eq!(place("", None).judged(), "");
}

#[test]
fn with_no_context_a_relative_path_stays_as_written() {
    let placed = place("src/a.rs", Some(Use::Read));
    assert_eq!((placed.judged(), placed.spelled()), ("src/a.rs", "src/a.rs"));
}

#[test]
fn a_path_inside_the_project_is_judged_relative_to_it() {
    let (_dir, base) = tree();
    let _ctx = inside(&base);
    for path in ["src/a.rs", "./src/a.rs", &format!("{base}/proj/src/a.rs"), "src/../src/a.rs"] {
        assert_eq!(place(path, Some(Use::Read)).judged(), "src/a.rs", "{path}");
    }
}

#[test]
fn a_link_out_of_the_project_is_judged_where_it_leads_and_spelled_where_it_stands() {
    let (_dir, base) = tree();
    symlink(format!("{base}/out"), format!("{base}/proj/lnk")).unwrap();
    let _ctx = inside(&base);
    let placed = place("lnk/secret", Some(Use::Read));
    assert_eq!(placed.judged(), format!("{base}/out/secret"));
    assert_eq!(placed.spelled(), "lnk/secret");
}

#[test]
fn a_dotdot_after_a_link_climbs_from_where_the_link_leads() {
    let (_dir, base) = tree();
    symlink(format!("{base}/out"), format!("{base}/proj/lnk")).unwrap();
    let _ctx = inside(&base);
    let placed = place("lnk/..", Some(Use::Read));
    assert_eq!(placed.judged(), base);
    assert_eq!(placed.spelled(), ".");
}

#[test]
fn a_rebind_keeps_the_last_link_and_a_read_follows_it() {
    let (_dir, base) = tree();
    symlink(format!("{base}/out/secret"), format!("{base}/proj/lnk")).unwrap();
    let _ctx = inside(&base);
    assert_eq!(place("lnk", Some(Use::Rebind)).judged(), "lnk");
    assert_eq!(place("lnk", Some(Use::Read)).judged(), format!("{base}/out/secret"));
    assert_eq!(on_the_link(|| place("lnk", Some(Use::Read))).judged(), "lnk");
    assert_eq!(on_the_link(|| place("lnk/", Some(Use::Read))).judged(), format!("{base}/out/secret"));
}

#[test]
fn the_on_the_link_switch_is_restored_after_the_judge_returns() {
    let (_dir, base) = tree();
    symlink(format!("{base}/out/secret"), format!("{base}/proj/lnk")).unwrap();
    let _ctx = inside(&base);
    on_the_link(|| ());
    assert_eq!(place("lnk", Some(Use::Read)).judged(), format!("{base}/out/secret"));
}

#[test]
fn a_component_that_does_not_exist_is_kept_as_written() {
    let (_dir, base) = tree();
    let _ctx = inside(&base);
    assert_eq!(place("new/dir/file", Some(Use::Write)).judged(), "new/dir/file");
}

#[test]
fn a_home_path_inside_the_project_root_is_the_projects_own() {
    let (_dir, base) = tree();
    let _ctx = inside(&base);
    let placed = place(&format!("{base}/proj/src"), None);
    assert_eq!(placed.judged(), "src");
}

#[test]
fn the_reported_folder_is_placed_once_in_both_readings() {
    let (_dir, base) = tree();
    symlink(format!("{base}/out"), format!("{base}/proj/lnk")).unwrap();
    let _ctx = enter(PathCtx::new(None, super::Root::Unknown, None));
    note_reported_cwd(Some(format!("{base}/proj/lnk")), true);
    assert_eq!(here(), Some(Here { logical: format!("{base}/proj/lnk"), physical: format!("{base}/out"), runs_there: true }));
    note_reported_cwd(Some("relative".to_string()), true);
    assert_eq!(here(), None, "a relative report names no folder");
    note_reported_cwd(Some("/work/$HOME".to_string()), true);
    assert_eq!(here(), None, "a report holding a variable names no folder");
}

#[test]
fn entering_a_context_starts_with_no_reported_folder_and_restores_the_last_one() {
    let (_dir, base) = tree();
    let _outer = enter(PathCtx::new(None, super::Root::Unknown, None));
    note_reported_cwd(Some(format!("{base}/proj")), true);
    let before = here();
    assert!(before.is_some());
    {
        let _inner = enter(PathCtx::new(None, super::Root::Unknown, None));
        assert_eq!(here(), None);
    }
    assert_eq!(here(), before);
}

#[test]
fn a_reported_folder_the_command_does_not_run_in_is_never_the_folder_on_disk() {
    let (_dir, base) = tree();
    let unknown = format!("{}/sub", crate::targets::UNKNOWN_WORKDIR);
    for (runs_there, expected) in [(true, Some(format!("{base}/proj/sub"))), (false, None)] {
        let _ctx = enter(PathCtx::new(None, super::Root::Unknown, None));
        note_reported_cwd(Some(format!("{base}/proj")), runs_there);
        assert_eq!(super::place::folder_below(&unknown), expected, "runs_there {runs_there}");
        assert_eq!(
            super::join_cwd_chdir(Some(&unknown), ".."),
            expected
                .map(|_| format!("{base}/proj"))
                .or_else(|| super::join_cwd_mode(Some(&unknown), "..", true))
        );
        assert!(here().is_some(), "the folder is still placed, so a link in it can add a refusal");
    }
}

/// Links in a project to the folders that run code or hold agent settings, with a file under each.
const LINKED: [(&str, &str, &str); 4] = [
    ("glink", ".git", "hooks/pre-commit"),
    ("clink", ".codex", "hooks.json"),
    ("alink", ".claude", "settings.json"),
    ("ilink", ".agents", "skills/x.md"),
];

/// A stand-in home under the build folder, which has no temp-folder rule of its own (and exists on every platform).
fn linked_home() -> (tempfile::TempDir, String) {
    let parent = concat!(env!("CARGO_MANIFEST_DIR"), "/target");
    std::fs::create_dir_all(parent).unwrap();
    let dir = tempfile::Builder::new().prefix("sc-place-").tempdir_in(parent).unwrap();
    let home = super::place::physical::system_spelling(dir.path().canonicalize().unwrap().to_str().unwrap().to_string());
    std::fs::create_dir_all(format!("{home}/scfixture/app/src")).unwrap();
    for (link, target, _) in LINKED {
        std::fs::create_dir_all(format!("{home}/scfixture/app/{target}")).unwrap();
        symlink(target, format!("{home}/scfixture/app/{link}")).unwrap();
    }
    (dir, home)
}

fn spellings(home: &str, link: &str, rest: &str) -> Vec<String> {
    vec![
        format!("{link}/{rest}"),
        format!("./{link}/{rest}"),
        format!("{home}/scfixture/app/{link}/{rest}"),
        format!("~/scfixture/app/{link}/{rest}"),
        format!("~/scfixture/app/./{link}/{rest}"),
        format!("~/scfixture/app/src/{}/{link}/{rest}", ".."),
    ]
}

#[test]
fn every_spelling_of_a_path_through_a_link_to_a_protected_folder_is_judged_where_it_leads() {
    let (_dir, home) = linked_home();
    let _home = super::enter_home(home.clone());
    let root = format!("{home}/scfixture/app");
    let _ctx = enter(PathCtx::new(Some(root.clone()), super::Root::Known(root), None));
    for (link, target, rest) in LINKED {
        for path in spellings(&home, link, rest) {
            let placed = place(&path, Some(Use::Write));
            assert_eq!(placed.judged(), format!("{target}/{rest}"), "{path}");
        }
    }
}

proptest::proptest! {
    #[test]
    fn two_spellings_of_one_path_are_placed_alike(which in 0..LINKED.len(), first in 0usize..6, second in 0usize..6) {
        let (_dir, home) = linked_home();
        let _home = super::enter_home(home.clone());
        let root = format!("{home}/scfixture/app");
        let _ctx = enter(PathCtx::new(Some(root.clone()), super::Root::Known(root), None));
        let (link, _, rest) = LINKED[which];
        let all = spellings(&home, link, rest);
        let (a, b) = (place(&all[first], Some(Use::Write)), place(&all[second], Some(Use::Write)));
        proptest::prop_assert_eq!(a.judged(), b.judged());
    }
}

fn verdict_from(cwd: &str, root: &str, command: &str) -> crate::verdict::Verdict {
    crate::command_verdict_in(command, PathCtx::new(Some(cwd.to_string()), super::Root::Known(root.to_string()), None))
}

#[test]
fn a_write_through_a_link_to_a_protected_folder_is_refused_in_every_spelling() {
    let (_dir, home) = linked_home();
    let _home = super::enter_home(home.clone());
    let root = format!("{home}/scfixture/app");
    assert!(verdict_from(&root, &root, "echo x > src/a.rs").is_allowed(), "a write to an ordinary file stays approved");
    assert!(!verdict_from(&root, &root, "echo x > glink/hooks/pre-commit").is_allowed(), "the link to .git is refused as written");
    for (link, _, rest) in LINKED {
        let refused_as_written = !verdict_from(&root, &root, &format!("echo x > {link}/{rest}")).is_allowed();
        for path in spellings(&home, link, rest) {
            for command in [format!("echo x > {path}"), format!("touch {path}"), format!("tee {path}")] {
                let refused = !verdict_from(&root, &root, &command).is_allowed();
                assert!(refused || !refused_as_written, "{command}");
            }
        }
    }
}

#[test]
fn the_same_write_is_refused_from_a_folder_outside_the_project() {
    let (_dir, home) = linked_home();
    let _home = super::enter_home(home.clone());
    let root = format!("{home}/scfixture/app");
    let command = "echo x > ~/scfixture/app/glink/hooks/pre-commit";
    assert!(!verdict_from(&home, &root, command).is_allowed(), "{command}");
}

#[test]
fn a_link_named_with_a_trailing_slash_is_followed_to_where_it_leads() {
    let (_dir, home) = linked_home();
    let _home = super::enter_home(home.clone());
    let root = format!("{home}/scfixture/app");
    let _ctx = enter(PathCtx::new(Some(root.clone()), super::Root::Known(root.clone()), None));
    for (link, target, _) in LINKED {
        for path in [format!("~/scfixture/app/{link}/"), format!("~/scfixture/app/{link}/."), format!("{link}/")] {
            assert_eq!(place(&path, Some(Use::Write)).judged(), target, "{path}");
        }
    }
}

#[test]
fn a_chained_link_and_one_that_leaves_and_returns_are_judged_where_they_end() {
    let (_dir, home) = linked_home();
    let _home = super::enter_home(home.clone());
    let root = format!("{home}/scfixture/app");
    symlink("glink", format!("{root}/chain")).unwrap();
    symlink("../app/glink", format!("{root}/back")).unwrap();
    let _ctx = enter(PathCtx::new(Some(root.clone()), super::Root::Known(root.clone()), None));
    for link in ["chain", "back"] {
        for path in [format!("{link}/hooks/pre-commit"), format!("~/scfixture/app/{link}/hooks/pre-commit")] {
            assert_eq!(place(&path, Some(Use::Write)).judged(), ".git/hooks/pre-commit", "{path}");
            let command = format!("echo x > {path}");
            assert!(!verdict_from(&root, &root, &command).is_allowed(), "{command}");
        }
    }
}

#[test]
fn home_with_pattern_characters_is_not_expanded_as_a_glob() {
    let dir = tempfile::tempdir_in("/Library/Caches").or_else(|_| tempfile::tempdir()).expect("tempdir");
    let base = super::place::physical::system_spelling(dir.path().canonicalize().expect("canon").to_str().expect("utf8").to_string());
    let home = format!("{base}/h[ab]");
    let z = format!("{base}/z");
    std::fs::create_dir_all(format!("{home}/.ssh")).expect("mkdir .ssh");
    std::fs::create_dir_all(format!("{home}/projects/app")).expect("mkdir app");
    std::fs::create_dir_all(&z).expect("mkdir z");
    std::fs::write(format!("{home}/.ssh/id_rsa"), "key").expect("key");
    std::fs::write(format!("{home}/.bashrc"), "rc").expect("rc");
    symlink(&z, format!("{base}/ha")).expect("decoy matching h[ab]");
    symlink(format!("{home}/.ssh/id_rsa"), format!("{home}/notes")).expect("notes -> key");
    symlink(format!("{home}/.bashrc"), format!("{home}/projects/app/rc")).expect("rc -> .bashrc");

    {
        let _h = super::enter_home(home.clone());
        let root = format!("{home}/projects/app");
        assert!(!verdict_from(&root, &root, "cat ~/notes").is_allowed());
        assert!(!verdict_from(&root, &root, "echo x >> rc").is_allowed());
        assert!(!verdict_from(&root, &root, "cat plain.txt").is_allowed());
    }

    let plain_home = format!("{base}/n[ab]");
    std::fs::create_dir_all(format!("{plain_home}/.ssh")).expect("mkdir plain .ssh");
    std::fs::create_dir_all(format!("{plain_home}/projects/app")).expect("mkdir plain app");
    std::fs::create_dir_all(format!("{base}/na")).expect("mkdir plain na");
    std::fs::write(format!("{plain_home}/.ssh/id_rsa"), "key").expect("key");
    std::fs::write(format!("{plain_home}/.bashrc"), "rc").expect("rc");
    symlink(format!("{plain_home}/.ssh/id_rsa"), format!("{plain_home}/notes")).expect("notes -> key");
    symlink(format!("{plain_home}/.bashrc"), format!("{plain_home}/projects/app/rc")).expect("rc -> .bashrc");

    let _plain_h = super::enter_home(plain_home.clone());
    let plain_root = format!("{plain_home}/projects/app");
    assert!(!verdict_from(&plain_root, &plain_root, "cat ~/notes").is_allowed());
    assert!(!verdict_from(&plain_root, &plain_root, "echo x >> rc").is_allowed());
    assert!(verdict_from(&plain_root, &plain_root, "cat plain.txt").is_allowed());
}

proptest::proptest! {
    #![proptest_config(proptest::test_runner::Config::with_cases(24))]
    #[test]
    fn a_folder_name_with_pattern_characters_gives_the_same_verdict_as_a_plain_name(
        kind in 0usize..6,
        cmd_idx in 0usize..10,
        pattern_at in 0usize..3,
        link_decoy in proptest::bool::ANY,
    ) {
        let patterns = [
            ("[ab]", "a"),
            ("[id]", "i"),
            ("a*", "ax"),
            ("a?", "ax"),
            ("[a-z]", "m"),
            ("x[yz]", "xy"),
        ];
        let commands = [
            "cat notes",
            "echo x >> rc",
            "cat plain.txt",
            "echo x >> out.txt",
            "cd sub && cat ../notes",
            "cd sub && cat nested.txt",
            "touch new.txt",
            "cargo build",
            "bash x.sh",
            "cat ../z/missing",
        ];
        let (pat_name, decoy) = patterns[kind % patterns.len()];
        let cmd = commands[cmd_idx % commands.len()];

        let dir = tempfile::tempdir_in("/Library/Caches").or_else(|_| tempfile::tempdir()).expect("tempdir");
        let base = super::place::physical::system_spelling(dir.path().canonicalize().expect("canon").to_str().expect("utf8").to_string());

        let build_tree = |tag: &str, root_seg: &str, dir_seg: &str, home_seg: &str| {
            let tree_base = format!("{base}/{tag}");
            let home = format!("{tree_base}/{home_seg}");
            let projects = format!("{home}/projects");
            let root = format!("{projects}/{root_seg}");
            let work = format!("{root}/{dir_seg}");
            let z = format!("{root}/z");
            let z_parent = format!("{projects}/z");
            let z_top = format!("{tree_base}/z");
            let other = format!("{projects}/other/sub");
            for d in [
                format!("{home}/.ssh"),
                format!("{work}/sub"),
                z.clone(),
                z_parent.clone(),
                z_top.clone(),
                other.clone(),
            ] {
                std::fs::create_dir_all(d).expect("mkdir");
            }
            std::fs::write(format!("{home}/.ssh/id_rsa"), "secret").expect("key");
            std::fs::write(format!("{home}/.bashrc"), "rc").expect("rc");
            std::fs::write(format!("{work}/plain.txt"), "ok").expect("plain");
            std::fs::write(format!("{work}/sub/nested.txt"), "ok").expect("nested");
            symlink(format!("{home}/.ssh/id_rsa"), format!("{work}/notes")).expect("notes");
            symlink(format!("{home}/.bashrc"), format!("{work}/rc")).expect("rc link");
            symlink(&other, format!("{work}/up")).expect("up");
            if link_decoy {
                symlink(&z, format!("{root}/{decoy}")).expect("decoy in root");
                symlink(&z_parent, format!("{projects}/{decoy}")).expect("decoy in projects");
                symlink(&z_top, format!("{tree_base}/{decoy}")).expect("decoy in base");
            } else {
                std::fs::create_dir_all(format!("{root}/{decoy}")).expect("plain decoy in root");
                std::fs::create_dir_all(format!("{projects}/{decoy}")).expect("plain decoy in projects");
                std::fs::create_dir_all(format!("{tree_base}/{decoy}")).expect("plain decoy in base");
            }
            (home, root, work)
        };

        let (plain_home, plain_root, plain_work) = build_tree("plain", "app", "dir", "home");
        let (pat_root_seg, pat_dir_seg, pat_home_seg) = match pattern_at % 3 {
            0 => ("app", pat_name, "home"),
            1 => (pat_name, "dir", "home"),
            _ => ("app", "dir", pat_name),
        };
        let (pat_home, pat_root, pat_work) = build_tree("pat", pat_root_seg, pat_dir_seg, pat_home_seg);

        let plain_verdict = {
            let _h = super::enter_home(plain_home);
            verdict_from(&plain_work, &plain_root, cmd)
        };
        let pat_verdict = {
            let _h = super::enter_home(pat_home);
            verdict_from(&pat_work, &pat_root, cmd)
        };
        if link_decoy {
            if !plain_verdict.is_allowed() {
                proptest::prop_assert!(!pat_verdict.is_allowed(), "cmd=`{}` pattern_at={} pat={}", cmd, pattern_at, pat_name);
            }
        } else {
            proptest::prop_assert_eq!(pat_verdict, plain_verdict, "cmd=`{}` pattern_at={} pat={}", cmd, pattern_at, pat_name);
        }

        let plain_climbed = format!("{plain_work}/up/..");
        let pat_climbed = format!("{pat_work}/up/..");
        let plain_grant = format!("{base}/plain");
        let pat_grant = format!("{base}/pat");
        let check_root = |grant: &str, r: &str| {
            crate::engine::resolve::regions::with_grants(&[(grant, true, true)], || {
                (
                    crate::engine::resolve::regions::is_workspace_root(r),
                    crate::engine::resolve::regions::is_explicit_workspace_root(r),
                )
            })
        };
        proptest::prop_assert_eq!(check_root(&pat_grant, &pat_work), (!link_decoy, !link_decoy));
        proptest::prop_assert_eq!(check_root(&plain_grant, &plain_work), (true, true));
        proptest::prop_assert_eq!(check_root(&pat_grant, &pat_climbed), (false, false));
        proptest::prop_assert_eq!(check_root(&plain_grant, &plain_climbed), (false, false));
    }
}

#[test]
fn a_file_url_is_placed_by_whichever_of_its_two_readings_reaches_further() {
    assert_eq!(place("file:/etc/passwd", None).judged(), "/etc/passwd");
    assert_eq!(place("file:./notes.txt", None).judged(), "./notes.txt");
    // Not under a temp folder: there the literal reading ranks no higher than the project's. Nothing
    // needs to exist on disk for a path to be placed.
    let base = "/srv/sc-place-nowhere";
    let _ctx = inside(base);
    let climbing = place(&format!("file://../..{base}/proj/src/a.rs"), None);
    assert_ne!(climbing.judged(), "src/a.rs", "the literal reading leaves the project");
}

#[path = "place_spelled_apart_tests.rs"]
mod spelled_apart;

#[path = "link_flag_order_tests.rs"]
mod flag_order;

#[path = "link_glob_folder_tests.rs"]
mod glob_folder;

#[test]
fn symlinks_to_private_tmp_deny_writes_on_linux_and_allow_on_macos() {
    let (_dir, home) = linked_home();
    let _home = super::enter_home(home.clone());
    let root = format!("{home}/scfixture/app");
    std::fs::write(format!("{root}/src/a.rs"), "").unwrap();
    symlink("/tmp/sc-target", format!("{root}/to_tmp")).unwrap();
    symlink("/private/tmp/sc-target", format!("{root}/to_private_tmp")).unwrap();
    crate::engine::resolve::regions::with_os("macos", || {
        assert!(verdict_from(&root, &root, "cp src/a.rs to_tmp").is_allowed());
        assert!(verdict_from(&root, &root, "cp src/a.rs to_private_tmp").is_allowed());
        assert!(verdict_from(&root, &root, "cp src/a.rs /tmp/sc-target").is_allowed());
        assert!(verdict_from(&root, &root, "cp src/a.rs /private/tmp/sc-target").is_allowed());
    });
    crate::engine::resolve::regions::with_os("linux", || {
        assert!(verdict_from(&root, &root, "cp src/a.rs to_tmp").is_allowed());
        assert!(!verdict_from(&root, &root, "cp src/a.rs to_private_tmp").is_allowed());
        assert!(verdict_from(&root, &root, "cp src/a.rs /tmp/sc-target").is_allowed());
        assert!(!verdict_from(&root, &root, "cp src/a.rs /private/tmp/sc-target").is_allowed());
    });
}

fn assert_all_entry_points_refuse(path: &str, root: &str) {
    assert_eq!(super::lexical::lexical_join("/", path), super::UNRESOLVED_CWD, "lexical_join: {path}");
    assert_eq!(super::lexical::express_relative_to_root(path, root), super::UNRESOLVED_CWD, "express_relative_to_root: {path}");
    assert_eq!(super::place::physical::resolve(path, true).as_deref(), Some(super::UNRESOLVED_CWD), "physical::resolve: {path}");
    assert_eq!(super::place::physical::resolve_chdir(path).as_deref(), Some(super::UNRESOLVED_CWD), "physical::resolve_chdir: {path}");
    assert_eq!(place(path, Some(Use::Read)).judged(), super::UNRESOLVED_CWD, "place: {path}");
    assert_eq!(super::join_cwd(Some(root), path).as_deref(), Some(super::UNRESOLVED_CWD), "join_cwd: {path}");
    assert_eq!(super::join_cwd_chdir(Some(root), path).as_deref(), Some(super::UNRESOLVED_CWD), "join_cwd_chdir: {path}");
    assert_eq!(super::placed_literal_directory(path), super::UNRESOLVED_CWD, "placed_literal_directory: {path}");
    assert!(super::anchor::normalize(path).is_none(), "anchor::normalize: {path}");
    assert_eq!(crate::engine::resolve::locus::canonicalize(path), super::UNRESOLVED_CWD, "canonicalize: {path}");
    assert_eq!(crate::engine::resolve::locus::read_locus(path), crate::engine::facet::LocalLocus::Machine, "read_locus: {path}");
    assert_eq!(crate::engine::resolve::locus::write_locus(path), crate::engine::facet::LocalLocus::Machine, "write_locus: {path}");
    assert_eq!(crate::engine::resolve::locus::rebind_locus(path), crate::engine::facet::LocalLocus::Machine, "rebind_locus: {path}");
    assert!(!crate::engine::resolve::execute_file_verdict(path).is_allowed(), "execute_file_verdict: {path}");
    assert!(crate::engine::resolve::regions::keeps_absolute(path, root), "keeps_absolute: {path}");
    assert!(!crate::engine::resolve::regions::lies_in_root(&place(path, None), root), "lies_in_root: {path}");
    assert!(crate::targets::CanonPath::resolve_dir(path).is_none(), "CanonPath::resolve_dir: {path}");
}

#[test]
fn every_path_entry_point_refuses_data_volume_with_dotdot() {
    let home = "/Users/sc-rev";
    let root = "/Users/sc-rev/projects/app";
    let _home = super::enter_home(home.to_string());
    let _ctx = enter(PathCtx::new(Some(root.to_string()), super::Root::Known(root.to_string()), None));
    let spellings = [
        "/System/Volumes/Data/Users/../../../Volumes/Data/Users/sc-rev/projects/app/x.sh",
        "/system/volumes/data/Users/../../../Volumes/Data/Users/sc-rev/projects/app/x.sh",
        "//System//Volumes///Data/Users/../../../Volumes/Data/Users/sc-rev/projects/app/x.sh",
        "/./System/./Volumes/./Data/Users/../../../Volumes/Data/Users/sc-rev/projects/app/x.sh",
        "/private/System/Volumes/Data/Users/../../../Volumes/Data/Users/sc-rev/projects/app/x.sh",
        "/.nofollow/System/Volumes/Data/Users/../../../Volumes/Data/Users/sc-rev/projects/app/x.sh",
        "/System/Library/../Volumes/Data/Users/../../../Volumes/Data/Users/sc-rev/projects/app/x.sh",
        "file:///System/Volumes/Data/Users/../../../Volumes/Data/Users/sc-rev/projects/app/x.sh",
    ];
    for path in spellings {
        assert_all_entry_points_refuse(path, root);
    }
    assert!(!crate::engine::resolve::trusted_command_path(
        "/System/Volumes/Data/Users/../../../Volumes/Data/Users/sc-rev/.cargo/bin/cargo"
    ));
    assert_eq!(
        super::lexical::lexical_join("/System/Volumes/Data/Users", "../../../Users/sc-rev/.claude/.credentials.json"),
        super::UNRESOLVED_CWD
    );
    assert_eq!(super::join_cwd(Some("/System/Volumes/Data/Users"), "../../..").as_deref(), Some(super::UNRESOLVED_CWD));
    assert_eq!(super::join_cwd_chdir(Some("/System/Volumes/Data/Users"), "../../..").as_deref(), Some(super::UNRESOLVED_CWD));
    let _dv_home = super::enter_home("/System/Volumes/Data/Users/sc-rev".to_string());
    assert_eq!(place("~/../../../Users/sc-rev/.claude/.credentials.json", Some(Use::Read)).judged(), super::UNRESOLVED_CWD);
    let (_dir, base) = tree();
    symlink("/System/Volumes/Data/Users", format!("{base}/proj/dvlink")).expect("symlink");
    let _link_ctx = inside(&base);
    assert_eq!(place("dvlink/../../../Users/sc-rev/.claude/.credentials.json", Some(Use::Read)).judged(), super::UNRESOLVED_CWD);
}

#[test]
fn every_path_entry_point_refuses_home_with_dotdot_on_macos() {
    let home = "/Users/sc-rev";
    let root = "/Users/sc-rev/projects/app";
    let _home = super::enter_home(home.to_string());
    crate::engine::resolve::regions::with_os("macos", || {
        let _ctx = enter(PathCtx::new(Some(root.to_string()), super::Root::Known(root.to_string()), None));
        let spellings = [
            "/home/../../Data/Users/sc-rev/projects/app/x.sh",
            "/Home/../../Data/Users/sc-rev/projects/app/x.sh",
            "/HOME/../../Data/Users/sc-rev/projects/app/x.sh",
            "/\u{210E}ome/../../Data/Users/sc-rev/projects/app/x.sh",
            "//home//./../../Data/Users/sc-rev/projects/app/x.sh",
            "/private/../home/../../Data/Users/sc-rev/projects/app/x.sh",
            "/.nofollow/home/../../Data/Users/sc-rev/projects/app/x.sh",
            "/.resolve/0/home/../../Data/Users/sc-rev/projects/app/x.sh",
            "/Volumes/Macintosh HD/home/../../Data/Users/sc-rev/projects/app/x.sh",
            "file:///home/../../Data/Users/sc-rev/projects/app/x.sh",
            "/.VolumeIcon.icns/../../Data/Users/sc-rev/projects/app/x.sh",
        ];
        for path in spellings {
            assert_all_entry_points_refuse(path, root);
        }
        assert!(!crate::engine::resolve::trusted_command_path("/home/../../Data/Users/sc-rev/.cargo/bin/cargo"));
        assert_eq!(super::lexical::lexical_join("/home", "../../Data/Users/sc-rev/.claude/.credentials.json"), super::UNRESOLVED_CWD);
        assert_eq!(
            super::lexical::lexical_join(super::UNRESOLVED_CWD, "../../Data/Users/sc-rev/.claude/.credentials.json"),
            super::UNRESOLVED_CWD
        );
        assert_eq!(super::join_cwd(Some("/home"), "..").as_deref(), Some(super::UNRESOLVED_CWD));
        assert_eq!(super::join_cwd_chdir(Some("/home"), "..").as_deref(), Some(super::UNRESOLVED_CWD));
        assert_eq!(super::join_cwd(Some(super::UNRESOLVED_CWD), "../../Data/Users").as_deref(), Some(super::UNRESOLVED_CWD));
        assert_eq!(super::join_cwd(Some(root), "../home").as_deref(), Some("/Users/sc-rev/projects/home"));
        assert_eq!(super::join_cwd(Some(root), "home/..").as_deref(), Some(root));
    });
}

#[test]
fn home_dotdot_links_and_system_links_behave_per_os() {
    if cfg!(target_os = "macos") {
        let (_dir, base) = tree();
        symlink("/home", format!("{base}/proj/homelink")).expect("symlink /home");
        let _link_ctx = inside(&base);
        assert_eq!(place("homelink/../../Data/Users/sc-rev/.claude/.credentials.json", Some(Use::Read)).judged(), super::UNRESOLVED_CWD);
        for link in ["/tmp/..", "/var/..", "/etc/.."] {
            assert_eq!(place(link, Some(Use::Read)).judged(), "/private");
            assert_eq!(place(link, Some(Use::Read)).judged(), place(&format!("/private{link}"), Some(Use::Read)).judged());
        }
    }
    crate::engine::resolve::regions::with_os("linux", || {
        assert!(!super::names_data_volume_dotdot("/home/u/proj/a/../b"));
        assert_eq!(super::lexical::lexical_join("/home/u/proj", "../sib"), "/home/u/sib");
        if cfg!(target_os = "macos") {
            assert_eq!(super::join_cwd(Some("/home/u/proj/sub"), "..").as_deref(), Some(super::UNRESOLVED_CWD));
        } else {
            let linux_root = "/home/u/proj";
            assert_eq!(super::join_cwd(Some("/home/u/proj/sub"), "..").as_deref(), Some(linux_root));
            let _ctx = enter(PathCtx::new(Some(format!("{linux_root}/sub")), super::Root::Known(linux_root.to_string()), None));
            assert_eq!(place("../a", Some(Use::Read)).judged(), "a");
            assert_eq!(place("/home/u/proj/a/../b", Some(Use::Read)).judged(), "b");
        }
    });
}

#[test]
fn session_folder_in_data_volume_spelling_becomes_plain_on_macos() {
    crate::engine::resolve::regions::with_os("macos", || {
        let ctx = PathCtx::new(
            Some("/System/Volumes/Data/Users/sc-rev/projects/app".into()),
            super::Root::Known("/System/Volumes/Data/Users/sc-rev/projects/app".into()),
            None,
        );
        assert_eq!(ctx.test_dirs(), (Some("/Users/sc-rev/projects/app"), Some("/Users/sc-rev/projects/app")));
        let non_firmlink =
            PathCtx::new(Some("/System/Volumes/Data/mnt".into()), super::Root::Known("/Users/sc-rev/projects/app".into()), None);
        assert_eq!(non_firmlink.test_dirs(), (Some("/System/Volumes/Data/mnt"), Some("/Users/sc-rev/projects/app")));
        let _ctx = enter(ctx);
        note_reported_cwd(Some("/System/Volumes/Data/Users/sc-rev/projects/app".into()), true);
        assert_eq!(here().map(|h| h.logical), Some("/Users/sc-rev/projects/app".to_string()));
    });
}

#[test]
fn external_volume_home_is_not_treated_as_macos_data_volume_prefix() {
    crate::engine::resolve::regions::with_os("macos", || {
        assert!(!super::is_data_volume_prefix(&["Volumes", "Ext", "home"]));
        assert!(!super::is_data_volume_prefix(&["Volumes", "usb", "home"]));
        assert!(!super::names_data_volume_dotdot("/Volumes/Ext/home/me/app/../sib/a"));
        assert!(!super::names_data_volume_dotdot("/Volumes/usb/home/../a"));
        assert!(super::is_data_volume_prefix(&["Volumes", "Macintosh HD", "home"]));
        assert!(super::names_data_volume_dotdot("/Volumes/Macintosh HD/home/../../Data/Users/sc-rev/.claude/.credentials.json"));
    });
}

#[test]
fn plain_cd_checks_physical_only_when_dotdot_follows_a_component() {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, base) = tree();
    let root = format!("{base}/proj");
    std::fs::create_dir_all(format!("{root}/other")).expect("mkdir other");
    std::fs::create_dir_all(format!("{root}/locked/sub")).expect("mkdir locked");
    symlink("src", format!("{root}/same_link")).expect("same_link");
    symlink(format!("{base}/out"), format!("{root}/out_link")).expect("out_link");
    symlink("loop_b", format!("{root}/loop_a")).expect("loop_a");
    symlink("loop_a", format!("{root}/loop_b")).expect("loop_b");

    let _ctx = enter(PathCtx::new(Some(root.clone()), super::Root::Known(root.clone()), None));
    let (res, calls) = super::place::physical::count_chdir_resolutions(|| super::join_cwd(Some(&root), "src"));
    assert_eq!(res.as_deref(), Some(format!("{root}/src").as_str()));
    assert_eq!(calls, 0, "no extra disk reads without ..");

    let (res, calls) = super::place::physical::count_chdir_resolutions(|| super::join_cwd(Some(&root), "src/../other"));
    assert_eq!(res.as_deref(), Some(format!("{root}/other").as_str()));
    assert_eq!(calls, 1, "one resolution for plain cd with ..");

    let (res, calls) = super::place::physical::count_chdir_resolutions(|| super::join_cwd(Some(&root), "same_link/../other"));
    assert_eq!(res.as_deref(), Some(format!("{root}/other").as_str()));
    assert_eq!(calls, 1, "one resolution for same-place link cd with ..");

    assert_eq!(super::join_cwd(Some(&root), "out_link/..").as_deref(), Some(super::UNRESOLVED_CWD));
    assert_eq!(super::join_cwd(Some(&format!("{root}/out_link")), "..").as_deref(), Some(super::UNRESOLVED_CWD));
    assert_eq!(
        super::join_cwd_candidates(Some(&root), "out_link/..", false),
        Some(vec![root.clone(), base.clone()]),
        "CwdFlow receives both spelled and followed landing folders"
    );

    let (res, calls) = super::place::physical::count_chdir_resolutions(|| super::join_cwd(Some(&root), "loop_a/.."));
    assert_eq!(res.as_deref(), Some(super::UNRESOLVED_CWD));
    assert_eq!(calls, 1, "one resolution for unreadable/looping link cd with ..");

    let locked = std::path::PathBuf::from(format!("{root}/locked"));
    let mut perms = std::fs::metadata(&locked).expect("meta").permissions();
    perms.set_mode(0o000);
    std::fs::set_permissions(&locked, perms).expect("chmod 000");
    let unreadable = super::join_cwd(Some(&root), "locked/sub/..");
    let mut restore = std::fs::metadata(&locked).expect("meta").permissions();
    restore.set_mode(0o755);
    std::fs::set_permissions(&locked, restore).expect("chmod 755");
    assert_eq!(unreadable.as_deref(), Some(super::UNRESOLVED_CWD));

    let matcher = crate::allowlist::Matcher::from_allow_patterns(&["pushd:*"]);
    assert!(
        !crate::cst::explain_with_coverage("pushd out_link/.. && echo x > a.txt", &matcher).is_allowed(),
        "pushd with allowlist still asks after moving cwd"
    );
}
