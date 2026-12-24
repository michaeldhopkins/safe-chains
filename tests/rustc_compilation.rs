//! Integration and property tests for `rustc` compilation and `repository_roots` refusal messaging.

#[path = "support/isolate_home.rs"]
mod isolate_home;

#[path = "support/hooks.rs"]
mod hooks;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use proptest::prelude::*;
use safe_chains::{command_verdict, command_verdict_ceilinged, level_ceiling, pathctx};

fn grok_envelope(cwd: &Path, workspace_root: &Path, command: &str) -> String {
    let raw = include_str!("fixtures/grok/1.0.62/default.envelope.json");
    let mut json: serde_json::Value = serde_json::from_str(raw).expect("fixture parses");
    let cwd_str = cwd.to_str().expect("utf8 cwd");
    let root_str = workspace_root.to_str().expect("utf8 root");
    json["cwd"] = serde_json::Value::String(cwd_str.to_string());
    json["workspaceRoot"] = serde_json::Value::String(root_str.to_string());
    json["toolInput"]["command"] = serde_json::Value::String(command.to_string());
    json["tool_input"]["command"] = serde_json::Value::String(command.to_string());
    json.to_string()
}

fn hook_grok(args: &[&str], home: &Path, cwd: &Path, workspace_root: &Path, command: &str) -> serde_json::Value {
    let payload = grok_envelope(cwd, workspace_root, command);
    let (stdout, _stderr, _code) = hooks::run_hook_in(args, &payload, None, Some(home));
    serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("invalid grok reply `{stdout}` for `{command}`: {e}"))
}

fn grok_decision(reply: &serde_json::Value) -> &str {
    reply["decision"].as_str().unwrap_or("")
}

fn grok_reason(reply: &serde_json::Value) -> &str {
    reply["reason"]
        .as_str()
        .or_else(|| reply["hookSpecificOutput"]["permissionDecisionReason"].as_str())
        .unwrap_or("")
}

fn make_temp_home() -> (tempfile::TempDir, PathBuf) {
    let dir = hooks::canonical_tempdir();
    let home = dir.path().join("home");
    std::fs::create_dir_all(home.join(".config")).expect("create .config");
    std::fs::create_dir_all(home.join(".ssh")).expect("create .ssh");
    std::fs::write(home.join(".ssh/id_rsa"), "fixture").expect("write ssh fixture");
    let canon = std::fs::canonicalize(&home).expect("canonicalize home");
    let folded = canon
        .to_str()
        .and_then(|s| s.strip_prefix("/private"))
        .filter(|rest| rest.starts_with("/var/") || rest.starts_with("/tmp/") || rest.starts_with("/etc/"))
        .map_or_else(|| canon.clone(), PathBuf::from);
    (dir, folded)
}

#[cfg(unix)]
fn make_symlink(target: &Path, link: &Path) {
    std::os::unix::fs::symlink(target, link).expect("create symlink");
}

#[test]
fn repository_roots_writes_refuse_without_claiming_outside_working_directory() {
    let (_tmp, home) = make_temp_home();
    let state_runs = home.join(".local/state/runs");
    let copy = state_runs.join("copy-1");
    let outside = home.join("outside");
    std::fs::create_dir_all(&copy).expect("create empty copy");
    std::fs::create_dir_all(&outside).expect("create outside");
    make_symlink(&outside, &copy.join("link_out"));
    std::fs::write(home.join(".config/safe-chains.toml"), format!("repository_roots = [\"{}\"]\n", state_runs.display()))
        .expect("write config");

    for hook_args in [&["hook", "grok"][..], &["hook", "grok", "--sandboxed"][..]] {
        for command in ["touch .scratch/x", "cp a .scratch/x", "rustc -o .scratch/x x.rs"] {
            let reply = hook_grok(hook_args, &home, &copy, &copy, command);
            assert_eq!(grok_decision(&reply), "deny", "{hook_args:?} should refuse `{command}`: {reply}");
            let reason = grok_reason(&reply);
            assert!(!reason.contains("outside the working directory"), "{hook_args:?} `{command}` gave false reason: {reason}");
            assert!(
                reason.contains("a folder safe-chains does not know as a project"),
                "{hook_args:?} `{command}` missing project reason: {reason}"
            );
            assert!(reason.contains(".scratch/x"), "{hook_args:?} `{command}` missing operand path: {reason}");
            assert!(reason.contains(copy.to_str().expect("utf8")), "{hook_args:?} `{command}` missing cwd: {reason}");
            assert!(reason.contains("safe-chains.toml"), "{hook_args:?} `{command}` missing config remedy: {reason}");
        }

        for outside_cmd in ["touch ../../x", "cp a ../../x", "rustc -o ../../x x.rs", "touch link_out/x", "rustc -o link_out/x x.rs"] {
            let reply = hook_grok(hook_args, &home, &copy, &copy, outside_cmd);
            assert_eq!(grok_decision(&reply), "deny", "{hook_args:?} should refuse `{outside_cmd}`: {reply}");
            let reason = grok_reason(&reply);
            assert!(
                reason.contains("outside the working directory"),
                "{hook_args:?} `{outside_cmd}` really leaves cwd and should say outside: {reason}"
            );
        }
    }

    std::fs::create_dir_all(copy.join(".git")).expect("create .git");
    let vcs_sandboxed = hook_grok(&["hook", "grok", "--sandboxed"], &home, &copy, &copy, "git status");
    assert_eq!(grok_decision(&vcs_sandboxed), "allow", "sandboxed repository_roots keeps VCS reads: {vcs_sandboxed}");
    let vcs_unsandboxed = hook_grok(&["hook", "grok"], &home, &copy, &copy, "git status");
    assert_eq!(grok_decision(&vcs_unsandboxed), "deny", "unsandboxed hook grok must still refuse ungranted repo: {vcs_unsandboxed}");
}

