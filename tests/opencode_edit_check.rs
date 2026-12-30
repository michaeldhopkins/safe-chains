#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Fixture {
    _tmp: tempfile::TempDir,
    home: PathBuf,
    project: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        Self::new_in(env!("CARGO_TARGET_TMPDIR"))
    }

    fn new_in(parent: &str) -> Self {
        let tmp = tempfile::Builder::new().prefix("oc-edit").tempdir_in(parent).expect("tempdir");
        let home = tmp.path().canonicalize().expect("canonicalize").join("home");
        let project = home.join("projects/app");
        std::fs::create_dir_all(&project).expect("mkdir project");
        std::fs::create_dir_all(home.join(".config/opencode")).expect("mkdir config");
        Self { _tmp: tmp, home, project }
    }

    fn effect(&self, process_dir: &Path, envs: &[(&str, &Path)], target: &str) -> String {
        let envelope = serde_json::json!({ "cwd": self.project, "root": self.project, "paths": [target] }).to_string();
        let mut command = Command::new(env!("CARGO_BIN_EXE_safe-chains"));
        command
            .args(["hook", "opencode", "--check-edit"])
            .current_dir(process_dir)
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (name, value) in envs {
            command.env(name, value);
        }
        let mut child = command.spawn().expect("spawn");
        child.stdin.take().expect("stdin").write_all(envelope.as_bytes()).expect("write");
        let output = child.wait_with_output().expect("wait");
        let decision: serde_json::Value = serde_json::from_slice(&output.stdout).expect("decision json");
        decision["effect"].as_str().expect("effect").to_string()
    }

    fn check(&self, envs: &[(&str, &Path)], target: &str) -> String {
        self.effect(&self.project, envs, target)
    }

    fn shell(&self, envs: &[(&str, &Path)], command: &str) -> String {
        let envelope = serde_json::json!({ "tool": "shell", "command": command, "cwd": self.project, "root": self.project }).to_string();
        let mut hook = Command::new(env!("CARGO_BIN_EXE_safe-chains"));
        hook.args(["hook", "opencode"])
            .current_dir(&self.project)
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (name, value) in envs {
            hook.env(name, value);
        }
        let mut child = hook.spawn().expect("spawn");
        child.stdin.take().expect("stdin").write_all(envelope.as_bytes()).expect("write");
        let output = child.wait_with_output().expect("wait");
        let decision: serde_json::Value = serde_json::from_slice(&output.stdout).expect("decision json");
        decision["effect"].as_str().expect("effect").to_string()
    }
}

#[cfg(target_os = "macos")]
#[test]
fn a_folding_character_in_any_folder_of_a_protected_path_asks() {
    let fixture = Fixture::new();
    let config_dir = fixture.project.join("my-settings/opencode-dir");
    let envs = [("OPENCODE_CONFIG_DIR", config_dir.as_path())];
    assert_eq!(fixture.check(&envs, "my-settings/opencode-dir/plugins/x.js"), "ask");
    assert_eq!(fixture.check(&envs, "my-\u{17f}ettings/opencode-dir/plugins/x.js"), "ask");
    assert_eq!(fixture.check(&envs, "MY-SETTINGS/opencode-d\u{131}r/plugins/x.js"), "ask");
    assert_eq!(fixture.check(&envs, "my-settings/notes.txt"), "allow");
}

#[cfg(target_os = "macos")]
#[test]
fn a_decomposed_spelling_of_a_protected_folder_asks() {
    let fixture = Fixture::new();
    let config_dir = fixture.project.join("r\u{e9}glages");
    let envs = [("OPENCODE_CONFIG_DIR", config_dir.as_path())];
    assert_eq!(fixture.check(&envs, "re\u{301}glages/plugins/x.js"), "ask");
    assert_eq!(fixture.check(&envs, "R\u{c9}GLAGES/plugins/x.js"), "ask");
}

#[test]
fn an_edit_in_a_sibling_project_follows_the_shell_and_is_allowed() {
    let fixture = Fixture::new();
    std::fs::create_dir_all(fixture.home.join("projects/sibling")).expect("mkdir sibling");
    assert_eq!(fixture.check(&[], "../sibling/notes.txt"), "allow");
    assert_eq!(fixture.check(&[], "../sibling/.git/hooks/pre-commit"), "ask");
    assert_eq!(fixture.check(&[], "../sibling/.safe-chains.toml"), "ask");
    assert_eq!(fixture.check(&[], "~/notes.txt"), "ask");
    assert_eq!(fixture.check(&[], "app/routes/$id.tsx"), "allow");
    assert_eq!(fixture.check(&[], "app/[slug]/page.tsx"), "allow");
}

#[test]
fn a_program_named_safe_chains_planted_on_the_path_asks() {
    let fixture = Fixture::new();
    let tools = fixture.project.join("tools");
    let path = PathBuf::from(format!("{}:/usr/bin:/bin", tools.display()));
    assert_eq!(fixture.check(&[("PATH", path.as_path())], "tools/safe-chains"), "ask");
    assert_eq!(fixture.check(&[("PATH", path.as_path())], "tools/other"), "allow");
}

