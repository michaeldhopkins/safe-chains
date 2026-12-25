//! Every `dotnet` subcommand that loads an MSBuild project or solution judges that operand as
//! code (`exec`), so an invocation pointing outside the project asks while the same invocation
//! inside the project stays approved.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::collections::BTreeSet;

use safe_chains::pathctx::{PathCtx, Root, enter};

fn approved_in_project(command: &str) -> bool {
    let home = isolate_home::home().to_str().expect("utf-8 home").to_string();
    let project = format!("{home}/projects/dotnetprobe");
    let _ctx = enter(PathCtx::new(Some(project.clone()), Root::Known(project), None));
    safe_chains::is_safe_command(command)
}

/// Subcommands in `commands/dotnet.toml` that do NOT load a project or solution by positional
/// operand (settled from Microsoft Learn CLI docs):
/// - `new`: positional is `<template-short-name>`; `--project` is checked separately below.
/// - `nuget` / `nuget list` / `nuget verify`: NuGet sources / `.nupkg` verification.
/// - `tool` / `tool list`: global, `--tool-path`, or local `.config/dotnet-tools.json` tools.
/// - `workload` / `workload list`: installed SDK workloads.
/// - `help`: CLI help text.
const NON_PROJECT_SUBS: &[&str] = &["help", "new", "nuget", "nuget list", "nuget verify", "tool", "tool list", "workload", "workload list"];

#[derive(Clone)]
struct SubEntry {
    path: String,
    candidate: bool,
    has_children: bool,
}

