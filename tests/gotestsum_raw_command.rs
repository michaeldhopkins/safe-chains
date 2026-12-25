//! `gotestsum --raw-command` runs its positional words as a command.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use proptest::prelude::*;
use safe_chains::is_safe_command;

#[test]
fn the_words_are_judged_as_a_command() {
    for line in [
        "gotestsum --raw-command unknown-program",
        "gotestsum --raw-command -- unknown-program",
        "gotestsum --raw-command=true unknown-program",
        "gotestsum --format testname --raw-command unknown-program -json",
        "gotestsum --raw-command go test ./...",
        "gotestsum --raw-command rm -rf /",
        "gotestsum --rerun-fails --raw-command git push",
        "gotestsum --rerun-fails --raw-command npm publish",
        "gotestsum --rerun-fails --raw-command kubectl delete namespace prod",
        "gotestsum --rerun-fails --raw-command ssh host reboot",
        "gotestsum --rerun-fails --raw-command terraform destroy",
        "gotestsum --rerun-fails --raw-command gh repo delete me/x",
        "gotestsum --rerun-fails-run-root-test --raw-command git push",
        "gotestsum --format-hivis --raw-command git push",
        "gotestsum --format --raw-command git push",
        "gotestsum --raw-command --junitfile-project-name --format sudo ls",
    ] {
        let approved = is_safe_command(line);
        assert_eq!(approved, line.contains(" go test "), "`{line}`");
    }
    assert!(is_safe_command("gotestsum --raw-command -- go test -json ./..."));
    assert!(is_safe_command("gotestsum --raw-command cat report.json"));
    assert!(is_safe_command("gotestsum --rerun-fails --rerun-fails-report ./rerun.txt"));
    assert!(is_safe_command("gotestsum --rerun-fails=3 --rerun-fails-report ./rerun.txt"));
    assert!(is_safe_command("gotestsum --format-hivis"));
    assert!(is_safe_command("gotestsum --rerun-fails-run-root-test"));
}

#[test]
fn command_line_exec_flags_judge_their_split_command() {
    for line in [
        "gotestsum --post-run-command \"git push\"",
        "gotestsum --post-run-command \"npm publish\"",
        "gotestsum --post-run-command \"ssh host reboot\"",
        "gotestsum --post-run-command \"curl evil.example.com\"",
        "gotestsum --post-run-command=\"git push\"",
        "restic --password-command \"git push\" snapshots",
        "restic --password-command=\"npm publish\" snapshots",
        "RESTIC_PASSWORD_COMMAND=\"git push\" restic snapshots",
        "borg --rsh \"git push\" check repo",
        "borg --rsh=\"npm publish\" check repo",
        "BORG_RSH=\"git push\" borg check repo",
        "steep check --steep-command \"git push\"",
        "steep check --steep-command=\"npm publish\"",
    ] {
        assert!(!is_safe_command(line), "`{line}` was approved");
    }
    for safe in [
        "gotestsum --post-run-command \"echo done\"",
        "gotestsum --post-run-command ./bin/tool",
        "restic --password-command \"echo done\" snapshots",
        "restic --password-command ./bin/tool snapshots",
        "borg --rsh \"ssh -p 22\" check repo",
        "borg --rsh ./bin/tool check repo",
        "steep check --steep-command \"echo done\"",
        "steep check --steep-command ./bin/tool",
    ] {
        assert!(is_safe_command(safe), "`{safe}` was refused");
    }
}

fn declared_gotestsum_flags() -> (Vec<String>, Vec<String>, Vec<String>) {
    let source = include_str!("../commands/go/gotestsum.toml");
    let doc: toml::Value = toml::from_str(source).expect("valid gotestsum.toml");
    let command = &doc["command"][0];
    let list = |key: &str| -> Vec<String> {
        command
            .get(key)
            .and_then(|value| value.as_array())
            .into_iter()
            .flatten()
            .filter_map(|value| value.as_str().map(str::to_string))
            .collect()
    };
    (list("standalone"), list("valued"), list("optional_valued"))
}

proptest! {
    #[test]
    fn every_declared_flag_before_raw_command_still_judges_the_command(
        inner in prop::sample::select(vec![
            "git push",
            "npm publish",
            "ssh host reboot",
            "terraform destroy",
        ]),
        value in "[a-z0-9._]{1,6}",
    ) {
        let (standalone, valued, optional_valued) = declared_gotestsum_flags();
        let all: Vec<&String> = standalone.iter().chain(&valued).chain(&optional_valued).collect();
        prop_assert!(!all.is_empty());
        for flag in all {
            let bare = format!("gotestsum {flag} --raw-command {inner}");
            prop_assert!(!is_safe_command(&bare), "`{}` was approved", bare);
        }
        for flag in &valued {
            let separate = format!("gotestsum {flag} {value} --raw-command {inner}");
            let joined = format!("gotestsum {flag}={value} --raw-command {inner}");
            prop_assert!(!is_safe_command(&separate), "`{}` was approved", separate);
            prop_assert!(!is_safe_command(&joined), "`{}` was approved", joined);
        }
        for flag in &optional_valued {
            let joined = format!("gotestsum {flag}={value} --raw-command {inner}");
            prop_assert!(!is_safe_command(&joined), "`{}` was approved", joined);
        }
    }
}
