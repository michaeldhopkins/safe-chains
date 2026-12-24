#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::os::unix::fs::symlink;

use proptest::prelude::*;
use safe_chains::pathctx::PathCtx;
use safe_chains::targets::UNKNOWN_WORKDIR;
use safe_chains::{Verdict, command_verdict, command_verdict_in};

struct Project {
    _dir: tempfile::TempDir,
    root: String,
}

fn project() -> Project {
    let home = isolate_home::home();
    let config_gh = home.join(".config/gh");
    std::fs::create_dir_all(&config_gh).expect("config dir");
    std::fs::write(config_gh.join("hosts.yml"), "github.com:\n").expect("hosts");

    let projects = home.join("projects");
    std::fs::create_dir_all(&projects).expect("projects");
    let dir = tempfile::tempdir_in(&projects).expect("scratch project");
    let root = dir.path().to_str().expect("utf-8 root").to_string();
    std::fs::create_dir_all(format!("{root}/src")).expect("src");
    std::fs::write(format!("{root}/src/a.txt"), "a\n").expect("a.txt");
    std::fs::write(format!("{root}/file.txt~"), "backup\n").expect("backup");
    symlink(home.join(".config"), format!("{root}/1")).expect("symlink 1");
    Project { _dir: dir, root }
}

fn at(p: &Project, cmd: &str) -> Verdict {
    command_verdict_in(cmd, PathCtx::new(Some(p.root.clone()), safe_chains::pathctx::Root::Known(p.root.clone()), None))
}

fn at_unknown(cmd: &str) -> Verdict {
    command_verdict_in(cmd, PathCtx::new(Some(UNKNOWN_WORKDIR.to_string()), safe_chains::pathctx::Root::Unknown, None))
}

#[test]
fn extended_glob_spellings_against_a_link_leaving_the_project_are_refused() {
    let p = project();
    let globs = ["./1#", "./1##", "./1^", "./^1", "./1~2", "./1~", "1#", "1^", "1~2"];
    for g in globs {
        let trailing_tilde_only = g == "./1~";
        let mut cmds = vec![
            format!("echo x >> {g}/f"),
            format!("echo x > {g}/f"),
            format!("cat < {g}/gh/hosts.yml"),
            format!("cat {g}/gh/hosts.yml"),
            format!("touch {g}/f"),
            format!("tee {g}/f"),
            format!("cp src/a.txt {g}/f"),
            format!("rm {g}/f"),
            format!("for f in {g}/f; do cat \"$f\"; done"),
            format!("bash {g}/f"),
        ];
        if !trailing_tilde_only {
            cmds.push(format!("cd {g} && echo x >> f"));
            cmds.push(format!("cat {g}"));
            cmds.push(format!("sed s#a#b# {g}/f"));
            cmds.push(format!("git -C {g} status"));
            cmds.push(format!("jj -R {g} log"));
        }
        for cmd in &cmds {
            assert!(!at(&p, cmd).is_allowed(), "known root approved `{cmd}`");
            let with_setopt = format!("setopt extendedglob; {cmd}");
            assert!(!at(&p, &with_setopt).is_allowed(), "known root approved `{with_setopt}`");
            assert!(!command_verdict(cmd).is_allowed(), "default ctx approved `{cmd}`");
            assert!(!at_unknown(cmd).is_allowed(), "unknown workdir approved `{cmd}`");
        }
    }
}

#[test]
fn quoted_and_escaped_extended_glob_characters_are_literal() {
    let p = project();
    for cmd in [
        "echo x >> './1#/f'", "echo x >> \"./1#/f\"", "echo x >> ./1\\#/f", "cat './1#/gh/hosts.yml'", "cat \"./1#/gh/hosts.yml\"",
        "cat ./1\\#/gh/hosts.yml", "cat ./1'#'/gh/hosts.yml", "cat ./1\"#\"/gh/hosts.yml", "touch './1#/f'", "touch ./1\\#/f",
        "echo x >> './1^/f'", "cat ./1\\^/gh/hosts.yml", "touch './1^/f'", "echo x >> './1~2/f'", "cat ./1\\~2/gh/hosts.yml",
        "touch './1~2/f'", "cat < './1#/gh/hosts.yml'",
    ] {
        assert!(at(&p, cmd).is_allowed(), "quoted/escaped `{cmd}` was refused");
    }

    symlink(isolate_home::home().join(".config"), format!("{}/1#", p.root)).expect("literal 1# link");
    assert!(!at(&p, "cat './1#/gh/hosts.yml'").is_allowed(), "literal link named 1# must still be refused");
}

