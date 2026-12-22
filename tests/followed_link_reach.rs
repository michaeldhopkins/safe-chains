//! A command that follows links while it reads (`tar -h`, `rg -L`, `zip`) reads wherever a link in
//! the tree leads, so it is judged as a read of that place, and a tree it cannot list in full is
//! judged as if it held a link to a secret.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::pathctx::PathCtx;
use safe_chains::{Verdict, command_verdict_in};

struct Project {
    _dir: tempfile::TempDir,
    root: String,
}

fn project() -> Project {
    project_in(env!("CARGO_TARGET_TMPDIR"))
}

fn project_in(parent: &str) -> Project {
    let dir = tempfile::tempdir_in(parent).expect("scratch project");
    let root = dir.path().canonicalize().expect("canonical root").to_str().expect("utf-8 root").to_string();
    std::fs::create_dir_all(format!("{root}/src")).expect("project folder");
    std::fs::write(format!("{root}/src/a.txt"), "a").expect("project file");
    Project { _dir: dir, root }
}

fn at(p: &Project, cmd: &str) -> Verdict {
    command_verdict_in(cmd, PathCtx::new(Some(p.root.clone()), safe_chains::pathctx::Root::Known(p.root.clone()), None))
}

const FOLLOWING_READS: [&str; 8] =
    ["tar -chf - .", "rg -L x", "zip -r - .", "7z a out.7z .", "ag -f x", "cp -RL . y", "rsync -aL ./ y", "find -L . -exec cat {} +"];

#[test]
fn a_link_to_a_folder_outside_the_project_is_judged_as_a_read_of_that_folder() {
    let home = isolate_home::home().to_str().expect("utf-8 home").to_string();
    for target in ["/etc", "/", home.as_str()] {
        let p = project();
        std::os::unix::fs::symlink(target, format!("{}/out", p.root)).expect("link to a folder");
        for cmd in FOLLOWING_READS {
            assert!(!at(&p, cmd).is_allowed(), "{cmd} was approved over a link to {target}");
        }
        for cmd in ["tar -cf - .", "rg x", "zip -y -r - ."] {
            assert!(at(&p, cmd).is_allowed(), "{cmd} was refused though it does not follow the link to {target}");
        }
    }
}

#[test]
fn a_link_to_a_folder_inside_the_project_is_still_read() {
    let p = project();
    std::os::unix::fs::symlink("src", format!("{}/in", p.root)).expect("link inside");
    for cmd in FOLLOWING_READS {
        assert!(at(&p, cmd).is_allowed(), "{cmd} was refused over a link inside the project");
    }
}

#[test]
fn a_tree_with_too_many_links_to_list_is_refused_to_a_following_read() {
    let p = project();
    for n in 0..70 {
        std::os::unix::fs::symlink("/etc/hosts", format!("{}/src/l{n}", p.root)).expect("link to an ordinary file");
    }
    std::os::unix::fs::symlink("/etc/ssh/not-a-real-key", format!("{}/src/zz", p.root)).expect("link to a secret");
    for cmd in FOLLOWING_READS {
        assert!(!at(&p, cmd).is_allowed(), "{cmd} was approved over a tree it could not list");
    }
    assert!(at(&p, "tar -cf - .").is_allowed());
}

#[test]
fn a_tree_with_too_many_entries_to_list_is_refused_to_a_following_read() {
    let p = project();
    for d in 0..21 {
        let dir = format!("{}/many/d{d:02}", p.root);
        std::fs::create_dir_all(&dir).expect("folder");
        for f in 0..1000 {
            std::fs::write(format!("{dir}/f{f}"), "").expect("file");
        }
    }
    std::os::unix::fs::symlink("/etc/ssh/not-a-real-key", format!("{}/many/d20/zz", p.root)).expect("link to a secret");
    for cmd in ["tar -chf - .", "rg -L x", "zip -r - .", "find -L . -exec cat {} +", "fd -L . -x cat"] {
        assert!(!at(&p, cmd).is_allowed(), "{cmd} was approved over a tree it could not list");
    }
    assert!(at(&p, "rg x").is_allowed());
}

