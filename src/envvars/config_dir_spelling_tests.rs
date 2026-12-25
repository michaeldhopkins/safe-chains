//! An environment value naming a folder gets an answer no more permissive under any other spelling
//! macOS opens that folder by (the data volume, `/private`, other letter case) than under its plain
//! one, whichever of the value, the project, its parent and `HOME` is spelled that way.

use std::collections::{BTreeMap, BTreeSet};

use super::super::table::{OptionSyntax, Sep, TABLE};
use crate::pathctx::{PathCtx, Root, enter, enter_home};

/// The plain spelling first, then every other one.
fn spellings(path: &str) -> Vec<String> {
    let mut aliases = vec![path.to_string()];
    if path.starts_with("/var/") || path.starts_with("/tmp/") {
        aliases.push(format!("/private{path}"));
        aliases.push(format!("/System/Volumes/Data/private{path}"));
    }
    if path.starts_with('/') {
        aliases.push(format!("/System/Volumes/Data{path}"));
    }
    let mut out = Vec::new();
    for alias in &aliases {
        let capital_projects = alias.replace("/projects", "/PROJECTS");
        let capital_prefix = match alias.rfind("/sc-eq") {
            Some(at) => format!("{}{}", alias[..at].to_uppercase(), &alias[at..]),
            None => alias.clone(),
        };
        for spelled in [alias.clone(), capital_projects, capital_prefix, alias.to_uppercase(), alias.to_lowercase()] {
            let spelled = match spelled.get(..1) {
                Some("~") => spelled,
                _ if path.starts_with('~') => path.to_string(),
                _ => spelled,
            };
            if !out.contains(&spelled) {
                out.push(spelled);
            }
        }
    }
    out
}

/// One variable for each way the table judges a value, with the text in front of the path.
fn judged_variables() -> Vec<(String, String)> {
    let mut by_rule = BTreeMap::new();
    let names: BTreeSet<&String> = TABLE.exact.keys().collect();
    for name in names {
        let rule = &TABLE.exact[name];
        let signature = format!(
            "{:?} {} {:?} {}",
            rule.shape,
            rule.single_value,
            rule.project_path,
            rule.path_flags.iter().map(|f| format!("{:?}{:?}", f.role, f.sep)).collect::<String>()
        );
        by_rule.entry(signature).or_insert_with(|| {
            let mut forms = vec![(name.clone(), String::new())];
            if rule.syntax == OptionSyntax::Standard {
                forms.extend(rule.path_flags.iter().map(|f| {
                    let joint = if f.sep == Sep::Equals { "=" } else { " " };
                    (name.clone(), format!("{}{joint}", f.flag))
                }));
            }
            forms
        });
    }
    by_rule.into_values().flatten().collect()
}

/// One spelling of each kind, for the project and `HOME`: the data volume, `/private`, other letter
/// case, and both together. The value takes every spelling against each.
fn kinds(path: &str) -> Vec<String> {
    let data = |p: &str| format!("/System/Volumes/Data{p}");
    let linked = |p: &str| if p.starts_with("/var/") { format!("/private{p}") } else { p.to_string() };
    let mut out = vec![path.to_string()];
    for spelled in [data(&linked(path)), linked(path), path.to_uppercase(), data(&path.replace("/sc-eq", "/SC-EQ"))] {
        if !out.contains(&spelled) {
            out.push(spelled);
        }
    }
    out
}

struct Project {
    home: &'static str,
}

impl Project {
    fn root(&self) -> String {
        format!("{}/projects/app", self.home)
    }

    fn values(&self) -> Vec<String> {
        let home = self.home;
        [
            "/projects/sibling", "/projects/sibling/cfg", "/projects", "/projects/file", "/projects/app", "/projects/app/sub", "",
            "/.config", "/.ssh",
        ]
        .iter()
        .map(|below| format!("{home}{below}"))
        .chain(["~/projects/sibling", "~/projects", "/tmp/sc-eq", "/opt/sc-eq"].map(String::from))
        .collect()
    }
}

