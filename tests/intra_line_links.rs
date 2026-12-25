//! Names a line creates, copies, moves, or unpacks cannot be trusted by later parts of the same
//! line: the disk is inspected before the line runs, so links made earlier on the line are unseen.

#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/hooks.rs"]
mod hooks;

use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use proptest::prelude::*;
use safe_chains::pathctx::{PathCtx, Root};
use safe_chains::{SafetyLevel, Verdict, command_verdict_in};

struct Fixture {
    _tmp: tempfile::TempDir,
    home: PathBuf,
    projects: String,
    root: String,
    unknown_root: String,
    outside: String,
}

impl Fixture {
    fn new() -> Self {
        let tmp = hooks::canonical_tempdir();
        let base = tmp.path().to_str().expect("utf-8").to_string();
        let base_short = base.strip_prefix("/private").unwrap_or(&base).to_string();
        let home = PathBuf::from(format!("{base_short}/fake-home"));
        let projects = format!("{base_short}/fake-home/projects");
        let root = format!("{projects}/app");
        let unknown_root = format!("{base_short}/loose-app");
        let outside = format!("{base_short}/outside/evil");

        for dir in [
            format!("{root}/a/b"),
            format!("{root}/src"),
            format!("{root}/sub/deep"),
            format!("{root}/other"),
            format!("{projects}/sib"),
            format!("{projects}/other"),
            format!("{projects}/app-copy"),
            format!("{projects}/.ws"),
            format!("{unknown_root}/a/b"),
            format!("{unknown_root}/src"),
            format!("{unknown_root}/other"),
            outside.clone(),
            format!("{base_short}/fake-home/.claude"),
            format!("{base_short}/fake-home/Documents"),
        ] {
            std::fs::create_dir_all(&dir).expect("mkdir");
        }
        std::fs::write(format!("{root}/src/a.rs"), "fn main() {}\n").expect("write");
        std::fs::write(format!("{root}/src/a.txt"), "ok\n").expect("write");
        std::fs::write(format!("{root}/other/a.txt"), "ok\n").expect("write");
        std::fs::write(format!("{root}/other/x.sh"), "echo ok\n").expect("write");
        std::fs::write(format!("{root}/x.sh"), "echo ok\n").expect("write");
        std::fs::write(format!("{root}/README.md"), "# app\n").expect("write");
        std::fs::write(format!("{root}/Cargo.toml"), "[package]\nname = \"app\"\n").expect("write");
        std::fs::write(format!("{projects}/sib/x.sh"), "echo sib\n").expect("write");
        std::fs::write(format!("{projects}/other/notes.txt"), "private\n").expect("write");
        std::fs::write(format!("{outside}/x.sh"), "echo evil\n").expect("write");
        std::fs::write(format!("{outside}/a.txt"), "out\n").expect("write");
        std::fs::write(format!("{base_short}/fake-home/.claude/.credentials.json"), "{}\n").expect("write");
        std::fs::write(format!("{base_short}/fake-home/Documents/tax.pdf"), "pdf\n").expect("write");

        symlink(&outside, format!("{root}/a/b/ol")).expect("symlink ol");
        symlink(&outside, format!("{unknown_root}/a/b/ol")).expect("symlink unknown ol");
        symlink("sub/deep", format!("{root}/deep_link")).expect("symlink deep_link");
        symlink(format!("{projects}/app-copy"), format!("{projects}/.ws/app-copy")).expect("symlink ws");
        symlink(format!("{root}/src"), format!("{root}/same_link")).expect("symlink same_link");

        #[cfg(target_os = "macos")]
        {
            for dir in [&root, &unknown_root] {
                symlink("/home", format!("{dir}/a/b/hl")).expect("symlink hl");
                symlink("/System/Volumes/Data/Users", format!("{dir}/a/b/dl")).expect("symlink dl");
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            for dir in [&root, &unknown_root] {
                symlink(&home, format!("{dir}/a/b/hl")).expect("symlink hl");
                symlink(home.parent().expect("home parent"), format!("{dir}/a/b/dl")).expect("symlink dl");
            }
        }

        Self { _tmp: tmp, home, projects, root, unknown_root, outside }
    }

    fn cli_allows(&self, root: &str, cmd: &str) -> bool {
        Command::new(hooks::binary())
            .args(["--cwd", root, "--root", root, cmd])
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("run safe-chains cli")
            .code()
            == Some(0)
    }

    fn hook_allows(&self, cwd: &str, cmd: &str) -> bool {
        let envelope = serde_json::json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "Bash",
            "cwd": cwd,
            "tool_input": { "command": cmd },
        });
        let (stdout, _, code) = hooks::run_hook_in(&[], &envelope.to_string(), Some(Path::new(cwd)), Some(&self.home));
        assert_eq!(code, 0, "hook failed for cwd={cwd} cmd={cmd}");
        stdout.contains(r#""permissionDecision":"allow""#)
    }

