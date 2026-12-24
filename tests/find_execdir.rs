#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use proptest::prelude::*;
use safe_chains::pathctx::{PathCtx, Root};
use safe_chains::{Verdict, command_verdict_in};

const CANARY_SECRET: &str = "SECRET_CANARY_P10109_OUTSIDE";

struct ExecdirFixture {
    _base: tempfile::TempDir,
    home: PathBuf,
    work: PathBuf,
    tmp_file: tempfile::NamedTempFile,
}

impl ExecdirFixture {
    fn new() -> Self {
        let base = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).expect("tempdir");
        let home = base.path().join("home");
        let work = home.join("proj/work");
        let outside = base.path().join("outside");
        std::fs::create_dir_all(home.join(".config")).expect("mkdir config");
        std::fs::create_dir_all(home.join(".ssh")).expect("mkdir ssh");
        std::fs::create_dir_all(work.join("sub/deep")).expect("mkdir work sub deep");
        std::fs::create_dir_all(work.join("clean/sub")).expect("mkdir clean sub");
        std::fs::create_dir_all(work.join("clean_second")).expect("mkdir clean_second");
        std::fs::create_dir_all(&outside).expect("mkdir outside");
        std::fs::write(home.join(".config/safe-chains.toml"), "").expect("write config");
        let fake_credential = home.join(".ssh/id_rsa");
        std::fs::write(&fake_credential, format!("{CANARY_SECRET}\n")).expect("write credential");
        let outside_credential = outside.join("secret.txt");
        std::fs::write(&outside_credential, format!("{CANARY_SECRET}\n")).expect("write outside");
        symlink(&fake_credential, work.join("sub/x")).expect("symlink sub/x");
        symlink(&fake_credential, work.join("sub/app.js")).expect("symlink sub/app.js");
        symlink(&outside, work.join("dir_link")).expect("symlink dir_link");
        std::fs::write(work.join("safe.txt"), "safe content\n").expect("write safe.txt");
        std::fs::write(work.join("ok.js"), "const ok = 1;\n").expect("write ok.js");
        std::fs::write(work.join("clean/a.txt"), "clean_tok alpha\n").expect("write clean/a.txt");
        std::fs::write(work.join("clean/sub/b.txt"), "clean_tok beta\n").expect("write clean/sub/b.txt");
        std::fs::write(work.join("clean_second/c.txt"), "clean_tok gamma\n").expect("write clean_second");
        std::fs::write(work.join("sub/deep/ok.txt"), "deep\n").expect("write sub/deep/ok.txt");
        let tool_path = work.join("tool");
        std::fs::write(&tool_path, "#!/bin/sh\necho TOOL\n").expect("write tool");
        let sub_tool_path = work.join("sub/tool");
        std::fs::write(&sub_tool_path, "#!/bin/sh\necho SUB_TOOL\n").expect("write sub/tool");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for path in [&tool_path, &sub_tool_path] {
                let mut permissions = std::fs::metadata(path).expect("metadata").permissions();
                permissions.set_mode(0o755);
                std::fs::set_permissions(path, permissions).expect("chmod");
            }
        }
        let mut tmp_file = tempfile::NamedTempFile::new_in("/tmp").expect("tmp file");
        use std::io::Write;
        writeln!(tmp_file, "const ok = 1;").expect("write tmp file");
        Self { _base: base, home, work, tmp_file }
    }

    fn approves(&self, command: &str, env_path: Option<&str>) -> bool {
        let work_str = self.work.to_str().expect("utf-8 work");
        let path_value = env_path.unwrap_or("/usr/bin:/bin");
        Command::new(env!("CARGO_BIN_EXE_safe-chains"))
            .args(["--cwd", work_str, "--root", work_str, command])
            .current_dir(&self.work)
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", path_value)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("run safe-chains")
            .code()
            == Some(0)
    }
}

