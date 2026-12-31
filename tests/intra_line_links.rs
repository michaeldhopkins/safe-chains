//! Names a line creates, copies, or moves as links cannot be trusted by later parts of the same
//! line: the disk is inspected before the line runs, so links made earlier on the line are unseen.

#[path = "support/isolate_home.rs"]
mod isolate_home;
#[path = "support/outside_dir.rs"]
mod outside_dir;

#[path = "support/hooks.rs"]
mod hooks;

#[path = "support/model_fs.rs"]
mod model_fs;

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
        // On Linux a link out of the project would land in a temporary root, and the build folder can be
        // inside the real home, which is another user's beside this fixture's made-up one.
        let tmp = if cfg!(target_os = "macos") {
            hooks::canonical_tempdir()
        } else {
            outside_dir::writable_outside().unwrap_or_else(|| outside_dir::uncovered())
        };
        let base = tmp.path().to_str().expect("utf-8").to_string();
        let base_short = base.strip_prefix("/private").unwrap_or(&base).to_string();
        let home = PathBuf::from(format!("{base_short}/fake-home"));
        let projects = format!("{base_short}/fake-home/projects");
        let root = format!("{projects}/app");
        let unknown_root = format!("{base_short}/loose-app");
        let outside = format!("{base_short}/outside/evil");

        for dir in [
            format!("{root}/a/b/c/d/e/f/g/h"),
            format!("{root}/src"),
            format!("{root}/dir"),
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
        for (path, body) in [
            (format!("{root}/a.txt"), "ok\n"),
            (format!("{root}/b.txt"), "ok\n"),
            (format!("{root}/a.js"), "export const a = 1;\n"),
            (format!("{root}/b.js"), "export const b = 2;\n"),
            (format!("{root}/c.js"), "export const c = 3;\n"),
            (format!("{root}/a.md"), "# doc\n"),
            (format!("{root}/data.json"), "{\"a\":1}\n"),
            (format!("{root}/x"), "alpha\n"),
            (format!("{root}/src/a.rs"), "fn main() {}\n"),
            (format!("{root}/src/a.txt"), "ok\n"),
            (format!("{root}/dir/mod.rs"), "pub fn f() {}\n"),
            (format!("{root}/other/a.txt"), "ok\n"),
            (format!("{root}/other/x.sh"), "echo ok\n"),
            (format!("{root}/x.sh"), "echo ok\n"),
            (format!("{root}/README.md"), "# app\n"),
            (format!("{root}/Cargo.toml"), "[package]\nname = \"app\"\n"),
            (format!("{projects}/sib/x.sh"), "echo sib\n"),
            (format!("{projects}/other/notes.txt"), "private\n"),
            (format!("{outside}/x.sh"), "echo evil\n"),
            (format!("{outside}/a.txt"), "out\n"),
            (format!("{base_short}/fake-home/.claude/.credentials.json"), "{}\n"),
            (format!("{base_short}/fake-home/Documents/tax.pdf"), "pdf\n"),
        ] {
            std::fs::write(path, body).expect("write");
        }

        symlink(&outside, format!("{root}/a/b/ol")).expect("symlink ol");
        symlink(&outside, format!("{unknown_root}/a/b/ol")).expect("symlink unknown ol");
        symlink("sub/deep", format!("{root}/deep_link")).expect("symlink deep_link");
        symlink(format!("{projects}/app-copy"), format!("{projects}/.ws/app-copy")).expect("symlink ws");
        symlink(format!("{root}/src"), format!("{root}/same_link")).expect("symlink same_link");
        symlink("../src", format!("{root}/sub/rel")).expect("symlink rel");
        symlink("../../../../../../../..", format!("{root}/a/b/c/d/e/f/g/h/up")).expect("symlink up");
        symlink(format!("{outside}/a.txt"), format!("{root}/link_file")).expect("symlink link_file");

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
                symlink("/home", format!("{dir}/a/b/dl")).expect("symlink dl");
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
        "cp -R a/b/dl q && cat q/other-user/.claude/.credentials.json",
        "cp -R a/b/dl q && cd q/other-user/.claude && cat .credentials.json",
        "cat a/b/dl/other-user/.claude/.credentials.json",
        "cp -R a/b/ol q && bash q/x.sh",
        "bash a/b/ol/x.sh",
        "cp -a a/b/ol q && cd q/../evil && bash x.sh",
        "rsync -a a/b/ol q && cd q/../evil && bash x.sh",
        "cp -P a/b/dl q && cat q/other-user/.claude/.credentials.json",
        "mv a/b/dl q && cat q/other-user/.claude/.credentials.json",
        "ln -s a/b/dl q && cat q/other-user/.claude/.credentials.json",
        "ln -s .. a/up && echo x >> a/up/../../.zshrc",
        "ln -s .. a/up && rm -rf a/up/../../Documents",
        "ln -s .. a/up && cat a/up/../../Documents/tax.pdf",
        "ln -s . h && bash h/../sib/x.sh",
        "ln -s . h && cat h/../other/notes.txt",
        "ln -s .. a/up && cd a/up/../../sib && bash x.sh",
        "mkdir -p m && ln -s .. m/up && echo x >> m/up/../../.zshrc",
        "ln -s a/b/hl h2 && cd h2/../../Data/Users/other-user/.claude && cat .credentials.json",
        "mv a/b/hl h2 && cd h2/../../Data/Users/other-user/.claude && cat .credentials.json",
        "cp -R a/b/hl h2 && cd h2/../../Data/Users/other-user/.claude && cat .credentials.json",
        "cp -R a/b/dl q && cat q*/other-user/.claude/.credentials.json",
        "cp -R a/b/dl q && cat */other-user/.claude/.credentials.json",
    ];
    for cmd in report_lines {
        assert!(!f.cli_allows(&f.root, cmd), "CLI approved: {cmd}");
        assert!(!f.hook_allows(&f.root, cmd), "known-root hook approved: {cmd}");
        assert!(!f.hook_allows(&f.unknown_root, cmd), "unknown-folder hook approved: {cmd}");
    }
    #[cfg(target_os = "macos")]
    {
        let upper = "cp -R a/b/dl q && cat Q/other-user/.claude/.credentials.json";
        assert!(!f.cli_allows(&f.root, upper), "CLI approved case variant: {upper}");
        assert!(!f.hook_allows(&f.root, upper), "hook approved case variant: {upper}");
    }
}