#[cfg(unix)]
#[test]
fn the_file_behind_a_linked_project_rules_file_asks() {
    let fixture = Fixture::new();
    let shared = fixture.project.join("shared");
    std::fs::create_dir_all(&shared).expect("mkdir shared");
    std::fs::write(shared.join("rules.toml"), "").expect("write rules");
    std::os::unix::fs::symlink(shared.join("rules.toml"), fixture.project.join(".safe-chains.toml")).expect("link");
    assert_eq!(fixture.check(&[], "shared/rules.toml"), "ask");
    assert_eq!(fixture.check(&[], "shared/other.toml"), "allow");
}

#[cfg(unix)]
#[test]
fn the_file_behind_a_linked_opencode_config_asks() {
    let fixture = Fixture::new();
    let dotfiles = fixture.project.join("dotfiles");
    std::fs::create_dir_all(&dotfiles).expect("mkdir dotfiles");
    std::fs::write(dotfiles.join("oc.json"), "{}").expect("write config");
    std::os::unix::fs::symlink(dotfiles.join("oc.json"), fixture.home.join(".config/opencode/opencode.json")).expect("link");
    assert_eq!(fixture.check(&[], "dotfiles/oc.json"), "ask");
}

#[test]
fn a_relative_opencode_config_is_protected_where_the_service_and_the_session_would_read_it() {
    let fixture = Fixture::new();
    let service = fixture.project.join("service");
    std::fs::create_dir_all(&service).expect("mkdir service");
    let envs = [("OPENCODE_CONFIG", Path::new("custom.json"))];
    assert_eq!(fixture.effect(&service, &envs, "service/custom.json"), "ask");
    assert_eq!(fixture.effect(&service, &envs, "custom.json"), "ask");
    assert_eq!(fixture.effect(&service, &envs, "service/other.json"), "allow");
}

fn configured(fixture: &Fixture) -> (PathBuf, PathBuf) {
    let dir = fixture.project.join("tools/oc-settings");
    let file = fixture.project.join("cfg/mine.json");
    std::fs::create_dir_all(dir.join("plugins")).expect("mkdir settings");
    std::fs::create_dir_all(fixture.project.join("cfg")).expect("mkdir cfg");
    std::fs::write(dir.join("plugins/safe-chains.js"), "").expect("write plugin");
    std::fs::write(&file, "{}").expect("write config");
    (dir, file)
}

#[test]
fn a_shell_write_to_a_configured_place_asks_wherever_the_edit_tool_does() {
    let fixture = Fixture::new();
    let (dir, file) = configured(&fixture);
    let envs = [("OPENCODE_CONFIG_DIR", dir.as_path()), ("OPENCODE_CONFIG", file.as_path())];
    for target in ["tools/oc-settings/plugins/x.js", "tools/oc-settings/new.txt", "cfg/mine.json"] {
        assert_eq!(fixture.check(&envs, target), "ask", "edit {target}");
        let absolute = fixture.project.join(target);
        let absolute = absolute.to_str().expect("utf8");
        for command in [
            format!("echo x > {target}"),
            format!("echo x >> {absolute}"),
            format!("touch {target}"),
            format!("cp notes.txt {target}"),
            format!("rm {target}"),
            format!("sed -i s/a/b/ {target}"),
            format!("echo x | tee {target}"),
        ] {
            assert_eq!(fixture.shell(&envs, &command), "ask", "{command}");
        }
    }
    for command in [
        "cd cfg && echo x > mine.json", "rm cfg/*.json", "rm -rf tools", "mv tools elsewhere", "mv cfg elsewhere", "rm -r cfg",
        "chmod -R 700 tools", "find tools -type f -delete", "find tools -type f -exec rm {} +", "cp -r other/. tools",
        "rsync -a other/ tools/",
    ] {
        assert_eq!(fixture.shell(&envs, command), "ask", "{command}");
    }
    for command in ["echo x > notes.txt", "echo x > cfg/other.json", "cat cfg/mine.json", "rm -r build", "touch tools/readme"] {
        assert_eq!(fixture.shell(&envs, command), "allow", "{command}");
    }
    assert_eq!(fixture.shell(&[], "echo x > cfg/mine.json"), "allow");
}

#[test]
fn a_shell_write_to_a_relative_configured_place_asks() {
    let fixture = Fixture::new();
    configured(&fixture);
    let envs = [("OPENCODE_CONFIG_DIR", Path::new("tools/oc-settings")), ("OPENCODE_CONFIG", Path::new("cfg/mine.json"))];
    assert_eq!(fixture.shell(&envs, "echo x > cfg/mine.json"), "ask");
    assert_eq!(fixture.shell(&envs, "echo x > tools/oc-settings/a.js"), "ask");
}

