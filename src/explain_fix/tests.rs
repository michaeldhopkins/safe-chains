use super::grants::approves_with;
use super::*;
use crate::engine::resolve::regions::hypothetical::with_hypothetical_grant;
use crate::pathctx::{PathCtx, enter};
use proptest::prelude::*;

fn home() -> String {
    crate::process_home::var().unwrap_or_else(|_| "/home/tester".into())
}

/// The fix for `command` run from a project under the home directory, at the default level.
fn fix(command: &str) -> Fix {
    let project = format!("{}/projects/fixprobe", home());
    let _ctx = enter(PathCtx::new(Some(project.clone()), crate::pathctx::Root::Known(project), None));
    fix_for(command, &|c| crate::is_safe_command(c), false)
}

fn entry_name(raw: &str) -> EntryName {
    EntryName::new(raw, crate::registry::EntrySource::Project, None, &[]).expect("valid entry name")
}

#[test]
fn an_unknown_command_is_fixed_by_an_entry() {
    assert_eq!(
        fix("zzfixtool sync --dry-run"),
        Fix::AddEntry { names: vec![entry_name("zzfixtool")], command: "zzfixtool sync --dry-run".into() }
    );
}

#[test]
fn a_known_command_refused_for_an_option_has_no_config_fix() {
    match fix("git push --force origin main") {
        Fix::Nothing(Because::BuiltInRule { names }) => assert!(names.is_empty() || names == ["git"], "{names:?}"),
        other => panic!("expected a built-in rule, got {other:?}"),
    }
}

#[test]
fn a_write_outside_the_project_is_fixed_by_a_grant_on_its_folder() {
    match fix(&format!("tee {}/fixnotes/today.md", home())) {
        Fix::Grant { path, access } => {
            assert_eq!(path, "~/fixnotes");
            assert_eq!(access, Access::Write, "the narrowest face that works");
        }
        other => panic!("expected a grant, got {other:?}"),
    }
}

#[test]
fn repository_grants_name_only_the_workspace() {
    for root in ["projects/fixprobe", "workspace"] {
        let project = format!("{}/{root}", home());
        let _ctx = enter(PathCtx::new(Some(project.clone()), crate::pathctx::Root::Known(project), None));
        for prefix in ["git -C", "jj -R", "jj --repository"] {
            let sub = if prefix == "git -C" { "status" } else { "log" };
            let command = format!("{prefix} {}/worktrees/other.v2 {sub}", home());
            let advice = fix_for(&command, &|c| crate::is_safe_command(c), false);
            assert_eq!(advice, Fix::Grant { path: "~/worktrees/other.v2".into(), access: Access::Write }, "{command}");
        }
    }
}

#[test]
fn protected_paths_have_no_config_fix() {
    for (command, expected) in [
        (format!("cat {}/.ssh/id_rsa", home()), ReachReason::Credential),
        ("tee /etc/sudoers".to_string(), ReachReason::FrozenSystemIntegrity),
        (format!("tee {}/.config/safe-chains.toml", home()), ReachReason::FrozenTrustFile),
    ] {
        match fix(&command) {
            Fix::Nothing(Because::ProtectedPath { reason, .. }) => assert_eq!(reason, expected, "{command}"),
            other => panic!("{command}: expected a protected path, got {other:?}"),
        }
    }
}

#[test]
fn the_whole_disk_is_too_wide_to_grant() {
    assert!(matches!(fix("rm -rf /"), Fix::Nothing(Because::TooWide { .. }) | Fix::Nothing(Because::BuiltInRule { .. })));
}

#[test]
fn an_unparseable_command_says_so() {
    assert_eq!(fix("echo 'unterminated"), Fix::Nothing(Because::Unparseable));
}

#[test]
fn a_stricter_level_is_named_rather_than_blamed_on_a_rule() {
    assert_eq!(fix_for("zzfixtool", &|_| false, true), Fix::RaiseLevel);
}

