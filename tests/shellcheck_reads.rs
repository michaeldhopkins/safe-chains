//! shellcheck quotes the lines it reports on, so the files it is handed are judged as reads.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::is_safe_command as ok;

#[test]
fn a_secret_handed_to_shellcheck_is_not_approved() {
    for line in [
        "shellcheck ~/.ssh/id_rsa", "shellcheck -x -s bash ~/.ssh/id_rsa", "shellcheck script.sh ~/.ssh/id_rsa",
        "shellcheck -- ~/.ssh/id_rsa", "shellcheck -f gcc ~/.aws/credentials", "shellcheck --rcfile ~/.ssh/id_rsa script.sh",
        "shellcheck --rcfile=~/.ssh/id_rsa script.sh", "shellcheck /etc/shadow",
    ] {
        assert!(!ok(line), "{line}");
    }
}

#[test]
fn ordinary_shellcheck_runs_are_still_approved() {
    for line in [
        "shellcheck script.sh",
        "shellcheck -x -s bash script.sh",
        "shellcheck -e SC2086 -f gcc bin/run",
        "shellcheck --exclude=SC1090,SC2086 --severity=warning scripts/*.sh",
        "shellcheck --source-path=SCRIPTDIR -P SCRIPTDIR script.sh",
        "shellcheck -",
        "shellcheck --version",
    ] {
        assert!(ok(line), "{line}");
    }
}