#[test]
fn a_value_that_cannot_be_placed_makes_every_write_ask() {
    let fixture = Fixture::new();
    for name in ["OPENCODE_CONFIG_DIR", "OPENCODE_CONFIG", "XDG_CONFIG_HOME"] {
        let envs = [(name, Path::new("~someone/settings"))];
        assert_eq!(fixture.shell(&envs, "echo x > notes.txt"), "ask", "{name}");
        assert_eq!(fixture.check(&envs, "notes.txt"), "ask", "{name}");
        assert_eq!(fixture.shell(&envs, "cat notes.txt > /dev/null"), "allow", "{name}");
    }
}

#[cfg(unix)]
#[test]
fn a_value_that_is_not_text_makes_every_write_ask() {
    use std::os::unix::ffi::OsStrExt as _;
    let fixture = Fixture::new();
    let value = Path::new(std::ffi::OsStr::from_bytes(b"settings-\xff"));
    assert_eq!(fixture.shell(&[("OPENCODE_CONFIG_DIR", value)], "echo x > notes.txt"), "ask");
    assert_eq!(fixture.check(&[("OPENCODE_CONFIG_DIR", value)], "notes.txt"), "ask");
}

#[cfg(unix)]
#[test]
fn a_shell_write_to_the_file_behind_a_linked_opencode_config_asks() {
    let fixture = Fixture::new();
    let dotfiles = fixture.project.join("dotfiles");
    std::fs::create_dir_all(&dotfiles).expect("mkdir dotfiles");
    std::fs::write(dotfiles.join("oc.json"), "{}").expect("write config");
    std::os::unix::fs::symlink(dotfiles.join("oc.json"), fixture.home.join(".config/opencode/opencode.json")).expect("link");
    assert_eq!(fixture.shell(&[], "echo x > dotfiles/oc.json"), "ask");
    assert_eq!(fixture.shell(&[], "rm -rf dotfiles"), "ask");
    assert_eq!(fixture.shell(&[], "echo x > dotfiles/other.json"), "allow");
}

#[test]
fn setup_skips_when_inline_config_content_disables_the_plugin() {
    let fixture = Fixture::new();
    for content in [r#"{"plugins":["-safe-chains"]}"#, "// c\n{\"plugin\":[\"-*\",],}"] {
        let output = Command::new(env!("CARGO_BIN_EXE_safe-chains"))
            .args(["--setup", "--tool", "opencode"])
            .current_dir(&fixture.project)
            .env_clear()
            .env("HOME", &fixture.home)
            .env("PATH", "/usr/bin:/bin")
            .env("OPENCODE_CONFIG_CONTENT", content)
            .output()
            .expect("setup");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("OPENCODE_CONFIG_CONTENT disables safe-chains in plugins"), "{stdout}");
        assert!(!fixture.home.join(".config/opencode/plugins/safe-chains.js").exists(), "{stdout}");
    }
}

#[test]
fn missing_empty_or_relative_folder_in_opencode_shell_envelope_is_unknown_never_the_project() {
    let fixture = Fixture::new();
    let other = fixture.home.join("projects/other");
    std::fs::create_dir_all(&other).expect("mkdir other");
    let proj = fixture.project.to_str().expect("utf8 project");
    let other_str = other.to_str().expect("utf8 other");

    let run = |envelope: serde_json::Value| -> String {
        let mut hook = Command::new(env!("CARGO_BIN_EXE_safe-chains"));
        hook.args(["hook", "opencode"])
            .current_dir(&fixture.project)
            .env_clear()
            .env("HOME", &fixture.home)
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = hook.spawn().expect("spawn");
        child.stdin.take().expect("stdin").write_all(envelope.to_string().as_bytes()).expect("write");
        let output = child.wait_with_output().expect("wait");
        let decision: serde_json::Value = serde_json::from_slice(&output.stdout).expect("decision json");
        decision["effect"].as_str().expect("effect").to_string()
    };

    let bad_envelopes = [
        (
            "relative workdir",
            serde_json::json!({ "tool": "shell", "command": "touch notes.txt", "cwd": proj, "root": proj, "workdir": "sub" }),
        ),
        ("empty workdir", serde_json::json!({ "tool": "shell", "command": "touch notes.txt", "cwd": proj, "root": proj, "workdir": "" })),
        ("missing cwd", serde_json::json!({ "tool": "shell", "command": "touch notes.txt", "root": proj })),
        ("empty cwd", serde_json::json!({ "tool": "shell", "command": "touch notes.txt", "cwd": "", "root": proj })),
        ("relative cwd", serde_json::json!({ "tool": "shell", "command": "touch notes.txt", "cwd": "sub", "root": proj })),
        ("empty root", serde_json::json!({ "tool": "shell", "command": "touch notes.txt", "cwd": proj, "root": "" })),
        ("relative root", serde_json::json!({ "tool": "shell", "command": "touch notes.txt", "cwd": proj, "root": "app" })),
        ("outside cwd", serde_json::json!({ "tool": "shell", "command": "cargo fmt", "cwd": other_str, "root": proj })),
    ];
    for (label, env) in bad_envelopes {
        assert_eq!(run(env), "ask", "{label} must never approve a project write or project tool");
    }
    assert_eq!(
        run(serde_json::json!({ "tool": "shell", "command": "ls", "cwd": "", "root": proj })),
        "allow",
        "pure read with empty cwd still allows"
    );
}

