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
