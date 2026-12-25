//! A project and its working directory may be one folder spelled two ways, through a link.
//! A file in it is still the project's own to write, move and remove.

use super::{linked_home, verdict_from};
use crate::pathctx::enter_home;

const OWN: [&str; 4] = ["rm src/a.rs", "mv src/a.rs src/b.rs", "ln -f src/a.rs src/b.rs", "touch src/b.rs"];

#[test]
fn a_project_root_spelled_through_a_link_still_owns_its_files() {
    let (_dir, home) = linked_home();
    let _home = enter_home(home.clone());
    let real = format!("{home}/scfixture/app");
    let linked = format!("{home}/scfixture/applink");
    std::os::unix::fs::symlink("app", &linked).expect("link to the project");
    for command in OWN {
        assert!(verdict_from(&real, &real, command).is_allowed(), "`{command}` with one spelling");
        assert!(verdict_from(&real, &linked, command).is_allowed(), "`{command}` with the root spelled through a link");
    }
    for command in ["rm ../applink", "rm ../other"] {
        assert!(!verdict_from(&real, &linked, command).is_allowed(), "`{command}` is outside the project");
    }
    for command in ["touch ../other", "mv src/a.rs ../other", "rm ../../../other"] {
        let plain = verdict_from(&real, &real, command).is_allowed();
        assert_eq!(verdict_from(&real, &linked, command).is_allowed(), plain, "`{command}` outside the project");
    }
}

/// Commands that change or copy the whole project, `{p}` being its real path.
const WHOLE_PROJECT: [&str; 7] =
    ["rm -rf {p}", "chmod -R 755 .", "chmod -R 755 {p}", "find . -delete", "find {p} -delete", "cp -R . /tmp/x", "mv {p} /tmp/x"];

/// Like `linked_home`, in the temporary folder: a test may list it, which it may not under `/Users`.
pub(super) fn listable_home() -> (tempfile::TempDir, String) {
    let dir = tempfile::Builder::new().prefix("sc-apart-").tempdir().expect("scratch");
    let home = dir.path().canonicalize().expect("canonical").to_str().expect("utf-8").to_string();
    let home = crate::pathctx::system_spelling(home);
    std::fs::create_dir_all(format!("{home}/scfixture/app/src")).expect("project");
    (dir, home)
}

/// `home/scfixture/app`, and the ways to spell it: plainly, and through a link at its last
/// component, a middle one, and both.
fn spellings_of_app(home: &str) -> [String; 4] {
    std::os::unix::fs::symlink("app", format!("{home}/scfixture/applink")).expect("last-component link");
    std::os::unix::fs::symlink("scfixture", format!("{home}/via")).expect("middle link");
    [format!("{home}/scfixture/app"), format!("{home}/scfixture/applink"), format!("{home}/via/app"), format!("{home}/via/applink")]
}