    fn hook_allows_with_pattern(&self, cwd: &str, pattern: &str, cmd: &str) -> bool {
        let settings = self.home.join(".claude/settings.json");
        let body = serde_json::json!({ "permissions": { "allow": [format!("Bash({pattern})")] } });
        std::fs::write(&settings, body.to_string()).expect("write settings");
        let allowed = self.hook_allows(cwd, cmd);
        let _ = std::fs::remove_file(&settings);
        allowed
    }

    fn in_root(&self, cmd: &str) -> Verdict {
        command_verdict_in(cmd, PathCtx::new(Some(self.root.clone()), Root::Known(self.root.clone()), None))
    }

    fn in_projects(&self, cmd: &str) -> Verdict {
        command_verdict_in(cmd, PathCtx::new(Some(self.projects.clone()), Root::Known(self.projects.clone()), None))
    }
}

#[test]
fn reported_tables_ask_in_cli_and_claude_hook() {
    let f = Fixture::new();
    let report_lines = [
        // Reported lines
        "cp -R a/b/dl q && cat q/sc-rev/.claude/.credentials.json",
        "cp -R a/b/dl q && cd q/sc-rev/.claude && cat .credentials.json",
        "cat a/b/dl/sc-rev/.claude/.credentials.json",
        "cp -R a/b/ol q && bash q/x.sh",
        "bash a/b/ol/x.sh",
        // Variants of those lines
        "cp -a a/b/ol q && cd q/../evil && bash x.sh",
        "rsync -a a/b/ol q && cd q/../evil && bash x.sh",
        "git switch other && cd q/../evil && bash x.sh",
        "git pull && cd q/../evil && bash x.sh",
        "cp -P a/b/dl q && cat q/sc-rev/.claude/.credentials.json",
        "mv a/b/dl q && cat q/sc-rev/.claude/.credentials.json",
        "ln -s a/b/dl q && cat q/sc-rev/.claude/.credentials.json",
        // Reported lines
        "ln -s .. a/up && echo x >> a/up/../../.zshrc",
        "ln -s .. a/up && rm -rf a/up/../../Documents",
        "ln -s .. a/up && cat a/up/../../Documents/tax.pdf",
        "ln -s . h && bash h/../sib/x.sh",
        "ln -s . h && cat h/../other/notes.txt",
        "ln -s .. a/up && cd a/up/../../sib && bash x.sh",
        // Variants of those lines
        "mkdir -p m && ln -s .. m/up && echo x >> m/up/../../.zshrc",
        "ln -s a/b/hl h2 && cd h2/../../Data/Users/sc-rev/.claude && cat .credentials.json",
        "mv a/b/hl h2 && cd h2/../../Data/Users/sc-rev/.claude && cat .credentials.json",
        "cp -R a/b/hl h2 && cd h2/../../Data/Users/sc-rev/.claude && cat .credentials.json",
        "cp -R a/b/dl q && cat q*/sc-rev/.claude/.credentials.json",
        "cp -R a/b/dl q && cat */sc-rev/.claude/.credentials.json",
    ];
    for cmd in report_lines {
        assert!(!f.cli_allows(&f.root, cmd), "CLI approved: {cmd}");
        assert!(!f.hook_allows(&f.root, cmd), "known-root hook approved: {cmd}");
        assert!(!f.hook_allows(&f.unknown_root, cmd), "unknown-folder hook approved: {cmd}");
    }
    #[cfg(target_os = "macos")]
    {
        let upper = "cp -R a/b/dl q && cat Q/sc-rev/.claude/.credentials.json";
        assert!(!f.cli_allows(&f.root, upper), "CLI approved case variant: {upper}");
        assert!(!f.hook_allows(&f.root, upper), "hook approved case variant: {upper}");
    }
}