/// The level in force is read here, not only from the flag the caller passes. A command the
/// default approves is a level change. An unknown command is still an entry.
#[test]
fn fix_for_honors_a_selected_level_that_the_caller_did_not_flag() {
    let project = format!("{}/projects/fixprobe", home());
    let _ctx = enter(PathCtx::new(Some(project.clone()), crate::pathctx::Root::Known(project), None));
    let reader = crate::engine::authoring::default_levels().iter().find(|l| l.name == "reader").unwrap();
    let paranoid = crate::engine::authoring::default_levels().iter().find(|l| l.name == "paranoid").unwrap();
    assert!(crate::is_safe_command("touch notes.txt"), "the default must approve touch notes.txt");
    {
        let _level = crate::engine::bridge::enter_eval_level(reader);
        assert!(!crate::is_safe_command("touch notes.txt"), "reader must refuse the write");
        assert_eq!(fix_for("touch notes.txt", &|_| false, false), Fix::RaiseLevel);
    }
    let _level = crate::engine::bridge::enter_eval_level(paranoid);
    assert!(matches!(fix_for("zzfixtool", &|_| false, false), Fix::AddEntry { .. }));
}

/// The pairing the module exists for: a grant is offered only when it would work, which the
/// classifier confirms with that grant in place, and never on a path `config grant` would refuse.
#[test]
fn every_offered_grant_changes_the_verdict() {
    let h = home();
    let project = format!("{h}/projects/fixprobe");
    let _ctx = enter(PathCtx::new(Some(project.clone()), crate::pathctx::Root::Known(project), None));
    let mut offered = 0;
    for command in [
        format!("tee {h}/fixnotes/a.md"),
        format!("cp ./x {h}/fixdocs/report.txt"),
        format!("mkdir {h}/fixbuild"),
        format!("touch {h}/fixdir/sub/file.rs"),
        format!("rm {h}/fixtrash/old.log"),
        format!("cat {h}/.ssh/id_rsa"),
        "tee /etc/hosts".to_string(),
        "touch /opt/fixtool/x".to_string(),
    ] {
        assert!(!crate::is_safe_command(&command), "{command} must start refused");
        if let Fix::Grant { path, access } = fix_for(&command, &|c| crate::is_safe_command(c), false) {
            offered += 1;
            assert!(crate::userconfig::grantable_path(&path).is_ok(), "{command}: offered {path}, which config grant refuses");
            let (read, write) = (matches!(access, Access::Read | Access::ReadWrite), matches!(access, Access::Write | Access::ReadWrite));
            assert!(
                with_hypothetical_grant(&path, read, write, || crate::is_safe_command(&command)),
                "{command}: the grant on {path} changes nothing"
            );
        }
    }
    assert!(offered >= 3, "only {offered} grants offered; the sweep proves nothing");
}

#[test]
fn every_fix_reads_plainly_and_names_its_next_step() {
    let fixes = [
        Fix::AddEntry { names: vec![entry_name("mytool")], command: "mytool sync".into() },
        Fix::Grant { path: "~/notes".into(), access: Access::Write },
        Fix::RaiseLevel,
        Fix::Nothing(Because::BuiltInRule { names: vec!["rm".into()] }),
        Fix::Nothing(Because::BuiltInRule { names: vec![] }),
        Fix::Nothing(Because::ProtectedPath { path: "~/.ssh/id_rsa".into(), reason: ReachReason::Credential }),
        Fix::Nothing(Because::ProtectedPath { path: "/dev/mem".into(), reason: ReachReason::RawDevice }),
        Fix::Nothing(Because::ProtectedPath { path: "/etc/sudoers".into(), reason: ReachReason::FrozenSystemIntegrity }),
        Fix::Nothing(Because::Unconfined { path: "./out/$i".into() }),
        Fix::Nothing(Because::TooWide { path: "/".into() }),
        Fix::Nothing(Because::RunsLater { path: "~/Library/LaunchAgents".into() }),
        Fix::Nothing(Because::RefusedEntry(EntryNameError::RunsAnAgent("goose".into()))),
        Fix::Nothing(Because::RefusedEntry(EntryNameError::ElevatesPrivileges("sudo".into()))),
        Fix::Nothing(Because::RefusedEntry(EntryNameError::PathOutsideProject("/tmp/x".into()))),
        Fix::Nothing(Because::Unparseable),
    ];
    for f in fixes {
        let text = f.render();
        assert!(text.starts_with("Fix: "), "{text}");
        assert!(!text.contains('—') && !text.contains(';'), "{text}");
        for word in crate::refusal::AVOID {
            assert!(!text.to_lowercase().contains(word), "`{word}` in {text}");
        }
    }
    assert!(
        Fix::AddEntry { names: vec![entry_name("mytool")], command: "mytool sync".into() }
            .render()
            .contains("safe-chains config add 'mytool sync'")
    );
    assert!(
        Fix::Grant { path: "~/my notes".into(), access: Access::Read }
            .render()
            .contains("safe-chains config grant ~/'my notes' --read")
    );
}

