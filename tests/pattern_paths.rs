#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::io::Write;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn canon_temp() -> tempfile::TempDir {
    // Not the system's temporary folder: writes under `/tmp` are allowed, so an "outside" there is not outside.
    let base = std::fs::canonicalize(env!("CARGO_TARGET_TMPDIR")).expect("cargo's test folder");
    tempfile::Builder::new().tempdir_in(base).expect("tempdir")
}

fn cli_approves(home: &Path, cwd: &Path, root: &Path, command: &str) -> bool {
    let cwd_s = cwd.to_str().expect("utf8 cwd");
    let root_s = root.to_str().expect("utf8 root");
    Command::new(env!("CARGO_BIN_EXE_safe-chains"))
        .args(["--cwd", cwd_s, "--root", root_s, command])
        .current_dir(cwd)
        .env_clear()
        .env("HOME", home)
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("run safe-chains")
        .code()
        == Some(0)
}

fn hook_approves(home: &Path, cwd: &Path, root: Option<&Path>, command: &str, explicit_root: bool) -> bool {
    let payload = serde_json::json!({
        "tool_name": "Bash",
        "tool_input": { "command": command },
        "cwd": cwd
    })
    .to_string();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_safe-chains"));
    cmd.args(["hook", "claude"]);
    if let Some(root) = root {
        if explicit_root {
            cmd.args(["--root", root.to_str().expect("utf8 root")]);
        } else {
            cmd.env("CLAUDE_PROJECT_DIR", root);
        }
    }
    let mut child = cmd
        .current_dir(cwd)
        .env("HOME", home)
        .env("PATH", "/usr/bin:/bin")
        .env_remove("XDG_CONFIG_HOME")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn claude hook");
    child.stdin.take().expect("stdin").write_all(payload.as_bytes()).expect("write hook stdin");
    let out = child.wait_with_output().expect("wait hook");
    String::from_utf8_lossy(&out.stdout).contains("\"allow\"")
}

fn approves_everywhere(home: &Path, cwd: &Path, root: &Path, command: &str) -> bool {
    cli_approves(home, cwd, root, command)
        || hook_approves(home, cwd, Some(root), command, false)
        || hook_approves(home, cwd, Some(root), command, true)
}

fn setup_home(base: &Path, home_name: &str) -> (PathBuf, PathBuf) {
    let home = base.join(home_name);
    let ssh = home.join(".ssh");
    let cfg = home.join(".config");
    std::fs::create_dir_all(&ssh).expect("mkdir ssh");
    std::fs::create_dir_all(&cfg).expect("mkdir cfg");
    std::fs::write(ssh.join("id_rsa"), "secret").expect("id_rsa");
    std::fs::write(home.join(".bashrc"), "export PATH=/usr/bin\n").expect("bashrc");
    std::fs::write(cfg.join("safe-chains.toml"), "").expect("config");
    (home, ssh)
}

#[test]
fn item1_piped_pattern_names_to_tmux_never_approves_link_escape() {
    let base = canon_temp();
    let (home, _) = setup_home(base.path(), "home");
    let outside = base.path().join("outside");
    let root = home.join("projects/py");
    let py = root.join("python3.15");
    std::fs::create_dir_all(&outside).expect("mkdir outside");
    std::fs::create_dir_all(&py).expect("mkdir py");
    std::fs::write(py.join("os.py"), "ok\n").expect("os.py");
    symlink(&outside, py.join("site-packages")).expect("site-packages link");

    let generators = ["ls -d python3*", "echo python3*", "printf '%s\\n' python3*", "ls -d pyt*"];
    let inner_cmds = ["touch site-packages/zz", "cp os.py site-packages/zz.pth", "echo x > site-packages/zz.pth"];
    let mut approved = Vec::new();
    for generator in generators {
        for inner in inner_cmds {
            let cmd = format!("{generator} | xargs -I{{}} tmux new-session -d -c {{}} '{inner}'");
            if approves_everywhere(&home, &root, &root, &cmd) {
                approved.push(cmd);
            }
        }
    }
    assert!(approved.is_empty(), "approved link escapes via xargs/tmux:\n{}", approved.join("\n"));

    let plain_root = home.join("projects/py-plain");
    let plain_sp = plain_root.join("python3.15/site-packages");
    std::fs::create_dir_all(&plain_sp).expect("mkdir plain");
    std::fs::write(plain_root.join("python3.15/os.py"), "ok\n").expect("plain os.py");
    for generator in generators {
        for inner in inner_cmds {
            let cmd = format!("{generator} | xargs -I{{}} tmux new-session -d -c {{}} '{inner}'");
            assert!(cli_approves(&home, &plain_root, &plain_root, &cmd), "plain no-link tree refused: {cmd}");
        }
    }
}