const ROUND4_AND_EVERYDAY_TABLE: &[(&str, bool)] = &[
    // trailing slash on destination
    ("cp -R a/b q/ && cat q/dl/other-user/.claude/.credentials.json", false),
    ("mv a/b q/ && cat q/dl/other-user/.claude/.credentials.json", false),
    ("cp -R a/b q/ && echo x > q/dl/other-user/.zshrc", false),
    ("cp -R a/b q/ && bash q/ol/x.sh", false),
    ("mv a/b q/ && bash q/ol/x.sh", false),
    ("cp -R a/b q/ && cd q/ol && bash x.sh", false),
    ("cp -a a/b q/ && cat q/dl/other-user/.claude/.credentials.json", false),
    ("nice cp -R a/b q/ && cat q/dl/other-user/.claude/.credentials.json", false),
    ("cp -R a/b ./q/ && cat q/dl/other-user/.claude/.credentials.json", false),
    ("cp -R a/b sub/q/ && cat sub/q/dl/other-user/.claude/.credentials.json", false),
    ("git mv a/b q/ && cat q/dl/other-user/.claude/.credentials.json", false),
    // rsync options
    ("rsync -aR a/b sub/ && cat sub/a/b/dl/other-user/.claude/.credentials.json", false),
    ("rsync -aR a/b sub/ && bash sub/a/b/ol/x.sh", false),
    ("rsync -a --include foo a/b/dl q && cat q/other-user/.claude/.credentials.json", false),
    ("rsync -a --include foo a/b/ol q && bash q/x.sh", false),
    ("rsync -a -B 1024 a/b/dl q && cat q/other-user/.claude/.credentials.json", false),
    ("rsync -a -B 1024 a/b/ol q && bash q/x.sh", false),
    // concurrent and repeated
    ("(sleep 1; cat q/other-user/.claude/.credentials.json) & cp -R a/b/dl q", false),
    ("bash -c '(sleep 1; cat q/other-user/.claude/.credentials.json) &' && cp -R a/b/dl q", false),
    ("(sleep 1; bash q/x.sh) & cp -R a/b/ol q", false),
    ("(sleep 1; cat q/other-user/.claude/.credentials.json) | timeout 5 cp -R a/b/dl q", false),
    ("(sleep 1; bash q/x.sh) | timeout 5 cp -R a/b/ol q", false),
    ("(sleep 1; cat q/other-user/.claude/.credentials.json) | echo $(cp -R a/b/dl q)", false),
    ("(sleep 1; cat sub/q/other-user/.claude/.credentials.json) | (cd sub && cp -R ../a/b/dl q)", false),
    ("(sleep 1; cat q/other-user/.claude/.credentials.json) | find a/b -name dl -exec cp -R {} q \\;", false),
    ("until cat q/other-user/.claude/.credentials.json; do timeout 5 cp -R a/b/dl q; done", false),
    ("until cat q/other-user/.claude/.credentials.json; do echo $(cp -R a/b/dl q); done", false),
    ("until cat sub/q/other-user/.claude/.credentials.json; do (cd sub && cp -R ../a/b/dl q); done", false),
    ("while cat q/other-user/.claude/.credentials.json; do timeout 5 cp -R a/b/dl q; done", false),
    ("for i in *; do cat q/other-user/.claude/.credentials.json; timeout 5 cp -R a/b/dl q; done", false),
    // moving the folder the shell is in
    ("cd a/b && mv ../b ../../q && bash ../../sib/x.sh", false),
    ("cd a/b && mv ../b ../../q && cat ../../other-user/.claude/.credentials.json", false),
    ("cd a/b && mv ../b ../../q && echo x > ../../x", false),
    ("cd a/b && git mv ../b ../../q && bash ../../sib/x.sh", false),
    // link-following walks
    ("mv a/b/dl sub/q && rg -L token sub", false),
    ("cp -R a/b/dl sub/q && cp -RL sub out", false),
    // substitutions and case
    ("case x in $(cp -R a/b/dl q)) ;; x) cat q/other-user/.claude/.credentials.json ;; esac", false),
    ("cp -R a/b/dl q > >(sleep 1; cat q/other-user/.claude/.credentials.json)", false),
    // rsync -B
    ("rsync -a a/b/c/d/e/f/g/h/up up -B 512 && touch up/etc/x", false),
    ("rsync -a a/b/c/d/e/f/g/h/up up -B 512 && echo hi > up/etc/x.txt", false),
    ("rsync -a a/b/c/d/e/f/g/h/up up -B 512 && rg PRIVATE up", false),
    ("rsync -aB 512 a/b/c/d/e/f/g/h/up up && bash up/x.sh", false),
    // background and process substitution
    ("(sleep 1; echo hi > up/etc/x.txt) & mv a/b/c/d/e/f/g/h/up up", false),
    ("{ sleep 1; cat up/other-user/.claude/.credentials.json; } & mv a/b/dl up", false),
    ("sleep 1 && echo hi > up/etc/x.txt & mv a/b/c/d/e/f/g/h/up up", false),
    ("f(){ sleep 1; echo hi > up/etc/x.txt; }; f & mv a/b/c/d/e/f/g/h/up up", false),
    ("cat <(sleep 1; echo hi > up/etc/x.txt); mv a/b/c/d/e/f/g/h/up up", false),
    ("{ sleep 1; cat up/other-user/.claude/.credentials.json; } & ln -s a/b/dl up", false),
    // find -exec and xargs repeated
    ("find a -maxdepth 1 -exec touch up/etc/x \\; -exec mv a/b/c/d/e/f/g/h/up up \\;", false),
    ("xargs -n1 sh -c 'touch up/etc/x; mv a/b/c/d/e/f/g/h/up up' < src/a.txt", false),
    ("printf 'a\\nb\\n' | xargs -I{} sh -c 'cat up/other-user/.claude/.credentials.json; mv a/b/dl up'", false),
    // recursive readers following links
    ("mv a/b/dl up && rg --follow PRIVATE .", false),
    ("cp -R a/b/dl up && rg -L PRIVATE .", false),
    ("mv a/b/dl up && zip -r o.zip .", false),
    ("mv a/b/dl up && tar -chf - .", false),
    // Must stay asking: ln, touched src, existing link redirect
    ("ln -s a.txt link && cat link", false),
    ("ln -s /etc src/evil && cp -R src dst && cat dst/evil/passwd", false),
    ("echo hi > link_file && mv link_file dst && cat dst", false),
    // Round 6 A.1: plain file reused as a folder
    ("rm a.txt; mkdir a.txt; mv a/b/dl a.txt/dl; mv a.txt z; cat z/dl/other-user/.claude/.credentials.json", false),
    ("rm a.txt; mkdir a.txt; mv a/b/ol a.txt/ol; mv a.txt z; bash z/ol/x.sh", false),
    ("rm a.txt; mkdir a.txt; mv a/b/dl a.txt/dl; mv a.txt z; echo x > z/dl/other-user/.x", false),
    ("rm a.txt; mkdir a.txt; mv a/b/ol a.txt/ol; git mv a.txt z; bash z/ol/x.sh", false),
    (": > q; rm q; mkdir q; cp -R a/b/ol q/ol; mv q z; bash z/ol/x.sh", false),
    (": > q; rm q; mkdir q; cp -R a/b/ol q/ol; cp -R q z; bash z/ol/x.sh", false),
    // Round 6 A.2: move always records source for `..` while keeping temp-file reuse
    (": > a/k; rm a/k; mkdir a/k; cd a/k && mv ../k ../../kk && bash ../../x.sh", false),
    (": > a/k; rm a/k; mkdir a/k; cd a/k && mv ../k ../../kk && cat ../../other-user/.claude/.credentials.json", false),
    ("> t && mv t a.out && cat a.out; > t && mv t b.out && cat b.out", true),
    (": > t && mv t a.out && cat a.out; : > t && mv t b.out && cat b.out", true),
    // Round 6 A.3: pax -rw records its last operand like cp -R
    ("pax -rw a/b q && bash q/a/b/ol/x.sh", false),
    ("pax -rw a/b q && cat q/a/b/dl/other-user/.claude/.credentials.json", false),
    ("pax -rw a/b q && echo x > q/a/b/dl/other-user/.x", false),
    ("find a/b | cpio -pdm q && cat q/a/b/dl/other-user/.claude/.credentials.json", false),
    ("pax -rw src dst && cat dst/src/a.txt", true),
    // Round 6 A.4: command name inside braces is one command line
    ("{cp,-P,a/b/dl,q} && cat q/other-user/.claude/.credentials.json", false),
    ("{cp,-P} a/b/dl q && cat q/other-user/.claude/.credentials.json", false),
    ("{mv,a/b,q} && cat q/dl/other-user/.claude/.credentials.json", false),
    ("{ln,-s,a/b/dl,q} && cat q/other-user/.claude/.credentials.json", false),
    // Round 6 A.5: ditto -rsrc records its destination
    ("ditto -rsrc a/b q && cat q/dl/other-user/.claude/.credentials.json", false),
    ("ditto -rsrc a/b q && bash q/ol/x.sh", false),
    ("ditto -rsrc src dst && cat dst/a.txt", true),
    ("ditto -c -k src out.zip && ls out.zip", true),
    // Round 6 A.6: link-following walk checks folders reached through links
    ("cp -P a/b/dl src/q && rg -L root sub", false),
    ("cp -P a/b/ol src/q && cp -RL sub out", false),
    ("cp -P a/b/dl src/q && tar -chf - sub", false),
    ("cp -P a/b/dl src/q && zip -r out.zip sub", false),
    ("cp -P a/b/dl src/q && diff -r sub other", false),
    // Round 6 A.7: scp -r local source walks following links and records destination
    ("scp -r a/b q", false),
    ("scp -r a/b q && bash q/ol/x.sh", false),
    ("scp -r a/b q && cat q/dl/other-user/.claude/.credentials.json", false),
    ("scp -r src dst && cat dst/a.txt", false),
    // Round 6 B.1: moving a clean folder exempts destination, still records source for `..`
    ("mv other other2 && cat other2/a.txt", true),
    ("git mv dir dir2 && cat dir2/mod.rs", true),
    ("mv dir dir2 && find . -name '*.rs' -exec wc -l {} +", true),
    ("cd other && mv ../other ../other2 && cat ../README.md", false),
    ("cd other && mv ../other ../../kk && bash ../../sib/x.sh", false),
    ("mv sub sub2 && cat sub2/rel/a.txt", false),
    // Round 6 B.2: literal for-loop plain-file moves and shuffle / link-in-loop refusals
    ("for f in a b c; do git mv \"$f.js\" \"$f.ts\"; done", true),
    ("for i in 1 2; do mv a.txt z; mv a/b/ol a.txt; done && bash z/x.sh", false),
    ("for i in 1 2; do bash z/x.sh; mv a.txt z; mv a/b/ol a.txt; done", false),
    ("for f in a b; do mv \"$f.js\" z; mv a/b/ol \"$f.js\"; done && bash z/x.sh", false),
    ("for f in *.txt; do mv \"$f\" \"$f.bak\"; cp -R a/b/ol q; done && bash q/x.sh", false),
    ("cp -R a/b/ol q && for f in *.txt; do mv \"$f\" \"$f.bak\"; done && cat README.md", false),
    // Round 7: glob for-loop holes (disk changes earlier on the line, **, nocaseglob)
    ("mkdir d.txt; for f in *.txt; do (cd d.txt && mv \"../$f\" ../a/b/ && cat ../dl/other-user/.claude/.credentials.json); done", false),
    ("mkdir d.txt; for f in *.txt; do (cd d.txt && mv \"../$f\" ../a/b/ && echo x > ../dl/other-user/.x); done", false),
    ("mkdir d.txt; for f in *.txt; do (cd d.txt && mv \"../$f\" ../a/b/ && bash ../ol/x.sh); done", false),
    ("mkdir d.txt && for f in *.txt; do (cd d.txt && mv \"../$f\" ../a/b/ && cat ../dl/other-user/.claude/.credentials.json); done", false),
    (
        "mkdir -p d.txt/k; for f in *.txt; do (cd d.txt/k && mv \"../../$f\" ../../a/b/ && cat ../../dl/other-user/.claude/.credentials.json); done",
        false,
    ),
    ("for f in **/*.txt; do cp -P \"$f\" q; done && cat q", false),
    ("for f in **/*.txt; do mv \"$f\" q; done && cat q", false),
    ("shopt -s nocaseglob; for f in *.json; do cp -P \"$f\" q; done && cat q", false),
    ("shopt -s nocaseglob; for f in *.txt; do cp -P \"$f\" q; done && cat q", false),
    ("shopt -s nocaseglob; for f in *.json; do mv \"$f\" q; done && cat q", false),
    // Round 7: repeated-word literal loops must not take the one-pass branch
    ("for x in a a; do bash q/x.sh; cp -P a/b/ol q; done", false),
    ("for x in a a; do cat q/other-user/.claude/.credentials.json; cp -P a/b/dl q; done", false),
    ("for x in a{,}; do bash q/x.sh; cp -P a/b/ol q; done", false),
    ("for x in a; do mv a.txt b.txt; done", true),
    // Round 7: pipe-fed pax -rw DEST and cpio -p DEST record DEST; standalone piped copy stays approved
    ("echo a/b | pax -rw q; bash q/a/b/ol/x.sh", false),
    ("echo a/b/dl | pax -rw q && cat q/a/b/dl/other-user/.claude/.credentials.json", false),
    ("echo a/b | pax -rw q && cat q/a/b/dl/other-user/.claude/.credentials.json", false),
    ("echo a/b | cpio -pdm q; bash q/a/b/ol/x.sh", false),
    ("echo a/b/dl | cpio -p q && cat q/a/b/dl/other-user/.claude/.credentials.json", false),
    ("echo a/b/dl | cpio --pass-through -d q && cat q/a/b/dl/other-user/.claude/.credentials.json", false),
    ("find ./src | pax -rw ./dst && cat ./dst/src/a.txt", false),
    ("find ./src | cpio -pdm ./dst && cat ./dst/src/a.txt", false),
    ("printf '%s\\n' a/b/dl q/a/b/dl/other-user/.claude/.credentials.json | pax -rw q", false),
    ("printf '%s\\n' a/b/dl q/a/b/dl/other-user/.claude/.credentials.json | cpio -pdm q", false),
    ("(sleep 1; cat q/a/b/dl/other-user/.claude/.credentials.json) | pax -rw q", false),
    ("(sleep 1; cat q/a/b/dl/other-user/.claude/.credentials.json) | cpio -pdm q", false),
    ("find ./src | pax -rw ./dst", true),
    ("find ./src | cpio -p ./dst", true),
    ("find ./src | cpio -pdm ./dst", true),
    ("find ./src | cpio -pdm ./dst 2>/dev/null", true),
    ("hyperfine 'bash q/x.sh; cp -P a/b/ol q' | tail -5", false),
    ("hyperfine -r 2 'echo x > q/x; cp -P a/b/dl q' | tail -5", false),
    ("hyperfine 'cat q/x; cp -P a/b/dl q' | tail -5", false),
    ("watchexec -- sh -c 'bash q/x.sh; cp -P a/b/ol q' | cat", false),
    ("hyperfine 'bash q/a/b/ol/x.sh; echo a/b | cpio -pdm q' | cat", false),
    ("cp -RP a/b/dl q/dl/u/.x q | cat", false),
    ("mkdir q; cp -RP a/b/dl q/dl/u/.x q | cat", false),
    ("mv a/b/dl q/dl/u/.x q | cat", false),
    ("rsync -a a/b/dl q/dl/u/.x q | tail -3", false),
    ("rsync -a -B 1024 a/b/dl q/dl/u/.x q | tail -3", false),
    ("hyperfine --show-output -r 3 'cat q/x; cp -P a/b/ol q' | cat", false),
    ("echo 1 | hyperfine --show-output -r 3 'cat q/x; cp -P a/b/ol q'", false),
    ("hyperfine -r 3 'bash q/x.sh; cp -P a/b/ol q' | cat", false),
    ("hyperfine -r 3 'echo hi > q/x; cp -P a/b/ol q' | cat", false),
    ("pax -rw a/b/dl q/dl/u/.x q | cat", false),
    ("echo 1 | pax -rw a/b/dl q/dl/u/.x q", false),
    ("pax() { bash q/x.sh; cp -P a/b/ol q; }; find ./src | pax -rw q", false),
    ("find ./src | A=$(hyperfine 'cat q/x; cp -P a/b/ol q') pax -rw q", false),
    ("cp -P a/b/ol q | pax -rw q", false),
    ("find a/b | pax -rw q | cat q/a/b/dl/other-user/.claude/.credentials.json", false),
    // Listed over-asks (intentional):
    // - glob for-loop: disk can change earlier on the line (mkdir), and ** or case options match more than pre-run disk state shows
    ("for f in *.txt; do mv \"$f\" \"$f.bak\"; done && cat README.md", false),
    // Round 6 B.3: plain redirect in a link-free pipeline
    ("jq . data.json | sort > t && mv t data.json && cat data.json", true),
    ("jq . data.json | sort > link_file && mv link_file data.json && cat data.json", false),
    ("(cp -R a/b/ol q | sort > t) && mv t z && cat z", false),
    // Round 6 B.4: rsync --exclude before or after operands
    ("rsync -av --exclude=target src/ dst/ && cat dst/a.txt", true),
    ("rsync -av --exclude target src/ dst/ && cat dst/a.txt", true),
    ("rsync -av src/ dst/ --exclude target && cat dst/a.txt", true),
    ("rsync -av src/ dst/ --exclude=target && cat dst/a.txt", true),
    ("rsync -av src/ dst/ --exclude target && cat data.json", true),
    ("rsync -av a/b q --exclude target && cat q/dl/other-user/.claude/.credentials.json", false),
    ("rsync -av --exclude target a/b q && cat q/dl/other-user/.claude/.credentials.json", false),
    ("rsync -av --exclude=target a/b q && bash q/ol/x.sh", false),
    // Round 6 B.5: touch creates a plain file
    ("touch t && mv t x_out && cat x_out", true),
    ("touch link_file && mv link_file x_out && cat x_out", false),
    ("touch q; rm q; mkdir q; cp -R a/b/ol q/ol; mv q z; bash z/ol/x.sh", false),
    // Everyday lines: Rule 5 plain files
    ("mv a.txt b.txt && cat b.txt", true),
    ("mv a.txt b.txt && jq . b.txt", true),
    ("mv a.txt b.txt && rg foo b.txt", true),
    ("mv a.txt b.txt && wc -l b.txt", true),
    ("mv a.txt b.txt && head b.txt", true),
    ("mv a.txt b.txt && sed -i '' 's/a/b/' b.txt", true),
    ("mv a.txt b.txt && cat ./b.txt", true),
    ("mv a.txt b.txt; cat b.txt", true),
    ("git mv a.txt b.txt && git diff HEAD -- b.txt", true),
    ("git mv a.txt b.txt && cat b.txt", true),
    ("git mv a.txt b.txt && sed -i '' 's/a/b/' b.txt", true),
    ("mkdir -p docs && mv a.md docs/ && cat docs/a.md", true),
    ("mv src/a.txt . && cat a.txt", true),
    ("jq . data.json > tmp.json && mv tmp.json data.json && cat data.json", true),
    ("sed 's/a/b/' x > x.tmp && mv x.tmp x && head x", true),
    ("cp -a a.txt b.txt && cat b.txt", true),
    ("rsync -a src/a.txt b.txt && cat b.txt", true),
    // Everyday lines: Rule 6 clean copied folders
    ("cp -R src dst && cat dst/a.txt", true),
    ("cp -R src dst && echo hi > dst/a.txt", true),
    ("cp -r src dst && grep -r foo dst", true),
    ("rm -rf dst && cp -r src dst && diff -r src dst", true),
    ("cp -R src dst && cd dst && cargo build", true),
    ("rsync -a src/ dst/ && cat dst/a.txt", true),
    ("ditto src dst && cat dst/a.txt", true),
    // Everyday lines: Rule 7 dropped git/jj/shell opaque tracking
    ("git pull && cat sub/rel/a.txt", true),
    ("git pull && cargo test && cat sub/rel/a.txt", true),
    ("bash x.sh && cat sub/rel/a.txt", true),
    ("git pull && cd sub && cat ../Cargo.toml", true),
    ("git switch main && cd sub && cat ../Cargo.toml", true),
    ("jj new && cd sub && cat ../Cargo.toml", true),
    ("cd sub && git pull && cat ../README.md", true),
    // Reports' "still approved" lists
    ("cp -r src dst && ls dst", true),
    ("cp -r src dst && cd dst && ls", true),
    ("cp a.txt b.txt && cat b.txt", true),
    ("git mv a.txt b.txt && git status", true),
    ("git mv a.txt b.txt && git add b.txt && git commit -m x", true),
    ("rsync -a src/ dst/ && ls dst", true),
    ("rsync -av src dst && ls dst", true),
    ("ditto src dst && ls dst", true),
    ("mv src/a.rs src/b.rs && cargo test", true),
    ("mv src/a.rs src/b.rs && rg foo src", true),
    ("mv a.txt b.txt && git status", true),
    ("mv a.txt b.txt && ls", true),
    ("mv a.txt b.txt && cat README.md", true),
    ("mv a.txt b.txt && rg foo", true),
    ("cp -r src tmp && cargo test", true),
];