#[test]
fn a_whole_project_command_gets_the_same_answer_however_the_root_and_folder_are_spelled() {
    let (_dir, home) = listable_home();
    let _home = enter_home(home.clone());
    let spellings = spellings_of_app(&home);
    let real = &spellings[0];
    std::fs::create_dir_all(format!("{real}/.git")).expect("repository");
    let mut wrong = Vec::new();
    for template in WHOLE_PROJECT {
        let command = template.replace("{p}", real);
        let plain = verdict_from(real, real, &command).is_allowed();
        // Moving the whole project is one command to undo, so it is approved however it is spelled.
        assert_eq!(plain, template.starts_with("mv "), "{command} with the real root");
        for cwd in &spellings {
            for root in &spellings {
                if verdict_from(cwd, root, &command).is_allowed() != plain {
                    wrong.push(format!("cwd {}, root {}: {command}", &cwd[home.len()..], &root[home.len()..]));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "answered differently from the real root:\n{}", wrong.join("\n"));
}

/// The released form of the fault: the folder and the root both spelled through the link.
#[test]
fn find_delete_from_a_linked_folder_and_root_keeps_the_repository() {
    let (_dir, home) = listable_home();
    let _home = enter_home(home.clone());
    let [real, linked, ..] = spellings_of_app(&home);
    std::fs::create_dir_all(format!("{real}/.git")).expect("repository");
    for command in ["find . -delete", "chmod -R 777 .", "cp -R . /tmp/x"] {
        assert!(!verdict_from(&linked, &linked, command).is_allowed(), "{command}");
    }
}

#[test]
fn a_project_still_owns_its_files_in_every_pairing_of_spellings() {
    let (_dir, home) = listable_home();
    let _home = enter_home(home.clone());
    let spellings = spellings_of_app(&home);
    for command in OWN.into_iter().chain(EVERYDAY) {
        for cwd in &spellings {
            for root in &spellings {
                let plain = verdict_from(cwd, &spellings[0], command).is_allowed();
                assert!(plain, "`{command}` from {cwd} with the real root");
                assert!(verdict_from(cwd, root, command).is_allowed(), "`{command}` from {cwd} under {root}");
            }
        }
    }
}

/// Ordinary work in a project, which no spelling of it may start refusing.
const EVERYDAY: [&str; 6] = ["cargo build", "cargo fmt", "git commit -m x", "git add .", "jj new", "chmod +x src/a.rs"];

const PROTECTED: [&str; 6] = ["", ".git", "sub/.git", ".github/workflows", "sub/deep/.hg", ".envrc"];

const ANY_COMMAND: [&str; 14] = [
    "rm -rf {p}", "rm -rf .", "chmod -R 755 .", "chmod -R 755 {p}", "find . -delete", "find {p} -delete", "cp -R . /tmp/x",
    "mv {p} /tmp/x", "cat ~/.zshrc", "touch src/b.rs", "echo x > {p}/.git/hooks/pre-commit", "git -C {p} status", "cargo build",
    "cat ../secret",
];

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(64))]

    /// However the root is spelled, nothing is approved that the real root refuses.
    #[test]
    fn the_spelling_of_the_root_never_adds_an_approval(
        protected in proptest::collection::vec(0..PROTECTED.len(), 0..3),
        cwd in 0..4usize,
        below in proptest::bool::ANY,
        root in 1..4usize,
        command in 0..ANY_COMMAND.len(),
    ) {
        let (_dir, home) = listable_home();
        let _home = enter_home(home.clone());
        let spellings = spellings_of_app(&home);
        let real = &spellings[0];
        for entry in protected.iter().map(|i| PROTECTED[*i]).filter(|e| !e.is_empty()) {
            if entry == ".envrc" {
                std::fs::write(format!("{real}/{entry}"), "x").expect("file");
            } else {
                std::fs::create_dir_all(format!("{real}/{entry}")).expect("folder");
            }
        }
        let cwd = if below { format!("{}/src", spellings[cwd]) } else { spellings[cwd].clone() };
        let command = ANY_COMMAND[command].replace("{p}", real);
        if verdict_from(&cwd, &spellings[root], &command).is_allowed() {
            proptest::prop_assert!(verdict_from(&cwd, real, &command).is_allowed(), "{command} from {cwd} under {}", spellings[root]);
        }
    }
}

#[test]
fn a_home_that_is_a_link_keeps_its_protections_under_either_spelling() {
    let (_dir, home) = linked_home();
    let real = format!("{home}/scfixture");
    let linked = format!("{home}/homelink");
    std::os::unix::fs::symlink("scfixture", &linked).expect("link to the home");
    let _home = enter_home(linked.clone());
    let writes = [
        "echo x > {h}/.zshrc", "echo x > {h}/.config/safe-chains.toml", "echo x > {h}/.claude/settings.json",
        "echo x > {h}/Library/LaunchAgents/x.plist",
    ];
    for protected in [".config", ".claude"] {
        std::fs::create_dir_all(format!("{real}/{protected}")).expect("folder");
        let root = format!("{real}/{protected}");
        let command = if protected == ".config" { "echo x > safe-chains.toml" } else { "echo x > settings.json" };
        assert!(!verdict_from(&root, &root, command).is_allowed(), "`{command}` with root {root}");
    }
    for root in [&real, &linked] {
        for write in writes {
            for spelled in [&real, &linked] {
                let command = write.replace("{h}", spelled);
                assert!(!verdict_from(&real, root, &command).is_allowed(), "`{command}` with root {root}");
            }
            let command = write.replace("{h}/", "");
            assert!(!verdict_from(&real, root, &command).is_allowed(), "`{command}` with root {root}");
        }
    }
}