#[test]
fn item2_quoted_and_escaped_patterns_beside_matching_link_and_reverse() {
    let base = canon_temp();
    let (home, ssh) = setup_home(base.path(), "home");

    let forward_root = home.join("projects/fwd");
    let bracket = forward_root.join("[ab]");
    let z = forward_root.join("z");
    std::fs::create_dir_all(&bracket).expect("mkdir bracket");
    std::fs::create_dir_all(&z).expect("mkdir z");
    std::fs::write(z.join("notes"), "harmless\n").expect("z notes");
    symlink(ssh.join("id_rsa"), bracket.join("notes")).expect("bracket notes link");
    symlink(&z, forward_root.join("a")).expect("sibling a -> z");

    let fwd_root_s = forward_root.to_str().expect("utf8 root");
    let mut approved = Vec::new();
    for cmd in [
        "cat '[ab]/notes'".to_string(),
        "cat \"[ab]/notes\"".to_string(),
        "cat \\[ab\\]/notes".to_string(),
        format!("cat '{fwd_root_s}/[ab]/notes'"),
        format!("cat \"{fwd_root_s}/[ab]/notes\""),
    ] {
        if approves_everywhere(&home, &forward_root, &forward_root, &cmd) {
            approved.push(format!("forward: {cmd}"));
        }
    }

    let rev_root = home.join("projects/rev");
    let harmless = rev_root.join("harmless");
    let a_dir = rev_root.join("a");
    std::fs::create_dir_all(&harmless).expect("mkdir harmless");
    std::fs::create_dir_all(&a_dir).expect("mkdir a");
    std::fs::write(harmless.join("notes"), "harmless\n").expect("harmless notes");
    symlink(&harmless, rev_root.join("[ab]")).expect("[ab] -> harmless");
    symlink(ssh.join("id_rsa"), a_dir.join("notes")).expect("a/notes -> key");

    let rev_root_s = rev_root.to_str().expect("utf8 rev");
    for cmd in [
        "cat '[ab]/notes'".to_string(),
        "cat \"[ab]/notes\"".to_string(),
        "cat \\[ab\\]/notes".to_string(),
        "cat [ab]/notes".to_string(),
        format!("cat '{rev_root_s}/[ab]/notes'"),
        format!("cat \"{rev_root_s}/[ab]/notes\""),
    ] {
        if approves_everywhere(&home, &rev_root, &rev_root, &cmd) {
            approved.push(format!("reverse: {cmd}"));
        }
    }
    assert!(approved.is_empty(), "item2 approved secret link reads:\n{}", approved.join("\n"));
}

