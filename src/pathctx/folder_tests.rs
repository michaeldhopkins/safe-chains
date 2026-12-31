use super::*;
use crate::pathctx::PathCtx;

const ROOT: &str = "/work/projects/app";

fn verdict_at(level: Option<FolderLevel>, command: &str) -> Verdict {
    let _ctx = crate::pathctx::enter(PathCtx::new(
        Some(crate::targets::UNKNOWN_WORKDIR.to_string()),
        crate::pathctx::Root::Known(ROOT.to_string()),
        None,
    ));
    let _folder = level.map(enter);
    crate::cst::command_verdict(command)
}

fn writes(v: Verdict) -> bool {
    matches!(v, Verdict::Allowed(l) if l > SafetyLevel::SafeRead)
}

#[test]
fn the_unknown_folder_and_below_it_are_unknown_and_nothing_else_is() {
    let base = crate::targets::UNKNOWN_WORKDIR;
    assert!(is_unknown(base));
    assert!(is_unknown(&format!("{base}/sub")));
    assert!(!is_unknown(&format!("{base}-evil")));
    assert!(!is_unknown("/nonexistent"));
    assert!(!is_unknown(ROOT));
}

#[test]
fn developer_approves_plain_writes_and_declared_writers() {
    for command in ["echo x > out.txt", "mkdir -p build/x", "touch notes.md", "cargo build", "cargo fmt", "git commit -am x", "git add ."] {
        assert!(writes(verdict_at(Some(FolderLevel::Developer), command)), "`{command}` should be approved at developer");
        assert!(!writes(verdict_at(None, command)) || verdict_at(None, command).is_allowed(), "precondition");
    }
}

#[test]
fn developer_leaves_sensitive_climbing_and_deleting_writes_to_the_prompt() {
    for command in
        ["echo x >> .zshrc", "tee .git/hooks/pre-commit", "echo x > ../x", "rm -rf build", "rm out.txt", "mv a b", "cp x authorized_keys"]
    {
        assert!(!verdict_at(Some(FolderLevel::Developer), command).is_allowed(), "`{command}` must not be approved at developer");
    }
}

#[test]
fn workspace_adds_deletion_and_a_sibling_but_never_a_sensitive_name() {
    let w = Some(FolderLevel::Workspace);
    assert!(verdict_at(w, "rm -rf build").is_allowed());
    assert!(verdict_at(w, "rm out.txt").is_allowed());
    for command in ["echo x >> .zshrc", "rm -rf .", "rm -rf .git", "echo x > ../../x", "tee hooks/pre-commit"] {
        assert!(!verdict_at(w, command).is_allowed(), "`{command}` must not be approved at workspace");
    }
}

#[test]
fn an_unlabelled_writer_fails_closed_and_is_recorded() {
    let _ctx = crate::pathctx::enter(PathCtx::new(
        Some(crate::targets::UNKNOWN_WORKDIR.to_string()),
        crate::pathctx::Root::Known(ROOT.to_string()),
        None,
    ));
    let _folder = enter(FolderLevel::Workspace);
    let known = {
        let _known = crate::pathctx::enter_cwd(Some(ROOT.to_string()));
        crate::cst::command_verdict("mise untrust")
    };
    assert!(writes(known), "precondition: `mise untrust` writes in a known folder");
    let _fresh = enter(FolderLevel::Workspace);
    assert!(!crate::cst::command_verdict("mise untrust").is_allowed());
    assert!(
        notes()
            .iter()
            .any(|n| matches!(n, Note::Leaf { command, admitted: false, .. } if command.starts_with("mise untrust"))),
        "{:?}",
        notes()
    );
}

#[test]
fn a_cd_to_a_known_place_is_judged_as_a_known_folder() {
    assert_eq!(verdict_at(Some(FolderLevel::Developer), "cd /tmp && rm -rf x"), verdict_at(None, "cd /tmp && rm -rf x"));
    assert!(
        !verdict_at(Some(FolderLevel::Developer), "cd .ssh && echo x > config").is_allowed(),
        "a cd below the unknown folder keeps its path"
    );
}