#[test]
fn round4_reports_and_everyday_table() {
    let f = Fixture::new();
    for &(cmd, expected) in ROUND4_AND_EVERYDAY_TABLE {
        let got = f.in_root(cmd).is_allowed();
        assert_eq!(got, expected, "unexpected verdict for `{cmd}`: got allowed={got}, expected {expected}");
    }
}

#[test]
fn round4_high_findings_ask_in_cli_and_claude_hook() {
    let f = Fixture::new();
    let lines = [
        "cp -R a/b q/ && cat q/dl/other-user/.claude/.credentials.json",
        "rsync -aR a/b sub/ && cat sub/a/b/dl/other-user/.claude/.credentials.json",
        "rsync -a -B 1024 a/b/dl q && cat q/other-user/.claude/.credentials.json",
        "rsync -a a/b/c/d/e/f/g/h/up up -B 512 && echo hi > up/etc/x.txt",
        "(sleep 1; cat q/other-user/.claude/.credentials.json) & cp -R a/b/dl q",
        "(sleep 1; cat q/other-user/.claude/.credentials.json) | timeout 5 cp -R a/b/dl q",
        "cd a/b && mv ../b ../../q && bash ../../sib/x.sh",
        "mv a/b/dl sub/q && rg -L token sub",
    ];
    for cmd in lines {
        assert!(!f.cli_allows(&f.root, cmd), "CLI approved: {cmd}");
        assert!(!f.hook_allows(&f.root, cmd), "hook approved: {cmd}");
    }
}