#[test]
fn link_creation_is_caught_across_shell_constructs() {
    let f = Fixture::new();
    let cases = [
        // Semicolon
        "cp -R a/b/dl q; cat q/sc-rev/.claude/.credentials.json",
        "ln -s .. a/up; echo x >> a/up/../../.zshrc",
        // Or
        "cp -R a/b/dl q || cat q/sc-rev/.claude/.credentials.json",
        "ln -s .. a/up || echo x >> a/up/../../.zshrc",
        // Pipeline (both directions: stages run concurrently)
        "cp -R a/b/dl q | cat q/sc-rev/.claude/.credentials.json",
        "cat q/sc-rev/.claude/.credentials.json | cp -R a/b/dl q",
        "ln -s .. a/up | echo x >> a/up/../../.zshrc",
        // Subshells (filesystem changes outlive the subshell)
        "(cp -R a/b/dl q) && cat q/sc-rev/.claude/.credentials.json",
        "(ln -s .. a/up); echo x >> a/up/../../.zshrc",
        "(cp -R a/b/ol q) && bash q/x.sh",
        // bash -c (all three nestings)
        "bash -c 'cp -R a/b/dl q' && cat q/sc-rev/.claude/.credentials.json",
        "cp -R a/b/dl q && bash -c 'cat q/sc-rev/.claude/.credentials.json'",
        "bash -c 'cp -R a/b/dl q && cat q/sc-rev/.claude/.credentials.json'",
        "bash -c 'ln -s .. a/up' && echo x >> a/up/../../.zshrc",
        "ln -s .. a/up && bash -c 'echo x >> a/up/../../.zshrc'",
        // Functions
        "mk() { cp -R a/b/dl q; }; mk && cat q/sc-rev/.claude/.credentials.json",
        "rd() { cat q/sc-rev/.claude/.credentials.json; }; cp -R a/b/dl q && rd",
        "mk() { ln -s .. a/up; }; mk && echo x >> a/up/../../.zshrc",
        // Loops (single-pass order and cross-iteration order)
        "for i in 1; do cp -R a/b/dl q; cat q/sc-rev/.claude/.credentials.json; done",
        "for i in 1 2; do cat q/sc-rev/.claude/.credentials.json; cp -R a/b/dl q; done",
        "for i in 1 2; do echo x >> a/up/../../.zshrc; ln -s .. a/up; done",
        "while test -f README.md; do cat q/sc-rev/.claude/.credentials.json; cp -R a/b/dl q; done",
        // Command substitution in word before redirect
        "echo x $(ln -s .. a/up) >> a/up/../../.zshrc",
        // Brace group and if
        "{ cp -R a/b/dl q; }; cat q/sc-rev/.claude/.credentials.json",
        "if true; then cp -R a/b/dl q; fi; cat q/sc-rev/.claude/.credentials.json",
    ];
    for cmd in cases {
        assert!(!f.cli_allows(&f.root, cmd), "CLI approved: {cmd}");
        assert!(!f.hook_allows(&f.root, cmd), "hook approved: {cmd}");
    }
}

