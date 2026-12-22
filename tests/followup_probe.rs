//! Folder-code tools, named justfiles, and loaded libraries: the answers after the one-rule fixes.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::pathctx::{PathCtx, enter};

fn allowed(root: &std::path::Path, cwd: &std::path::Path, command: &str) -> bool {
    let root = root.to_string_lossy().into_owned();
    let cwd = cwd.to_string_lossy().into_owned();
    let _ctx = enter(PathCtx::new(Some(cwd), safe_chains::pathctx::Root::Known(root), None));
    safe_chains::is_safe_command(command)
}

struct Layout {
    _dir: tempfile::TempDir,
    root: std::path::PathBuf,
    outside: std::path::PathBuf,
    bare: std::path::PathBuf,
}

fn layout() -> Layout {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = std::fs::canonicalize(dir.path()).expect("canonical");
    let parent = base.join("outer");
    let root = parent.join("proj");
    let outside = parent.join("other");
    let bare = parent.join("bare");
    std::fs::create_dir_all(root.join("src")).expect("proj");
    std::fs::create_dir_all(root.join(".git")).expect("git");
    std::fs::create_dir_all(root.join("node_modules")).expect("nm");
    std::fs::create_dir_all(root.join("bin")).expect("bin");
    std::fs::create_dir_all(outside.join("bin")).expect("other");
    std::fs::create_dir_all(bare.join("src")).expect("bare");
    std::fs::create_dir_all(parent.join(".cargo")).expect("cargo dir");
    std::fs::create_dir_all(parent.join("bin")).expect("parent bin");
    std::fs::write(parent.join(".cargo/config.toml"), "[build]\nrustc-wrapper = \"/tmp/w\"\n").expect("config");
    std::fs::write(parent.join("bin/rails"), "APP_PATH = 1\n").expect("parent rails");
    std::fs::write(outside.join("bin/rails"), "APP_PATH = 1\n").expect("rails");
    std::fs::write(root.join("bin/rails"), "APP_PATH = 1\n").expect("own rails");
    Layout { _dir: dir, root, outside, bare }
}

#[test]
fn tools_that_run_the_folders_code_ask_outside_it_and_in_an_unreviewed_folder() {
    let _home = isolate_home::home();
    let layout = layout();
    let root = &layout.root;
    let outside = layout.outside.to_string_lossy().into_owned();
    let stays = [
        "npm test", "pytest", "yarn test", "bun test", "go test ./...", "rspec", "jest", "vitest run", "vitest --run", "just --evaluate",
        "bazel query //...", "eslint .", "prettier --check .", "rubocop", "phpstan analyse", "phpunit --list-tests", "mypy .",
        "rails --version",
    ];
    for command in stays {
        assert!(allowed(root, root, command), "{command} should stay approved in the project");
        assert!(!allowed(root, root, &format!("cd {outside} && {command}")), "cd outside: {command}");
        assert!(!allowed(root, root, &format!("cd .git && {command}")), "cd .git: {command}");
        assert!(!allowed(root, root, &format!("cd node_modules && {command}")), "cd node_modules: {command}");
    }
    for command in [
        "cd ~ && npm test", "cd .. && pytest", "cd .. && yarn test", "cd .. && bun test", "cd .. && go test ./...", "cd .. && rspec",
        "cd .. && jest", "cd .. && vitest run",
    ] {
        assert!(!allowed(root, root, command), "{command}");
    }
    assert!(!allowed(root, root, "cargo metadata"), "cargo loaded the config above the project");
    assert!(!allowed(root, root, "cargo tree"), "cargo loaded the config above the project");
    let bare = &layout.bare;
    assert!(!allowed(bare, bare, "cargo metadata"), "cargo loaded the config above the bare project");
    assert!(!allowed(bare, bare, "rails --version"), "rails ran the binstub above the bare project");
}

#[test]
fn a_named_file_that_is_code_is_judged_and_a_loaded_library_is_too() {
    let _home = isolate_home::home();
    let layout = layout();
    let root = &layout.root;
    let outside = layout.outside.to_string_lossy().into_owned();
    let home = isolate_home::home().display().to_string();
    for command in [
        format!("php {outside}/artisan list"),
        "php .git/artisan list".into(),
        format!("just -f {outside}/x --evaluate"),
        format!("just -f {home}/x --evaluate"),
        "just -f /dev/stdin --evaluate".into(),
        format!("phpunit --bootstrap {outside}/x.php"),
        format!("phpunit -c {outside}/phpunit.xml"),
        format!("rubocop --require {outside}/x.rb"),
        format!("rubocop -c {outside}/r.yml"),
        format!("prettier --check --plugin {outside}/p.js ."),
        format!("prettier --check --config {outside}/p.config.js ."),
        format!("phpstan analyse -c {outside}/x.neon"),
        format!("mypy --config-file {outside}/mypy.ini ."),
        "opt -load /tmp/x.so".into(),
        "opt -load-pass-plugin /tmp/x.so a.bc".into(),
        "ar --plugin /tmp/x.so t a.a".into(),
        "ldd /tmp/x".into(),
    ] {
        assert!(!allowed(root, root, &command), "{command}");
    }
    for command in [
        "php ./artisan list", "just --evaluate", "just -f ./justfile --evaluate", "phpunit --list-tests", "rubocop", "prettier --check .",
        "phpstan analyse", "mypy .", "opt -S a.bc", "opt -load=./x.so a.bc", "opt -load ./plugin.so a.bc", "ar t a.a",
        "ar --plugin=./x.so t a.a", "ldd ./a", "ldd --version",
    ] {
        assert!(allowed(root, root, command), "{command}");
    }
}