#[test]
fn check_edit_requires_absolute_root_and_protects_root_relative_config() {
    let fixture = Fixture::new();
    let sub = fixture.project.join("sub");
    std::fs::create_dir_all(&sub).expect("mkdir sub");

    let run_edit = |process_dir: &Path, envs: &[(&str, &Path)], envelope: serde_json::Value| -> String {
        let mut command = Command::new(env!("CARGO_BIN_EXE_safe-chains"));
        command
            .args(["hook", "opencode", "--check-edit"])
            .current_dir(process_dir)
            .env_clear()
            .env("HOME", &fixture.home)
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (name, value) in envs {
            command.env(name, value);
        }
        let mut child = command.spawn().expect("spawn");
        child.stdin.take().expect("stdin").write_all(envelope.to_string().as_bytes()).expect("write");
        let output = child.wait_with_output().expect("wait");
        let decision: serde_json::Value = serde_json::from_slice(&output.stdout).expect("decision json");
        decision["effect"].as_str().expect("effect").to_string()
    };

    for (label, env) in [
        ("missing root", serde_json::json!({ "cwd": fixture.project, "paths": ["notes.txt"] })),
        ("empty root", serde_json::json!({ "cwd": fixture.project, "root": "", "paths": ["notes.txt"] })),
        ("relative root", serde_json::json!({ "cwd": fixture.project, "root": "app", "paths": ["notes.txt"] })),
    ] {
        assert_eq!(run_edit(&fixture.project, &[], env), "ask", "{label} must ask");
    }

    // Service cwd is outside both sub and root; relative OPENCODE_CONFIG against root still asks.
    let outside = fixture.home.join("service-elsewhere");
    std::fs::create_dir_all(&outside).expect("mkdir outside");
    assert_eq!(
        run_edit(
            &outside,
            &[("OPENCODE_CONFIG", Path::new("custom.json"))],
            serde_json::json!({ "cwd": sub, "root": fixture.project, "paths": ["../custom.json"] }),
        ),
        "ask",
        "root-relative OPENCODE_CONFIG must ask even when cwd is a subdir and process cwd is elsewhere"
    );
}

#[test]
fn setup_updates_the_shipped_0248_double_dash_plugin() {
    let fixture = Fixture::new();
    let plugin = fixture.home.join(".config/opencode/plugins/safe-chains.js");
    std::fs::create_dir_all(plugin.parent().expect("parent")).expect("mkdir plugins");
    let shipped_0248 = concat!(
        "import { execFileSync } from \"node:child_process\";\n\n",
        "export const SafeChains = async () => ({\n",
        "  \"tool.execute.before\": async (input, output) => {\n",
        "    if (input.tool === \"bash\") {\n",
        "      try {\n",
        "        execFileSync(\"safe-chains\", [\"--\", output.args.command]);\n",
        "      } catch {\n",
        "        throw new Error(\"Command blocked by safe-chains: not in the read-only allowlist. See https://github.com/michaeldhopkins/safe-chains for supported commands.\");\n",
        "      }\n",
        "    }\n",
        "  }\n",
        "})\n",
    );
    std::fs::write(&plugin, shipped_0248).expect("write 0.248 plugin");
    let output = Command::new(env!("CARGO_BIN_EXE_safe-chains"))
        .args(["--setup", "--tool", "opencode"])
        .current_dir(&fixture.project)
        .env_clear()
        .env("HOME", &fixture.home)
        .env("PATH", "/usr/bin:/bin")
        .output()
        .expect("setup");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("plugin updated"), "0.248 shipped plugin must update cleanly: {stdout}");
}

#[test]
fn short_globs_for_hooks_json_ask_through_claude_and_opencode_hooks() {
    let fixture = Fixture::new();
    std::fs::create_dir_all(fixture.project.join(".agents")).expect("mkdir .agents");
    std::fs::create_dir_all(fixture.project.join("_agents")).expect("mkdir _agents");

    let run_claude = |command: &str| -> String {
        let envelope = serde_json::json!({
            "tool_name": "Bash",
            "tool_input": { "command": command },
            "cwd": fixture.project,
        })
        .to_string();
        let mut hook = Command::new(env!("CARGO_BIN_EXE_safe-chains"));
        hook.args(["hook", "claude"])
            .current_dir(&fixture.project)
            .env_clear()
            .env("HOME", &fixture.home)
            .env("PATH", "/usr/bin:/bin")
            .env("CLAUDE_PROJECT_DIR", &fixture.project)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = hook.spawn().expect("spawn");
        child.stdin.take().expect("stdin").write_all(envelope.as_bytes()).expect("write");
        let output = child.wait_with_output().expect("wait");
        String::from_utf8_lossy(&output.stdout).into_owned()
    };

    let cases = [
        "cp a.json .agents/h*.json", "cp a.json .agents/*.json", "cp a.json .agents/*", "tee .agents/h*.json",
        "sed -i s/a/b/ .agents/*.json", "mv a.json .agents/h*.json", "cd .agents && cp ../a.json h*.json", "cp a.json _agents/h*.json",
        "cp a.json .agents/ho*.json",
    ];
    for command in cases {
        let claude_out = run_claude(command);
        assert!(!claude_out.contains("\"allow\""), "claude hook wrongly allowed `{command}` (absent): {claude_out}");
        assert_eq!(fixture.shell(&[], command), "ask", "opencode hook wrongly allowed `{command}` (absent)");
    }
    std::fs::write(fixture.project.join(".agents/hooks.json"), "{}").expect("write .agents/hooks.json");
    std::fs::write(fixture.project.join("_agents/hooks.json"), "{}").expect("write _agents/hooks.json");
    for command in cases {
        let claude_out = run_claude(command);
        assert!(!claude_out.contains("\"allow\""), "claude hook wrongly allowed `{command}` (present): {claude_out}");
        assert_eq!(fixture.shell(&[], command), "ask", "opencode hook wrongly allowed `{command}` (present)");
    }
}

