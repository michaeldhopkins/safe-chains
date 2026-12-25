#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use safe_chains::command_verdict;

fn collect_toml_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read_dir") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            collect_toml_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "toml") {
            out.push(path);
        }
    }
}

#[derive(serde::Deserialize)]
struct CommandsFile {
    #[serde(default)]
    command: Vec<CommandHead>,
}

#[derive(serde::Deserialize)]
struct CommandHead {
    name: String,
    #[serde(default)]
    bare: bool,
    #[serde(default)]
    aliases: Vec<String>,
}

#[derive(serde::Deserialize)]
struct EnvFile {
    #[serde(default)]
    env: std::collections::BTreeMap<String, EnvHead>,
}

#[derive(serde::Deserialize)]
struct EnvHead {
    shape: String,
    /// Names the variable may hold because they are what runs when it is unset.
    #[serde(default)]
    usual: Vec<String>,
}

#[test]
fn bare_only_programs_are_refused_in_program_taking_variables_and_options() {
    let _ = isolate_home::home();
    for cmd in [
        "GIT_EXTERNAL_DIFF=java git diff --no-index /tmp/Evil.java README.md",
        "GIT_EXTERNAL_DIFF=swiftc git diff --no-index /tmp/Evil.swift README.md",
        "GIT_EXTERNAL_DIFF='java --version' git diff --no-index /tmp/Evil.java README.md",
        "GIT_EXTERNAL_DIFF='java #' git diff --no-index /tmp/Evil.java README.md",
        "GIT_EXTERNAL_DIFF='java ; cat' git diff --no-index /tmp/Evil.java README.md",
        "RUSTC_WRAPPER=java cargo check",
        "RUSTC_WRAPPER=java cargo build",
        "RUSTC_WRAPPER=swiftc cargo check",
        "RUSTC_WORKSPACE_WRAPPER=java cargo check",
        "CARGO_BUILD_RUSTC_WRAPPER=java cargo check",
        "RUSTC=java cargo check",
        "GIT_EDITOR=java git status",
        "GIT_EDITOR=swiftc git status",
        "GIT_SEQUENCE_EDITOR=java git status",
        "EDITOR=java ls",
        "VISUAL=java ls",
        "JJ_EDITOR=java jj status",
        "KUBECTL_EXTERNAL_DIFF=java kubectl version --client",
        "npm run test --script-shell=java",
        "npm run test --script-shell java",
        "npm --script-shell=java run test",
        "npm test --script-shell=java",
        "npm run test --script-shell=swiftc",
        "npm run test --script-shell swiftc",
        "npm run test --script-shell=ulimit",
        "npm run test --script-shell ulimit",
        "npm_config_script_shell=java npm run test",
        "npm_config_script_shell=swiftc npm run test",
        "npm_config_script_shell=ulimit npm run test",
        "yarn test --script-shell=java",
        "yarn test --script-shell=swiftc",
        "yarn test --script-shell=ulimit",
        "pnpm list --script-shell=java",
        "pnpm list --script-shell=swiftc",
        "pnpm list --script-shell=ulimit",
    ] {
        assert!(!command_verdict(cmd).is_allowed(), "bare program allowed in slot: {cmd}");
    }
    for ok in [
        "GIT_PAGER=cat git log", "PAGER=less ls", "EDITOR=vim ls", "npm run test --script-shell=cat", "npm run test --script-shell cat",
        "FZF_DEFAULT_COMMAND='fd --type f' fzf",
    ] {
        assert!(command_verdict(ok).is_allowed(), "valid program denied: {ok}");
    }
}

