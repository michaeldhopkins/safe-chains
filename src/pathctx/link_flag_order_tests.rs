//! A flag that would loosen the answer about a link counts only before the first operand: BSD
//! programs stop reading flags there, GNU programs do not, and which one runs is unknown.

use super::spelled_apart::listable_home;
use super::verdict_from;
use crate::pathctx::enter_home;

const MAC: bool = cfg!(target_os = "macos");

/// A project with a file, a link `inside` it, and links out of it: `away` to the home, `keys` to
/// the key folder, `key` to a private key, and `src/keys` below a folder.
fn project() -> (tempfile::TempDir, String, String) {
    let (dir, home) = listable_home();
    let app = format!("{home}/scfixture/app");
    std::fs::create_dir_all(format!("{home}/.ssh")).expect("key folder");
    std::fs::write(format!("{home}/.ssh/id_rsa"), "x").expect("key");
    std::fs::write(format!("{app}/src/a.rs"), "x").expect("file");
    std::fs::create_dir_all(format!("{app}/empty")).expect("folder");
    for (link, target) in [
        ("away", home.clone()),
        ("keys", format!("{home}/.ssh")),
        ("key", format!("{home}/.ssh/id_rsa")),
        ("src/keys", format!("{home}/.ssh")),
        ("inside", "src".to_string()),
    ] {
        std::os::unix::fs::symlink(target, format!("{app}/{link}")).expect("link");
    }
    (dir, home, app)
}

/// Commands some implementation runs through the link, and whether only macOS's does.
const LATE: [(&str, bool); 13] = [
    ("cp -r keys -P src", true),
    ("cp -r away -P /tmp", true),
    ("cp -r src -P /tmp", true),
    ("cp key -R src", false),
    ("cp keys -a /tmp/x", false),
    ("chmod 777 away -h", false),
    ("chmod 777 keys --no-dereference", false),
    ("chmod -R 777 away -P", false),
    ("chmod -R -w -P away", false),
    ("chmod -R 777 keys -P", false),
    ("chflags nodump away -h", false),
    ("ln -sf src/a.rs keys -n", false),
    ("diff -r src empty --no-dereference", false),
];

#[test]
fn a_flag_after_the_first_operand_does_not_keep_a_command_off_a_link() {
    let (_dir, home, app) = project();
    let _home = enter_home(home);
    let approved: Vec<&str> = LATE
        .iter()
        .filter(|(command, mac_only)| (MAC || !mac_only) && verdict_from(&app, &app, command).is_allowed())
        .map(|(command, _)| *command)
        .collect();
    assert!(approved.is_empty(), "approved:\n{}", approved.join("\n"));
}

/// The same flags written first still say what they say.
#[test]
fn a_flag_before_the_operands_still_keeps_a_command_on_the_link() {
    let (_dir, home, app) = project();
    let _home = enter_home(home);
    for command in [
        "cp -r -P away /tmp/x", "cp -R away /tmp/x", "cp -a keys /tmp/x", "cp -R src /tmp/x -v", "chmod -h 777 away",
        "chmod --no-dereference 777 keys", "chmod -R -P 777 away", "chmod -R 755 src -v", "chflags -h nodump away",
        "ln -sfn src/a.rs keys", "diff -r --no-dereference src empty", "cp src/a.rs src/b.rs -v",
        // The value of `-x` is not the first operand, so the flag after it still leads.
        "diff -r -x pat --no-dereference src empty",
    ] {
        assert!(verdict_from(&app, &app, command).is_allowed(), "{command}");
    }
}

/// A command and a flag of it that would loosen the answer, `{}` standing where the flag goes.
const LOOSENING: [(&str, &str); 9] = [
    ("cp -r {f} away /tmp/x", "-P"),
    ("cp -r {f} src /tmp/x", "-P"),
    ("cp {f} key src", "-R"),
    ("chmod {f} 777 away", "-h"),
    ("chmod -R {f} 777 away", "-P"),
    ("chmod {f} 777 keys", "--no-dereference"),
    ("chflags {f} nodump away", "-h"),
    ("ln -sf {f} src/a.rs keys", "-n"),
    ("diff -r {f} src empty", "--no-dereference"),
];

/// A flag behind the operands is a flag to one program and a file to another, so it is approved
/// only where both the flag written first and no flag at all are.
#[test]
fn moving_a_loosening_flag_behind_the_operands_never_loosens_an_answer() {
    let (_dir, home, app) = project();
    let _home = enter_home(home);
    let allowed = |command: &str| verdict_from(&app, &app, command).is_allowed();
    let mut wrong = Vec::new();
    for (template, flag) in LOOSENING {
        let first = template.replace("{f}", flag);
        let without = template.replace("{f} ", "");
        let last = format!("{without} {flag}");
        if allowed(&last) && !(allowed(&first) && allowed(&without)) {
            wrong.push(last);
        }
    }
    assert!(wrong.is_empty(), "looser behind the operands:\n{}", wrong.join("\n"));
}

/// A walk that keeps a link does not search behind it; one that follows it, by a flag or a
/// trailing `/`, does.
#[test]
fn a_recursive_walk_searches_behind_a_link_only_when_it_follows_it() {
    let (_dir, home, app) = project();
    std::fs::create_dir_all(format!("{app}/repo/.git")).expect("frozen folder");
    std::os::unix::fs::symlink("repo", format!("{app}/other")).expect("link");
    let _home = enter_home(home);
    let allowed = |command: &str| verdict_from(&app, &app, command).is_allowed();
    for command in ["chmod -R -P 755 other", "cp -R other empty"] {
        assert!(allowed(command), "{command}");
    }
    for command in ["chmod -R -P 755 other/", "cp -RL other empty", "cp other -R empty"] {
        assert!(!allowed(command), "{command}");
    }
}

/// Not overwriting is the milder profile, so only `-n` itself, before the operands, earns it.
#[test]
fn only_a_leading_no_clobber_flag_makes_a_copy_keep_what_is_there() {
    let profile = |line: &str| {
        let tokens: Vec<crate::parse::Token> = line.split(' ').map(crate::parse::Token::from_test).collect();
        crate::engine::resolve::resolve(&tokens).expect("cp resolves")
    };
    let plain = profile("cp a b");
    assert_ne!(profile("cp -n a b"), plain);
    assert_eq!(profile("cp -v a b"), plain);
    assert_eq!(profile("cp a b -n"), plain);
}

/// `rsync` copies a link as a link unless a flag says otherwise, lands what a source tree holds,
/// and writes where its destination leads.
#[test]
fn rsync_is_judged_by_what_each_operand_is_to_it() {
    let (_dir, home, app) = project();
    std::fs::create_dir_all(format!("{app}/repo/.git")).expect("frozen folder");
    let _home = enter_home(home);
    let allowed = |command: &str| verdict_from(&app, &app, command).is_allowed();
    for command in ["rsync -a key empty", "rsync -a src repo"] {
        assert!(allowed(command), "{command}");
    }
    for command in ["rsync -a repo/ empty", "rsync -a src/a.rs key", "rsync -a key empty -L"] {
        assert!(!allowed(command), "{command}");
    }
}