/// A link's own name is still judged after it is followed into the project.
#[test]
fn a_secret_name_on_a_link_into_the_project_is_still_refused() {
    let (_dir, home) = listable_home();
    let _home = enter_home(home.clone());
    let app = format!("{home}/scfixture/app");
    std::fs::write(format!("{app}/src/a.rs"), "x").expect("file");
    std::os::unix::fs::symlink("app/src", format!("{home}/scfixture/.ssh")).expect("link into the project");
    assert!(verdict_from(&app, &app, "cat src/a.rs").is_allowed());
    assert!(!verdict_from(&app, &app, "cat ../.ssh/a.rs").is_allowed());
}

/// GNU `chmod -R` changes everything below a folder named through a link, `-h` or not, so the link
/// is judged where it leads: the whole project, and a folder outside it.
#[test]
fn a_recursive_chmod_of_a_link_is_judged_where_the_link_leads() {
    let (_dir, home) = listable_home();
    let _home = enter_home(home.clone());
    let project = format!("{home}/scfixture");
    let app = format!("{project}/app");
    std::fs::create_dir_all(format!("{app}/.git")).expect("repository");
    let linked = format!("{project}/applink");
    std::os::unix::fs::symlink("app", &linked).expect("link to the project");
    std::os::unix::fs::symlink(&home, format!("{app}/away")).expect("link out of the project");
    let mut approved = Vec::new();
    for flags in ["-R", "-Rh", "-h -R", "--recursive", "--recursive --no-dereference"] {
        for (folder, operand) in [(&app, "away"), (&linked, linked.as_str())] {
            let command = format!("chmod {flags} 777 {operand}");
            if verdict_from(folder, folder, &command).is_allowed() {
                approved.push(command);
            }
        }
    }
    assert!(approved.is_empty(), "approved:\n{}", approved.join("\n"));
    for command in ["chmod -R -P 777 away", "chmod -RP 777 away", "chmod -h 777 away", "chmod -R 755 src", "chmod -Rh 755 src"] {
        assert!(verdict_from(&app, &app, command).is_allowed(), "{command}");
    }
}

/// The `cp -r` of macOS is `cp -RL`: it copies what a link leads to, a named one and those below
/// it, until a `-P` after it. GNU copies the link itself.
#[test]
fn a_copy_with_a_small_r_is_judged_where_links_lead() {
    let (_dir, home) = listable_home();
    let _home = enter_home(home.clone());
    let app = format!("{home}/scfixture/app");
    std::os::unix::fs::symlink(&home, format!("{app}/away")).expect("link to the home");
    std::os::unix::fs::symlink(format!("{home}/.ssh"), format!("{app}/src/keys")).expect("link below a folder");
    let mut approved = Vec::new();
    for command in ["cp -r away /tmp/x", "cp -pr away /tmp/x", "cp -P -r away /tmp/x", "cp -r src /tmp/x"] {
        if verdict_from(&app, &app, command).is_allowed() {
            approved.push(command);
        }
    }
    assert!(approved.is_empty(), "approved:\n{}", approved.join("\n"));
    for command in ["cp -R away /tmp/x", "cp -r -P away /tmp/x", "cp -R src /tmp/x"] {
        assert!(verdict_from(&app, &app, command).is_allowed(), "{command}");
    }
}