fn with_secret_link() -> Project {
    let p = project();
    std::os::unix::fs::symlink("/etc/ssh/not-a-real-key", format!("{}/k", p.root)).expect("link to a secret");
    p
}

#[test]
fn a_y_inside_a_zip_option_value_does_not_stop_it_following_links() {
    let p = with_secret_link();
    for cmd in ["zip -r -n.y - .", "zip -rn.y - .", "zip -r -n .y - .", "zip -r -t2020-01-01y - ."] {
        assert!(!at(&p, cmd).is_allowed(), "{cmd} was approved over a link to a secret");
    }
    for cmd in ["zip -r -y - .", "zip -ry - .", "zip -r -n.z -y - .", "zip -r --symlinks - ."] {
        assert!(at(&p, cmd).is_allowed(), "{cmd} was refused though it stores the link");
    }
}

#[test]
fn a_ripgrep_config_path_set_for_later_commands_is_refused() {
    let p = with_secret_link();
    std::fs::write(format!("{}/rgrc", p.root), "--follow\n").expect("config");
    for cmd in [
        "export RIPGREP_CONFIG_PATH=./rgrc; rg x", "declare -x RIPGREP_CONFIG_PATH=./rgrc; rg x", "RIPGREP_CONFIG_PATH=./rgrc; rg x",
        "export RIPGREP_CONFIG_PATH=./rgrc",
    ] {
        assert!(!at(&p, cmd).is_allowed(), "{cmd} was approved");
    }
    for cmd in ["export RIPGREP_CONFIG_PATH=; rg x", "RIPGREP_CONFIG_PATH= rg x", "export FOO=bar; rg x"] {
        assert!(at(&p, cmd).is_allowed(), "{cmd} was refused");
    }
}

#[test]
fn ack_follows_links_when_a_config_file_it_reads_says_so() {
    let p = with_secret_link();
    std::fs::write(format!("{}/.ackrc", p.root), "# project settings\n--smart-case\n--follow\n").expect("project ackrc");
    std::fs::write(format!("{}/other-ackrc", p.root), "--follow\n").expect("another ackrc");
    for cmd in ["ack x", "ack -i x", "ACKRC=./other-ackrc ack x"] {
        assert!(!at(&p, cmd).is_allowed(), "{cmd} was approved over a link to a secret");
    }
    for cmd in ["ack --noenv x", "ack --nofollow x", "ack x src/a.txt"] {
        assert!(at(&p, cmd).is_allowed(), "{cmd} was refused");
    }
    let plain = with_secret_link();
    std::fs::write(format!("{}/.ackrc", plain.root), "--smart-case\n").expect("plain ackrc");
    assert!(at(&plain, "ack x").is_allowed());
}

const FOLLOWING_TREE_READS: [&str; 11] = [
    "rg -L foo", "tar -chf o.tar .", "zip -r o.zip .", "diff -r . .", "ag -f foo", "ack --follow foo", "pax -wL -f o.pax .", "7z a o.7z .",
    "find -L . -type f -exec cat {} +", "cp -RL . y", "rsync -aL ./ y",
];

fn outside(secret: Option<&str>) -> Project {
    let p = project_in("/tmp");
    std::fs::create_dir_all(format!("{}/out2/inner", p.root)).expect("outside folder");
    std::fs::write(format!("{}/out2/inner/note", p.root), "n").expect("outside file");
    if let Some(target) = secret {
        std::os::unix::fs::symlink(target, format!("{}/out2/inner/k", p.root)).expect("link to a secret");
    }
    p
}

fn nest_linking_to(out: &Project) -> Project {
    let nest = project();
    std::fs::remove_dir_all(format!("{}/src", nest.root)).expect("empty nest");
    std::os::unix::fs::symlink(format!("{}/out2", out.root), format!("{}/x", nest.root)).expect("link out of the project");
    nest
}

fn secrets() -> [String; 2] {
    ["/etc/ssh/not-a-real-key".to_string(), isolate_home::home().to_str().expect("utf-8 home").to_string()]
}