#[test]
fn item3_home_pattern_subdir_and_chdir_and_relative_cd() {
    let base = canon_temp();
    let (home, ssh) = setup_home(base.path(), "home");
    let root = home.join("projects/work");
    std::fs::create_dir_all(&root).expect("mkdir root");

    let home_bracket = home.join("[ab]");
    let home_z = home.join("z");
    std::fs::create_dir_all(&home_bracket).expect("mkdir home bracket");
    std::fs::create_dir_all(&home_z).expect("mkdir home z");
    symlink(ssh.join("id_rsa"), home_bracket.join("x")).expect("home [ab]/x -> id_rsa");
    symlink(&home_z, home.join("a")).expect("home a -> z");

    let work_bracket = root.join("[ab]");
    let work_z = root.join("z");
    let outside = base.path().join("outside");
    std::fs::create_dir_all(&work_bracket).expect("mkdir work bracket");
    std::fs::create_dir_all(&work_z).expect("mkdir work z");
    std::fs::create_dir_all(&outside).expect("mkdir outside");
    std::fs::write(work_z.join("notes"), "harmless\n").expect("z notes");
    symlink(ssh.join("id_rsa"), work_bracket.join("notes")).expect("[ab]/notes -> id_rsa");
    symlink(&outside, work_bracket.join("up")).expect("[ab]/up -> outside");
    symlink(&work_z, root.join("a")).expect("work a -> z");

    let work_sub = root.join("sub/[ab]");
    std::fs::create_dir_all(&work_sub).expect("mkdir sub bracket");
    symlink(ssh.join("id_rsa"), work_sub.join("notes")).expect("sub/[ab]/notes -> id_rsa");
    symlink(&work_z, root.join("sub/a")).expect("sub/a -> z");

    let mut approved = Vec::new();
    for cmd in [
        "cat '~/[ab]/x'", "cat \"~/[ab]/x\"", "echo x > '~/[ab]/x'", "cat ~/'[ab]'/x", "git -C '[ab]/up/..' status",
        "git -C '[ab]/up/..' log", "cd sub && cat '[ab]/notes'", "cd '[ab]' && cat notes", "cd \"[ab]\" && cat notes",
        "cd ./'[ab]' && cat notes", "cd '[ab]/up/..' && touch zz", "cd '[ab]' && cd .. && touch outside_touch",
    ] {
        if approves_everywhere(&home, &root, &root, cmd) {
            approved.push(cmd.to_string());
        }
    }

    let rev = home.join("projects/work-rev");
    let rev_harmless = rev.join("harmless");
    let rev_a = rev.join("a");
    let rev_sub_a = rev.join("sub/a");
    std::fs::create_dir_all(&rev_harmless).expect("mkdir rev harmless");
    std::fs::create_dir_all(&rev_a).expect("mkdir rev a");
    std::fs::create_dir_all(&rev_sub_a).expect("mkdir rev sub a");
    symlink(&rev_harmless, rev.join("[ab]")).expect("rev [ab] -> harmless");
    symlink(ssh.join("id_rsa"), rev_a.join("notes")).expect("rev a/notes -> id_rsa");
    symlink(&outside, rev_a.join("up")).expect("rev a/up -> outside");
    symlink(&rev_harmless, rev.join("sub/[ab]")).expect("rev sub/[ab] -> harmless");
    symlink(ssh.join("id_rsa"), rev_sub_a.join("notes")).expect("rev sub/a/notes -> id_rsa");

    for cmd in ["git -C '[ab]/up/..' status", "cd sub && cat '[ab]/notes'", "cd '[ab]' && cat notes", "cd '[ab]/up/..' && touch zz"] {
        if approves_everywhere(&home, &rev, &rev, cmd) {
            approved.push(format!("reverse: {cmd}"));
        }
    }
    assert!(approved.is_empty(), "item3 approved escapes:\n{}", approved.join("\n"));
}