#[test]
fn workspace_roots_allows_direct_child_writes_while_protecting_boundaries() {
    let (_tmp, home) = make_temp_home();
    let state_runs = home.join(".local/state/runs");
    let copy = state_runs.join("copy-1");
    let outside = home.join("outside");
    std::fs::create_dir_all(&copy).expect("create copy");
    std::fs::create_dir_all(&outside).expect("create outside");
    make_symlink(&outside, &copy.join("link_out"));
    std::fs::write(home.join(".config/safe-chains.toml"), format!("workspace_roots = [\"{}\"]\n", state_runs.display()))
        .expect("write config");

    for command in ["touch .scratch/x", "cp a .scratch/x", "rustc -o .scratch/x x.rs"] {
        let reply = hook_grok(&["hook", "grok"], &home, &copy, &copy, command);
        assert_eq!(grok_decision(&reply), "allow", "`{command}` should allow under workspace_roots: {reply}");
    }

    for command in ["touch x", "rustc -o x x.rs"] {
        let reply = hook_grok(&["hook", "grok"], &home, &state_runs, &state_runs, command);
        assert_eq!(grok_decision(&reply), "deny", "root itself must stay protected for `{command}`: {reply}");
    }

    for command in [
        "touch ../../x", "rustc -o ../../x x.rs", "touch link_out/x", "rustc -o link_out/x x.rs", "touch .git/hooks/pre-commit",
        "rustc -o .git/hooks/pre-commit x.rs", "rustc -o .jj/repo/config.toml x.rs", "rustc -o ~/.claude/settings.json x.rs",
        "rustc -o ~/.config/safe-chains.toml x.rs",
    ] {
        let reply = hook_grok(&["hook", "grok"], &home, &copy, &copy, command);
        assert_eq!(grok_decision(&reply), "deny", "boundary `{command}` must stay refused: {reply}");
    }
}