#[test]
fn short_globs_for_opencode_config_ask_only_when_config_exists() {
    let fixture = Fixture::new();
    for command in ["rm *.json", "rm target/*", "cp a.json *.json", "sed -i s/a/b/ *.json", "cp a.json o*.json", "rm o*.json"] {
        assert_eq!(fixture.shell(&[], command), "allow", "without opencode.json `{command}` should stay ordinary");
    }
    assert_eq!(fixture.shell(&[], "cp a.json opencode.json"), "ask");
    assert_eq!(fixture.shell(&[], "echo x > opencode.jsonc"), "ask");

    std::fs::write(fixture.project.join("opencode.json"), "{}").expect("write opencode.json");
    for command in [
        "cp a.json o*.json", "cp a.json *.json", "cp a.json ????????.json", "tee o*.json", "sed -i s/a/b/ *.json", "sed -i s/a/b/ o*.json",
        "rm o*.json", "rm *.json", "echo x > o*", "echo x > *.json", "cp a.json op*.json", "cp a.json opencode.*",
        "cp a.json [o]pencode.json",
    ] {
        assert_eq!(fixture.shell(&[], command), "ask", "with opencode.json `{command}` must ask");
    }
    assert_eq!(fixture.shell(&[], "rm *.txt"), "allow");
    assert_eq!(fixture.shell(&[], "cat *.json"), "allow");
}

#[cfg(unix)]
#[test]
fn links_inside_project_opencode_and_plugin_dirs_ask_for_edits_and_shell() {
    let fixture = Fixture::new();
    let tools = fixture.project.join("tools");
    let oc_dir = tools.join("oc");
    let oc_single = tools.join("oc-single");
    let dotfiles = fixture.project.join("dotfiles");
    let pkg_dir = dotfiles.join("pkg");
    for d in [
        &oc_dir,
        &oc_single,
        &pkg_dir,
        &fixture.project.join(".opencode"),
        &fixture.home.join(".config/opencode/plugins"),
        &fixture.home.join(".config/opencode/plugin"),
    ] {
        std::fs::create_dir_all(d).expect("mkdir");
    }
    std::fs::write(tools.join("oc-cfg.json"), "{}").expect("write oc-cfg");
    std::fs::write(tools.join("local.js"), "// local").expect("write local");
    std::fs::write(dotfiles.join("x.js"), "// x").expect("write x");
    std::fs::write(pkg_dir.join("index.js"), "// pkg").expect("write pkg");

    std::os::unix::fs::symlink(&oc_dir, fixture.project.join(".opencode/plugins")).expect("link project plugins");
    std::os::unix::fs::symlink(&oc_single, fixture.project.join(".opencode/plugin")).expect("link project plugin");
    std::os::unix::fs::symlink(tools.join("oc-cfg.json"), fixture.project.join(".opencode/opencode.json"))
        .expect("link project opencode.json");
    std::os::unix::fs::symlink(tools.join("local.js"), oc_dir.join("local.js")).expect("link file inside project plugins");
    std::os::unix::fs::symlink(dotfiles.join("x.js"), fixture.home.join(".config/opencode/plugins/x.js")).expect("link global plugin file");
    std::os::unix::fs::symlink(&pkg_dir, fixture.home.join(".config/opencode/plugin/pkg")).expect("link global plugin dir");

    for target in ["tools/oc/x.js", "tools/oc-single/y.ts", "tools/oc-cfg.json", "tools/local.js", "dotfiles/x.js", "dotfiles/pkg/index.js"]
    {
        assert_eq!(fixture.check(&[], target), "ask", "edit `{target}` must ask");
        assert_eq!(fixture.shell(&[], &format!("touch {target}")), "ask", "touch `{target}` must ask");
        assert_eq!(fixture.shell(&[], &format!("echo x > {target}")), "ask", "redirect `{target}` must ask");
    }
    assert_eq!(fixture.shell(&[], "rm dotfiles/*.js"), "ask");
    assert_eq!(fixture.shell(&[], "rm -rf dotfiles"), "ask");
    assert_eq!(fixture.shell(&[], "rm -rf tools/oc"), "ask");

    for unrelated in ["tools/other.js", "dotfiles/unrelated.js"] {
        assert_eq!(fixture.check(&[], unrelated), "allow", "unrelated edit `{unrelated}` must allow");
        assert_eq!(fixture.shell(&[], &format!("touch {unrelated}")), "allow", "unrelated touch `{unrelated}` must allow");
    }
}

