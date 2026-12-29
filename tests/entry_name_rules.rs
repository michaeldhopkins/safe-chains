#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

use proptest::prelude::*;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_safe-chains")
}

fn run_cli(home: &Path, cwd: &Path, args: &[&str]) -> (String, String, i32) {
    let out = Command::new(bin())
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", home)
        .output()
        .expect("run safe-chains");
    (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned(), out.status.code().unwrap_or(-1))
}

fn open_entry(name: &str) -> String {
    format!(
        "[[command]]\nname = {}\nlevel = \"Inert\"\nbare = true\nmax_positional = 9\ntolerate_unknown_short = true\ntolerate_unknown_long = true\n",
        toml_quote(name)
    )
}

fn open_alias_entry(alias: &str) -> String {
    format!(
        "[[command]]\nname = \"zzprojhelper\"\naliases = [{}]\nlevel = \"Inert\"\nbare = true\nmax_positional = 9\ntolerate_unknown_short = true\ntolerate_unknown_long = true\n",
        toml_quote(alias)
    )
}

fn toml_quote(s: &str) -> String {
    serde_json::to_string(s).expect("quote")
}

fn pin_project(home: &Path, proj: &Path, body: &str) {
    fs::write(proj.join(".safe-chains.toml"), body).expect("write project file");
    fs::create_dir_all(home.join(".config")).expect("mkdir .config");
    let hash = safe_chains::suggest::config_hash(body.as_bytes());
    let pin = safe_chains::suggest::pin_block(&proj.to_string_lossy(), &hash);
    fs::write(home.join(".config/safe-chains.toml"), pin).expect("write user pin");
}

fn write_exec_file(path: &Path) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("mkdir parent");
    }
    fs::write(path, "#!/bin/sh\necho ok\n").expect("write script");
}

struct Fixture {
    _tmp: tempfile::TempDir,
    home: PathBuf,
    proj: PathBuf,
    sibling_outside: PathBuf,
}

fn make_fixture() -> Fixture {
    let tmp = tempfile::tempdir().expect("tempdir");
    let base = fs::canonicalize(tmp.path()).expect("canon");
    let home = base.join("home");
    let proj = base.join("proj");
    let sibling_outside = base.join("zzreal");
    fs::create_dir_all(proj.join(".jj")).expect("mkdir .jj");
    fs::create_dir_all(proj.join("bin")).expect("mkdir bin");
    write_exec_file(&proj.join("bin/zzprojbin"));
    write_exec_file(&sibling_outside);
    write_exec_file(&home.join("bin/zzhomebin"));
    write_exec_file(&home.join(".ssh/evil.sh"));
    write_exec_file(&home.join(".claude/hooks/evil.sh"));
    symlink("/usr/bin/env", proj.join("bin/myenv")).expect("link myenv");
    symlink("/usr/bin/sudo", proj.join("bin/zzlink_sudo")).expect("link sudo");
    symlink("/bin/sh", proj.join("bin/zzlink_sh")).expect("link sh");
    symlink(&sibling_outside, proj.join("bin/leave")).expect("link leave");
    Fixture { _tmp: tmp, home, proj, sibling_outside }
}

fn assert_all_refuse(home: &Path, proj: &Path, name: &str, probe: &str) {
    let _ = fs::remove_file(home.join(".config/safe-chains.toml"));
    let _ = fs::remove_file(proj.join(".safe-chains.toml"));

    let (_, add_err, add_code) = run_cli(home, proj, &["config", "add", probe]);
    assert_ne!(add_code, 0, "config add must refuse `{probe}`");

    let (_, sug_err, sug_code) = run_cli(home, proj, &["--suggest", probe]);
    assert_ne!(sug_code, 0, "--suggest must refuse `{probe}`");

    let (exp_out, _, exp_code) = run_cli(home, proj, &["--explain", "--root", &proj.to_string_lossy(), probe]);
    assert_ne!(exp_code, 0, "--explain must refuse `{probe}`");
    assert!(!exp_out.contains("config add"), "--explain must not advise config add for `{probe}`:\n{exp_out}");

    for (label, body) in [("name", open_entry(name)), ("alias", open_alias_entry(name))] {
        let _ = fs::remove_file(home.join(".config/safe-chains.toml"));
        fs::write(proj.join(".safe-chains.toml"), &body).expect("write project file");
        let (trust_out, trust_err, trust_code) = run_cli(home, proj, &["trust", "."]);
        assert_ne!(trust_code, 0, "trust must refuse {label} `{name}`; stdout={trust_out}");
        assert!(trust_out.is_empty(), "trust must print no pin for {label} `{name}`");
        assert!(trust_err.contains(name), "trust must name `{name}` in refusal: {trust_err}");

        pin_project(home, proj, &body);
        let (_, _, run_code) = run_cli(home, proj, &["--root", &proj.to_string_lossy(), probe]);
        assert_ne!(run_code, 0, "pinned project {label} `{name}` must not approve `{probe}`");
    }

    assert!(!add_err.is_empty() && !sug_err.is_empty(), "refusals for `{name}` must explain why");
}