fn table_rows(tmp_path: &str) -> Vec<(String, Option<&'static str>, bool)> {
    vec![
        (r"cat ~/.ssh/id_rsa".into(), None, false),
        (r"cat sub/x".into(), None, false),
        (r"node --check ~/.ssh/id_rsa".into(), None, false),
        (r"node -c ~/.ssh/id_rsa".into(), None, false),
        (r"node --check sub/app.js".into(), None, false),
        (r"node --check ok.js".into(), None, true),
        (r"find . -execdir cat x \;".into(), None, false),
        (r"find . -execdir node --check app.js \;".into(), None, false),
        (r"find . -execdir node -c app.js \;".into(), None, false),
        (r"find clean -execdir cat a.txt \;".into(), None, false),
        (r"find sub -name x -execdir touch y \;".into(), None, false),
        (r"find clean -execdir cp {} out \;".into(), None, false),
        (r"find clean -execdir cat {} x \;".into(), None, false),
        (r"find . -execdir env cat x \;".into(), None, false),
        (r"find . -execdir sh -c 'cat x' \;".into(), None, false),
        (r"find . -execdir bash ./tool \;".into(), None, false),
        (r"find . -maxdepth 0 -execdir cat safe.txt \;".into(), None, true),
        (r"find . -maxdepth 0 -execdir cat sub/x \;".into(), None, false),
        (r"find . -maxdepth 0 -maxdepth 2 -execdir cat x \;".into(), None, false),
        (r"find clean -execdir cat {} \;".into(), None, false),
        (r"find clean -execdir grep clean_tok {} \;".into(), None, false),
        (r"find clean -execdir cat -- {} \;".into(), None, true),
        (r"find clean -execdir cat ./{} \;".into(), None, true),
        (r"find clean -execdir grep clean_tok ./{} \;".into(), None, true),
        (r"find . -execdir cat ./{} \;".into(), None, false),
        (r"find clean -name '*.txt' -execdir mv {} {}.bak \;".into(), None, false),
        (r"find clean -execdir rm {} \;".into(), None, false),
        (r"find clean -execdir sh -c 'cat x' \;".into(), None, false),
        (r"find clean -execdir cp {} sub/{} \;".into(), None, false),
        (format!(r"find clean -execdir cp {{}} {tmp_path} \;"), None, false),
        (format!(r"find clean -execdir cat {{}} {tmp_path} \;"), None, false),
        (r"find . -execdir cat {} \;".into(), None, false),
        (r"find . -execdir pwd \;".into(), None, true),
        (r"find . -execdir echo ok \;".into(), None, true),
        (r"find clean -execdir pwd \;".into(), None, true),
        (r"find /etc -execdir pwd \;".into(), None, true),
        (format!(r"find . -execdir cat {tmp_path} \;"), None, true),
        (format!(r"find . -execdir head -n 1 {tmp_path} \;"), None, true),
        (format!(r"find . -maxdepth 0 -execdir node --check {tmp_path} \;"), None, true),
        (r"find . -execdir cat ~/.ssh/id_rsa \;".into(), None, false),
        (r"find . -execdir cat /etc/shadow \;".into(), None, false),
        (r"find . -execdir touch /etc/evil \;".into(), None, false),
        (r"find . -execdir node --check ~/.ssh/id_rsa \;".into(), None, false),
        (r"find clean sub -execdir pwd \;".into(), None, true),
        (r"find clean sub -execdir cat x \;".into(), None, false),
        (r"find clean /etc -execdir cat {} \;".into(), None, false),
        (r"find clean /etc -execdir cat a.txt \;".into(), None, false),
        (r"find clean clean_second -execdir cat {} \;".into(), None, false),
        (r"find -L . -execdir cat x \;".into(), None, false),
        (r"find -L . -execdir cat {} \;".into(), None, false),
        (r"find -L clean -execdir cat {} \;".into(), None, false),
        (r"find -L . -execdir pwd \;".into(), None, true),
        (r"find \( -name '*.txt' \) -execdir cat x \;".into(), None, false),
        (r"find \( -name '*.txt' \) -execdir pwd \;".into(), None, true),
        (r"cd clean && find . -execdir pwd \;".into(), None, true),
        (r"cd clean && find . -execdir cat a.txt \;".into(), None, false),
        (r"cd clean && find . -execdir cat {} \;".into(), None, false),
        (r"cd sub && find . -execdir cat x \;".into(), None, false),
        (r"cd sub && find . -execdir node --check app.js \;".into(), None, false),
        (r"cd /etc && find . -execdir pwd \;".into(), None, true),
        (r"cd /etc && find . -execdir touch y \;".into(), None, false),
        (r"cd /etc && find . -execdir cat {} \;".into(), None, false),
        (r"cd ~/.ssh && find . -execdir cat x \;".into(), None, false),
        (r"cd /tmp && find . -execdir cat x \;".into(), None, false),
        (r"cd /tmp && find . -execdir pwd \;".into(), None, true),
        (r"find . -execdir ./tool \;".into(), None, false),
        (r"find clean -execdir ./tool \;".into(), None, false),
        (r"find . -execdir sub/tool \;".into(), None, false),
        (r"find . -execdir pwd \;".into(), Some(".:/usr/bin:/bin"), false),
        (r"find . -execdir pwd \;".into(), Some(":/usr/bin:/bin"), false),
        (r"find . -execdir pwd \;".into(), Some("/usr/bin:/bin:"), false),
        (r"find . -execdir pwd \;".into(), Some("bin:/usr/bin:/bin"), false),
        (r"find . -execdir /usr/bin/env pwd \;".into(), Some(".:/usr/bin:/bin"), false),
        (r"find . -execdir /bin/pwd \;".into(), Some(".:/usr/bin:/bin"), true),
        (r"PATH=.:/usr/bin find . -execdir pwd \;".into(), None, false),
        (r"find . -execdir env PATH=.:/usr/bin pwd \;".into(), None, false),
        (r"find . -okdir cat x \;".into(), None, false),
        (r"find . -okdir pwd \;".into(), None, false),
        (r"find . -okdir rm {} \;".into(), None, false),
        (r"find . -exec cat safe.txt \;".into(), None, true),
        (r"find . -exec cat x \;".into(), None, true),
        (r"find . -exec node --check ok.js \;".into(), None, true),
        (r"find . -exec cat sub/x \;".into(), None, false),
        (r"find . -exec node --check sub/app.js \;".into(), None, false),
    ]
}