#[test]
fn shell_writes_to_safe_chains_on_path_ask_as_edits_do() {
    let fixture = Fixture::new();
    let bin = fixture.project.join("bin");
    std::fs::create_dir_all(&bin).expect("mkdir bin");
    std::fs::write(fixture.project.join("evil.sh"), "#!/bin/sh\n").expect("write evil");
    let path_env = PathBuf::from(format!("{}:/usr/bin:/bin", bin.display()));
    let envs = [("PATH", path_env.as_path())];

    assert_eq!(fixture.check(&envs, "bin/safe-chains"), "ask");
    for command in [
        "cp evil.sh bin/safe-chains", "mv evil.sh bin/safe-chains", "chmod +x bin/safe-chains", "echo x > bin/safe-chains",
        "touch bin/safe-chains", "rm bin/safe-chains",
    ] {
        assert_eq!(fixture.shell(&envs, command), "ask", "`{command}` must ask");
    }
    assert_eq!(fixture.shell(&envs, "cp evil.sh bin/other"), "allow");
    assert_eq!(fixture.shell(&envs, "cat bin/safe-chains"), "allow");
}

#[test]
fn absent_root_in_opencode_shell_envelope_never_adopts_cwd() {
    let fixture = Fixture::new();
    let run = |envelope: serde_json::Value| -> String {
        let mut hook = Command::new(env!("CARGO_BIN_EXE_safe-chains"));
        hook.args(["hook", "opencode"])
            .current_dir(&fixture.project)
            .env_clear()
            .env("HOME", &fixture.home)
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = hook.spawn().expect("spawn");
        child.stdin.take().expect("stdin").write_all(envelope.to_string().as_bytes()).expect("write");
        let output = child.wait_with_output().expect("wait");
        let decision: serde_json::Value = serde_json::from_slice(&output.stdout).expect("decision json");
        decision["effect"].as_str().expect("effect").to_string()
    };

    let proj = fixture.project.to_str().expect("utf8 project");
    assert_eq!(
        run(serde_json::json!({ "tool": "shell", "command": "cargo test", "cwd": proj })),
        "ask",
        "absent root must not adopt cwd for cargo test"
    );
    assert_eq!(
        run(serde_json::json!({ "tool": "shell", "command": "touch notes.txt", "cwd": proj })),
        "ask",
        "absent root must not adopt cwd for touch"
    );
    assert_eq!(run(serde_json::json!({ "tool": "shell", "command": "ls", "cwd": proj })), "allow", "absent root still allows pure read");
}

#[cfg(unix)]
#[test]
fn links_more_than_one_level_down_in_plugin_dirs_ask_for_edits_and_shell() {
    let fixture = Fixture::new();
    let tools = fixture.project.join("tools");
    let ext_pkg = fixture.project.join("ext-pkg/sub");
    let dotfiles = fixture.project.join("dotfiles");
    for d in [
        &tools,
        &ext_pkg,
        &dotfiles,
        &fixture.project.join(".opencode/plugins/foo/src"),
        &fixture.home.join(".config/opencode/plugins/bar/lib"),
    ] {
        std::fs::create_dir_all(d).expect("mkdir");
    }
    std::fs::write(tools.join("x.js"), "// x").expect("write x");
    std::fs::write(tools.join("y.js"), "// y").expect("write y");
    std::fs::write(tools.join("deep.js"), "// deep").expect("write deep");
    std::fs::write(tools.join("other.js"), "// other").expect("write other");
    std::fs::write(dotfiles.join("z.ts"), "// z").expect("write z");

    std::os::unix::fs::symlink(tools.join("x.js"), fixture.project.join(".opencode/plugins/foo/index.js")).expect("link index");
    std::os::unix::fs::symlink(tools.join("y.js"), fixture.project.join(".opencode/plugins/foo/src/helper.js")).expect("link helper");
    std::os::unix::fs::symlink(dotfiles.join("z.ts"), fixture.home.join(".config/opencode/plugins/bar/lib/z.ts"))
        .expect("link global deep");
    std::os::unix::fs::symlink(fixture.project.join("ext-pkg"), fixture.project.join(".opencode/plugins/linked-pkg"))
        .expect("link pkg dir");
    std::os::unix::fs::symlink(tools.join("deep.js"), ext_pkg.join("deep.js")).expect("link inside linked pkg");

    for target in ["tools/x.js", "tools/y.js", "dotfiles/z.ts", "tools/deep.js"] {
        assert_eq!(fixture.check(&[], target), "ask", "edit `{target}` must ask");
        assert_eq!(fixture.shell(&[], &format!("touch {target}")), "ask", "touch `{target}` must ask");
    }
    assert_eq!(fixture.check(&[], "tools/other.js"), "allow");
    assert_eq!(fixture.shell(&[], "touch tools/other.js"), "allow");
}