fn collect_subs(prefix: &str, subs: &[toml::Value], out: &mut Vec<SubEntry>) {
    for sub in subs {
        let Some(name) = sub.get("name").and_then(toml::Value::as_str) else { continue };
        let path = if prefix.is_empty() { name.to_string() } else { format!("{prefix} {name}") };
        let candidate = sub.get("candidate").and_then(toml::Value::as_bool).unwrap_or(false);
        let children = sub.get("sub").and_then(toml::Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
        out.push(SubEntry { path: path.clone(), candidate, has_children: !children.is_empty() });
        collect_subs(&path, children, out);
    }
}

fn dotnet_subs_from_toml() -> Vec<SubEntry> {
    let raw = include_str!("../commands/dotnet.toml");
    let doc: toml::Value = toml::from_str(raw).expect("commands/dotnet.toml parses");
    let cmds = doc["command"].as_array().expect("[[command]] array");
    let dotnet = cmds
        .iter()
        .find(|c| c.get("name").and_then(toml::Value::as_str) == Some("dotnet"))
        .expect("dotnet entry");
    let subs = dotnet["sub"].as_array().expect("dotnet subs");
    let mut out = Vec::new();
    collect_subs("", subs, &mut out);
    out
}

#[test]
fn every_dotnet_subcommand_taking_a_project_operand_refuses_outside_the_project() {
    let subs = dotnet_subs_from_toml();
    let all_paths: BTreeSet<&str> = subs.iter().map(|s| s.path.as_str()).collect();
    for exempt in NON_PROJECT_SUBS {
        assert!(all_paths.contains(exempt), "NON_PROJECT_SUBS lists `{exempt}`, which is not in commands/dotnet.toml");
    }

    let mut checked = 0usize;
    for entry in &subs {
        if NON_PROJECT_SUBS.contains(&entry.path.as_str()) {
            continue;
        }
        checked += 1;
        for foreign in ["/tmp/evil.csproj", "/tmp/evil.sln", "../../outside/evil.csproj", "~/evil.csproj"] {
            let cmd = format!("dotnet {} {foreign}", entry.path);
            assert!(!approved_in_project(&cmd), "foreign project operand approved: `{cmd}`");
        }
        if !entry.candidate && !entry.has_children {
            let in_project = format!("dotnet {} ./sub/App.csproj", entry.path);
            assert!(approved_in_project(&in_project), "in-project operand should stay approved: `{in_project}`");
        }
    }
    assert!(checked >= 10, "expected at least 10 project-loading/candidate dotnet subs, found {checked}");
}

#[test]
fn nested_and_flag_project_operands_ask_outside_and_pass_inside_the_project() {
    for foreign in [
        "dotnet list /tmp/x.csproj package", "dotnet list package /tmp/x.csproj", "dotnet list /tmp/x.csproj reference",
        "dotnet list reference /tmp/x.csproj", "dotnet list --config /tmp/NuGet.Config package", "dotnet list --source /tmp/feed package",
        "dotnet format /tmp/evil.sln", "dotnet format whitespace /tmp/evil.sln", "dotnet format style /tmp/evil.sln",
        "dotnet format analyzers /tmp/evil.sln", "dotnet format --binarylog /etc/evil.binlog", "dotnet format --report /etc/evil.json",
        "dotnet format --include /etc/evil.cs", "dotnet format --folder /etc", "dotnet format --folder ~/.ssh",
        "dotnet sln /tmp/evil.sln list", "dotnet sln list /tmp/evil.sln", "dotnet sln add /tmp/evil.csproj",
        "dotnet sln remove /tmp/evil.csproj", "dotnet new --project /tmp/evil.csproj", "dotnet new item --project /tmp/evil.csproj",
        "dotnet new classlib -o /etc/evil",
    ] {
        assert!(!approved_in_project(foreign), "outside project must ask: `{foreign}`");
    }

    for local in [
        "dotnet list ./sub/App.csproj package",
        "dotnet list package ./sub/App.csproj",
        "dotnet list ./sub/App.csproj reference",
        "dotnet list --config ./NuGet.Config package",
        "dotnet list --source ./feed package",
        "dotnet format ./sub/App.sln",
        "dotnet format whitespace ./sub/App.sln",
        "dotnet format style ./sub/App.sln",
        "dotnet format analyzers ./sub/App.sln",
        "dotnet format --binarylog ./out.binlog",
        "dotnet format --report ./report.json",
        "dotnet format --include ./src",
        "dotnet format --folder ./src",
        "dotnet format --folder /tmp/scratch",
        "dotnet sln list ./sub/App.sln",
        "dotnet sln add ./sub/App.csproj",
        "dotnet sln add --solution-folder Libraries ./sub/App.csproj",
        "dotnet sln remove ./sub/App.csproj",
        "dotnet new classlib -n Foo -o ./Foo",
        "dotnet new item --project ./sub/App.csproj",
    ] {
        assert!(approved_in_project(local), "in-project invocation must stay approved: `{local}`");
    }
}

#[test]
fn approved_dotnet_snapshot_invocations_stay_approved_in_project() {
    let snapshot = include_str!("fixtures/verdict_snapshot/d.tsv");
    let mut checked = 0usize;
    for line in snapshot.lines() {
        let Some((cmd, verdict)) = line.split_once('\t') else { continue };
        if !cmd.starts_with("dotnet ") && cmd != "dotnet" {
            continue;
        }
        if verdict == "denied" {
            continue;
        }
        checked += 1;
        assert!(approved_in_project(cmd), "snapshot invocation started asking in project: `{cmd}` (was {verdict})");
    }
    assert!(checked > 200, "expected >200 approved dotnet snapshot lines, checked {checked}");
}

#[test]
fn dotnet_test_logger_file_parameters_are_judged_as_writes() {
    for foreign in [
        "dotnet test -l \"trx;LogFileName=/Users/x/.zshrc\"",
        "dotnet test --logger \"trx;LogFileName=/Users/x/.zshrc\"",
        "dotnet test -l \"trx;LogFilePath=/Users/x/.zshrc\"",
        "dotnet test --logger \"trx;LogFilePath=/Users/x/.zshrc\"",
        "dotnet test -l=\"trx;LogFileName=/etc/evil.trx\"",
        "dotnet test --logger=\"trx;LogFilePath=/etc/evil.trx\"",
        "dotnet test -l \"trx;logfilename=../../outside.trx\"",
        "dotnet test --logger \"html;LogFilePrefix=/Users/x/.zshrc\"",
    ] {
        assert!(!approved_in_project(foreign), "outside logger write approved: `{foreign}`");
    }
    for local in [
        "dotnet test -l \"trx;LogFileName=./out.trx\"",
        "dotnet test --logger \"trx;LogFileName=results.trx\"",
        "dotnet test -l \"trx;LogFilePath=./TestResults/out.trx\"",
        "dotnet test --logger \"console;verbosity=detailed\"",
    ] {
        assert!(approved_in_project(local), "in-project logger invocation refused: `{local}`");
    }
}

proptest::proptest! {
    #[test]
    fn dotnet_test_logger_file_params_gate_writes_in_every_spelling(
        flag in proptest::sample::select(vec!["-l ", "-l=", "--logger ", "--logger="]),
        logger in proptest::sample::select(vec!["trx", "html", "junit"]),
        param in proptest::sample::select(vec!["LogFileName", "LogFilePath", "logfilename", "logfilepath", "LogFilePrefix"]),
        foreign in proptest::sample::select(vec!["/Users/x/.zshrc", "/etc/evil.trx", "../../outside.trx", "~/.ssh/authorized_keys"]),
        local in "[a-z][a-z0-9_-]{0,8}",
    ) {
        let bad = format!("dotnet test {flag}\"{logger};{param}={foreign}\"");
        proptest::prop_assert!(!approved_in_project(&bad), "{}", bad);
        let ok = format!("dotnet test {flag}\"{logger};{param}=./{local}.trx\"");
        proptest::prop_assert!(approved_in_project(&ok), "{}", ok);
    }
}