const PROJECTS: [Project; 2] = [Project { home: "/Users/sc-eq-user" }, Project { home: "/var/sc-eq-home" }];

/// The project and `HOME` spellings asked together: each spelled with the other plain, and both
/// spelled the same way.
fn pairs(project: &Project) -> Vec<(String, String)> {
    let (roots, homes) = (kinds(&project.root()), kinds(project.home));
    let mut out: Vec<(String, String)> = roots.iter().cloned().zip(homes.iter().cloned()).collect();
    out.extend(roots.iter().skip(1).map(|root| (root.clone(), homes[0].clone())));
    out.extend(homes.iter().skip(1).map(|home| (roots[0].clone(), home.clone())));
    out
}

/// Every `(value, project, home)` spelling where `allowed` says yes and said no to the plain one.
fn widened(project: &Project, allowed: &dyn Fn(&str) -> bool) -> Vec<String> {
    let ask = |value: &str, root: &str, home: &str| {
        let _home = enter_home(home.to_string());
        let _ctx = enter(PathCtx::new(Some(root.to_string()), Root::Known(root.to_string()), None));
        allowed(value)
    };
    let mut out = Vec::new();
    for value in project.values() {
        if ask(&value, &project.root(), project.home) {
            continue;
        }
        for value_spelled in spellings(&value) {
            for (root, home) in pairs(project) {
                if ask(&value_spelled, &root, &home) {
                    out.push(format!("value={value_spelled} project={root} HOME={home}"));
                }
            }
        }
    }
    out
}

fn report(failures: &BTreeMap<String, Vec<String>>) -> String {
    failures
        .iter()
        .map(|(what, cases)| format!("{what}: {} spellings widen, e.g.\n  {}", cases.len(), cases[..cases.len().min(3)].join("\n  ")))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_command_gets_no_wider_answer_for_another_spelling_of_a_folder() {
    let mut failures = BTreeMap::new();
    for (variable, command) in [("HOME", "git log"), ("HOME", "git status"), ("XDG_CONFIG_HOME", "git log"), ("XDG_CONFIG_HOME", "jj log")]
    {
        for project in &PROJECTS {
            let found = widened(project, &|value| crate::command_verdict(&format!("{variable}={value} {command}")).is_allowed());
            if !found.is_empty() {
                failures.insert(format!("{variable} {command} {}", project.home), found);
            }
        }
    }
    assert!(failures.is_empty(), "{}", report(&failures));
}

fn every_variable_in(project: &Project) {
    let mut failures = BTreeMap::new();
    for (name, before) in judged_variables() {
        let found = widened(project, &|value| super::super::assignment_verdict(&name, &format!("{before}{value}")).is_allowed());
        if !found.is_empty() {
            failures.insert(format!("{name} {before}"), found);
        }
    }
    assert!(failures.is_empty(), "{}", report(&failures));
}

#[test]
fn no_variable_gets_a_wider_answer_for_another_spelling_under_users() {
    every_variable_in(&PROJECTS[0]);
}

#[test]
fn no_variable_gets_a_wider_answer_for_another_spelling_behind_a_system_link() {
    every_variable_in(&PROJECTS[1]);
}

/// Names the disk may treat as one with the plain one.
const RESPELLED: [(&str, &str); 6] =
    [("s", "\u{17F}"), ("k", "\u{212A}"), ("\u{E9}", "e\u{301}"), ("\u{E9}", "\u{C9}"), ("s", "S"), ("app", "APP")];

/// Whether the disk opens one folder by both names, asked in a scratch folder.
fn one_folder_on_disk(plain: &str, other: &str) -> bool {
    use std::os::unix::fs::MetadataExt;
    let scratch = tempfile::tempdir().expect("scratch folder");
    let folder = scratch.path().join(format!("a{plain}b"));
    std::fs::create_dir(&folder).expect("folder");
    let made = std::fs::metadata(&folder).expect("the folder made");
    std::fs::metadata(scratch.path().join(format!("a{other}b"))).is_ok_and(|found| (found.dev(), found.ino()) == (made.dev(), made.ino()))
}

fn disk_equivalents() -> &'static [(&'static str, &'static str)] {
    static FOUND: std::sync::OnceLock<Vec<(&str, &str)>> = std::sync::OnceLock::new();
    FOUND.get_or_init(|| RESPELLED.into_iter().filter(|(plain, other)| one_folder_on_disk(plain, other)).collect())
}

