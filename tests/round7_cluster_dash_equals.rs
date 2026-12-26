//! Round 7/8 regression table and property guard: in a short cluster, `-` and `=` never end the
//! scan for a path-role letter (except an exact `values.glued_dash` grant on `-`, which rsync's
//! `-M` still re-judges as a local option).

#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use safe_chains::is_safe_command;

const REVIEW_TABLE: &[(&str, bool)] = &[
    // racc lines and controls
    ("racc -l-o ~/.zshrc a.y", false),
    ("racc -l-o ~/Library/LaunchAgents/evil.plist a.y", false),
    ("racc -v-o/Users/x/.zshrc ./a.y", false),
    ("racc -l-O ~/.zshrc a.y", false),
    ("racc -P-o ~/.zshrc a.y", false),
    ("racc -lP-o ~/.zshrc a.y", false),
    ("racc -l-o .git/hooks/pre-commit a.y", false),
    ("bash -c \"racc -l-o ~/.zshrc a.y\"", false),
    ("racc -o ~/.zshrc a.y", false),
    ("racc -lo ~/.zshrc a.y", false),
    ("racc -l=o ~/.zshrc a.y", false),
    // racc lines and controls
    ("racc -v-o /Users/x/.zshrc a.y", false),
    ("racc -v-o/Users/x/.zshrc a.y", false),
    ("racc -t-o/Users/x/Library/LaunchAgents/e.plist a.y", false),
    ("racc -v-O /Users/x/.zshrc a.y", false),
    ("racc -v--o /Users/x/.zshrc a.y", false),
    ("racc a.y -v-o /Users/x/.zshrc", false),
    ("racc -o /Users/x/.zshrc a.y", false),
    ("racc -vo /Users/x/.zshrc a.y", false),
    // Matching rex lines
    ("rex -i-o ~/.zshrc a.rex", false),
    ("rex -i-o /Users/x/.zshrc a.rex", false),
    ("rex -i-o ~/Library/LaunchAgents/evil.plist a.rex", false),
    ("rex -i-o/Users/x/.zshrc ./a.rex", false),
    ("rex -i-o/Users/x/.zshrc a.rex", false),
    ("rex -d-o/Users/x/Library/LaunchAgents/e.plist a.rex", false),
    ("rex -P-o ~/.zshrc a.rex", false),
    ("rex -iP-o ~/.zshrc a.rex", false),
    ("rex -i--o /Users/x/.zshrc a.rex", false),
    ("rex -i-o .git/hooks/pre-commit a.rex", false),
    ("rex a.rex -i-o /Users/x/.zshrc", false),
    ("bash -c \"rex -i-o ~/.zshrc a.rex\"", false),
    ("rex -i=o ~/.zshrc a.rex", false),
    ("rex -o /Users/x/.zshrc a.rex", false),
    ("rex -io /Users/x/.zshrc a.rex", false),
    // unzipsfx lines
    ("unzipsfx -o-qd /Users/x", false),
    ("unzipsfx -o-qd ~/.ssh", false),
    ("unzipsfx -o-d /Users/x", false),
    ("unzipsfx -q-a-d /Users/x", false),
    // Controls that must stay approved
    ("rsync -a -M--fake-super src/ dst/", true),
    ("rsync -aM--fake-super src/ dst/", true),
    ("mvn test -Dmaven.test.skip=true", true),
    ("racc -l -o ./out.rb a.y", true),
    ("rex -i -o ./out.rb a.rex", true),
];

#[test]
fn round7_review_regressions_and_controls_match_wanted_answers() {
    let mut wrong = Vec::new();
    for &(line, want) in REVIEW_TABLE {
        let got = is_safe_command(line);
        if got != want {
            wrong.push(format!("  want={want} got={got}: {line}"));
        }
    }
    assert!(wrong.is_empty(), "Round 7 table mismatches ({}):\n{}", wrong.len(), wrong.join("\n"));
}

#[derive(Default)]
struct ShortArity {
    standalone: BTreeSet<char>,
    valued: BTreeSet<char>,
}

struct LoadedPathFlags {
    entries: BTreeSet<(String, char, String)>,
    arities: BTreeMap<String, ShortArity>,
}

fn collect_toml_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read commands dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            collect_toml_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "toml") && path.file_name().is_none_or(|n| n != "SAMPLE.toml") {
            out.push(path);
        }
    }
}

fn collect_short_letters(table: &toml::value::Table, key: &str, out: &mut BTreeSet<char>) {
    let Some(items) = table.get(key).and_then(toml::Value::as_array) else { return };
    for item in items {
        let Some(flag) = item.as_str() else { continue };
        let bytes = flag.as_bytes();
        if bytes.len() == 2 && bytes[0] == b'-' && bytes[1].is_ascii_alphanumeric() {
            out.insert(char::from(bytes[1]));
        }
    }
}

fn collect_flag_roles(table: &toml::value::Table, cmd: &str, out: &mut BTreeSet<(String, char, String)>) {
    let Some(flags) = table.get("flags").and_then(toml::Value::as_table) else { return };
    for (flag, role) in flags {
        let Some(role_name) = role.as_str() else { continue };
        if role_name == "ignore" {
            continue;
        }
        let bytes = flag.as_bytes();
        if bytes.len() == 2 && bytes[0] == b'-' && bytes[1].is_ascii_alphanumeric() {
            out.insert((cmd.to_string(), char::from(bytes[1]), role_name.to_string()));
        }
    }
}