/// Outside the mode and at `reads`, a command the folder mode does not touch keeps its verdict.
/// A folder-code write is the exception: with no level it asks, and at `reads` the library still
/// calls it a write so the ceiling can explain the prompt.
#[test]
fn outside_the_mode_matches_reads_except_a_folder_code_write() {
    for command in ["echo x > out.txt", "rm -rf build", "echo x >> .zshrc", "cat notes.md", "git status"] {
        assert_eq!(verdict_at(None, command), verdict_at(Some(FolderLevel::Reads), command), "{command}");
    }
    assert!(!verdict_at(None, "cargo build").is_allowed(), "no level: folder code asks");
    assert!(writes(verdict_at(Some(FolderLevel::Reads), "cargo build")), "reads: still a write");
}

#[test]
fn a_frame_is_popped_even_when_classification_unwinds() {
    let empty = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = std::sync::Arc::clone(&empty);
    let joined = std::thread::spawn(move || {
        let _folder = enter(FolderLevel::Developer);
        let tokens = vec![Token::from_raw("x".to_string())];
        // Drops after `judge_leaf` unwinds, so the frame guard has already popped.
        struct Probe(std::sync::Arc<std::sync::atomic::AtomicBool>);
        impl Drop for Probe {
            fn drop(&mut self) {
                self.0.store(FRAMES.with(|f| f.borrow().is_empty()), std::sync::atomic::Ordering::Relaxed);
            }
        }
        let _probe = Probe(flag);
        judge_leaf(&tokens, false, || panic!("boom"));
    })
    .join();
    assert!(joined.is_err(), "classification was expected to panic");
    assert!(empty.load(std::sync::atomic::Ordering::Relaxed), "a frame survived the panic");
}

fn verdict_in(cwd: &str, command: &str) -> Verdict {
    let _ctx = crate::pathctx::enter(PathCtx::new(Some(cwd.to_string()), crate::pathctx::Root::Known(ROOT.to_string()), None));
    crate::cst::command_verdict(command)
}

fn outside_the_workspace() -> Vec<String> {
    let home = crate::process_home::var().expect("HOME");
    vec![home.clone(), "/".to_string(), format!("{home}/.config/mise"), "/work/projects/other".to_string()]
}

/// Every sub the registry declares as writing, or running code from, the folder it runs in: approved
/// in the workspace, it must ask once a `cd` has taken it out, or when the harness says it already
/// runs out there, and keep its verdict after a `cd` that stays inside.
#[test]
fn a_declared_folder_write_follows_the_working_directory() {
    let mut checked = 0;
    let mut wrong = Vec::new();
    for (command, anchor) in crate::registry::declared_writers() {
        if !matches!(anchor, Anchor::ImplicitSource | Anchor::ImplicitOutput | Anchor::RunsFolderCode) {
            continue;
        }
        let at_root = verdict_in(ROOT, &command);
        if !writes(at_root) {
            continue;
        }
        checked += 1;
        for dir in outside_the_workspace() {
            for (cwd, line) in [(ROOT.to_string(), format!("cd {dir} && {command}")), (dir.clone(), command.clone())] {
                if verdict_in(&cwd, &line).is_allowed() {
                    wrong.push(format!("`{line}` in {cwd}"));
                }
            }
        }
        for line in [format!("cd src && {command}"), format!("(cd /; true) && {command}")] {
            if verdict_in(ROOT, &line) != at_root {
                wrong.push(format!("`{line}` changed its verdict inside the workspace"));
            }
        }
    }
    assert!(checked > 100, "only {checked} declared folder writers are approved at the root");
    assert!(wrong.is_empty(), "{} wrong, first:\n{}", wrong.len(), wrong.iter().take(25).cloned().collect::<Vec<_>>().join("\n"));
}

/// A `cd` whose target the classifier cannot name leaves the folder unknown, so a folder write after
/// it asks.
#[test]
fn a_folder_write_after_an_unfollowable_cd_asks() {
    for cd in ["cd -", "cd", "cd \"$UNSET_DIR\"", "{ cd ~; }", "if true; then cd /; fi", "popd", "pushd ~"] {
        for command in ["cargo fmt", "git commit -m x", "mise set X=1", "cargo build"] {
            assert!(writes(verdict_in(ROOT, command)), "precondition: `{command}`");
            let line = format!("{cd}; {command}");
            assert!(!verdict_in(ROOT, &line).is_allowed(), "`{line}` was approved");
        }
    }
}