/// `path` with the chosen equivalents swapped in, then perhaps the data volume or `/private`.
fn respell(path: &str, picks: &[bool], prefix: usize) -> String {
    let (tilde, mut spelled) = match path.strip_prefix('~') {
        Some(rest) => ("~", rest.to_string()),
        None => ("", path.to_string()),
    };
    for ((plain, other), pick) in disk_equivalents().iter().zip(picks) {
        if *pick {
            spelled = spelled.replace(plain, other);
        }
    }
    let linked = if spelled.starts_with("/var/") && prefix > 0 { format!("/private{spelled}") } else { spelled.clone() };
    match (tilde, prefix) {
        ("", 1) => format!("/System/Volumes/Data{linked}"),
        ("", 2) => linked,
        _ => format!("{tilde}{spelled}"),
    }
}

#[test]
fn the_disk_opens_one_folder_by_the_names_respelled() {
    for name in [("s", "\u{17F}"), ("k", "\u{212A}"), ("\u{E9}", "e\u{301}"), ("s", "S")] {
        assert!(disk_equivalents().contains(&name), "{name:?}");
    }
}

const FOLDING_HOMES: [&str; 3] = ["/Users/sc-eq-user", "/var/sc-eq-home", "/Users/sc-\u{E9}k-user"];

const PARENTS: [&str; 4] = ["desks", "work", "proj\u{E9}ts", "projects"];

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(3000))]

    #[test]
    fn a_respelled_folder_is_never_approved_where_the_plain_one_is_not(
        which in (0usize..FOLDING_HOMES.len(), 0usize..PARENTS.len(), 0usize..10, 0usize..1000),
        picks in proptest::collection::vec(proptest::bool::ANY, RESPELLED.len() * 3),
        prefixes in (0usize..3, 0usize..3, 0usize..3),
    ) {
        let (home, parent, value, variable) = which;
        let (home, parent) = (FOLDING_HOMES[home], PARENTS[parent]);
        let root = format!("{home}/{parent}/app");
        let values = [
            format!("{home}/{parent}/sib"),
            format!("{home}/{parent}/sib/cfg"),
            format!("{home}/{parent}/sib/.git"),
            format!("{home}/{parent}"),
            root.clone(),
            format!("{root}/sub"),
            home.to_string(),
            format!("{home}/.config"),
            format!("~/{parent}/sib"),
            format!("~/{parent}/sib/.envrc"),
        ];
        let value = &values[value];
        let variables = judged_variables();
        let (name, before) = &variables[variable % variables.len()];
        let ask = |value: &str, root: &str, home: &str| {
            let _home = enter_home(home.to_string());
            let _ctx = enter(PathCtx::new(Some(root.to_string()), Root::Known(root.to_string()), None));
            super::super::assignment_verdict(name, &format!("{before}{value}")).is_allowed()
        };
        let n = RESPELLED.len();
        let spelled = respell(value, &picks[..n], prefixes.0);
        let spelled_root = respell(&root, &picks[n..2 * n], prefixes.1);
        let spelled_home = respell(home, &picks[2 * n..], prefixes.2);
        if ask(&spelled, &spelled_root, &spelled_home) {
            proptest::prop_assert!(
                ask(value, &root, home),
                "{name} {before}: value={spelled} project={spelled_root} HOME={spelled_home} is approved, plain {value} is not"
            );
        }
    }
}
