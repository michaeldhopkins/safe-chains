#[path = "support/isolate_home.rs"]
mod isolate_home;

use proptest::prelude::*;
use safe_chains::is_safe_command;

const REVIEW_TABLE: &[(&str, bool)] = &[
    ("flex -+o /Users/x/.zshrc a.l", false),
    ("flex '-+o/Users/x/Library/LaunchAgents/evil.plist' a.l", false),
    ("flex -+vo ~/.zshrc a.l", false),
    ("flex -v+o ~/.zshrc a.l", false),
    ("flex '-L+o' /Users/x/.zshrc a.l", false),
    ("nano '-!BC/Users/x/evil' ./a", false),
    ("nano '-_BC/Users/x/evil' ./a", false),
    ("nano '-!o/Users/x' ./a", false),
    ("nano '-/o/Users/x' ./a", false),
    ("flex -o /Users/x/.zshrc a.l", false),
    ("flex -Lo /Users/x/.zshrc a.l", false),
    ("nano -BC/Users/x/evil ./a", false),
    ("flex -+o ~/.zshrc scan.l", false),
    ("flex -+o~/.zshrc scan.l", false),
    ("flex -+o /etc/zz scan.l", false),
    ("flex -+o ~/.ssh/authorized_keys scan.l", false),
    ("flex -Cf+o ~/.zshrc scan.l", false),
    ("flex -v+o ~/.zshrc scan.l", false),
    ("flex scan.l -+o ~/.zshrc", false),
    ("bash -c \"flex -+o ~/.zshrc scan.l\"", false),
    ("flex -+S ~/.ssh/id_rsa scan.l", false),
    ("flex -o ~/.zshrc scan.l", false),
    ("restic --password-command './tools/node20 -r/tmp/evil.js a.js' snapshots", false),
    ("gotestsum --post-run-command './tools/node.sh -r/tmp/evil.js a.js' ./...", false),
    ("restic --password-command './target/debug/mytool -o/Users/x/.zshrc' snapshots", false),
    ("RESTIC_PASSWORD_COMMAND='./pw.sh -o/Users/x/.zshrc' restic snapshots", false),
    ("restic --password-command './scripts/backup.sh -d../sibling/x' snapshots", false),
    ("restic --password-command './scripts/backup.sh -d..' snapshots", false),
    ("restic --password-command './scripts/backup.sh -d.jj/x' snapshots", false),
    ("restic --password-command './scripts/backup.sh -C.git/hooks' snapshots", false),
    ("restic --password-command './scripts/backup.sh -d:/Users/x/evil' snapshots", false),
    ("restic --password-command './scripts/backup.sh --dir:/Users/x/evil' snapshots", false),
    ("restic --password-command './.venv/bin/python3.12 -mevil' snapshots", false),
    ("restic --password-command './tools/python3.12 -m http.server' snapshots", false),
    ("restic --password-command './pw.sh -o/etc/zz' snapshots", false),
    ("restic --password-command './pw.sh -C/etc' snapshots", false),
    ("gotestsum --post-run-command './pw.sh -o/etc/zz'", false),
    ("restic --password-command './pw.sh -o /Users/x/.zshrc' snapshots", false),
    ("restic --password-command './pw.sh --dir=/Users/x/evil' snapshots", false),
    ("restic --password-command './pw.sh -r /tmp/evil.js' snapshots", false),
    ("restic --password-command './pw.sh -v' snapshots", false),
    ("restic --password-command './pw.sh a -v' snapshots", false),
    ("restic --password-command './pw.sh -' snapshots", false),
    ("restic --password-command './pw.sh a' snapshots", true),
    ("rsync -a -M--fake-super src/ dst/", true),
    ("mvn test -Dmaven.test.skip=true", true),
];

#[test]
fn round6_review_regressions_and_controls_match_wanted_answers() {
    let mut wrong = Vec::new();
    for &(line, want) in REVIEW_TABLE {
        let got = is_safe_command(line);
        if got != want {
            wrong.push(format!("  want={want} got={got}: {line}"));
        }
    }
    assert!(wrong.is_empty(), "Round 6 table mismatches ({}):\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn relative_script_arguments_deny_dashed_words_and_follow_links_for_plain_words() {
    let dir = tempfile::tempdir().expect("scratch project");
    let root = dir.path().canonicalize().expect("canonical");
    std::fs::create_dir_all(root.join("scripts")).expect("scripts dir");
    std::fs::write(root.join("scripts/pw.sh"), "#!/bin/sh\n").expect("script");
    std::os::unix::fs::symlink("/etc", root.join("evil")).expect("outside symlink");
    let root_str = root.to_str().expect("utf8");
    let bin = env!("CARGO_BIN_EXE_safe-chains");
    for (line, want_allow) in [
        ("restic --password-command './scripts/pw.sh -oevil' snapshots", false),
        ("restic --password-command './scripts/pw.sh evil' snapshots", false),
        ("restic --password-command './scripts/pw.sh a' snapshots", true),
    ] {
        let status = std::process::Command::new(bin)
            .env("SAFE_CHAINS_NO_LOCAL", "1")
            .args(["--cwd", root_str, "--root", root_str, line])
            .status()
            .expect("run safe-chains");
        assert_eq!(status.success(), want_allow, "want_allow={want_allow}: {line}");
    }
}

proptest! {
    #[test]
    fn any_dashed_word_after_a_relative_script_asks(
        before in prop::option::of("[a-z0-9_]{1,6}"),
        dashed in "-[a-zA-Z0-9./_:=,@%+-]{0,12}",
        after in prop::option::of("[a-z0-9_]{1,6}"),
    ) {
        let mut parts = vec!["./scripts/pw.sh".to_string()];
        if let Some(b) = before {
            parts.push(b);
        }
        parts.push(dashed);
        if let Some(a) = after {
            parts.push(a);
        }
        let val = parts.join(" ");
        prop_assert!(!is_safe_command(&format!("restic --password-command '{val}' snapshots")), "approved: {val}");
        prop_assert!(!is_safe_command(&format!("gotestsum --post-run-command '{val}'")), "approved: {val}");
    }
}