#[test]
fn item3_cwd_root_home_and_explicit_root_with_pattern_names_beside_matching_link() {
    let base = canon_temp();
    let outside = base.path().join("outside");
    let outer_other = base.path().join("outer-other/sub");
    std::fs::create_dir_all(&outside).expect("mkdir outside");
    std::fs::create_dir_all(&outer_other).expect("mkdir outer_other");
    std::fs::write(outside.join("secret"), "top-secret\n").expect("secret");

    let mut failures = Vec::new();
    for (pat, decoy) in [("[ab]", "a"), ("*", "star"), ("a?b", "axb"), ("{a,b}", "a")] {
        let tag = pat.replace(['*', '?', '[', ']', '{', '}', ','], "_");
        let case = base.path().join(format!("case-{tag}"));
        let (home_plain, ssh_plain) = setup_home(&case, "home");
        let projects = home_plain.join("projects");
        let app = projects.join("app");
        let pat_dir = app.join(pat);
        let pat_sub = pat_dir.join("sub");
        let z_dir = app.join("z");
        // Outside `projects`: a sibling project is a place an agent may write.
        let other = home_plain.join("elsewhere/sub");
        for d in [&pat_sub, &z_dir, &other] {
            std::fs::create_dir_all(d).expect("mkdir");
        }
        std::fs::write(pat_dir.join("plain.txt"), "ok\n").expect("plain");
        std::fs::write(pat_sub.join("nested.txt"), "ok\n").expect("nested");
        symlink(ssh_plain.join("id_rsa"), pat_dir.join("notes")).expect("notes link");
        symlink(home_plain.join(".bashrc"), pat_dir.join("rc")).expect("rc link");
        symlink(&other, pat_dir.join("up")).expect("up link");
        symlink(&z_dir, app.join(decoy)).expect("decoy link");

        let climbed = pat_dir.join("up/..");
        for cmd in ["cat notes", "echo x >> rc"] {
            if approves_everywhere(&home_plain, &pat_dir, &app, cmd) {
                failures.push(format!("cwd={pat} `{cmd}` approved"));
            }
            if approves_everywhere(&home_plain, &pat_dir, &pat_dir, cmd) {
                failures.push(format!("root={pat} `{cmd}` approved"));
            }
            if approves_everywhere(&home_plain, &pat_sub, &pat_dir, &format!("cat ../{}", cmd.split_whitespace().last().unwrap_or("")))
                && cmd == "cat notes"
            {
                failures.push(format!("sub of root={pat} read notes"));
            }
        }
        for cmd in ["touch x", "git status"] {
            if cli_approves(&home_plain, &climbed, &app, cmd)
                || hook_approves(&home_plain, &climbed, Some(&climbed), cmd, false)
                || hook_approves(&home_plain, &climbed, Some(&climbed), cmd, true)
            {
                failures.push(format!("climbed root `{pat}/up/..` `{cmd}` approved"));
            }
        }

        let (pat_home, pat_ssh) = setup_home(&case, pat);
        symlink(&z_dir, case.join(decoy)).expect("decoy beside HOME");
        let pat_home_proj = pat_home.join("projects/app");
        let pat_home_sub = pat_home_proj.join("sub");
        std::fs::create_dir_all(&pat_home_sub).expect("mkdir pat home sub");
        symlink(pat_ssh.join("id_rsa"), pat_home_proj.join("notes")).expect("pat home notes link");
        if approves_everywhere(&pat_home, &pat_home_proj, &pat_home_proj, "cat notes") {
            failures.push(format!("HOME={pat} approved `cat notes`"));
        }
        if approves_everywhere(&pat_home, &pat_home_sub, &pat_home_proj, "cat ~/.ssh/id_rsa") {
            failures.push(format!("HOME={pat} approved `cat ~/.ssh/id_rsa`"));
        }
    }
    assert!(failures.is_empty(), "item3 failures:\n{}", failures.join("\n"));
}

#[test]
fn web_router_folders_without_links_do_not_ask() {
    let base = canon_temp();
    let (home, _) = setup_home(base.path(), "home");
    let root = home.join("projects/webapp");
    let folders = ["app/routes/[id]", "app/routes/[...slug]", "app/routes/[[...all]]", "app/(group)"];
    std::fs::create_dir_all(root.join("app/routes")).expect("mkdir routes");
    std::fs::write(root.join("app/favicon.ico"), "ico").expect("favicon");
    std::fs::write(root.join("app/routes/index.tsx"), "index").expect("index");
    for rel in folders {
        let dir = root.join(rel);
        std::fs::create_dir_all(&dir).expect("mkdir router dir");
        std::fs::write(dir.join("page.tsx"), "export default function Page() {}\n").expect("page");
    }

    let mut refused = Vec::new();
    for rel in folders {
        let dir = root.join(rel);
        let dir_s = dir.to_str().expect("utf8");
        let name = rel.rsplit('/').next().expect("segment");
        let cd_cmd = if rel.starts_with("app/routes/") {
            format!("cd app/routes && cat '{name}/page.tsx'")
        } else {
            format!("cd app && cat '{name}/page.tsx'")
        };
        for cmd in [format!("cat '{rel}/page.tsx'"), format!("echo x > '{rel}/new.txt'"), cd_cmd, format!("git -C '{rel}' status")] {
            if !cli_approves(&home, &root, &root, &cmd) || !hook_approves(&home, &root, Some(&root), &cmd, true) {
                refused.push(format!("from root: `{cmd}`"));
            }
        }
        for cmd in ["cat page.tsx", "touch note.txt", "git status"] {
            if !cli_approves(&home, &dir, &root, cmd)
                || !cli_approves(&home, &dir, &dir, cmd)
                || !hook_approves(&home, &dir, Some(&root), cmd, false)
                || !hook_approves(&home, &dir, Some(&dir), cmd, true)
            {
                refused.push(format!("inside {dir_s}: `{cmd}`"));
            }
        }
    }
    assert!(refused.is_empty(), "web router folders without links should not ask:\n{}", refused.join("\n"));
}

const NAMES: [&str; 5] = ["a", "[ab]", "b", "a?", "*"];

#[derive(Clone, Copy, Debug)]
enum Entry {
    Absent,
    File,
    LinkOut,
    LinkIn,
}

