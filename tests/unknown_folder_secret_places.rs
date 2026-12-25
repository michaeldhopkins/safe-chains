//! The rule behind Cursor's default folder level (`none`), stated against the classifier itself:
//! what is approved without knowing the folder is approved in every folder, the worst ones included.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::pathctx::{self, PathCtx, Root, folder};
use safe_chains::targets::{self, UNKNOWN_WORKDIR};

const ROOT: &str = "/work/projects/app";

const WORST: &[&str] = &["~/.ssh", "~/.aws", "~/.gnupg", "~/.config/gh", "~", "/etc", "/"];

const HEADS: &[&str] = &[
    "cat", "head -n 5", "tail -n 5", "base64", "strings", "xxd", "wc -l", "sort", "uniq", "nl", "cut -c1-9", "diff /dev/null", "grep KEY",
    "grep -r KEY", "rg KEY", "awk 1", "sed -n p", "jq .", "tar cf -", "cp -t /tmp", "file", "stat", "ls -la", "du -a", "find", "tree",
    "sha256sum", "openssl dgst -sha256", "git diff --no-index /dev/null", "git status", "git diff", "git log -p", "git grep KEY",
    "git show HEAD", "jj log", "jj diff", "hg diff", "gitleaks detect", "cargo metadata", "npm ls", "terraform show",
];

const OPERANDS: &[&str] =
    &["", "config", "known_hosts", "hosts.yml", "key.pem", ".", "./.", "sub/config", "*", "-- config", "< config", "/etc/hosts"];

fn allowed(command: &str) -> bool {
    safe_chains::command_verdict(command).is_allowed()
}

fn allowed_unknown(command: &str) -> bool {
    let _ctx = pathctx::enter(PathCtx::new(Some(UNKNOWN_WORKDIR.to_string()), Root::Known(ROOT.to_string()), None));
    let _folder = folder::enter(targets::default_unknown_folder_level("cursor"));
    allowed(command)
}

fn allowed_in(dir: &str, command: &str) -> bool {
    let dir = dir.replacen('~', &std::env::var("HOME").expect("HOME"), 1);
    let _ctx = pathctx::enter(PathCtx::new(Some(dir.clone()), Root::Known(ROOT.to_string()), None));
    pathctx::note_reported_cwd(Some(dir), true);
    allowed(command)
}

#[test]
fn what_is_approved_with_no_folder_is_approved_in_a_secret_one() {
    let mut escaped = Vec::new();
    let mut approved = 0usize;
    for head in HEADS {
        for operand in OPERANDS {
            let command = format!("{head} {operand}");
            if !allowed_unknown(&command) {
                continue;
            }
            approved += 1;
            if let Some(dir) = WORST.iter().find(|dir| !allowed_in(dir, &command)) {
                escaped.push(format!("`{command}` is refused in {dir}"));
            }
        }
    }
    assert!(approved > 30, "a rule that approves nothing proves nothing: {approved}");
    assert!(escaped.is_empty(), "approved with no folder, {} of {approved}: {escaped:#?}", escaped.len());
}