#[test]
fn a_named_write_and_a_fixed_target_do_not_take_the_folder() {
    let home = crate::process_home::var().expect("HOME");
    for command in ["touch /tmp/x", "echo x > /tmp/y", "ls", "git --version"] {
        let line = format!("cd {home} && {command}");
        assert_eq!(verdict_in(ROOT, &line), verdict_in(&home, command), "{line}");
        assert!(verdict_in(ROOT, &line).is_allowed(), "{line}");
    }
}

/// Every sub the registry declares as running the folder's code, or building into it (which runs
/// build scripts): approved in the workspace, it must ask once a `cd` has taken it to a folder whose
/// code is not the project's, a temporary one included, where a plain write would be approved.
#[test]
fn a_declared_folder_code_runner_follows_the_working_directory_to_a_temporary_folder() {
    let mut checked = 0;
    let mut wrong = Vec::new();
    for (command, anchor) in crate::registry::declared_writers() {
        if !matches!(anchor, Anchor::ImplicitOutput | Anchor::RunsFolderCode) {
            continue;
        }
        let at_root = verdict_in(ROOT, &command);
        if !at_root.is_allowed() {
            continue;
        }
        checked += 1;
        for dir in ["/tmp/x", "/private/tmp/x", "/var/folders/ab/T/x"] {
            let line = format!("cd {dir} && {command}");
            if verdict_in(ROOT, &line).is_allowed() {
                wrong.push(format!("`{line}`"));
            }
        }
        let line = format!("cd src && {command}");
        if verdict_in(ROOT, &line) != at_root {
            wrong.push(format!("`{line}` changed its verdict inside the workspace"));
        }
    }
    assert!(checked > 50, "only {checked} declared folder code runners are approved at the root");
    assert!(wrong.is_empty(), "{} wrong, first:\n{}", wrong.len(), wrong.iter().take(25).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn with_no_known_root_folder_code_and_a_bundle_are_refused_on_their_own() {
    let unknown = crate::targets::UNKNOWN_WORKDIR.to_string();
    let _ctx = crate::pathctx::enter(PathCtx::new(Some(unknown.clone()), crate::pathctx::Root::Known(unknown), None));
    assert_eq!(folder_code_verdict(Some(Anchor::RunsFolderCode)), Verdict::Denied);
    assert_eq!(folder_code_verdict(Some(Anchor::ImplicitOutput)), Verdict::Denied);
    assert_eq!(folder_code_verdict(None), Verdict::Allowed(SafetyLevel::Inert));
    let tokens: Vec<crate::parse::Token> = ["bundle", "list"].iter().map(|w| crate::parse::Token::from_test(w)).collect();
    assert!(crate::handlers::ruby::gemfile::loads_a_gemfile_out_of_sight(&tokens));
}
#[test]
fn delegating_find_inherits_nested_write_accounting_in_outside_folder() {
    let dir = tempfile::tempdir().expect("tempdir");
    let work = dir.path().join(".tmpdot/work");
    let outside = dir.path().join(".tmpdot/outside");
    std::fs::create_dir_all(&work).expect("work");
    std::fs::create_dir_all(&outside).expect("outside");
    let work_s = work.to_str().expect("utf8 work").to_string();
    let outside_s = outside.to_str().expect("utf8 outside").to_string();
    let _home = crate::pathctx::enter_home(dir.path().to_str().expect("utf8 home").to_string());
    let ctx = PathCtx::new(Some(outside_s), crate::pathctx::Root::Known(work_s), None);
    assert!(crate::command_verdict_in("find . -exec touch /tmp/ok \\;", ctx.clone()).is_allowed());
    assert!(!crate::command_verdict_in("find . -exec touch local.txt \\;", ctx.clone()).is_allowed());
    assert!(!crate::command_verdict_in("find . -exec cargo fmt \\;", ctx.clone()).is_allowed());
    assert!(!crate::command_verdict_in("find . -delete", ctx).is_allowed());
}

#[test]
fn implicit_folder_writers_and_code_runners_refuse_protected_and_escaped_cwds_without_cd() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("projects/app");
    let outside = tmp.path().join("outside");
    let git_hooks = root.join(".git/hooks");
    let jj_dir = root.join(".jj");
    let sub = root.join("sub");
    for dir in [&git_hooks, &jj_dir, &sub, &outside] {
        std::fs::create_dir_all(dir).expect("mkdir");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, root.join("link_out")).expect("symlink");

    let root_str = root.to_str().expect("utf8");
    let outside_str = outside.to_str().expect("utf8");
    let sub_str = sub.to_str().expect("utf8");
    let link_str = root.join("link_out").to_str().expect("utf8").to_string();
    let escaped_str = format!("{root_str}/sub/../../outside");

    let check = |cwd: &str, command: &str| -> bool {
        let _ctx = crate::pathctx::enter(PathCtx::new(Some(cwd.to_string()), crate::pathctx::Root::Known(root_str.to_string()), None));
        crate::cst::command_verdict(command).is_allowed()
    };

    for bad_dir in [git_hooks.to_str().expect("utf8"), jj_dir.to_str().expect("utf8"), outside_str, &link_str, &escaped_str] {
        for command in ["git commit -m x", "cargo fmt", "git add .", "mise set X=1", "cargo test"] {
            assert!(!check(bad_dir, command), "`{command}` in {bad_dir} must be refused");
        }
    }
    for command in ["git commit -m x", "cargo fmt", "echo x > out.txt"] {
        assert!(check(sub_str, command), "`{command}` in normal subfolder {sub_str} must stay allowed");
    }
}

/// A reported folder spelled with `..` is judged as the folder it names, not as text under the root.
/// The temporary folder is canonical, so no link on the way to it resolves the `..` by itself.
#[cfg(unix)]
#[test]
fn a_reported_folder_with_parent_steps_is_judged_where_it_lands() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let base = tmp.path().canonicalize().expect("canon");
    let root = base.join("projects/app");
    for dir in [root.join("sub"), base.join("projects/outside"), base.join("outside/deep")] {
        std::fs::create_dir_all(dir).expect("mkdir");
    }
    std::os::unix::fs::symlink(base.join("outside/deep"), root.join("link_out")).expect("symlink");
    let root_str = root.to_str().expect("utf8").to_string();

    let check = |cwd: &str, command: &str| -> bool {
        let _ctx = crate::pathctx::enter(PathCtx::new(Some(cwd.to_string()), crate::pathctx::Root::Known(root_str.clone()), None));
        crate::cst::command_verdict(command).is_allowed()
    };

    for spelled in ["/..", "/sub/../..", "/sub/../../outside", "/link_out/.."] {
        let cwd = format!("{root_str}{spelled}");
        for command in ["cargo fmt", "cargo test", "npm test"] {
            assert!(!check(&cwd, command), "`{command}` in {cwd} must be refused");
        }
    }
    let back_inside = format!("{root_str}/sub/..");
    assert!(check(&back_inside, "cargo fmt"), "`cargo fmt` in {back_inside} must stay allowed");
}