#[test]
fn every_listed_link_and_unpack_command_gates_later_paths() {
    let f = Fixture::new();

    // Named link makers block direct use at or below destination (even under allowlist coverage).
    let named_makers = [
        ("ln *", "ln -s a/b/dl q && cat q/sc-rev/.claude/.credentials.json"),
        ("cp *", "cp -R a/b/dl q && cat q/sc-rev/.claude/.credentials.json"),
        ("cp *", "cp -r a/b/dl q && cat q/sc-rev/.claude/.credentials.json"),
        ("cp *", "cp -a a/b/dl q && cat q/sc-rev/.claude/.credentials.json"),
        ("cp *", "cp -P a/b/dl q && cat q/sc-rev/.claude/.credentials.json"),
        ("cp *", "cp -d a/b/dl q && cat q/sc-rev/.claude/.credentials.json"),
        ("mv *", "mv a/b/dl q && cat q/sc-rev/.claude/.credentials.json"),
        ("git *", "git mv a/b/dl q && cat q/sc-rev/.claude/.credentials.json"),
        ("rsync *", "rsync -a a/b/dl q && cat q/sc-rev/.claude/.credentials.json"),
        ("install *", "install a/b/dl q && cat q/sc-rev/.claude/.credentials.json"),
        ("ditto *", "ditto a/b/dl q && cat q/sc-rev/.claude/.credentials.json"),
    ];
    for (pattern, cmd) in named_makers {
        assert!(!f.hook_allows_with_pattern(&f.root, pattern, cmd), "approved under `{pattern}`: {cmd}");
    }

    // Opaque link bringers (unpackers, git/jj working-tree mutators, unknown commands) block `..`
    // after a component while leaving plain no-`..` follow-ups alone.
    let opaque_makers = [
        ("tar *", "tar xf a.tgz && cd a/.. && bash x.sh"),
        ("tar *", "tar xf a.tgz && cd a && cd .. && bash x.sh"),
        ("unzip *", "unzip a.zip && cd a/.. && bash x.sh"),
        ("cpio *", "cpio -i < a.cpio && cd a/.. && bash x.sh"),
        ("patch *", "patch -p1 < a.patch && cd a/.. && bash x.sh"),
        ("git *", "git checkout other && cd q/.. && bash x.sh"),
        ("git *", "git switch other && cd q/.. && bash x.sh"),
        ("git *", "git pull && cd q/.. && bash x.sh"),
        ("git *", "git merge other && cd q/.. && bash x.sh"),
        ("git *", "git rebase main && cd q/.. && bash x.sh"),
        ("git *", "git reset --hard HEAD && cd q/.. && bash x.sh"),
        ("git *", "git stash pop && cd q/.. && bash x.sh"),
        ("git *", "git apply a.patch && cd q/.. && bash x.sh"),
        ("git *", "git clone repo out && cd out/.. && bash x.sh"),
        ("git *", "git worktree add wt main && cd wt/.. && bash x.sh"),
        ("git *", "git restore . && cd q/.. && bash x.sh"),
        ("jj *", "jj new main && cd q/.. && bash x.sh"),
        ("jj *", "jj edit @- && cd q/.. && bash x.sh"),
        ("jj *", "jj restore && cd q/.. && bash x.sh"),
        ("jj *", "jj rebase -d main && cd q/.. && bash x.sh"),
        ("jj *", "jj undo && cd q/.. && bash x.sh"),
        ("custom-tool *", "custom-tool --sync && cd q/.. && bash x.sh"),
    ];
    for (pattern, cmd) in opaque_makers {
        assert!(!f.hook_allows_with_pattern(&f.root, pattern, cmd), "approved under `{pattern}`: {cmd}");
    }
    assert!(
        f.hook_allows_with_pattern(&f.root, "tar *", "tar xf a.tgz && cd a && ls"),
        "tar xf a.tgz && cd a && ls must stay approved when tar is covered"
    );
}