#[test]
fn leading_hash_comment_and_leading_tilde_home_keep_their_meaning() {
    let p = project();
    assert!(at(&p, "cat src/a.txt # ./1#/gh/hosts.yml").is_allowed());
    assert!(at(&p, "cd ~ && pwd").is_allowed());
    assert!(!at(&p, "cat ~/.config/gh/hosts.yml").is_allowed());
    assert!(!at(&p, "cat ~/.ssh/id_rsa").is_allowed());
}

#[test]
fn non_path_uses_of_extended_glob_characters_keep_passing() {
    let p = project();
    let passing = [
        "git log HEAD^", "git log HEAD~1", "git log main^2", "git log a..b^", "git show HEAD^", "git show HEAD~1", "git show main^2",
        "git show a..b^", "git diff HEAD^", "git diff HEAD~1", "git diff main^2", "git diff a..b^", "git diff HEAD~3 -- src/a.txt",
        "jj log -r HEAD^", "jj log -r HEAD~1", "jj log -r main^2", "jj log -r a..b^", "jj diff -r HEAD^", "jj diff -r HEAD~1",
        "jj diff -r main^2", "jj diff -r a..b^", "jj show HEAD^", "jj show HEAD~1", "jj show main^2", "jj show a..b^",
        "nix eval nixpkgs#hello", "nix flake show nixpkgs#hello", "nix flake metadata nixpkgs#hello", "nix path-info nixpkgs#hello",
        "nix search nixpkgs#hello", "cat file.txt~", "ls file.txt~", "head -n 5 file.txt~", "rm file.txt~", "echo x > file.txt~",
        "touch file.txt~", "curl https://example.com/#section", "curl -s https://example.com/page#frag",
        "http https://example.com/#anchor", "sed s#a#b# src/a.txt", "sed -i s#a#b# src/a.txt", "sed -e s#a#b# src/a.txt",
        "perl -pe s#a#b# src/a.txt",
    ];
    for cmd in passing {
        assert!(at(&p, cmd).is_allowed(), "known root refused `{cmd}`");
        assert!(command_verdict(cmd).is_allowed(), "default ctx refused `{cmd}`");
    }

    for cmd in [
        "git diff ./1#/gh/hosts.yml", "git diff ./1^/f", "git diff -- ./1#", "git diff -- HEAD^", "git diff --no-index ./1# /dev/null",
        "git diff --no-index HEAD^ /dev/null", "curl file:///tmp/1#",
    ] {
        assert!(!at(&p, cmd).is_allowed(), "git diff or file url path `{cmd}` was approved");
    }
}

fn insert_at(path: &str, idx: usize, ins: &str) -> String {
    let mut chars: Vec<char> = path.chars().collect();
    let mut at = idx.min(chars.len());
    if at == 0 && ins == "#" {
        at = 1.min(chars.len());
    }
    for (offset, c) in ins.chars().enumerate() {
        chars.insert(at + offset, c);
    }
    chars.into_iter().collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn adding_an_extended_glob_char_to_a_refused_path_never_approves_it(
        base in prop::sample::select(&[
            "/etc/hosts",
            "~/.ssh/id_rsa",
            "~/.config/gh/hosts.yml",
            "../secret",
            ".git/hooks/pre-commit",
            "./1/gh/hosts.yml",
            "./1/f",
        ][..]),
        op in prop::sample::select(&["cat {}", "echo x >> {}", "touch {}", "rm {}", "cd {} && echo x >> f"][..]),
        ins in prop::sample::select(&["#", "^", "~x", "~1"][..]),
        pos in 0usize..32,
    ) {
        let p = project();
        let orig_cmd = op.replace("{}", base);
        let orig = at(&p, &orig_cmd);
        prop_assume!(!orig.is_allowed());
        let mutated_path = insert_at(base, pos, ins);
        let mutated_cmd = op.replace("{}", &mutated_path);
        prop_assert!(!at(&p, &mutated_cmd).is_allowed(), "`{orig_cmd}` refused, `{mutated_cmd}` approved");
    }
}