#[test]
fn rustc_hook_allows_repository_writes_and_refuses_escapes_and_dangerous_flags() {
    let (_tmp, home) = make_temp_home();
    let repo = home.join("projects/repo");
    let outside = home.join("outside");
    let ssh = home.join(".ssh");
    std::fs::create_dir_all(repo.join(".git")).expect("create repo");
    std::fs::create_dir_all(&outside).expect("create outside");
    make_symlink(&outside, &repo.join("link_out"));
    make_symlink(&ssh, &repo.join("link_ssh"));

    let allowed = [
        "rustc -o .scratch/x x.rs",
        "rustc -o x x.rs",
        "rustc --out-dir target x.rs",
        "rustc -o.scratch/x x.rs",
        "rustc -ox x.rs",
        "rustc --out-dir=target x.rs",
        "rustc --emit=metadata=foo.rmeta x.rs",
        "rustc --emit metadata=foo.rmeta x.rs",
        "rustc --emit=asm=a.s,obj=b.o x.rs",
        "rustc --emit asm=a.s,obj=b.o x.rs",
        "rustc -o missing_sub/deep/x x.rs",
        "rustc --out-dir missing_out x.rs",
        "rustc --emit=obj=missing_dir/x.o x.rs",
        "rustc +nightly -o x x.rs",
        "rustc +nightly --edition 2024 --crate-type lib,rlib --crate-name demo -O -g -D warnings -C opt-level=3 -o x x.rs",
        "rustc --edition=2024 -Dwarnings -Copt-level=3 --out-dir=target x.rs",
        "rustc x.rs",
        "rustc --version",
        "rustc +nightly --version",
        "rustc --help -v",
    ];
    for command in allowed {
        let reply = hook_grok(&["hook", "grok"], &home, &repo, &repo, command);
        assert_eq!(grok_decision(&reply), "allow", "`{command}` should allow in repo: {reply}");
    }

    let refused = [
        "rustc",
        "rustc -o out.bin",
        "rustc +nightly -o out.bin",
        "rustc -o ../../x x.rs",
        "rustc -o../../x x.rs",
        "rustc --out-dir ../../x x.rs",
        "rustc --out-dir=../../x x.rs",
        "rustc --emit=metadata=../../x.rmeta x.rs",
        "rustc --emit metadata=../../x.rmeta x.rs",
        "rustc --emit=asm=a.s,obj=../../x.o x.rs",
        "rustc -o link_out/x x.rs",
        "rustc -olink_out/x x.rs",
        "rustc --out-dir link_out x.rs",
        "rustc --out-dir=link_out/sub x.rs",
        "rustc --emit=obj=link_out/x.o x.rs",
        "rustc -o .git/hooks/pre-commit x.rs",
        "rustc --out-dir .jj/repo x.rs",
        "rustc --emit=link=.envrc x.rs",
        "rustc -o ~/.ssh/authorized_keys x.rs",
        "rustc -o x ~/.ssh/id_rsa",
        "rustc -o x link_ssh/id_rsa",
        "rustc -C linker=/tmp/evil x.rs",
        "rustc -C link-arg=-fuse-ld=/tmp/evil x.rs",
        "rustc -Clinker=/tmp/evil x.rs",
        "rustc -Clinker /tmp/evil x.rs",
        "rustc --codegen linker=/tmp/evil x.rs",
        "rustc --codegen=opt-level=2 x.rs",
        "rustc --codegen opt-level=2 x.rs",
        "rustc -Z macro-backtrace x.rs",
        "rustc -Zunpretty=expanded x.rs",
        "rustc --extern proc=/tmp/libproc.dylib x.rs",
        "rustc --extern=proc=/tmp/libproc.dylib x.rs",
        "rustc --extern foo x.rs",
        "rustc -L /tmp/deps x.rs",
        "rustc -Ldependency=/tmp/deps x.rs",
        "rustc -L/tmp/deps x.rs",
        "rustc -l dylib=foo x.rs",
        "rustc @argfile",
        "rustc x.rs @argfile",
        "rustc --sysroot /tmp/sys x.rs",
        "rustc --sysroot=/tmp/sys x.rs",
        "rustc --print sysroot",
        "rustc --print cfg=/etc/passwd x.rs",
        "rustc --unknown-flag x.rs",
        "RUSTC_WRAPPER=/tmp/evil rustc -o x x.rs",
        "RUSTC_WORKSPACE_WRAPPER=/tmp/evil rustc -o x x.rs",
        "CARGO_BUILD_RUSTC_WRAPPER=/tmp/evil rustc -o x x.rs",
        "RUSTC=/tmp/evil rustc -o x x.rs",
        "CARGO_BUILD_RUSTC=/tmp/evil rustc -o x x.rs",
        "RUSTFLAGS='-C linker=/tmp/evil' rustc -o x x.rs",
    ];
    for command in refused {
        let reply = hook_grok(&["hook", "grok"], &home, &repo, &repo, command);
        assert_eq!(grok_decision(&reply), "deny", "`{command}` must stay refused: {reply}");
    }
}

#[test]
fn compiling_does_not_approve_running_the_output() {
    let home = isolate_home::home();
    let repo = home.join("projects/repo");
    std::fs::create_dir_all(repo.join(".git")).expect("create repo");
    let repo_str = repo.to_str().expect("utf8 repo").to_string();

    {
        let _ctx = pathctx::enter(pathctx::PathCtx::new(
            Some(repo_str.clone()),
            pathctx::Root::Known(repo_str.clone()),
            None,
        ));
        let (threshold, editor) = level_ceiling("editor").expect("editor level");
        assert!(command_verdict_ceilinged("rustc -o x x.rs", threshold, editor).is_allowed());
        assert!(!command_verdict_ceilinged("./x", threshold, editor).is_allowed());
        assert!(!command_verdict_ceilinged("rustc -o x x.rs && ./x", threshold, editor).is_allowed());
        assert_eq!(command_verdict("rustc -o x x.rs && ./x"), command_verdict("./x"));
        assert!(!command_verdict("rustc -o .scratch/x x.rs && /tmp/x").is_allowed());
        assert!(!command_verdict("rustc -o x x.rs && ../../x").is_allowed());
    }

    let out = Command::new(hooks::binary())
        .args(["--root", &repo_str, "--level", "editor", "rustc -o x x.rs && ./x"])
        .env("HOME", home)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("run safe-chains");
    assert!(!out.success(), "editor ceiling must refuse executing compiled output");
}