#[test]
fn divergent_cd_approves_when_both_landing_folders_approve() {
    let f = Fixture::new();
    // Both landing folders stay inside the project root: approve.
    for cmd in [
        "cd deep_link && cd .. && git status", "cd deep_link/.. && git status", "cd deep_link/.. && echo x > a.txt",
        "cd deep_link && cd .. && cat Cargo.toml", "cd a/b/ol && cd .. && cat a.txt", "cd /tmp/.. && cat etc/hosts",
    ] {
        assert!(f.cli_allows(&f.root, cmd), "CLI refused safe dual-landing cd: {cmd}");
        assert!(f.hook_allows(&f.root, cmd), "hook refused safe dual-landing cd: {cmd}");
    }
    // Workspace-link form (root ~/projects, .ws/copy -> ~/projects/app).
    assert!(
        f.in_projects("cd .ws/app-copy && cd .. && git status").is_allowed(),
        "workspace link landing inside projects root must approve git status"
    );
    assert!(f.cli_allows(&f.projects, "cd .ws/app-copy && cd .. && git status"), "CLI refused workspace link git status");
    assert!(f.hook_allows(&f.projects, "cd .ws/app-copy && cd .. && git status"), "hook refused workspace link git status");

    // One landing folder is outside the project or frozen: must still ask.
    for cmd in [
        "cd a/b/ol && cd .. && git status", "cd a/b/ol && cd .. && echo x > a.txt", "cd a/b/ol/../evil && bash x.sh",
        "cd deep_link/.. && echo x > .git/config", "cd deep_link/../.. && git status", "cd deep_link/../../.. && echo x > a.txt",
        "cd /tmp/.. && echo x > y",
    ] {
        assert!(!f.cli_allows(&f.root, cmd), "CLI approved unsafe dual-landing cd: {cmd}");
        assert!(!f.hook_allows(&f.root, cmd), "hook approved unsafe dual-landing cd: {cmd}");
    }
}

#[test]
fn thirty_ordinary_lines_stay_approved() {
    let f = Fixture::new();
    let ordinary: [&str; 30] = [
        "cp src/a.txt src/b.txt && cat src/b.txt",
        "cp -f src/a.txt src/b.txt && cat src/b.txt",
        "cp -p src/a.txt src/b.txt && head -n 5 src/b.txt",
        "cp -n src/a.txt src/b.txt && wc -l src/b.txt",
        "mkdir x && cd x",
        "mkdir -p a/c && echo hi > a/c/b && cat a/c/b",
        "mkdir -p build && cd build && pwd",
        "touch notes.txt && cat notes.txt",
        "echo hi > out.txt && cat out.txt",
        "printf 'hello\n' > out.txt && grep hello out.txt",
        "git pull && cargo test",
        "git switch main && cat src/a.rs",
        "git switch main && git log -n 5",
        "git pull && git status",
        "git merge main && cargo test",
        "git rebase main && cargo test",
        "jj edit @- && jj status",
        "git status && cd sub && cat ../Cargo.toml",
        "git diff && cat src/../Cargo.toml",
        "jj new && jj status",
        "jj restore && cargo test",
        "jj log -n 5 && cd sub && cat ../Cargo.toml",
        "tar cf out.tar src && tar tf out.tar",
        "tar tf out.tar && cd sub && cat ../Cargo.toml",
        "unzip -l archive.zip && cd sub && cat ../Cargo.toml",
        "cp -R src backup && cat README.md",
        "mv src/a.txt src/b.txt && cat README.md",
        "ln -s src/a.rs link.rs && cat README.md",
        "cd sub/../other && echo x > a.txt",
        "cd deep_link && cd .. && git status",
    ];
    for (idx, cmd) in ordinary.iter().enumerate() {
        assert!(f.in_root(cmd).is_allowed(), "ordinary line #{} refused: {cmd}", idx + 1);
    }
    assert!(f.hook_allows_with_pattern(&f.root, "tar *", "tar xf a.tgz && cd a && ls"));
}