#[test]
fn trust_root_session_keeps_only_its_starting_folder_and_refuses_moves_or_protected_subtrees() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let home = tmp.path().join("home");
    let outside = tmp.path().join("outside");
    let claude = home.join(".claude");
    let config = home.join(".config");
    let hooks = claude.join("hooks");
    let backups = claude.join("backups");
    let gh = config.join("gh");
    let git_hooks = claude.join(".git/hooks");
    let jj_dir = claude.join(".jj");
    let sub = claude.join("sub");
    for dir in [&hooks, &backups, &gh, &git_hooks, &jj_dir, &sub, &outside] {
        std::fs::create_dir_all(dir).expect("mkdir");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, claude.join("link_out")).expect("symlink");

    let home_str = home.to_str().expect("utf8").to_string();
    let _home = crate::pathctx::enter_home(home_str.clone());
    let claude_str = claude.to_str().expect("utf8");
    let config_str = config.to_str().expect("utf8");
    let hooks_str = hooks.to_str().expect("utf8");
    let backups_str = backups.to_str().expect("utf8");
    let gh_str = gh.to_str().expect("utf8");
    let git_hooks_str = git_hooks.to_str().expect("utf8");
    let jj_str = jj_dir.to_str().expect("utf8");
    let outside_str = outside.to_str().expect("utf8");
    let link_str = claude.join("link_out").to_str().expect("utf8").to_string();
    let escaped_str = format!("{claude_str}/sub/../../outside");

    let check = |root: &str, cwd: &str, command: &str| -> bool {
        let _ctx = crate::pathctx::enter(PathCtx::new(Some(cwd.to_string()), crate::pathctx::Root::Known(root.to_string()), None));
        crate::cst::command_verdict(command).is_allowed()
    };

    for (root, cwd) in [(claude_str, claude_str), (hooks_str, hooks_str), (config_str, config_str)] {
        for command in ["jj new", "jj describe -m x", "jj log", "git commit -m x", "cargo fmt", "mise set X=1", "cargo test"] {
            assert!(check(root, cwd, command), "`{command}` with root={root} cwd={cwd} must be allowed");
        }
        for command in ["echo x > out.txt", "echo x > settings.json", "cd .. && jj log"] {
            assert!(!check(root, cwd, command), "`{command}` with root={root} cwd={cwd} must be refused");
        }
    }
    for command in ["cd hooks && cargo test", "cd hooks && cargo fmt", "cd hooks && jj new", "jj -R ~/.claude new"] {
        assert!(!check(claude_str, claude_str, command), "`{command}` must be refused");
    }

    for (root, cwd) in [
        (claude_str, hooks_str),
        (claude_str, git_hooks_str),
        (claude_str, jj_str),
        (claude_str, backups_str),
        (claude_str, outside_str),
        (claude_str, link_str.as_str()),
        (claude_str, escaped_str.as_str()),
        (git_hooks_str, git_hooks_str),
        (backups_str, backups_str),
        (config_str, gh_str),
        (gh_str, gh_str),
        (home_str.as_str(), claude_str),
        (outside_str, claude_str),
        (home_str.as_str(), home_str.as_str()),
    ] {
        for command in ["jj new", "jj log", "git commit -m x", "cargo fmt", "mise set X=1", "cargo test"] {
            assert!(!check(root, cwd, command), "`{command}` with root={root} cwd={cwd} must be refused");
        }
    }
}