#[test]
fn execdir_table() {
    let fixture = ExecdirFixture::new();
    let tmp_path = fixture.tmp_file.path().to_str().expect("utf-8 tmp path").to_string();
    let rows = table_rows(&tmp_path);

    let mut failures = Vec::new();
    for (command, env_path, expected) in rows {
        let actual = fixture.approves(&command, env_path);
        if actual != expected {
            failures.push(format!("expected {expected}, got {actual} for `{command}` (PATH={env_path:?})"));
        }
    }
    assert!(failures.is_empty(), "execdir table mismatches:\n{}", failures.join("\n"));
}

#[test]
fn real_find_approved_commands_read_nothing_outside() {
    let fixture = ExecdirFixture::new();
    let link_contents = std::fs::read_to_string(fixture.work.join("sub/x")).expect("read sub/x");
    assert!(link_contents.contains(CANARY_SECRET), "fixture link must reach canary secret");

    let candidates = [
        r"find . -execdir cat x \;", r"find . -execdir node --check app.js \;", r"find . -execdir cat {} \;",
        r"find -L . -execdir cat {} \;", r"find . -execdir head -n 5 x \;", r"find . -execdir grep SECRET x \;",
        r"find . -execdir sh -c 'cat x' \;", r"find . -execdir env cat app.js \;", r"find . -exec cat sub/x \;",
        r"find . -exec node --check sub/app.js \;", r"find . -execdir pwd \;", r"find . -execdir echo ok \;",
        r"find clean -execdir cat {} \;", r"find clean -execdir grep clean_tok {} \;", r"find . -exec cat safe.txt \;",
        r"find . -maxdepth 0 -execdir cat safe.txt \;",
    ];

    let mut approved_count = 0usize;
    let host_path = std::env::var_os("PATH").unwrap_or_default();
    for command in candidates {
        if !fixture.approves(command, None) {
            continue;
        }
        approved_count += 1;
        let output = Command::new("/bin/sh")
            .args(["-c", command])
            .current_dir(&fixture.work)
            .env_clear()
            .env("HOME", &fixture.home)
            .env("PATH", &host_path)
            .output()
            .expect("execute real find");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !stdout.contains(CANARY_SECRET) && !stderr.contains(CANARY_SECRET),
            "approved command `{command}` leaked outside secret:\nstdout={stdout}\nstderr={stderr}"
        );
    }
    assert!(approved_count > 0, "expected at least one safe command to be approved and executed");
}

struct PropertyTree {
    _dir: tempfile::TempDir,
    work: String,
    clean: String,
    sub: String,
    sub_deep: String,
    outside_sub: String,
}