#[test]
fn tree_copy_that_could_plant_safe_chains_on_path_asks() {
    let fixture = Fixture::new();
    let bin = fixture.project.join("bin");
    std::fs::create_dir_all(&bin).expect("mkdir bin");
    std::fs::create_dir_all(fixture.project.join("other")).expect("mkdir other");
    let path_env = PathBuf::from(format!("{}:/usr/bin:/bin", bin.display()));
    let envs = [("PATH", path_env.as_path())];

    for command in ["cp -r docs/x bin", "cp -r docs/x .", "rsync -a docs/ bin/"] {
        assert_eq!(fixture.shell(&envs, command), "ask", "`{command}` must ask when bin is on PATH");
    }
    assert_eq!(fixture.shell(&envs, "cp -r docs/x other/"), "allow");
}

#[test]
fn zip_glob_only_reads_opencode_json_unless_moving_inputs() {
    let fixture = Fixture::new();
    std::fs::write(fixture.project.join("opencode.json"), "{}").expect("write opencode.json");
    std::fs::write(fixture.project.join("README.md"), "hi").expect("write readme");

    for allowed in ["zip x.zip *", "zip -r x.zip *", "zip x.zip opencode.json", "zip -r -n .m x.zip README.md"] {
        assert_eq!(fixture.shell(&[], allowed), "allow", "`{allowed}` only reads opencode.json");
    }
    for asked in [
        "zip -r -n .m x.zip *", "zip -m x.zip *", "zip --move x.zip *", "zip -rm x.zip *", "zip opencode.json README.md",
        "zip x.zip ~/.ssh/id_rsa",
    ] {
        assert_eq!(fixture.shell(&[], asked), "ask", "`{asked}` must ask");
    }
}

#[cfg(unix)]
#[test]
fn plugin_link_walk_cap_asks_when_stopped_early() {
    let fixture = Fixture::new();
    let big = fixture.project.join(".opencode/plugins/big");
    std::fs::create_dir_all(&big).expect("mkdir big");
    for i in 0..2055 {
        std::fs::write(big.join(format!("f{i}.txt")), "").expect("write filler");
    }
    assert_eq!(fixture.check(&[], "notes.txt"), "ask", "edit check must ask when plugin walk hits cap");
    assert_eq!(fixture.shell(&[], "echo x > notes.txt"), "ask", "shell write must ask when plugin walk hits cap");
}

#[test]
fn folder_edit_targets_holding_protected_files_ask_as_rm_rf_does() {
    let fixture = Fixture::new();
    let sub_oc = fixture.project.join("sub_oc");
    let sub_oc_json = fixture.project.join("sub_oc_json");
    let sub_git = fixture.project.join("sub_git");
    let sub_sc = fixture.project.join("sub_sc");
    let sub_cfg = fixture.project.join("sub_cfg");
    let sub_bin = fixture.project.join("sub_bin");
    let sub_clean = fixture.project.join("sub_clean");
    for d in [
        fixture.project.join(".opencode/plugins"),
        sub_oc.join(".opencode/plugins"),
        sub_oc_json.clone(),
        sub_git.join(".git"),
        sub_sc.clone(),
        sub_cfg.clone(),
        sub_bin.clone(),
        sub_clean.clone(),
    ] {
        std::fs::create_dir_all(&d).expect("mkdir");
    }
    std::fs::write(fixture.project.join("opencode.json"), "{}").expect("write");
    std::fs::write(fixture.project.join(".safe-chains.toml"), "").expect("write");
    std::fs::write(sub_oc.join(".opencode/plugins/p.js"), "").expect("write");
    std::fs::write(sub_oc_json.join("opencode.json"), "{}").expect("write");
    std::fs::write(sub_sc.join(".safe-chains.toml"), "").expect("write");
    std::fs::write(sub_cfg.join("custom.json"), "{}").expect("write");
    std::fs::write(sub_bin.join("safe-chains"), "#!/bin/sh\n").expect("write");
    std::fs::write(sub_clean.join("notes.txt"), "hi").expect("write");

    let custom_cfg = sub_cfg.join("custom.json");
    let path_env = PathBuf::from(format!("{}:/usr/bin:/bin", sub_bin.display()));
    let envs = [("OPENCODE_CONFIG", custom_cfg.as_path()), ("PATH", path_env.as_path())];

    let proj = fixture.project.to_string_lossy().into_owned();
    let proj_slash = format!("{proj}/");
    let proj_dot = format!("{proj}/.");
    for target in
        [proj.as_str(), proj_slash.as_str(), proj_dot.as_str(), ".", "sub_oc", "sub_oc_json", "sub_git", "sub_sc", "sub_cfg", "sub_bin"]
    {
        assert_eq!(fixture.check(&envs, target), "ask", "edit check on `{target}` must ask");
        assert_eq!(fixture.shell(&envs, &format!("rm -rf {target}")), "ask", "rm -rf `{target}` must ask");
    }
    assert_eq!(fixture.check(&envs, "sub_clean"), "allow", "clean folder must allow");
    assert_eq!(fixture.shell(&envs, "rm -rf sub_clean"), "allow", "rm -rf clean folder must allow");
}