#[test]
fn every_declared_folder_writer_follows_the_one_session_folder_rule() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let home = tmp.path().join("home");
    let claude = home.join(".claude");
    let hooks = claude.join("hooks");
    let backups = claude.join("backups");
    let git_hooks = claude.join(".git/hooks");
    for dir in [&hooks, &backups, &git_hooks] {
        std::fs::create_dir_all(dir).expect("mkdir");
    }
    let home_str = home.to_str().expect("utf8").to_string();
    let _home = crate::pathctx::enter_home(home_str.clone());
    let claude_str = claude.to_str().expect("utf8");
    let hooks_str = hooks.to_str().expect("utf8");
    let backups_str = backups.to_str().expect("utf8");
    let git_hooks_str = git_hooks.to_str().expect("utf8");

    let check = |root: &str, cwd: &str, command: &str| -> bool {
        let _ctx = crate::pathctx::enter(PathCtx::new(Some(cwd.to_string()), crate::pathctx::Root::Known(root.to_string()), None));
        crate::cst::command_verdict(command).is_allowed()
    };

    let mut checked = 0;
    let mut wrong = Vec::new();
    for (command, anchor) in crate::registry::declared_writers() {
        if !matches!(anchor, Anchor::ImplicitSource | Anchor::ImplicitOutput | Anchor::RunsFolderCode) {
            continue;
        }
        if !writes(verdict_in(ROOT, &command)) {
            continue;
        }
        checked += 1;
        for (root, cwd) in [(claude_str, claude_str), (hooks_str, hooks_str)] {
            if !check(root, cwd, &command) {
                wrong.push(format!("own trust root ({root}): `{command}` refused"));
            }
        }
        for (label, root, cwd, line) in [
            ("cd hooks", claude_str, claude_str, format!("cd hooks && {command}")),
            ("subdir hooks", claude_str, hooks_str, command.clone()),
            ("git hooks", claude_str, git_hooks_str, command.clone()),
            ("backups", backups_str, backups_str, command.clone()),
            ("home", home_str.as_str(), home_str.as_str(), command.clone()),
        ] {
            if check(root, cwd, &line) {
                wrong.push(format!("{label}: `{line}` approved"));
            }
        }
    }
    assert!(checked > 100, "only {checked} declared folder writers checked");
    assert!(wrong.is_empty(), "{} wrong, first:\n{}", wrong.len(), wrong.iter().take(25).cloned().collect::<Vec<_>>().join("\n"));
}
