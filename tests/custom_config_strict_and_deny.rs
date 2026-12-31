#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use sha2::{Digest, Sha256};

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

struct Output {
    ok: bool,
    stdout: String,
    stderr: String,
}

fn run_cli(home: &Path, cwd: &Path, args: &[&str]) -> Output {
    let out = Command::new(env!("CARGO_BIN_EXE_safe-chains"))
        .env_clear()
        .env("HOME", home)
        .env("PATH", "/usr/bin:/bin")
        .current_dir(cwd)
        .args(args)
        .output()
        .expect("run safe-chains");
    Output {
        ok: out.status.success(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

fn run_hook(home: &Path, cwd: &Path, target: &str, extra_args: &[&str], payload: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_safe-chains"))
        .env_clear()
        .env("HOME", home)
        .env("PATH", "/usr/bin:/bin")
        .current_dir(cwd)
        .arg("hook")
        .arg(target)
        .args(extra_args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn safe-chains hook");
    child.stdin.take().expect("stdin").write_all(payload.as_bytes()).expect("write payload");
    let out = child.wait_with_output().expect("wait");
    Output {
        ok: out.status.success(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

struct TestDir {
    _keep: Option<tempfile::TempDir>,
    path: std::path::PathBuf,
}

impl TestDir {
    fn path(&self) -> &Path {
        &self.path
    }
}

fn setup_homes() -> (TestDir, TestDir) {
    let base = tempfile::tempdir().expect("base tempdir");
    let canon = base.path().canonicalize().expect("canonicalize base tempdir");
    let home = canon.join("home");
    let proj = home.join("projects/app");
    std::fs::create_dir_all(home.join(".config")).expect("mkdir .config");
    std::fs::create_dir_all(proj.join(".git")).expect("mkdir .git");
    (TestDir { _keep: Some(base), path: home }, TestDir { _keep: None, path: proj })
}

fn write_personal(home: &Path, content: &str) {
    std::fs::write(home.join(".config/safe-chains.toml"), content).expect("write personal config");
}

fn write_pinned_project(home: &Path, proj: &Path, project_toml: &str, extra_personal: &str) {
    let proj_file = proj.join(".safe-chains.toml");
    std::fs::write(&proj_file, project_toml).expect("write project config");
    let canon = std::fs::canonicalize(proj).expect("canonicalize proj");
    let hash = sha256_hex(project_toml.as_bytes());
    let personal = format!("{extra_personal}\n[[trusted]]\npath = \"{}\"\nsha256 = \"{hash}\"\n", canon.display());
    write_personal(home, &personal);
}

#[test]
fn personal_config_unknown_keys_are_refused_with_file_key_and_line() {
    let cases: &[(&str, &str, &str)] = &[
        ("top-level typo", "level = \"yolo\"\nlevle = \"reader\"\n", "levle"),
        ("unknown_folder section", "level = \"yolo\"\n[unknown_folder]\nwrite = \"reads\"\n", "write"),
        ("trusted section", "[[trusted]]\npath = \"/tmp\"\nhash = \"abc\"\n", "hash"),
        ("grant section", "[[grant]]\npath = \"/opt/zztest\"\nreads = true\n", "reads"),
        ("command section", "[[command]]\nname = \"zzunk\"\nstandlone = [\"--ok\"]\n", "standlone"),
        ("command.sub section", "[[command]]\nname = \"zzunk\"\n[[command.sub]]\nname = \"run\"\nstandlone = [\"--ok\"]\n", "standlone"),
        (
            "command.sub.sub section",
            "[[command]]\nname = \"zzunk\"\n[[command.sub]]\nname = \"db\"\n[[command.sub.sub]]\nname = \"list\"\nstandlone = [\"--ok\"]\n",
            "standlone",
        ),
        (
            "command.flag section",
            "[[command]]\nname = \"zzunk\"\n[[command.flag]]\nname = \"-d\"\nclassifies = \"decrypt-read\"\nfact = \"f\"\nsource = \"s\"\nextra_key = true\n",
            "extra_key",
        ),
        (
            "command.handler_policy section",
            "[[command]]\nname = \"zzunk\"\nhandler = \"gh\"\n[command.handler_policy.p]\nstandlone = [\"--ok\"]\n",
            "standlone",
        ),
        (
            "command.fallback section",
            "[[command]]\nname = \"zzunk\"\nhandler = \"tilt\"\n[command.fallback]\nstandlone = [\"--ok\"]\n",
            "standlone",
        ),
        (
            "command.wrapper section",
            "[[command]]\nname = \"zzunk\"\n[command.wrapper]\nstandlone = [\"-v\"]\n[[command.sub]]\nname = \"run\"\n",
            "standlone",
        ),
        (
            "command.sub.passthrough section",
            "[[command]]\nname = \"zzunk\"\n[[command.sub]]\nname = \"fmt\"\n[command.sub.passthrough]\nstandlone = [\"--check\"]\n",
            "standlone",
        ),
        (
            "command.path_gate section",
            "[[command]]\nname = \"zzunk\"\nbare = true\n[command.path_gate]\npositionals = \"read\"\n",
            "positionals",
        ),
    ];

    for (label, content, bad_key) in cases {
        let (home, proj) = setup_homes();
        let line_num = content
            .lines()
            .enumerate()
            .find(|(_, l)| l.contains(bad_key))
            .map(|(i, _)| i + 1)
            .expect("bad_key present");
        let full = format!("{content}\n[[command]]\nname = \"zzother\"\nbare = true\n");
        write_personal(home.path(), &full);

        let res = run_cli(home.path(), proj.path(), &["zzother"]);
        assert!(!res.ok, "{label}: bad personal config must not approve zzother");
        assert!(res.stderr.contains("safe-chains.toml"), "{label}: stderr missing file name:\n{}", res.stderr);
        assert!(res.stderr.contains(bad_key), "{label}: stderr missing key `{bad_key}`:\n{}", res.stderr);
        assert!(res.stderr.contains(&format!("line {line_num}")), "{label}: stderr missing `line {line_num}`:\n{}", res.stderr);

        assert!(
            !run_cli(home.path(), proj.path(), &["grep -r TODO /opt/zztest"]).ok,
            "{label}: grant must not apply when personal file has an unknown key"
        );

        let edit_res = run_cli(home.path(), proj.path(), &["config", "grant", "/opt/zzadd", "--read"]);
        assert!(!edit_res.ok, "{label}: config grant must refuse invalid file");
        assert!(
            edit_res.stderr.contains("safe-chains.toml")
                && edit_res.stderr.contains(bad_key)
                && edit_res.stderr.contains(&format!("line {line_num}")),
            "{label}: config grant error missing file/key/line:\n{}",
            edit_res.stderr
        );

        let list_res = run_cli(home.path(), proj.path(), &["config", "list"]);
        assert!(list_res.ok, "{label}: config list failed: {}", list_res.stderr);
        assert!(
            list_res.stdout.contains(bad_key) && list_res.stdout.contains(&format!("line {line_num}")),
            "{label}: config list must report invalid key and line instead of listing rules:\n{}",
            list_res.stdout
        );
    }
}

#[test]
fn personal_unknown_key_disables_all_other_sections_fail_safe() {
    let (home, proj) = setup_homes();
    let outside = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).expect("outside");
    let proj_toml = "[[command]]\nname = \"zzprojcmd\"\nbare = true\n";
    let proj_file = proj.path().join(".safe-chains.toml");
    std::fs::write(&proj_file, proj_toml).expect("write proj");
    let canon = std::fs::canonicalize(proj.path()).expect("canon");
    let hash = sha256_hex(proj_toml.as_bytes());
    let personal = format!(
        "level = \"network-admin\"\n\
         workspace_roots = [\"{}\"]\n\
         [unknown_folder]\nwrites = \"workspace\"\n\
         [[grant]]\npath = \"{}\"\nread = true\nwrite = true\n\
         [[trusted]]\npath = \"{}\"\nsha256 = \"{hash}\"\n\
         bogus_key = true\n",
        outside.path().display(),
        outside.path().display(),
        canon.display(),
    );
    write_personal(home.path(), &personal);

    assert!(!run_cli(home.path(), proj.path(), &["zzprojcmd"]).ok, "trusted pin must not apply when personal file has an unknown key");
    assert!(
        !run_cli(home.path(), proj.path(), &[&format!("tee {}/out.txt", outside.path().display())]).ok,
        "grant must not apply when personal file has an unknown key"
    );
    assert!(
        !run_cli(home.path(), proj.path(), &["--level", "network-admin", "git push origin main"]).ok
            || run_hook(
                home.path(),
                proj.path(),
                "codex",
                &[],
                r#"{"tool_name":"Bash","tool_input":{"command":"git push origin main"},"cwd":"/tmp"}"#,
            )
            .stdout
            .contains("\"deny\""),
        "level = network-admin must not apply when personal file has an unknown key"
    );
    let hook_unknown =
        run_hook(home.path(), proj.path(), "claude", &["--unknown-folder"], r#"{"tool_name":"Bash","tool_input":{"command":"cargo fmt"}}"#);
    assert!(
        !hook_unknown.stdout.contains("\"allow\""),
        "unknown_folder must fail closed to reads when personal file has an unknown key: {}",
        hook_unknown.stdout
    );
}

#[test]
fn project_config_unknown_keys_are_refused_with_file_key_and_line() {
    let cases: &[(&str, &str, &str)] = &[
        ("top-level unknown", "bogus = true\n[[command]]\nname = \"zzp\"\nbare = true\n", "bogus"),
        ("personal-only level", "level = \"yolo\"\n[[command]]\nname = \"zzp\"\nbare = true\n", "level"),
        ("personal-only grant", "[[grant]]\npath = \"/opt/x\"\nread = true\n[[command]]\nname = \"zzp\"\nbare = true\n", "grant"),
        ("personal-only trusted", "[[trusted]]\npath = \"/a\"\nsha256 = \"b\"\n[[command]]\nname = \"zzp\"\nbare = true\n", "trusted"),
        (
            "personal-only unknown_folder",
            "[unknown_folder]\nwrites = \"reads\"\n[[command]]\nname = \"zzp\"\nbare = true\n",
            "unknown_folder",
        ),
        ("command unknown key", "[[command]]\nname = \"zzp\"\nstandlone = [\"--ok\"]\n", "standlone"),
        ("sub unknown key", "[[command]]\nname = \"zzp\"\n[[command.sub]]\nname = \"run\"\nstandlone = [\"--ok\"]\n", "standlone"),
        ("path_gate unknown key", "[[command]]\nname = \"zzp\"\nbare = true\n[command.path_gate]\npositionals = \"read\"\n", "positionals"),
    ];

    for (label, content, bad_key) in cases {
        let (home, proj) = setup_homes();
        let line_num = content
            .lines()
            .enumerate()
            .find(|(_, l)| l.contains(bad_key))
            .map(|(i, _)| i + 1)
            .expect("bad_key present");
        write_pinned_project(home.path(), proj.path(), content, "");

        let res = run_cli(home.path(), proj.path(), &["zzp"]);
        assert!(!res.ok, "{label}: bad project config must not approve zzp");
        assert!(res.stderr.contains(".safe-chains.toml"), "{label}: stderr missing `.safe-chains.toml`:\n{}", res.stderr);
        assert!(res.stderr.contains(bad_key), "{label}: stderr missing key `{bad_key}`:\n{}", res.stderr);
        assert!(res.stderr.contains(&format!("line {line_num}")), "{label}: stderr missing `line {line_num}`:\n{}", res.stderr);
        assert!(res.stderr.contains("Warning: ignoring `"), "{label}: stderr missing warning:\n{}", res.stderr);
        assert!(!res.stderr.contains("ignoring rejected project config"), "{label}: {}", res.stderr);

        let trust = run_cli(home.path(), proj.path(), &["trust", "."]);
        assert!(!trust.ok, "{label}: trust must refuse the project config: {}", trust.stdout);
        assert!(trust.stderr.contains("safe-chains trust:"), "{label}: {}", trust.stderr);
        assert!(trust.stderr.contains("refusing"), "{label}: {}", trust.stderr);
        assert!(trust.stderr.contains(bad_key), "{label}: trust missing key `{bad_key}`:\n{}", trust.stderr);
        assert!(trust.stderr.contains(&format!("line {line_num}")), "{label}: trust missing line:\n{}", trust.stderr);

        let list_res = run_cli(home.path(), proj.path(), &["config", "list"]);
        assert!(!list_res.ok, "{label}: config list must refuse the project config: {}", list_res.stdout);
        assert!(
            list_res.stdout.contains(bad_key) && list_res.stdout.contains(&format!("line {line_num}")),
            "{label}: config list must report project config error:\n{}",
            list_res.stdout
        );
        assert!(list_res.stdout.contains("ignored:"), "{label}: {}", list_res.stdout);
        assert!(!list_res.stdout.contains("refused:"), "{label}: {}", list_res.stdout);

        let suggest_res = run_cli(home.path(), proj.path(), &["--suggest", "zzother"]);
        assert!(!suggest_res.ok, "{label}: --suggest must refuse project config with unknown key");
        assert!(
            suggest_res.stderr.contains(".safe-chains.toml")
                && suggest_res.stderr.contains(bad_key)
                && suggest_res.stderr.contains(&format!("line {line_num}")),
            "{label}: --suggest stderr missing file/key/line:\n{}",
            suggest_res.stderr
        );
    }
}

#[test]
fn subcommand_deny_true_blocks_only_that_subcommand() {
    let (home, proj) = setup_homes();
    let cfg = r#"
[[command]]
name = "zzmytool"
bare = true

[[command.sub]]
name = "status"
level = "SafeRead"

[[command.sub]]
name = "delete"
deny = true
"#;
    write_personal(home.path(), cfg);

    assert!(run_cli(home.path(), proj.path(), &["zzmytool"]).ok, "bare zzmytool must be approved");
    assert!(run_cli(home.path(), proj.path(), &["zzmytool status"]).ok, "zzmytool status must be approved");
    assert!(!run_cli(home.path(), proj.path(), &["zzmytool delete"]).ok, "zzmytool delete must be denied");
    assert!(!run_cli(home.path(), proj.path(), &["zzmytool delete --force foo"]).ok);

    let hook = run_hook(home.path(), proj.path(), "claude", &[], r#"{"tool_name":"Bash","tool_input":{"command":"zzmytool delete"}}"#);
    assert!(!hook.stdout.contains("\"allow\""), "claude hook must ask for denied subcommand: {}", hook.stdout);
}

#[test]
fn subcommand_deny_true_works_on_nested_subs_and_first_arg_globs() {
    let (home, proj) = setup_homes();
    let cfg = r#"
[[command]]
name = "zzmytool"
bare = true
first_arg = ["get-*"]

[[command.sub]]
name = "get-secret"
deny = true

[[command.sub]]
name = "db"
nested_bare = true

[[command.sub.sub]]
name = "status"
level = "SafeRead"

[[command.sub.sub]]
name = "drop"
deny = true
"#;
    write_personal(home.path(), cfg);

    assert!(run_cli(home.path(), proj.path(), &["zzmytool"]).ok);
    assert!(run_cli(home.path(), proj.path(), &["zzmytool get-users"]).ok);
    assert!(!run_cli(home.path(), proj.path(), &["zzmytool get-secret"]).ok);
    assert!(run_cli(home.path(), proj.path(), &["zzmytool db"]).ok);
    assert!(run_cli(home.path(), proj.path(), &["zzmytool db status"]).ok);
    assert!(!run_cli(home.path(), proj.path(), &["zzmytool db drop"]).ok);
}

#[test]
fn subcommand_deny_true_wins_across_personal_and_project_files_in_both_directions() {
    let (home, proj) = setup_homes();
    let personal_deny = r#"
[[command]]
name = "zzmytool"
[[command.sub]]
name = "delete"
deny = true
"#;
    let project_approve = r#"
[[command]]
name = "zzmytool"
bare = true
[[command.sub]]
name = "status"
level = "SafeRead"
[[command.sub]]
name = "delete"
level = "SafeWrite"
"#;
    write_pinned_project(home.path(), proj.path(), project_approve, personal_deny);
    assert!(run_cli(home.path(), proj.path(), &["zzmytool"]).ok);
    assert!(run_cli(home.path(), proj.path(), &["zzmytool status"]).ok);
    assert!(!run_cli(home.path(), proj.path(), &["zzmytool delete"]).ok, "personal deny must beat project approval");

    let (home2, proj2) = setup_homes();
    let personal_approve = r#"
[[command]]
name = "zzmytool"
bare = true
[[command.sub]]
name = "status"
level = "SafeRead"
[[command.sub]]
name = "delete"
level = "SafeWrite"
"#;
    let project_deny = r#"
[[command]]
name = "zzmytool"
[[command.sub]]
name = "delete"
deny = true
"#;
    write_pinned_project(home2.path(), proj2.path(), project_deny, personal_approve);
    assert!(run_cli(home2.path(), proj2.path(), &["zzmytool"]).ok, "personal bare approval must survive deny-only project override");
    assert!(run_cli(home2.path(), proj2.path(), &["zzmytool status"]).ok, "personal sub approval must survive deny-only project override");
    assert!(!run_cli(home2.path(), proj2.path(), &["zzmytool delete"]).ok, "project deny must beat personal approval");
}

#[test]
fn subcommand_deny_true_wins_over_builtin_rules_and_claude_allow_rules() {
    let (home, proj) = setup_homes();
    std::fs::create_dir_all(home.path().join(".claude")).expect("mkdir .claude");
    std::fs::write(home.path().join(".claude/settings.json"), r#"{"permissions":{"allow":["Bash(zzmytool:*)","Bash(git status:*)"]}}"#)
        .expect("write settings.json");

    let cfg = r#"
[[command]]
name = "zzmytool"
bare = true
[[command.sub]]
name = "delete"
deny = true

[[command]]
name = "git"
[[command.sub]]
name = "status"
deny = true

[[command]]
name = "git"
[[command.sub]]
name = "push"
deny = true

[[command]]
name = "gh"
[[command.sub]]
name = "pr"
[[command.sub.sub]]
name = "list"
deny = true
"#;
    write_personal(home.path(), cfg);

    assert!(run_cli(home.path(), proj.path(), &["zzmytool"]).ok);
    assert!(!run_cli(home.path(), proj.path(), &["zzmytool delete"]).ok, "deny = true must beat Claude allow rule");
    assert!(!run_cli(home.path(), proj.path(), &["git status"]).ok, "deny = true must beat built-in git status");
    assert!(!run_cli(home.path(), proj.path(), &["git -C . status"]).ok, "deny = true must catch git status after -C");
    assert!(!run_cli(home.path(), proj.path(), &["git -c diff.noprefix=false status"]).ok, "deny = true must catch git status after -c");
    assert!(
        !run_cli(home.path(), proj.path(), &["git -c diff.noprefix=false -C . status"]).ok,
        "deny = true must catch git status after -c and -C"
    );
    assert!(run_cli(home.path(), proj.path(), &["git log -n 1"]).ok, "sibling built-in git log must stay approved");
    assert!(
        !run_cli(home.path(), proj.path(), &["--level", "network-admin", "git push origin main"]).ok,
        "deny = true must beat engine-resolved git push at network-admin"
    );
    assert!(!run_cli(home.path(), proj.path(), &["gh pr list"]).ok, "deny = true must beat built-in handler gh pr list");
    assert!(run_cli(home.path(), proj.path(), &["gh issue list"]).ok, "sibling gh issue list must stay approved");
}

#[test]
fn subcommand_deny_true_beats_claude_wildcard_over_git_c_eval_safe_and_level_only_siblings() {
    let (home, proj) = setup_homes();
    std::fs::create_dir_all(home.path().join(".claude")).expect("mkdir .claude");
    std::fs::write(home.path().join(".claude/settings.json"), r#"{"permissions":{"allow":["Bash(git:*)"]}}"#).expect("write settings.json");

    let personal = r#"
[[command]]
name = "git"
[[command.sub]]
name = "status"
deny = true
[[command.sub]]
name = "push"
deny = true

[[command]]
name = "gh"
[[command.sub]]
name = "completion"
deny = true
"#;
    let project_with_level_only_sibling = r#"
[[command]]
name = "zzlevelonly"
[[command.sub]]
name = "status"
level = "SafeRead"
[[command.sub]]
name = "delete"
deny = true
"#;
    write_pinned_project(home.path(), proj.path(), project_with_level_only_sibling, personal);

    assert!(
        !run_cli(home.path(), proj.path(), &["git -c diff.noprefix=false status"]).ok,
        "deny = true must beat Bash(git:*) even across git -c"
    );
    assert!(
        !run_cli(home.path(), proj.path(), &["--level", "network-admin", "git -c diff.noprefix=false push origin main"]).ok,
        "deny = true must beat engine-resolved git push even across git -c"
    );
    assert!(
        !run_cli(home.path(), proj.path(), &[r#"eval "$(gh completion bash)""#]).ok,
        "deny = true must beat eval_safe on gh completion"
    );
    assert!(run_cli(home.path(), proj.path(), &["zzlevelonly status"]).ok, "sibling sub with level-only approval must still be loaded");
    assert!(!run_cli(home.path(), proj.path(), &["zzlevelonly delete"]).ok, "deny = true sub must stay denied");
}