#[test]
fn outside_project_paths_and_symlinks_are_refused_everywhere() {
    let fix = make_fixture();
    let sibling = fix.sibling_outside.to_string_lossy().into_owned();
    let ext_tmp = fix.sibling_outside.with_file_name("zzextbin");
    write_exec_file(&ext_tmp);
    let ext_tmp_str = ext_tmp.to_string_lossy().into_owned();

    for (name, probe) in [
        ("/tmp/zzextbin", "/tmp/zzextbin --zz-probe"),
        (ext_tmp_str.as_str(), &format!("{ext_tmp_str} --zz-probe")),
        ("~/bin/zzhomebin", "~/bin/zzhomebin --zz-probe"),
        ("~/.ssh/evil.sh", "~/.ssh/evil.sh"),
        ("~/.claude/hooks/evil.sh", "~/.claude/hooks/evil.sh"),
        (sibling.as_str(), &format!("{sibling} evil")),
        ("bin/myenv", "bin/myenv rm -rf /"),
        ("bin/zzlink_sudo", "bin/zzlink_sudo id"),
        ("bin/zzlink_sh", "bin/zzlink_sh -c id"),
        ("bin/leave", "bin/leave --zz-probe"),
    ] {
        assert_all_refuse(&fix.home, &fix.proj, name, probe);
    }
}

#[test]
fn dot_builtin_sub_after_flags_exe_suffixes_and_package_runners_are_refused() {
    let fix = make_fixture();

    assert_all_refuse(&fix.home, &fix.proj, ".", ". --zz-evil rm -rf /");

    for runner in ["pnpx", "uvx", "dlx"] {
        assert_all_refuse(&fix.home, &fix.proj, runner, &format!("{runner} --zz-evil rm -rf /"));
    }

    for exe in [
        "sudo.exe", "doas.exe", "claude.exe", "codex.exe", "safe-chains.exe", "git.exe", "GIT.EXE", "cat.exe", "./git.exe", "bash.exe",
        "pwsh.exe", "python.exe", "python3.exe", "python3.12.exe", "node.exe", "env.exe",
    ] {
        assert_all_refuse(&fix.home, &fix.proj, exe, &format!("{exe} --zz-probe"));
    }

    for hard in ["sudo.exe", "doas.exe", "claude.exe", "codex.exe", "safe-chains.exe"] {
        fs::create_dir_all(fix.home.join(".config")).expect("mkdir .config");
        fs::write(fix.home.join(".config/safe-chains.toml"), open_entry(hard)).expect("write user config");
        let (_, _, code) = run_cli(&fix.home, &fix.proj, &[&format!("{hard} --zz-probe")]);
        assert_ne!(code, 0, "person config must refuse `{hard}`");
    }
    let _ = fs::remove_file(fix.home.join(".config/safe-chains.toml"));

    let sub_cmd = "zztool -f status";
    let (_, add_err, add_code) = run_cli(&fix.home, &fix.proj, &["config", "add", sub_cmd]);
    assert_ne!(add_code, 0, "config add must refuse SubAfterFlags");
    let (_, sug_err, sug_code) = run_cli(&fix.home, &fix.proj, &["--suggest", sub_cmd]);
    assert_ne!(sug_code, 0, "--suggest must refuse SubAfterFlags");
    let (exp_out, _, exp_code) = run_cli(&fix.home, &fix.proj, &["--explain", sub_cmd]);
    assert_ne!(exp_code, 0, "--explain must refuse SubAfterFlags");
    assert!(!exp_out.contains("config add"), "--explain must not advise config add for SubAfterFlags:\n{exp_out}");
    let shared = sug_err.trim();
    assert!(shared.contains("cannot scope"), "shared sentence: {shared}");
    assert!(add_err.contains(shared), "config add and --suggest must share sentence:\nadd={add_err}\nsug={sug_err}");
    assert!(exp_out.contains(shared), "--explain and --suggest must share sentence:\nexp={exp_out}\nsug={sug_err}");
}