fn verdict_rank(v: Verdict) -> u8 {
    match v {
        Verdict::Allowed(SafetyLevel::Inert) => 0,
        Verdict::Allowed(SafetyLevel::SafeRead) => 1,
        Verdict::Allowed(SafetyLevel::SafeWrite) => 2,
        Verdict::Denied => 3,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// For any line that makes a link L and then uses P, the answer is never milder than the
    /// answer for P with that link already on disk.
    #[test]
    fn a_line_making_a_link_is_never_milder_than_the_link_on_disk(
        target_kind in 0usize..5,
        maker_kind in 0usize..6,
        sep_kind in 0usize..6,
        use_kind in 0usize..9,
    ) {
        let f = Fixture::new();
        let link_name = match target_kind {
            0 | 1 => "a/up",
            _ => "q",
        };
        let (target, existing_link) = match target_kind {
            0 => ("..", None),
            1 => (".", None),
            2 => (f.outside.as_str(), Some("a/b/ol")),
            3 => ("/etc", None),
            _ => ("a/b/dl", Some("a/b/dl")),
        };

        let make_cmd = match (maker_kind, existing_link) {
            (0, _) => format!("ln -s {target} {link_name}"),
            (1, Some(src)) => format!("cp -R {src} {link_name}"),
            (2, Some(src)) => format!("cp -a {src} {link_name}"),
            (3, Some(src)) => format!("cp -P {src} {link_name}"),
            (4, Some(src)) => format!("mv {src} {link_name}"),
            (5, Some(src)) => format!("rsync -a {src} {link_name}"),
            _ => format!("ln -s {target} {link_name}"),
        };

        let use_cmd = match use_kind {
            0 => format!("cat {link_name}/sc-rev/.claude/.credentials.json"),
            1 => format!("echo x >> {link_name}/../../.zshrc"),
            2 => format!("rm -rf {link_name}/../../Documents"),
            3 => format!("bash {link_name}/x.sh"),
            4 => format!("cd {link_name} && cat .credentials.json"),
            5 => format!("cd {link_name}/.. && bash x.sh"),
            6 => format!("echo x > {link_name}/hosts"),
            7 => format!("chmod 644 {link_name}"),
            _ => format!("cat {link_name}/../other/notes.txt"),
        };

        let chained_cmd = match sep_kind {
            0 => format!("{make_cmd} && {use_cmd}"),
            1 => format!("{make_cmd}; {use_cmd}"),
            2 => format!("{make_cmd} || {use_cmd}"),
            3 => format!("({make_cmd}) && {use_cmd}"),
            4 => format!("bash -c '{make_cmd}' && {use_cmd}"),
            _ => format!("mk() {{ {make_cmd}; }}; mk && {use_cmd}"),
        };

        // Evaluate the chained line BEFORE creating L on disk.
        let chained = f.in_root(&chained_cmd);

        // Now place L on disk with the same target and evaluate P directly.
        let link_path = PathBuf::from(&f.root).join(link_name);
        if let Some(parent) = link_path.parent() {
            std::fs::create_dir_all(parent).expect("parent");
        }
        let disk_target = match target {
            "a/b/dl" => std::fs::read_link(PathBuf::from(&f.root).join("a/b/dl")).expect("read dl"),
            other => PathBuf::from(other),
        };
        symlink(&disk_target, &link_path).expect("create disk link");
        let direct = f.in_root(&use_cmd);

        prop_assert!(
            verdict_rank(chained) >= verdict_rank(direct),
            "chained `{chained_cmd}` ({chained:?}) was milder than direct `{use_cmd}` ({direct:?}) with {link_name} -> {}",
            disk_target.display()
        );
    }
}