proptest! {
    #[test]
    fn equal_flag_spellings_agree_on_verdict(
        path in prop::sample::select(vec![
            "x", ".scratch/x", "missing_sub/out", "../../x", "/etc/x", "~/.ssh/authorized_keys", ".git/hooks/pre-commit", ".envrc",
        ]),
        kind in prop::sample::select(vec!["asm", "dep-info", "link", "llvm-bc", "llvm-ir", "metadata", "mir", "obj"]),
        tc in prop::sample::select(vec!["", "+nightly ", "+1.99.1 "]),
        codegen in prop::sample::select(vec!["opt-level=3", "debuginfo=2", "strip=symbols", "linker=/tmp/evil", "link-arg=-v"]),
        lint_flag in prop::sample::select(vec![("D", "--deny"), ("W", "--warn"), ("A", "--allow"), ("F", "--forbid")]),
        edition in prop::sample::select(vec!["2015", "2018", "2021", "2024"]),
    ) {
        let repo = isolate_home::home().join("projects/repo-prop");
        std::fs::create_dir_all(repo.join(".git")).expect("create repo");
        let repo_str = repo.to_str().expect("utf8 repo").to_string();
        let _ctx = pathctx::enter(pathctx::PathCtx::new(
            Some(repo_str.clone()),
            pathctx::Root::Known(repo_str),
            None,
        ));

        let out_sp = command_verdict(&format!("rustc {tc}-o {path} x.rs"));
        let out_gl = command_verdict(&format!("rustc {tc}-o{path} x.rs"));
        let is_safe_dest = matches!(path, "x" | ".scratch/x" | "missing_sub/out");
        prop_assert_eq!(out_sp.is_allowed(), is_safe_dest, "unexpected verdict for `-o {}`: {:?}", path, out_sp);
        prop_assert_eq!(out_sp, out_gl, "-o spellings diverged for `{}`", path);

        let dir_sp = command_verdict(&format!("rustc {tc}--out-dir {path} x.rs"));
        let dir_eq = command_verdict(&format!("rustc {tc}--out-dir={path} x.rs"));
        prop_assert_eq!(dir_sp, dir_eq, "--out-dir spellings diverged for `{}`", path);

        let emit_sp = command_verdict(&format!("rustc {tc}--emit {kind}={path} x.rs"));
        let emit_eq = command_verdict(&format!("rustc {tc}--emit={kind}={path} x.rs"));
        prop_assert_eq!(emit_sp, emit_eq, "--emit spellings diverged for `{}={}`", kind, path);
        prop_assert_eq!(out_sp, emit_eq, "-o and --emit=kind=path diverged for `{}`", path);

        let cg_sp = command_verdict(&format!("rustc {tc}-C {codegen} -o x x.rs"));
        let cg_gl = command_verdict(&format!("rustc {tc}-C{codegen} -o x x.rs"));
        let is_safe_cg = !codegen.starts_with("link");
        prop_assert_eq!(cg_sp.is_allowed(), is_safe_cg, "unexpected verdict for `-C {}`: {:?}", codegen, cg_sp);
        prop_assert_eq!(cg_sp, cg_gl, "-C spellings diverged for `{}`", codegen);

        let (short_l, long_l) = lint_flag;
        let l_sp = command_verdict(&format!("rustc {tc}-{short_l} warnings x.rs"));
        let l_gl = command_verdict(&format!("rustc {tc}-{short_l}warnings x.rs"));
        let l_lg = command_verdict(&format!("rustc {tc}{long_l} warnings x.rs"));
        let l_eq = command_verdict(&format!("rustc {tc}{long_l}=warnings x.rs"));
        prop_assert_eq!(l_sp, l_gl);
        prop_assert_eq!(l_sp, l_lg);
        prop_assert_eq!(l_sp, l_eq);

        let ed_sp = command_verdict(&format!("rustc {tc}--edition {edition} x.rs"));
        let ed_eq = command_verdict(&format!("rustc {tc}--edition={edition} x.rs"));
        prop_assert_eq!(ed_sp, ed_eq);
    }
}