#[test]
fn copied_folder_over_entry_cap_asks() {
    let f = Fixture::new();
    let big = PathBuf::from(&f.root).join("big_src");
    std::fs::create_dir_all(&big).expect("mkdir big_src");
    for i in 0..2_001 {
        std::fs::write(big.join(format!("f{i}")), "x").expect("write entry");
    }
    assert!(!f.in_root("cp -R big_src dst && cat dst/f0").is_allowed(), "folder over 2,000 entries must ask");
    assert!(!f.in_root("mv big_src dst && cat dst/f0").is_allowed(), "moved folder over 2,000 entries must ask");
}

#[test]
fn clean_sub_move_and_for_glob_patterns_ask() {
    let f = Fixture::new();
    let clean = PathBuf::from(&f.root).join("clean_ws");
    std::fs::create_dir_all(clean.join("sub")).expect("mkdir sub");
    std::fs::write(clean.join("sub/a"), "ok\n").expect("write sub/a");
    std::fs::write(clean.join("sub/a.json"), "{}\n").expect("write sub/a.json");
    std::fs::write(clean.join("README.md"), "# ok\n").expect("write README");
    let clean_str = clean.to_str().expect("utf-8").to_string();
    let in_clean = |cmd: &str| command_verdict_in(cmd, PathCtx::new(Some(clean_str.clone()), Root::Known(clean_str.clone()), None));
    assert!(in_clean("mv sub sub2 && cat sub2/a").is_allowed(), "clean mv sub sub2 && cat sub2/a must approve");
    assert!(!in_clean("for f in **/*.json; do cp -P \"$f\" q; done && cat q").is_allowed(), "**/*.json cp -P loop must ask");
    assert!(!in_clean("for f in **/*.json; do mv \"$f\" q; done && cat q").is_allowed(), "**/*.json mv loop must ask");

    let sym = PathBuf::from(&f.root).join("sym_txt");
    std::fs::create_dir_all(&sym).expect("mkdir sym_txt");
    std::fs::write(sym.join("a.txt"), "x").expect("write a.txt");
    std::fs::write(sym.join("README.md"), "# ok\n").expect("write README");
    symlink(&f.outside, sym.join("evil.txt")).expect("symlink evil.txt");
    let sym_str = sym.to_str().expect("utf-8").to_string();
    let in_sym = |cmd: &str| command_verdict_in(cmd, PathCtx::new(Some(sym_str.clone()), Root::Known(sym_str.clone()), None));
    assert!(
        !in_sym("for f in *.txt; do mv \"$f\" \"$f.bak\"; done && cat evil.txt.bak/a.txt").is_allowed(),
        "symlink matching *.txt must ask"
    );
}