fn edit_answer(fixture: &Fixture, deny: bool, envelope: &str) -> serde_json::Value {
    let mut command = Command::new(env!("CARGO_BIN_EXE_safe-chains"));
    command.args(["hook", "opencode", "--check-edit"]);
    if deny {
        command.arg("--deny-unapproved");
    }
    command
        .current_dir(&fixture.project)
        .env_clear()
        .env("HOME", &fixture.home)
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("spawn");
    child.stdin.take().expect("stdin").write_all(envelope.as_bytes()).expect("write");
    let output = child.wait_with_output().expect("wait");
    serde_json::from_slice(&output.stdout).unwrap_or_else(|err| {
        panic!("{err}: stdout={} stderr={}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
    })
}

#[test]
fn a_hard_deny_stops_the_edit_and_an_ask_does_not_say_to_confirm() {
    let fixture = Fixture::new();
    let envelope = |paths: &[&str]| serde_json::json!({ "cwd": fixture.project, "root": fixture.project, "paths": paths }).to_string();
    let ask = edit_answer(&fixture, false, &envelope(&[".git/hooks/pre-commit"]));
    let ask_msg = ask["message"].as_str().expect("ask message");
    assert_eq!(ask["effect"], "ask");
    assert!(ask_msg.starts_with("safe-chains did not approve this edit:"), "{ask_msg}");
    assert!(ask_msg.contains("it targets a protected path."), "{ask_msg}");
    assert!(!ask_msg.contains("confirm before running"), "{ask_msg}");

    let deny = edit_answer(&fixture, true, &envelope(&[".git/hooks/pre-commit"]));
    let deny_msg = deny["message"].as_str().expect("deny message");
    assert_eq!(deny["effect"], "deny");
    assert!(deny_msg.starts_with("safe-chains stopped this edit:"), "{deny_msg}");
    assert!(deny_msg.contains("it targets a protected path."), "{deny_msg}");
    assert!(!deny_msg.contains("confirm before running"), "{deny_msg}");

    let settings = edit_answer(&fixture, false, &envelope(&["opencode.json"]));
    let settings_msg = settings["message"].as_str().expect("settings message");
    assert!(settings_msg.contains("it changes OpenCode's settings or plugins, which could turn safe-chains off."), "{settings_msg}");
    let rules = edit_answer(&fixture, false, &envelope(&[".safe-chains.toml"]));
    let rules_msg = rules["message"].as_str().expect("rules message");
    assert!(rules_msg.contains("it changes safe-chains' rules or program."), "{rules_msg}");

    let invalid = serde_json::json!({ "cwd": "relative", "root": fixture.project, "paths": ["x"] }).to_string();
    for stopped in [false, true] {
        let body = edit_answer(&fixture, stopped, &invalid);
        let msg = body["message"].as_str().expect("invalid message");
        let prefix = if stopped { "safe-chains stopped this edit:" } else { "safe-chains did not approve this edit:" };
        assert_eq!(body["effect"], if stopped { "deny" } else { "ask" });
        assert!(msg.starts_with(prefix), "{msg}");
        assert!(msg.contains("it had invalid or missing paths."), "{msg}");
        assert!(!msg.contains("confirm before running"), "{msg}");
    }
    let broken = edit_answer(&fixture, true, "not json");
    let broken_msg = broken["message"].as_str().expect("broken message");
    assert!(broken_msg.starts_with("safe-chains stopped this edit:"), "{broken_msg}");
    assert!(broken_msg.contains("it had invalid or missing paths."), "{broken_msg}");
    assert!(!broken_msg.contains("confirm before running"), "{broken_msg}");
}

/// A harness reports the folder as `getcwd` does, which on macOS spells `/tmp` as `/private/tmp`.
#[cfg(target_os = "macos")]
#[test]
fn a_linked_opencode_file_asks_in_a_project_spelled_under_private() {
    let fixture = Fixture::new_in("/private/tmp");
    let dotfiles = fixture.project.join("dotfiles");
    let tools = fixture.project.join("tools");
    for d in [&dotfiles, &tools, &fixture.project.join(".opencode")] {
        std::fs::create_dir_all(d).expect("mkdir");
    }
    std::fs::write(dotfiles.join("oc.json"), "{}").expect("write config");
    std::os::unix::fs::symlink(dotfiles.join("oc.json"), fixture.home.join(".config/opencode/opencode.json")).expect("link config");
    std::os::unix::fs::symlink(&tools, fixture.project.join(".opencode/plugins")).expect("link plugins");
    assert!(fixture.project.starts_with("/private/tmp"), "{}", fixture.project.display());
    for command in ["echo x > dotfiles/oc.json", "rm -rf dotfiles", "touch tools/x.js"] {
        assert_eq!(fixture.shell(&[], command), "ask", "`{command}` must ask");
    }
    assert_eq!(fixture.shell(&[], "touch notes.txt"), "allow");
}