proptest! {
    /// Command text never forges a line of the fix.
    #[test]
    fn command_text_cannot_add_a_line(name in "zz[a-z]{3,8}", tail in "[a-z\n\r ]{0,20}") {
        let text = Fix::AddEntry { names: vec![entry_name(&name)], command: format!("{name} {tail}") }.render();
        prop_assert_eq!(text.lines().count(), 3, "{}", text);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Whatever folder a write lands in, a grant is offered only if it works.
    #[test]
    fn an_offered_grant_always_works(folder in "zz[a-z]{2,8}", file in "[a-z]{1,8}\\.(txt|md|rs)", verb in prop::sample::select(vec!["tee", "touch", "rm", "mkdir"])) {
        let command = format!("{verb} /opt/{folder}/{file}");
        let _ctx = enter(PathCtx::new(Some("/work/app".into()), crate::pathctx::Root::Known("/work/app".into()), None));
        if let Fix::Grant { path, access } = fix_for(&command, &|c| crate::is_safe_command(c), false) {
            let (read, write) = (matches!(access, Access::Read | Access::ReadWrite), matches!(access, Access::Write | Access::ReadWrite));
            prop_assert!(with_hypothetical_grant(&path, read, write, || crate::is_safe_command(&command)), "{} on {}", command, path);
            prop_assert!(crate::userconfig::grantable_path(&path).is_ok());
        }
    }

    #[test]
    fn privilege_elevation_and_agent_commands_never_get_add_entry_fix(
        wrapper in prop::sample::select(crate::userconfig::elevation_commands()),
        upper in any::<bool>(),
    ) {
        let name = if upper { wrapper.to_ascii_uppercase() } else { (*wrapper).to_string() };
        let cmd = format!("{name} zzfixtool");
        let got = fix(&cmd);
        prop_assert!(!matches!(got, Fix::AddEntry { .. }), "{} => {:?}", cmd, got);
    }
}

/// Found in review: `--explain` offered a grant on `~/Library/LaunchAgents`, where a grant would let
/// an agent install something that runs at every login.
#[test]
fn a_place_that_runs_later_is_never_offered() {
    let fix = fix(&format!("tee {}/Library/LaunchAgents/x.plist", home()));
    assert!(matches!(fix, Fix::Nothing(Because::RunsLater { .. })), "{fix:?}");
}

#[test]
fn the_snapshot_fix_names_the_flag_only_when_the_flag_is_approved() {
    let command = format!("jj -R {}/.claude log", home());
    let repo = format!("{}/.claude", home());
    let snapshot = Fix::Nothing(Because::ProtectedPath { path: repo.clone(), reason: ReachReason::RepositorySnapshot });
    assert_eq!(fix(&command), Fix::Nothing(Because::ProtectedPath { path: repo.clone(), reason: ReachReason::FrozenTrustRoot }));
    assert_eq!(crate::engine::resolve::regions::with_grants(&[(repo.as_str(), true, true)], || fix(&command)), snapshot);
    assert!(snapshot.render().contains("--ignore-working-copy"));
    let project = format!("{}/projects/fixprobe", home());
    let _ctx = enter(PathCtx::new(Some(project.clone()), crate::pathctx::Root::Known(project), None));
    let stricter = fix_for(&command, &|_| false, false);
    assert_eq!(
        stricter,
        Fix::Nothing(Because::ProtectedPath { path: format!("{}/.claude", home()), reason: ReachReason::FrozenTrustRoot })
    );
    assert!(!stricter.render().contains("--ignore-working-copy"));
}

#[test]
fn another_users_home_is_said_to_be_another_users_home() {
    let fix = Fix::Nothing(Because::ProtectedPath { path: "/Users/someone/notes".into(), reason: ReachReason::OtherUsersHome });
    assert!(fix.render().contains("`/Users/someone/notes` is in another user's home folder"), "{}", fix.render());
}

#[test]
fn a_built_in_command_fix_uses_the_approved_wording() {
    assert_eq!(
        Fix::Nothing(Because::BuiltInRule { names: vec!["git".into()] }).render(),
        "Fix: none from safe-chains config. `git` is built in, and its rules don't approve this option or subcommand so it goes to the user for approval.\n"
    );
    assert_eq!(
        Fix::Nothing(Because::BuiltInRule { names: vec![] }).render(),
        "Fix: none from safe-chains config. Built-in rules didn't approve all of the commands or subcommands used here.\n"
    );
}

#[test]
fn a_pipeline_or_chain_fix_targets_the_first_refused_stage() {
    for cmd in [
        "echo hello | curl -X POST https://example.com",
        "echo hello | grep hello | curl -X POST https://example.com",
        "echo hello && curl -X POST https://example.com",
        "echo hello; curl -X POST https://example.com",
    ] {
        assert_eq!(fix(cmd), Fix::Nothing(Because::BuiltInRule { names: vec!["curl".into()] }), "{cmd}");
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let proj_root = std::fs::canonicalize(dir.path()).expect("canon");
    std::fs::write(proj_root.join("my-script.sh"), "#!/bin/sh\n").expect("write script");
    let proj_str = proj_root.to_str().expect("utf8").to_string();
    let script_entry = EntryName::new("./my-script.sh", crate::registry::EntrySource::Project, Some(ProjectScope::at(&proj_root)), &[])
        .expect("project script");
    {
        let _ctx = enter(PathCtx::new(Some(proj_str.clone()), crate::pathctx::Root::Known(proj_str.clone()), None));
        assert_eq!(
            fix_for("./my-script.sh | curl -X POST https://example.com", &|c| crate::is_safe_command(c), false),
            Fix::AddEntry { names: vec![script_entry], command: "./my-script.sh".into() }
        );
        let with_script_allowed = |c: &str| c == "./my-script.sh" || crate::is_safe_command(c);
        assert_eq!(
            fix_for("./my-script.sh | curl -X POST https://example.com", &with_script_allowed, false),
            Fix::Nothing(Because::BuiltInRule { names: vec!["curl".into()] })
        );
    }
    assert_eq!(
        fix("echo hello | grep hello | zzfixtool --flag"),
        Fix::AddEntry { names: vec![entry_name("zzfixtool")], command: "zzfixtool --flag".into() }
    );
}

#[test]
fn two_places_that_each_need_a_grant_are_both_named() {
    let command = "rsync -a /opt/sc/a/ /srv/sc/b/";
    let approved = |c: &str| crate::is_safe_command(c);
    let got = fix(command);
    let project = format!("{}/projects/fixprobe", home());
    let _ctx = enter(PathCtx::new(Some(project.clone()), crate::pathctx::Root::Known(project), None));
    let both = vec![("/opt/sc/a".to_string(), Access::Read), ("/srv/sc/b".to_string(), Access::Write)];
    assert_eq!(got, Fix::Grants(both.clone()));
    assert!(approves_with(command, &both, &approved));
    for (path, access) in &both {
        assert!(!approves_with(command, &[(path.clone(), *access)], &approved), "{path} alone approves");
        let one = Fix::Grant { path: path.clone(), access: *access }.render();
        assert!(got.render().contains(&one), "{}", got.render());
    }
    assert_ne!(gate::segment_kind(command, &approved, false), gate::GateKind::Boundary);
}

/// `--explain` asks after it has already read the whole line, so what that reading left behind must
/// not decide what a grant would do.
#[test]
fn the_explain_output_names_both_places_too() {
    let command = "rsync -a /opt/sc/a/ /srv/sc/b/";
    let project = format!("{}/projects/fixprobe", home());
    let _ctx = enter(PathCtx::new(Some(project.clone()), crate::pathctx::Root::Known(project), None));
    let out = fixes_for(command, &crate::cst::explain(command), None);
    for place in ["config grant /opt/sc/a --read", "config grant /srv/sc/b --write"] {
        assert!(out.contains(place), "{out}");
    }
}