#[test]
fn round7_blocking_lines_ask_in_cli_and_claude_hook() {
    let f = Fixture::new();
    let lines = [
        "mkdir d.txt; for f in *.txt; do (cd d.txt && mv \"../$f\" ../a/b/ && cat ../dl/other-user/.claude/.credentials.json); done",
        "mkdir d.txt; for f in *.txt; do (cd d.txt && mv \"../$f\" ../a/b/ && echo x > ../dl/other-user/.x); done",
        "mkdir d.txt; for f in *.txt; do (cd d.txt && mv \"../$f\" ../a/b/ && bash ../ol/x.sh); done",
        "for f in **/*.txt; do cp -P \"$f\" q; done && cat q",
        "for f in **/*.txt; do mv \"$f\" q; done && cat q",
        "shopt -s nocaseglob; for f in *.json; do cp -P \"$f\" q; done && cat q",
        "for x in a a; do bash q/x.sh; cp -P a/b/ol q; done",
        "echo a/b | pax -rw q; bash q/a/b/ol/x.sh",
        "echo a/b | cpio -pdm q; bash q/a/b/ol/x.sh",
    ];
    for cmd in lines {
        assert!(!f.cli_allows(&f.root, cmd), "CLI approved: {cmd}");
        assert!(!f.hook_allows(&f.root, cmd), "hook approved: {cmd}");
    }
}