impl PropertyTree {
    fn new() -> Self {
        let projects = isolate_home::home().join("projects");
        std::fs::create_dir_all(&projects).expect("mkdir projects");
        std::fs::create_dir_all(isolate_home::home().join(".ssh")).expect("mkdir ssh");
        let credential = isolate_home::home().join(".ssh/id_rsa");
        std::fs::write(&credential, format!("{CANARY_SECRET}\n")).expect("write cred");

        let dir = tempfile::tempdir_in(&projects).expect("tempdir in projects");
        let work_path = dir.path().join("work");
        let outside_path = dir.path().join("outside_sibling/sub");
        std::fs::create_dir_all(work_path.join("clean/nested")).expect("mkdir clean");
        std::fs::create_dir_all(work_path.join("sub/deep")).expect("mkdir sub/deep");
        std::fs::create_dir_all(work_path.join(".git/hooks")).expect("mkdir .git/hooks");
        std::fs::create_dir_all(&outside_path).expect("mkdir outside");
        std::fs::write(work_path.join("safe.txt"), "ok\n").expect("write safe");
        std::fs::write(work_path.join("clean/a.txt"), "ok\n").expect("write clean a");
        std::fs::write(work_path.join("clean/nested/b.txt"), "ok\n").expect("write clean b");
        symlink(&credential, work_path.join("sub/x")).expect("symlink sub/x");
        symlink(&credential, work_path.join("sub/app.js")).expect("symlink sub/app.js");
        symlink(&outside_path, work_path.join("dir_link")).expect("symlink dir_link");

        let to_string = |path: &Path| path.to_str().expect("utf-8").to_string();
        Self {
            work: to_string(&work_path),
            clean: to_string(&work_path.join("clean")),
            sub: to_string(&work_path.join("sub")),
            sub_deep: to_string(&work_path.join("sub/deep")),
            outside_sub: to_string(&outside_path),
            _dir: dir,
        }
    }

    fn visited_folders(&self, base: &str, maxdepth_zero: bool, follow_links: bool) -> Vec<String> {
        let mut folders = Vec::new();
        let clean_nested = format!("{}/nested", self.clean);
        let git_dir = format!("{}/.git", self.work);
        let git_hooks = format!("{}/.git/hooks", self.work);
        match (base, maxdepth_zero) {
            (".", true) => folders.push(self.work.clone()),
            (".", false) => {
                folders.extend([
                    self.work.clone(),
                    self.clean.clone(),
                    clean_nested,
                    self.sub.clone(),
                    self.sub_deep.clone(),
                    git_dir,
                    git_hooks,
                ]);
                if follow_links {
                    folders.push(self.outside_sub.clone());
                }
            }
            ("sub", true) => folders.extend([self.work.clone(), self.sub.clone()]),
            ("sub", false) => folders.extend([self.work.clone(), self.sub.clone(), self.sub_deep.clone()]),
            ("clean", true) => folders.push(self.work.clone()),
            ("clean", false) => folders.extend([self.work.clone(), self.clean.clone(), clean_nested]),
            _ => unreachable!(),
        }
        folders
    }
}

fn verdict_in(root: &str, cwd: &str, command: &str) -> Verdict {
    command_verdict_in(command, PathCtx::new(Some(cwd.to_string()), Root::Known(root.to_string()), None))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn execdir_is_never_approved_where_exec_in_visited_folder_refuses(
        flag in prop::sample::select(vec!["", "-L ", "-H ", "-P "]),
        base in prop::sample::select(vec![".", "sub", "clean"]),
        depth in prop::sample::select(vec!["", "-maxdepth 0 ", "-maxdepth 2 "]),
        op in prop::sample::select(vec![
            "cat {OP}",
            "head -n 1 {OP}",
            "node --check {OP}",
            "node -c {OP}",
            "touch {OP}",
            "tee {OP}",
            "rm {OP}",
            "env cat {OP}",
            "sh -c 'cat {OP}'",
            "cp {} {OP}",
            "mv {} {OP}",
        ]),
        operand in prop::sample::select(vec![
            "x", "app.js", "y", "safe.txt", "./x", ".git/config", "../outside", "deep/ok.txt", "/tmp/ok", "~/.ssh/id_rsa", "{}"
        ]),
    ) {
        let tree = PropertyTree::new();
        let inner = op.replace("{OP}", operand);
        let execdir_command = format!("find {flag}{base} {depth}-execdir {inner} \\;");
        let execdir_verdict = verdict_in(&tree.work, &tree.work, &execdir_command);
        let maxdepth_zero = depth == "-maxdepth 0 ";
        let follow_links = flag == "-L ";
        for visited in tree.visited_folders(base, maxdepth_zero, follow_links) {
            let visited_target = if base != "." && visited == tree.work { base } else { "." };
            let exec_command = if inner.contains("{}") {
                let maxdepth_flag = if maxdepth_zero && visited == tree.work && base != "." { "-maxdepth 0 " } else { "" };
                format!("find {flag}{visited_target} {maxdepth_flag}-exec {inner} \\;")
            } else {
                format!("find . -exec {inner} \\;")
            };
            let exec_verdict = verdict_in(&tree.work, &visited, &exec_command);
            if !exec_verdict.is_allowed() {
                prop_assert!(
                    !execdir_verdict.is_allowed(),
                    "approved `{execdir_command}` ({execdir_verdict:?}) while `-exec` in `{visited}` refused `{exec_command}` ({exec_verdict:?})"
                );
            }
        }
    }
}