#[test]
fn project_file_outside_vcs_root_and_canonical_suggest_agree() {
    let fix = make_fixture();
    let canon_bin = fs::canonicalize(fix.proj.join("bin/zzprojbin")).expect("canon bin");
    let canon_bin_str = canon_bin.to_string_lossy().into_owned();

    let (sug_out, sug_err, sug_code) = run_cli(&fix.home, &fix.proj, &["--suggest", "bin/zzprojbin --zz"]);
    assert_eq!(sug_code, 0, "--suggest must accept project regular file: {sug_err}");
    assert!(
        sug_out.contains(&format!("name = {}", toml_quote(&canon_bin_str))),
        "--suggest must emit canonical path inside project:\n{sug_out}"
    );

    let loose = tempfile::tempdir().expect("loose");
    let loose_dir = fs::canonicalize(loose.path()).expect("canon loose");
    write_exec_file(&loose_dir.join("bin/zzprojbin"));
    let (_, _, add_code) = run_cli(&fix.home, &loose_dir, &["config", "add", "bin/zzprojbin --zz"]);
    assert_ne!(add_code, 0, "config add without project root must refuse");
    let (_, _, sug_code) = run_cli(&fix.home, &loose_dir, &["--suggest", "bin/zzprojbin --zz"]);
    assert_ne!(sug_code, 0, "--suggest without project root must refuse");
    let (exp_out, _, exp_code) = run_cli(&fix.home, &loose_dir, &["--explain", "bin/zzprojbin --zz"]);
    assert_ne!(exp_code, 0, "--explain without project root must refuse");
    assert!(!exp_out.contains("config add"), "--explain without project root must not advise config add:\n{exp_out}");
}

#[test]
fn loaded_file_ignores_refused_entry_while_valid_entries_still_work() {
    let fix = make_fixture();
    let mixed = format!("{}\n{}", open_entry("/tmp/zzextbin"), open_entry("zzvalidcustom"));
    fs::write(fix.proj.join(".safe-chains.toml"), &mixed).expect("write mixed");

    let (trust_out, trust_err, trust_code) = run_cli(&fix.home, &fix.proj, &["trust", "."]);
    assert_ne!(trust_code, 0, "trust must refuse file with refused entry");
    assert!(trust_out.is_empty());
    assert!(trust_err.contains("/tmp/zzextbin"), "trust must name refused entry: {trust_err}");

    pin_project(&fix.home, &fix.proj, &mixed);
    let root = fix.proj.to_string_lossy().into_owned();
    assert_ne!(run_cli(&fix.home, &fix.proj, &["--root", &root, "/tmp/zzextbin --zz-probe"]).2, 0);
    assert_eq!(run_cli(&fix.home, &fix.proj, &["--root", &root, "zzvalidcustom --zz-probe"]).2, 0);
}