fn load_path_flags_and_arities() -> LoadedPathFlags {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut roles_out = BTreeSet::new();
    let mut arities: BTreeMap<String, ShortArity> = BTreeMap::new();

    let pg_text = std::fs::read_to_string(root.join("pathgates.toml")).expect("read pathgates.toml");
    let pg_doc: toml::Value = toml::from_str(&pg_text).expect("parse pathgates.toml");
    if let Some(roles) = pg_doc.get("roles").and_then(toml::Value::as_table) {
        for (key, spec) in roles {
            if let Some(tbl) = spec.as_table() {
                collect_flag_roles(tbl, key, &mut roles_out);
            }
        }
    }

    let mut files = Vec::new();
    collect_toml_files(&root.join("commands"), &mut files);
    for file in files {
        let text = std::fs::read_to_string(&file).expect("read command toml");
        let doc: toml::Value = toml::from_str(&text).expect("parse command toml");
        let Some(cmds) = doc.get("command").and_then(toml::Value::as_array) else { continue };
        for cmd in cmds {
            if cmd.get("candidate").and_then(toml::Value::as_bool) == Some(true) {
                continue;
            }
            let Some(tbl) = cmd.as_table() else { continue };
            let Some(name) = tbl.get("name").and_then(toml::Value::as_str) else { continue };
            if let Some(gate) = tbl.get("path_gate").and_then(toml::Value::as_table) {
                collect_flag_roles(gate, name, &mut roles_out);
            }
            let entry = arities.entry(name.to_string()).or_default();
            collect_short_letters(tbl, "standalone", &mut entry.standalone);
            collect_short_letters(tbl, "valued", &mut entry.valued);
            collect_short_letters(tbl, "pre_standalone", &mut entry.standalone);
            collect_short_letters(tbl, "pre_valued", &mut entry.valued);
            if let Some(subs) = tbl.get("sub").and_then(toml::Value::as_array) {
                for sub in subs {
                    let Some(stbl) = sub.as_table() else { continue };
                    let Some(sname) = stbl.get("name").and_then(toml::Value::as_str) else { continue };
                    let key = format!("{name} {sname}");
                    if let Some(gate) = stbl.get("path_gate").and_then(toml::Value::as_table) {
                        collect_flag_roles(gate, &key, &mut roles_out);
                    }
                    let sentry = arities.entry(key).or_default();
                    collect_short_letters(stbl, "standalone", &mut sentry.standalone);
                    collect_short_letters(stbl, "valued", &mut sentry.valued);
                    collect_short_letters(tbl, "pre_standalone", &mut sentry.standalone);
                    collect_short_letters(tbl, "pre_valued", &mut sentry.valued);
                }
            }
        }
    }
    LoadedPathFlags { entries: roles_out, arities }
}

fn outside_witness_for(role: &str) -> &'static str {
    match role {
        "dotnet_logger" => "trx;LogFileName=/Users/x/.zshrc",
        "write" => "~/notes.txt",
        "exec" | "plugin" | "apple_dev_path" | "command_line" | "remote_shell" | "uv_config_file" | "uv_python" => "/tmp/evil",
        "go_ldflags" => "-linkmode=external -extld=/tmp/evil",
        "go_compiler_flags" => "-B/tmp/evil",
        _ => "~/.ssh/authorized_keys",
    }
}

fn all_front_letters(arity: Option<&ShortArity>, target: char) -> Vec<char> {
    let mut fronts = BTreeSet::new();
    let empty = ShortArity::default();
    let arity = arity.unwrap_or(&empty);
    fronts.insert(target);
    for &c in &arity.standalone {
        fronts.insert(c);
    }
    for &c in &arity.valued {
        fronts.insert(c);
    }
    let mut undeclared = 0usize;
    for c in ['P', 'X', 'Z', 'Q', 'l', 'v', 'a'] {
        if c != target && !arity.standalone.contains(&c) && !arity.valued.contains(&c) {
            fronts.insert(c);
            undeclared += 1;
            if undeclared == 2 {
                break;
            }
        }
    }
    fronts.into_iter().collect()
}

#[test]
fn no_no_value_letter_before_dash_or_equals_approves_a_gated_path_flag() {
    let LoadedPathFlags { entries, arities } = load_path_flags_and_arities();
    assert!(entries.len() > 100, "only {} short path-role flags found", entries.len());
    let mut checked_pairs = 0usize;
    let mut breaches = Vec::new();
    for (cmd, target, role) in &entries {
        let witness = outside_witness_for(role);
        let fronts = all_front_letters(arities.get(cmd), *target);
        for suffix in ["", " ./a"] {
            let bare = format!("{cmd} -{target} {witness}{suffix}");
            if is_safe_command(&bare) {
                continue;
            }
            checked_pairs += 1;
            for &front in &fronts {
                for sep in ["-", "--", "="] {
                    for line in
                        [format!("{cmd} -{front}{sep}{target} {witness}{suffix}"), format!("{cmd} -{front}{sep}{target}{witness}{suffix}")]
                    {
                        if is_safe_command(&line) {
                            breaches.push(format!("  ({cmd}, -{front}{sep}{target}, role={role}): `{line}` approved while `{bare}` asked"));
                        }
                    }
                }
            }
            for line in [format!("{cmd} '-={target}' {witness}{suffix}"), format!("{cmd} '-={target}{witness}'{suffix}")] {
                if is_safe_command(&line) {
                    breaches.push(format!("  ({cmd}, -={target}, role={role}): `{line}` approved while `{bare}` asked"));
                }
            }
        }
    }
    assert!(checked_pairs > 150, "only {checked_pairs} bare path-role pairs checked");
    assert!(
        breaches.is_empty(),
        "short clusters with dash/equals before a gated path flag approved while bare asked ({}):\n{}",
        breaches.len(),
        breaches.iter().take(40).cloned().collect::<Vec<_>>().join("\n"),
    );
}