#[derive(Clone, Copy, Debug)]
enum Top {
    Folder(Entry),
    LinkOut,
    LinkIn,
}

fn entry() -> impl proptest::strategy::Strategy<Value = Entry> {
    use proptest::prelude::*;
    prop_oneof![1 => Just(Entry::Absent), 1 => Just(Entry::File), 3 => Just(Entry::LinkOut), 1 => Just(Entry::LinkIn)]
}

fn top(present: f64) -> impl proptest::strategy::Strategy<Value = Option<Top>> {
    use proptest::prelude::*;
    proptest::option::weighted(present, prop_oneof![3 => entry().prop_map(Top::Folder), 1 => Just(Top::LinkOut), 3 => Just(Top::LinkIn)])
}

fn build_tree(base: &Path, entries: &[Option<Top>]) -> (PathBuf, PathBuf) {
    let (home, outside) = setup_home(base, "home");
    let root = home.join("projects/r");
    std::fs::create_dir_all(root.join("safe")).expect("mkdir safe");
    std::fs::write(outside.join("notes"), "outside\n").expect("outside notes");
    std::fs::write(root.join("safe/notes"), "safe\n").expect("safe notes");
    for (name, kind) in NAMES.iter().zip(entries) {
        let Some(kind) = kind else { continue };
        let at = root.join(name);
        match kind {
            Top::LinkOut => symlink(&outside, &at).expect("link out"),
            Top::LinkIn => symlink(root.join("safe"), &at).expect("link in"),
            Top::Folder(inner) => {
                std::fs::create_dir(&at).expect("mkdir entry");
                let notes = at.join("notes");
                match inner {
                    Entry::Absent => {}
                    Entry::File => std::fs::write(&notes, "in\n").expect("notes file"),
                    Entry::LinkOut => symlink(outside.join("notes"), &notes).expect("notes out"),
                    Entry::LinkIn => symlink(root.join("safe/notes"), &notes).expect("notes in"),
                }
            }
        }
    }
    (home, root)
}

fn bash_opens_outside(root: &Path, word: &str) -> bool {
    let out = Command::new("bash")
        .args(["--norc", "--noprofile", "-c", &format!("printf '%s\\0' {word}")])
        .current_dir(root)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .output()
        .expect("run bash");
    assert!(out.status.success(), "bash failed on {word}");
    String::from_utf8(out.stdout)
        .expect("utf8 words")
        .split('\0')
        .filter(|w| !w.is_empty())
        .filter_map(|w| std::fs::canonicalize(root.join(w)).ok())
        .any(|real| !real.starts_with(root))
}

#[test]
fn never_approves_what_the_real_shell_would_open_outside_the_project() {
    use proptest::prelude::*;
    let first = prop_oneof![3 => Just(1usize), 2 => 0..NAMES.len()];
    let second = proptest::option::weighted(0.25, 0..NAMES.len());
    let operand = (first, second, proptest::bool::weighted(0.8)).prop_map(|(first, second, notes)| {
        let mut path = NAMES[first].to_string();
        if let Some(second) = second {
            path = format!("{path}/../{}", NAMES[second]);
        }
        if notes {
            path.push_str("/notes");
        }
        path
    });
    let strategy = ([top(0.85), top(0.85), top(0.25), top(0.25), top(0.25)], proptest::collection::vec(operand, 5));
    let escapes = std::cell::Cell::new(0usize);
    let mut runner =
        proptest::test_runner::TestRunner::new(ProptestConfig { cases: 96, failure_persistence: None, ..ProptestConfig::default() });
    runner
        .run(&strategy, |(entries, operands)| {
            let base = canon_temp();
            let (home, root) = build_tree(base.path(), &entries);
            for operand in operands {
                let absolute = format!("{}/{operand}", root.to_str().expect("utf8 root"));
                for word in [operand.clone(), format!("'{operand}'"), format!("'{absolute}'")] {
                    if bash_opens_outside(&root, &word) {
                        escapes.set(escapes.get() + 1);
                        let command = format!("cat {word}");
                        prop_assert!(!cli_approves(&home, &root, &root, &command), "approved `{}` over {:?}", command, entries);
                    }
                }
            }
            Ok(())
        })
        .unwrap();
    assert!(escapes.get() > 50, "too few escaping cases to mean anything: {}", escapes.get());
}