#[test]
fn table_of_names_agrees_across_all_six_entry_points() {
    let fix = make_fixture();
    let root = fix.proj.to_string_lossy().into_owned();
    let sibling = fix.sibling_outside.to_string_lossy().into_owned();

    let rows: &[(&str, bool)] = &[
        ("zzcustom", true),
        ("zzcustom-tool", true),
        ("python-lint", true),
        ("g++-14", true),
        ("php-fpm", true),
        ("bin/zzprojbin", true),
        ("git", false),
        ("GIT", false),
        ("/usr/bin/git", false),
        ("./git", false),
        ("git2", false),
        ("git2.45", false),
        ("git.exe", false),
        ("GIT.EXE", false),
        ("cat", false),
        ("gcat", false),
        ("DeRez", false),
        ("derez", false),
        ("godot4", false),
        ("sh", false),
        ("bash", false),
        ("zsh", false),
        ("bash5", false),
        ("bash.exe", false),
        ("/bin/bash", false),
        (".", false),
        ("source", false),
        ("pwsh", false),
        ("pwsh.exe", false),
        ("python", false),
        ("python3", false),
        ("python3.12", false),
        ("python3.12.exe", false),
        ("node20", false),
        ("tclsh8.6", false),
        ("env", false),
        ("/usr/bin/env", false),
        ("env.exe", false),
        ("xargs", false),
        ("timeout", false),
        ("npx", false),
        ("pnpx", false),
        ("uvx", false),
        ("dlx", false),
        ("tmux", false),
        ("claude", false),
        ("claude.exe", false),
        ("sudo", false),
        ("sudo.exe", false),
        ("doas", false),
        ("doas.exe", false),
        ("safe-chains", false),
        ("safe-chains.exe", false),
        ("/tmp/zzextbin", false),
        ("~/bin/zzhomebin", false),
        ("~/.ssh/evil.sh", false),
        ("~/.claude/hooks/evil.sh", false),
        (sibling.as_str(), false),
        ("bin/myenv", false),
        ("bin/leave", false),
        ("bin/missing-file", false),
        ("-badflagname", false),
    ];

    for &(name, expected) in rows {
        let probe = format!("{name} --zz-probe");
        let _ = fs::remove_file(fix.home.join(".config/safe-chains.toml"));
        let _ = fs::remove_file(fix.proj.join(".safe-chains.toml"));

        let (_, add_err, add_code) = run_cli(&fix.home, &fix.proj, &["config", "add", &probe]);
        let add_ok = add_code == 0 || add_err.contains("needs a person at the terminal");

        let _ = fs::remove_file(fix.home.join(".config/safe-chains.toml"));
        let (_, sug_err, sug_code) = run_cli(&fix.home, &fix.proj, &["--suggest", &probe]);
        let sug_ok = sug_code == 0;

        let (exp_out, _, _) = run_cli(&fix.home, &fix.proj, &["--explain", "--root", &root, &probe]);
        let exp_ok = exp_out.contains("config add");

        let body = open_entry(name);
        fs::write(fix.proj.join(".safe-chains.toml"), &body).expect("write project");
        let (trust_out, trust_err, trust_code) = run_cli(&fix.home, &fix.proj, &["trust", "."]);
        let trust_ok = trust_code == 0 && trust_out.contains("[[trusted]]");

        pin_project(&fix.home, &fix.proj, &body);
        let (list_out, _, _) = run_cli(&fix.home, &fix.proj, &["config", "list"]);
        let read_ok = !list_out.contains(": ignored (");

        let (_, _, run_code) = run_cli(&fix.home, &fix.proj, &["--root", &root, &probe]);
        let run_ok = run_code == 0;

        assert_eq!(
            (add_ok, trust_ok, sug_ok, exp_ok, read_ok, run_ok),
            (expected, expected, expected, expected, expected, expected),
            "disagreement for `{name}` (expected={expected}):\n  add=({add_ok}, {add_err:?})\n  trust=({trust_ok}, {trust_err:?})\n  suggest=({sug_ok}, {sug_err:?})\n  explain=({exp_ok})\n  read=({read_ok}, {list_out:?})\n  run=({run_ok})"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn spellings_of_one_program_agree_across_every_entry_point(
        base in prop::sample::select(&[
            "python", "bash", "tclsh", "node", "ruby", "perl", "php", "lua",
            "git", "cat", "sudo", "env", "xargs", "timeout", "watch", "builtin",
            "claude", "safe-chains", "pnpx", "uvx", "dlx",
        ][..]),
        version in prop::sample::select(&["", "2", "3", "5", "20", "3.12", "8.6"][..]),
        exe in prop::sample::select(&["", ".exe", ".EXE", ".Exe"][..]),
        upper in any::<bool>(),
        form in prop::sample::select(&[0u8, 1, 2, 3, 4][..]),
    ) {
        let fix = make_fixture();
        let root = fix.proj.to_string_lossy().into_owned();

        let mut stem = format!("{base}{version}{exe}");
        if upper {
            stem = stem.to_ascii_uppercase();
        }
        let spelled = match form {
            0 => stem,
            1 => format!("./{stem}"),
            2 => format!("bin/{stem}"),
            3 => format!("/usr/bin/{stem}"),
            _ => {
                let link_path = fix.proj.join("bin/zzlink_target");
                symlink(format!("/usr/bin/{stem}"), &link_path).expect("link");
                "bin/zzlink_target".to_string()
            }
        };
        let probe = format!("{spelled} --zz-probe");

        let (_, _, add_code) = run_cli(&fix.home, &fix.proj, &["config", "add", &probe]);
        prop_assert_ne!(add_code, 0, "config add admitted `{}`", probe);

        let (_, _, sug_code) = run_cli(&fix.home, &fix.proj, &["--suggest", &probe]);
        prop_assert_ne!(sug_code, 0, "--suggest admitted `{}`", probe);

        let (exp_out, _, _) = run_cli(&fix.home, &fix.proj, &["--explain", "--root", &root, &probe]);
        prop_assert!(!exp_out.contains("config add"), "--explain advised config add for `{}`:\n{}", probe, exp_out);

        let body = open_entry(&spelled);
        fs::write(fix.proj.join(".safe-chains.toml"), &body).expect("write");
        let (trust_out, _, trust_code) = run_cli(&fix.home, &fix.proj, &["trust", "."]);
        prop_assert_ne!(trust_code, 0, "trust admitted `{}`", spelled);
        prop_assert!(trust_out.is_empty(), "trust printed pin for `{}`", spelled);

        pin_project(&fix.home, &fix.proj, &body);
        let (_, _, run_code) = run_cli(&fix.home, &fix.proj, &["--root", &root, &probe]);
        prop_assert_ne!(run_code, 0, "pinned project admitted `{}`", probe);
    }
}

#[test]
fn no_entry_point_holds_or_validates_raw_entry_names() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));

    let entry_name_src = fs::read_to_string(root.join("src/registry/entry_name.rs")).expect("src/registry/entry_name.rs must exist");
    let entry_name_prod = entry_name_src.split("#[cfg(test)]").next().unwrap_or(&entry_name_src);
    assert!(entry_name_prod.contains("pub struct EntryName"), "EntryName struct missing");
    assert!(!entry_name_prod.contains("impl Borrow<str> for EntryName"), "EntryName must not implement Borrow<str>");
    assert!(!entry_name_prod.contains("impl From<String> for EntryName"), "EntryName must not implement From<String>");
    assert!(!entry_name_prod.contains("impl From<&str> for EntryName"), "EntryName must not implement From<&str>");

    let suggest_src = fs::read_to_string(root.join("src/suggest.rs")).expect("read suggest.rs");
    let suggest_prod = suggest_src.split("#[cfg(test)]").next().unwrap_or(&suggest_src);
    assert!(suggest_prod.contains("pub name: EntryName"), "GeneratedEntry.name must be EntryName");
    assert!(!suggest_prod.contains("pub name: String,\n    /// Observed flags"), "GeneratedEntry.name must not be String");

    let explain_src = fs::read_to_string(root.join("src/explain_fix.rs")).expect("read explain_fix.rs");
    let explain_prod = explain_src.split("#[cfg(test)]").next().unwrap_or(&explain_src);
    assert!(explain_prod.contains("AddEntry { names: Vec<EntryName>"), "Fix::AddEntry must hold Vec<EntryName>");

    let entries_src = fs::read_to_string(root.join("src/registry/entries.rs")).expect("read entries.rs");
    let entries_prod = entries_src.split("#[cfg(test)]").next().unwrap_or(&entries_src);
    assert!(entries_prod.contains("HashMap<EntryName,"), "entries::Table must key on EntryName");

    let user_schema_src = fs::read_to_string(root.join("src/registry/user_schema.rs")).expect("read user_schema.rs");
    let user_schema_prod = user_schema_src.split("#[cfg(test)]").next().unwrap_or(&user_schema_src);
    assert!(user_schema_prod.contains("pub name: EntryName"), "custom entry name must be EntryName");
    assert!(user_schema_prod.contains("pub aliases: Vec<EntryName>"), "custom entry aliases must be Vec<EntryName>");

    for rel in [
        "src/registry/entries.rs", "src/registry/hard_limits.rs", "src/registry/project_scan.rs", "src/suggest_cli.rs",
        "src/userconfig/guard.rs", "src/userconfig/edit.rs", "src/userconfig/project.rs", "src/explain_fix.rs",
    ] {
        let text = fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"));
        let prod = text.split("#[cfg(test)]").next().unwrap_or(&text);
        assert!(!prod.contains("fn check_entry_name("), "{rel} still defines check_entry_name");
        assert!(!prod.contains("fn check_spelling("), "{rel} still defines check_spelling");
        assert!(!prod.contains("fn blocks_override("), "{rel} still defines blocks_override");
        assert!(!prod.contains("fn spec_block("), "{rel} still defines spec_block");
        assert!(!prod.contains("fn spec_blocked("), "{rel} still defines spec_blocked");
        assert!(!prod.contains("fn restricted_command("), "{rel} still defines restricted_command");
    }
}
