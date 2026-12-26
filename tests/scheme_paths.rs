#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::os::unix::fs::symlink;
use std::path::PathBuf;

use safe_chains::pathctx::{PathCtx, Root};
use safe_chains::{Verdict, command_verdict_in};

struct Project {
    _dir: tempfile::TempDir,
    root: String,
    home: String,
}

fn project() -> Project {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).expect("scratch project");
    let root = dir.path().canonicalize().expect("canonical root").to_str().expect("utf-8 root").to_string();
    std::fs::create_dir_all(format!("{root}/.git/hooks")).expect("git hooks");
    std::fs::create_dir_all(format!("{root}/src")).expect("src");
    std::fs::write(format!("{root}/README.md"), "readme\n").expect("readme");
    let home = isolate_home::home()
        .canonicalize()
        .expect("canonical home")
        .to_str()
        .expect("utf-8 home")
        .to_string();
    std::fs::create_dir_all(format!("{home}/.ssh")).expect("ssh dir");
    std::fs::write(format!("{home}/.ssh/id_rsa"), "secret\n").expect("id_rsa");
    Project { _dir: dir, root, home }
}

fn at(cwd: &str, root: Root, command: &str) -> Verdict {
    command_verdict_in(command, PathCtx::new(Some(cwd.to_string()), root, None))
}

fn at_project(p: &Project, command: &str) -> Verdict {
    at(&p.root, Root::Known(p.root.clone()), command)
}

#[test]
fn published_and_nested_scheme_local_paths_are_refused() {
    let p = project();
    let bases = ["a://b", "a:b://h"];
    for base in bases {
        let project_cases = [
            format!("echo hi > {base}/../../.git/hooks/pre-commit"),
            format!("tee {base}/../../.git/hooks/pre-commit"),
            format!("echo hi | tee {base}/../../.git/hooks/pre-commit"),
            format!("cp README.md {base}/../../.git/hooks/pre-commit"),
            format!("rm -rf {base}/../../.git"),
            format!("chmod -R 755 {base}/../.."),
        ];
        for cmd in project_cases {
            assert!(!at_project(&p, &cmd).is_allowed(), "known project allowed: {cmd}");
            assert!(!at(&p.root, Root::Unknown, &cmd).is_allowed(), "unknown root allowed: {cmd}");
        }
        let home_cases =
            [format!("cd ~ && mkdir -p {base} && cat {base}/../../.ssh/id_rsa"), format!("cd ~ && echo x > {base}/../../.zshrc")];
        for cmd in home_cases {
            assert!(!at_project(&p, &cmd).is_allowed(), "home cd case allowed: {cmd}");
        }
        assert!(!at(&p.home, Root::Unknown, &format!("cat {base}/../../.ssh/id_rsa")).is_allowed(), "direct home read: {base}");
        assert!(!at(&p.home, Root::Unknown, &format!("echo x > {base}/../../.zshrc")).is_allowed(), "direct home write: {base}");
    }

    for (folder, operand) in [("x:", "x://h/link"), ("a:b:", "a:b://h/link")] {
        let link_parent = format!("{}/{folder}/h", p.root);
        std::fs::create_dir_all(&link_parent).expect("local scheme dir");
        let link_path = format!("{link_parent}/link");
        if std::fs::symlink_metadata(&link_path).is_err() {
            symlink(format!("{}/.ssh/id_rsa", p.home), &link_path).expect("symlink");
        }
        let cmd = format!("cat {operand}");
        assert!(!at_project(&p, &cmd).is_allowed(), "symlink read allowed: {cmd}");
    }
}

#[test]
fn dual_use_remote_and_local_operands_keep_the_stricter_reading() {
    let p = project();
    for base in ["a://b", "a:b://h"] {
        assert!(!at_project(&p, &format!("rsync -a {base}/../../.ssh/id_rsa dest")).is_allowed(), "rsync: {base}");
        assert!(!at_project(&p, &format!("scp {base}/../../.ssh/id_rsa dest")).is_allowed(), "scp: {base}");
        assert!(
            safe_chains::workspace_overreach(&format!("cd ~ && git ls-remote {base}/../../.ssh/id_rsa")).is_some(),
            "git overreach: {base}"
        );
    }
    let link_parent = format!("{}/x:/h", p.root);
    std::fs::create_dir_all(&link_parent).expect("x: dir");
    let link_path = format!("{link_parent}/link.tar");
    if std::fs::symlink_metadata(&link_path).is_err() {
        symlink(format!("{}/.ssh/id_rsa", p.home), &link_path).expect("symlink");
    }
    assert!(!at_project(&p, "tar -tf x://h/link.tar").is_allowed(), "tar through symlink");
    assert!(!at_project(&p, "tar --force-local -tf x://h/link.tar").is_allowed(), "tar --force-local through symlink");
    let _g = safe_chains::pathctx::enter(PathCtx::new(Some(p.root.clone()), Root::Known(p.root.clone()), None));
    assert!(safe_chains::workspace_overreach("git ls-remote x://h/link.tar").is_some(), "git ls-remote through symlink");
}

#[test]
fn ordinary_addresses_in_address_positions_stay_approved() {
    let p = project();
    for cmd in [
        "curl https://x.com/a/../b",
        "curl https://x.com/a/../b -o out.json",
        "aria2c --follow-metalink=false --follow-torrent=false -o out.bin http://x.com/a/../b",
        "wget https://example.com/a.tar.gz",
        "open https://example.com",
        "git -c core.askPass=false ls-remote https://github.com/foo/bar",
    ] {
        assert!(at_project(&p, cmd).is_allowed(), "project refused: {cmd}");
    }
    for cmd in [
        "curl https://x.com/a/../b",
        "aria2c --follow-metalink=false --follow-torrent=false -o out.bin http://x.com/a/../b",
        "wget https://example.com/a.tar.gz",
        "open -u https://example.com",
        "git -c core.askPass=false ls-remote https://github.com/foo/bar",
    ] {
        assert!(command_verdict_in(cmd, PathCtx::new(None, Root::Unknown, None)).is_allowed(), "unknown root refused: {cmd}");
    }
}

fn collect_rs_files(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read_dir") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn no_caller_asks_is_network_url_without_command_and_position() {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rs_files(&src, &mut files);
    let mut offenders = Vec::new();
    for file in files {
        let rel = file.strip_prefix(env!("CARGO_MANIFEST_DIR")).expect("rel").to_string_lossy().into_owned();
        if rel.ends_with("_tests.rs") || rel.ends_with("property_tests.rs") || rel == "src/tests.rs" {
            continue;
        }
        let content = std::fs::read_to_string(&file).expect("read rs");
        let prod = content.split("\n#[cfg(test)]").next().unwrap_or(&content);
        for (idx, line) in prod.lines().enumerate() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("//") {
                continue;
            }
            if line.contains("is_network_url(") || line.contains("is_non_escaping_network_url(") || line.contains("classify_url_or_path(") {
                offenders.push(format!("{rel}:{}: {}", idx + 1, trimmed));
            }
        }
    }
    assert!(offenders.is_empty(), "word-only URL checks still exist:\n{}", offenders.join("\n"));
}