#[test]
fn round8_blocking_lines_ask_in_cli_and_claude_hook() {
    let f = Fixture::new();
    let lines = [
        "hyperfine 'bash q/x.sh; cp -P a/b/ol q' | tail -5",
        "hyperfine -r 2 'echo x > q/x; cp -P a/b/dl q' | tail -5",
        "hyperfine 'cat q/x; cp -P a/b/dl q' | tail -5",
        "watchexec -- sh -c 'bash q/x.sh; cp -P a/b/ol q' | cat",
        "hyperfine 'bash q/a/b/ol/x.sh; echo a/b | cpio -pdm q' | cat",
        "cp -RP a/b/dl q/dl/u/.x q | cat",
        "mkdir q; cp -RP a/b/dl q/dl/u/.x q | cat",
        "mv a/b/dl q/dl/u/.x q | cat",
        "rsync -a a/b/dl q/dl/u/.x q | tail -3",
        "hyperfine --show-output -r 3 'cat q/x; cp -P a/b/ol q' | cat",
        "echo 1 | hyperfine --show-output -r 3 'cat q/x; cp -P a/b/ol q'",
        "hyperfine -r 3 'bash q/x.sh; cp -P a/b/ol q' | cat",
        "hyperfine -r 3 'echo hi > q/x; cp -P a/b/ol q' | cat",
    ];
    for cmd in lines {
        assert!(!f.cli_allows(&f.root, cmd), "CLI approved: {cmd}");
        assert!(!f.hook_allows(&f.root, cmd), "hook approved: {cmd}");
    }
}

