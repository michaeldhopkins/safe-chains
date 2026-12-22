//! Cargo merges `.cargo/config.toml` and `.cargo/config` from the working directory and every
//! directory above it. Rails runs the nearest `bin/rails` or `script/rails` it finds by the same
//! walk. The cargo home's own config is cargo's, and a binstub the project itself holds is the
//! project's. A file above the project is code from outside it.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::pathctx::{PathCtx, enter};

fn approved_in(root: &std::path::Path, command: &str) -> bool {
    let root = root.to_string_lossy().into_owned();
    let _ctx = enter(PathCtx::new(Some(root.clone()), safe_chains::pathctx::Root::Known(root), None));
    safe_chains::is_safe_command(command)
}

struct Tree {
    home: std::path::PathBuf,
}

fn tree() -> Tree {
    let home = isolate_home::home().to_path_buf();
    Tree { home }
}

fn project(home: &std::path::Path, name: &str) -> std::path::PathBuf {
    let dir = home.join("projects").join(name).join("app");
    std::fs::create_dir_all(dir.join("src")).expect("project");
    dir
}

fn write(path: &std::path::Path, text: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("parent");
    }
    std::fs::write(path, text).expect("write");
}

const CARGO: [&str; 4] = ["cargo metadata", "cargo tree", "cargo --version", "cd src && cargo metadata"];

#[test]
fn the_cargo_home_config_is_cargos_own_and_a_parent_config_is_not() {
    let tree = tree();
    write(&tree.home.join(".cargo/config.toml"), "[build]\nrustc-wrapper = \"/tmp/w\"\n");
    let only_home = project(&tree.home, "cargo-home-only");
    for command in CARGO {
        assert!(approved_in(&only_home, command), "`{command}` should stay approved with only the cargo home config");
    }

    let own = project(&tree.home, "cargo-own");
    write(&own.join(".cargo/config.toml"), "[build]\nrustc-wrapper = \"wrapper\"\n");
    assert!(approved_in(&own, "cargo metadata"), "the project's own config is the project's");

    let merged = project(&tree.home, "cargo-merged");
    write(&merged.join(".cargo/config.toml"), "[build]\nrustc-wrapper = \"wrapper\"\n");
    write(&merged.parent().expect("parent").join(".cargo/config.toml"), "[build]\nrustc-wrapper = \"/tmp/w\"\n");
    for command in CARGO {
        assert!(!approved_in(&merged, command), "`{command}` loaded a config above the project");
    }

    let legacy = project(&tree.home, "cargo-legacy");
    write(&legacy.parent().expect("parent").join(".cargo/config"), "[build]\nrustc-wrapper = \"/tmp/w\"\n");
    assert!(!approved_in(&legacy, "cargo build"), "the older .cargo/config above the project was loaded");
}

#[test]
fn rails_runs_the_nearest_binstub_and_stops_when_none_exists() {
    let tree = tree();
    let none = project(&tree.home, "rails-none");
    assert!(approved_in(&none, "rails --version"), "no binstub means rails does not boot an application");

    let parent_bin = project(&tree.home, "rails-parent-bin");
    write(&parent_bin.parent().expect("parent").join("bin/rails"), "APP_PATH\n");
    assert!(!approved_in(&parent_bin, "rails --version"), "rails ran bin/rails above the project");
    assert!(!approved_in(&parent_bin, "cd src && rails --version"), "rails ran bin/rails above the project from src");

    let parent_script = project(&tree.home, "rails-parent-script");
    write(&parent_script.parent().expect("parent").join("script/rails"), "ENGINE_PATH\n");
    assert!(!approved_in(&parent_script, "rails --version"), "rails ran script/rails above the project");

    let own = project(&tree.home, "rails-own");
    write(&own.parent().expect("parent").join("bin/rails"), "APP_PATH\n");
    write(&own.join("bin/rails"), "APP_PATH\n");
    assert!(approved_in(&own, "rails --version"), "the project's own bin/rails is the one rails runs");

    let own_script = project(&tree.home, "rails-own-script");
    write(&own_script.parent().expect("parent").join("bin/rails"), "APP_PATH\n");
    write(&own_script.join("script/rails"), "ENGINE_PATH\n");
    assert!(approved_in(&own_script, "rails --version"), "a script/rails in the project is nearer than a parent binstub");
}