#[test]
fn sweep_every_bare_true_command_across_program_variables_and_options() {
    let _ = isolate_home::home();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    collect_toml_files(&root.join("commands"), &mut files);
    files.sort();
    let mut bare_cmds = BTreeSet::new();
    for file in files {
        let content = std::fs::read_to_string(&file).expect("read toml");
        let parsed: CommandsFile = toml::from_str(&content).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        for c in parsed.command {
            if c.bare {
                bare_cmds.insert(c.name);
                bare_cmds.extend(c.aliases);
            }
        }
    }
    let env_raw = std::fs::read_to_string(root.join("envvars.toml")).expect("envvars.toml");
    let env_file: EnvFile = toml::from_str(&env_raw).expect("parse envvars.toml");
    let cmd_vars: Vec<(String, Vec<String>)> = env_file
        .env
        .into_iter()
        .filter(|(_, e)| e.shape == "command")
        .map(|(k, e)| (k.replace('*', "x86_64_apple_darwin"), e.usual))
        .collect();
    assert!(!bare_cmds.is_empty());
    assert!(!cmd_vars.is_empty());
    for cmd in ["java", "swiftc", "ulimit"] {
        assert!(command_verdict(cmd).is_allowed(), "bare {cmd} precondition");
        for (var, _) in cmd_vars.iter().filter(|(_, usual)| !usual.iter().any(|u| u == cmd)) {
            let line = format!("{var}={cmd} ls");
            assert!(!command_verdict(&line).is_allowed(), "{line}");
        }
        for opt_line in [
            format!("npm run test --script-shell={cmd}"),
            format!("npm run test --script-shell {cmd}"),
            format!("rsync -e {cmd} ./a ./b"),
            format!("git -c core.pager={cmd} log"),
            format!("git -c diff.external={cmd} diff"),
        ] {
            assert!(!command_verdict(&opt_line).is_allowed(), "{opt_line}");
        }
    }
    let mut report = Vec::new();
    for name in &bare_cmds {
        let bare_ok = command_verdict(name).is_allowed();
        let diff_v = command_verdict(&format!("GIT_EXTERNAL_DIFF={name} git diff"));
        let wrap_v = command_verdict(&format!("RUSTC_WRAPPER={name} cargo check"));
        let edit_v = command_verdict(&format!("GIT_EDITOR={name} git status"));
        let shell_v = command_verdict(&format!("npm run test --script-shell={name}"));
        let rsh_v = command_verdict(&format!("rsync -e {name} ./src ./dst"));
        let gp_v = command_verdict(&format!("git -c core.pager={name} log"));
        let ge_v = command_verdict(&format!("git -c diff.external={name} diff"));
        let java_v = command_verdict(&format!("JAVACMD={name} mvn test"));
        let swift_v = command_verdict(&format!("SWIFT_EXEC={name} xcodebuild build"));
        report.push(format!(
            "{name}: bare={bare_ok} GIT_EXTERNAL_DIFF={diff_v:?} RUSTC_WRAPPER={wrap_v:?} GIT_EDITOR={edit_v:?} --script-shell={shell_v:?} rsync-e={rsh_v:?} git-pager={gp_v:?} git-diff-ext={ge_v:?} JAVACMD={java_v:?} SWIFT_EXEC={swift_v:?}"
        ));
    }
    let handler_bare: BTreeSet<&str> = safe_chains::registry::toml_command_names()
        .into_iter()
        .filter(|name| !bare_cmds.contains(*name) && command_verdict(name).is_allowed())
        .collect();
    let mut handler_report = Vec::new();
    for name in &handler_bare {
        let diff_v = command_verdict(&format!("GIT_EXTERNAL_DIFF={name} git diff"));
        let wrap_v = command_verdict(&format!("RUSTC_WRAPPER={name} cargo check"));
        let edit_v = command_verdict(&format!("GIT_EDITOR={name} git status"));
        let shell_v = command_verdict(&format!("npm run test --script-shell={name}"));
        let rsh_v = command_verdict(&format!("rsync -e {name} ./src ./dst"));
        let gp_v = command_verdict(&format!("git -c core.pager={name} log"));
        let ge_v = command_verdict(&format!("git -c diff.external={name} diff"));
        let java_v = command_verdict(&format!("JAVACMD={name} mvn test"));
        let swift_v = command_verdict(&format!("SWIFT_EXEC={name} xcodebuild build"));
        handler_report.push(format!(
            "{name}: bare=true GIT_EXTERNAL_DIFF={diff_v:?} RUSTC_WRAPPER={wrap_v:?} GIT_EDITOR={edit_v:?} --script-shell={shell_v:?} rsync-e={rsh_v:?} git-pager={gp_v:?} git-diff-ext={ge_v:?} JAVACMD={java_v:?} SWIFT_EXEC={swift_v:?}"
        ));
    }
    println!("BARE_SWEEP_COUNT={}\n{}", report.len(), report.join("\n"));
    println!("HANDLER_BARE_SWEEP_COUNT={}\n{}", handler_report.len(), handler_report.join("\n"));
}

#[test]
fn a_program_that_ignores_its_arguments_still_skips_an_editor_or_pager_step() {
    let _ = isolate_home::home();
    for cmd in [
        "GIT_EDITOR=true git rebase --continue", "GIT_EDITOR=true git commit --amend --no-edit", "GIT_SEQUENCE_EDITOR=true git status",
        "EDITOR=true git status", "JJ_EDITOR=false jj st", "GIT_PAGER=true git log", "PAGER=false ls",
        "GIT_EDITOR=/usr/bin/true git status",
    ] {
        assert!(command_verdict(cmd).is_allowed(), "must stay allowed: {cmd}");
    }
}

#[test]
fn javacmd_and_swift_exec_keep_working_for_exact_and_project_values() {
    let _ = isolate_home::home();
    for allowed in [
        "JAVACMD=java mvn test", "JAVACMD=./bin/java mvn test", "SWIFT_EXEC=swiftc xcodebuild build",
        "SWIFT_EXEC=./bin/swiftc xcodebuild build",
    ] {
        assert!(command_verdict(allowed).is_allowed(), "must stay allowed: {allowed}");
    }
    for denied in [
        "JAVACMD=java2 mvn test", "JAVACMD=/tmp/y/java mvn test", "SWIFT_EXEC=swift xcodebuild build",
        "SWIFT_EXEC=notswift xcodebuild build", "SWIFT_EXEC=/tmp/y/evil xcodebuild build",
    ] {
        assert!(!command_verdict(denied).is_allowed(), "must stay denied: {denied}");
    }
}