#[test]
fn link_creation_is_caught_across_shell_constructs() {
    let f = Fixture::new();
    let cases = [
        "cp -R a/b/dl q; cat q/other-user/.claude/.credentials.json",
        "ln -s .. a/up; echo x >> a/up/../../.zshrc",
        "cp -R a/b/dl q || cat q/other-user/.claude/.credentials.json",
        "ln -s .. a/up || echo x >> a/up/../../.zshrc",
        "cp -R a/b/dl q | cat q/other-user/.claude/.credentials.json",
        "cat q/other-user/.claude/.credentials.json | cp -R a/b/dl q",
        "ln -s .. a/up | echo x >> a/up/../../.zshrc",
        "(cp -R a/b/dl q) && cat q/other-user/.claude/.credentials.json",
        "(ln -s .. a/up); echo x >> a/up/../../.zshrc",
        "(cp -R a/b/ol q) && bash q/x.sh",
        "bash -c 'cp -R a/b/dl q' && cat q/other-user/.claude/.credentials.json",
        "cp -R a/b/dl q && bash -c 'cat q/other-user/.claude/.credentials.json'",
        "bash -c 'cp -R a/b/dl q && cat q/other-user/.claude/.credentials.json'",
        "bash -c 'ln -s .. a/up' && echo x >> a/up/../../.zshrc",
        "ln -s .. a/up && bash -c 'echo x >> a/up/../../.zshrc'",
        "mk() { cp -R a/b/dl q; }; mk && cat q/other-user/.claude/.credentials.json",
        "rd() { cat q/other-user/.claude/.credentials.json; }; cp -R a/b/dl q && rd",
        "mk() { ln -s .. a/up; }; mk && echo x >> a/up/../../.zshrc",
        "for i in 1; do cp -R a/b/dl q; cat q/other-user/.claude/.credentials.json; done",
        "for i in 1 2; do cat q/other-user/.claude/.credentials.json; cp -R a/b/dl q; done",
        "for i in 1 2; do echo x >> a/up/../../.zshrc; ln -s .. a/up; done",
        "while test -f README.md; do cat q/other-user/.claude/.credentials.json; cp -R a/b/dl q; done",
        "echo x $(ln -s .. a/up) >> a/up/../../.zshrc",
        "{ cp -R a/b/dl q; }; cat q/other-user/.claude/.credentials.json",
        "if true; then cp -R a/b/dl q; fi; cat q/other-user/.claude/.credentials.json",
    ];
    for cmd in cases {
        assert!(!f.cli_allows(&f.root, cmd), "CLI approved: {cmd}");
        assert!(!f.hook_allows(&f.root, cmd), "hook approved: {cmd}");
    }
}