#[test]
fn a_link_to_an_outside_folder_is_judged_by_the_links_inside_that_folder() {
    for secret in secrets() {
        let out = outside(Some(&secret));
        let nest = nest_linking_to(&out);
        for cmd in FOLLOWING_TREE_READS {
            assert!(!at(&nest, cmd).is_allowed(), "{cmd} was approved through an outside folder holding a link to {secret}");
        }
        for cmd in ["rg foo", "tar -cf o.tar .", "zip -y -r o.zip ."] {
            assert!(at(&nest, cmd).is_allowed(), "{cmd} was refused though it does not follow the link");
        }
    }
}

#[test]
fn a_link_to_a_clean_outside_folder_is_still_read() {
    let out = outside(None);
    let nest = nest_linking_to(&out);
    for cmd in
        ["rg -L foo", "tar -chf o.tar .", "zip -r o.zip .", "diff -r . .", "ag -f foo", "7z a o.7z .", "find -L . -type f -exec cat {} +"]
    {
        assert!(at(&nest, cmd).is_allowed(), "{cmd} was refused through a clean outside folder");
    }
}

/// A home holding `out2`, which a hand-written grant lets the agent read, and a project elsewhere.
struct Granted {
    _base: tempfile::TempDir,
    home: String,
    work: String,
}

fn granted(secret: Option<&str>) -> Granted {
    // Not CARGO_TARGET_TMPDIR: a copy of the tree under the system temp folder (cargo-mutants builds
    // one) puts it below /private/var/folders, where a home's grant is not honoured, so the same
    // test would pass or fail by where the checkout lives.
    let base = tempfile::tempdir_in("/tmp").expect("scratch");
    let canonical = base.path().canonicalize().expect("canonical").to_str().expect("utf-8").to_string();
    let root = canonical.strip_prefix("/private").unwrap_or(&canonical);
    let (home, work) = (format!("{root}/home"), format!("{root}/work"));
    for dir in [format!("{home}/.config"), format!("{home}/out2/inner"), work.clone()] {
        std::fs::create_dir_all(dir).expect("folder");
    }
    std::fs::write(format!("{home}/out2/inner/note"), "n").expect("outside file");
    if let Some(target) = secret {
        let target = if target == "~" { home.as_str() } else { target };
        std::os::unix::fs::symlink(target, format!("{home}/out2/inner/k")).expect("link to a secret");
    }
    std::fs::write(format!("{home}/.config/safe-chains.toml"), "[[grant]]\npath = \"~/out2\"\nread = true\n").expect("grant");
    Granted { _base: base, home, work }
}

impl Granted {
    fn approves(&self, command: &str) -> bool {
        std::process::Command::new(env!("CARGO_BIN_EXE_safe-chains"))
            .args(["--cwd", &self.work, "--root", &self.work, command])
            .current_dir(&self.work)
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", "/usr/bin:/bin")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .expect("run safe-chains")
            .code()
            == Some(0)
    }

    fn reads(&self) -> Vec<String> {
        [format!("{}/out2", self.home), "~/out2".to_string()]
            .into_iter()
            .flat_map(|tree| {
                [
                    format!("rg -L foo {tree}"),
                    format!("tar -chf o.tar {tree}"),
                    format!("diff -r {tree} {tree}"),
                    format!("ag -f foo {tree}"),
                    format!("pax -wL -f o.pax {tree}"),
                    format!("cp -RL {tree}/inner ."),
                ]
            })
            .collect()
    }
}

#[test]
fn a_readable_outside_folder_named_to_a_following_read_is_judged_by_the_links_inside_it() {
    for secret in ["/etc/ssh/not-a-real-key", "~"] {
        let machine = granted(Some(secret));
        for cmd in machine.reads() {
            assert!(!machine.approves(&cmd), "{cmd} was approved over an outside tree holding a link to {secret}");
        }
        assert!(machine.approves(&format!("rg foo {}/out2", machine.home)), "a read that does not follow the link was refused");
    }
}

#[test]
fn a_clean_readable_outside_folder_named_to_a_following_read_is_still_read() {
    let machine = granted(None);
    for cmd in machine.reads() {
        assert!(machine.approves(&cmd), "{cmd} was refused over a clean outside tree");
    }
}