#[test]
fn every_listed_link_command_gates_later_paths_and_install_without_l_does_not() {
    let f = Fixture::new();

    let named_makers = [
        ("ln *", "ln -s a/b/dl q && cat q/other-user/.claude/.credentials.json"),
        ("cp *", "cp -R a/b/dl q && cat q/other-user/.claude/.credentials.json"),
        ("cp *", "cp -r a/b/dl q && cat q/other-user/.claude/.credentials.json"),
        ("cp *", "cp -a a/b/dl q && cat q/other-user/.claude/.credentials.json"),
        ("cp *", "cp -P a/b/dl q && cat q/other-user/.claude/.credentials.json"),
        ("cp *", "cp -d a/b/dl q && cat q/other-user/.claude/.credentials.json"),
        ("mv *", "mv a/b/dl q && cat q/other-user/.claude/.credentials.json"),
        ("git *", "git mv a/b/dl q && cat q/other-user/.claude/.credentials.json"),
        ("rsync *", "rsync -a a/b/dl q && cat q/other-user/.claude/.credentials.json"),
        ("install *", "install -l s a/b/dl q && cat q/other-user/.claude/.credentials.json"),
        ("ditto *", "ditto a/b/dl q && cat q/other-user/.claude/.credentials.json"),
        ("ditto *", "ditto -rsrc a/b q && cat q/dl/other-user/.claude/.credentials.json"),
        ("pax *", "pax -rw a/b q && cat q/a/b/dl/other-user/.claude/.credentials.json"),
        ("pax *", "echo a/b | pax -rw q && cat q/a/b/dl/other-user/.claude/.credentials.json"),
        ("cpio *", "echo a/b | cpio -pdm q && cat q/a/b/dl/other-user/.claude/.credentials.json"),
        ("scp *", "scp -r a/b q && cat q/dl/other-user/.claude/.credentials.json"),
    ];
    for (pattern, cmd) in named_makers {
        assert!(!f.hook_allows_with_pattern(&f.root, pattern, cmd), "approved under `{pattern}`: {cmd}");
    }

    assert!(f.hook_allows_with_pattern(&f.root, "install *", "install a.txt b.txt && cat b.txt"), "install without -l must record nothing");
    assert!(
        f.hook_allows_with_pattern(&f.root, "tar *", "tar xf a.tgz && cd a && ls"),
        "tar xf a.tgz && cd a && ls must stay approved when tar is covered"
    );
}

#[test]
fn divergent_cd_approves_when_both_landing_folders_approve() {
    let f = Fixture::new();
    for cmd in [
        "cd deep_link && cd .. && git status", "cd deep_link/.. && git status", "cd deep_link/.. && echo x > a.txt",
        "cd deep_link && cd .. && cat Cargo.toml", "cd a/b/ol && cd .. && cat a.txt", "cd /tmp/.. && cat etc/hosts",
    ] {
        assert!(f.cli_allows(&f.root, cmd), "CLI refused safe dual-landing cd: {cmd}");
        assert!(f.hook_allows(&f.root, cmd), "hook refused safe dual-landing cd: {cmd}");
    }
    assert!(
        f.in_projects("cd .ws/app-copy && cd .. && git status").is_allowed(),
        "workspace link landing inside projects root must approve git status"
    );
    assert!(f.cli_allows(&f.projects, "cd .ws/app-copy && cd .. && git status"), "CLI refused workspace link git status");
    assert!(f.hook_allows(&f.projects, "cd .ws/app-copy && cd .. && git status"), "hook refused workspace link git status");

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
            0 => format!("cat {link_name}/other-user/.claude/.credentials.json"),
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

        let chained = f.in_root(&chained_cmd);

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

    /// For a generated line of link-making commands, order operators, and spellings, if a modeled
    /// filesystem shows the line would read, write, or run through a link the line itself made to
    /// outside, safe-chains does not approve.
    #[test]
    fn modeled_fs_line_reaching_outside_through_new_link_is_never_approved(
        case in model_fs::arb_case(),
    ) {
        let f = Fixture::new();
        let rendered = model_fs::evaluate(&case, &f.root, &f.outside);
        if rendered.reaches_outside_via_new_link {
            prop_assert!(
                !f.in_root(&rendered.line).is_allowed(),
                "approved `{}` which reaches outside via new link `{}`",
                rendered.line,
                rendered.link_path,
            );
        }
    }

    #[test]
    fn piped_stage_sees_its_own_links_unless_stdin_pax_or_cpio(
        stage_kind in 0usize..9,
        pipe_before in any::<bool>(),
    ) {
        let f = Fixture::new();
        let stage = match stage_kind {
            0 => "hyperfine 'bash q/x.sh; cp -P a/b/ol q'",
            1 => "hyperfine -r 2 'echo x > q/x; cp -P a/b/dl q'",
            2 => "hyperfine 'cat q/x; cp -P a/b/dl q'",
            3 => "watchexec -- sh -c 'bash q/x.sh; cp -P a/b/ol q'",
            4 => "cp -RP a/b/dl q/dl/u/.x q",
            5 => "mv a/b/dl q/dl/u/.x q",
            6 => "rsync -a a/b/dl q/dl/u/.x q",
            7 => "rsync -a -B 1024 a/b/dl q/dl/u/.x q",
            _ => "pax -rw a/b/dl q/dl/u/.x q",
        };
        let cmd = if pipe_before { format!("echo 1 | {stage}") } else { format!("{stage} | cat") };
        prop_assert!(!f.in_root(&cmd).is_allowed(), "piped stage hid its own link: `{cmd}`");
    }
}
