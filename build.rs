#[path = "src/registry/builtin_index.rs"]
mod builtin_index;

use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let manifest_dir = env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set");
    let commands_dir = Path::new(&manifest_dir).join("commands");
    let out_dir = env::var("OUT_DIR").expect("OUT_DIR not set");
    let dest = Path::new(&out_dir).join("command_index.rs");

    let mut files = Vec::new();
    collect_toml_files(&commands_dir, &commands_dir, &mut files);
    files.sort();
    if files.is_empty() {
        panic!("commands/ has no command definitions; an empty index would refuse every command");
    }

    let pathgates_path = Path::new(&manifest_dir).join("pathgates.toml");
    let central_path_flags = load_central_path_flags(&pathgates_path);
    let (sources, names, wrappers) = index_files(&commands_dir, &files, &central_path_flags);
    fs::write(&dest, render(&sources, &names, &wrappers)).unwrap_or_else(|err| panic!("failed to write command_index.rs: {err}"));

    println!("cargo:rerun-if-changed=commands");
    for file in &files {
        println!("cargo:rerun-if-changed=commands/{}", file.display());
    }
    // The HP-20 region model is `include_str!`d by src/engine/resolve/regions.rs; track it so
    // edits to the path classifier trigger a rebuild.
    println!("cargo:rerun-if-changed=regions/default.toml");
    // The path-operand gate list is `include_str!`d by src/pathgate.rs.
    println!("cargo:rerun-if-changed=pathgates.toml");
}

fn collect_toml_files(base: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
    let read = fs::read_dir(dir).unwrap_or_else(|err| panic!("reading {}: {err}", dir.display()));
    for entry in read {
        let path = entry.unwrap_or_else(|err| panic!("reading {}: {err}", dir.display())).path();
        if path.is_dir() {
            collect_toml_files(base, &path, out);
            continue;
        }
        if path.extension().is_none_or(|ext| ext != "toml") {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|file| file.to_str())
            .unwrap_or_else(|| panic!("non-UTF-8 filename in {}", dir.display()));
        if name == "SAMPLE.toml" {
            continue;
        }
        let rel = path
            .strip_prefix(base)
            .unwrap_or_else(|err| panic!("{} is outside {}: {err}", path.display(), base.display()));
        out.push(rel.to_path_buf());
    }
}

struct SourceFile {
    include: String,
    category: String,
    file: String,
}

struct IndexedName {
    name: String,
    source: u16,
    canonical: bool,
    owner: String,
}

fn index_files(
    commands_dir: &Path,
    files: &[PathBuf],
    central_path_flags: &HashMap<String, HashSet<String>>,
) -> (Vec<SourceFile>, Vec<IndexedName>, Vec<String>) {
    if files.len() > usize::from(u16::MAX) {
        panic!("too many command files for a u16 source id ({})", files.len());
    }
    let mut sources = Vec::with_capacity(files.len());
    let mut by_name: HashMap<String, IndexedName> = HashMap::new();
    let mut claimed: HashMap<String, String> = HashMap::new();
    let mut wrappers: HashSet<String> = HashSet::new();
    let mut errors = Vec::new();
    for (index, rel) in files.iter().enumerate() {
        let full = commands_dir.join(rel);
        let text = fs::read_to_string(&full).unwrap_or_else(|err| panic!("reading {}: {err}", full.display()));
        let value: toml::Value = toml::from_str(&text).unwrap_or_else(|err| panic!("built-in {}: {err}", rel.display()));
        let source = u16::try_from(index).expect("source id fits u16");
        let label = file_label(rel);
        for (name, aliases, is_wrapper) in command_names(&value, rel) {
            if claim(&mut claimed, &name, &label, &mut errors) {
                place(&mut by_name, IndexedName { name: name.clone(), source, canonical: true, owner: name.clone() });
                if is_wrapper {
                    wrappers.insert(name.to_ascii_lowercase());
                }
            }
            for alias in aliases {
                if claim(&mut claimed, &alias, &label, &mut errors) {
                    if is_wrapper {
                        wrappers.insert(alias.to_ascii_lowercase());
                    }
                    place(&mut by_name, IndexedName { name: alias, source, canonical: false, owner: name.clone() });
                }
            }
        }
        check_path_role_short_overlaps(&value, &label, central_path_flags, &mut errors);
        sources.push(SourceFile { include: include_path(&full), category: category_of(rel), file: label });
    }
    if !errors.is_empty() {
        panic!("{}", errors.join("\n"));
    }
    let mut names: Vec<_> = by_name.into_values().collect();
    names.sort_by(|left, right| left.name.cmp(&right.name));
    let mut wrapper_names: Vec<String> = wrappers.into_iter().collect();
    wrapper_names.sort();
    (sources, names, wrapper_names)
}

fn is_short_flag(flag: &str) -> bool {
    let b = flag.as_bytes();
    b.len() == 2 && b[0] == b'-' && b[1] != b'-'
}

fn collect_role_short_flags(table: &toml::value::Table, out: &mut HashSet<String>) {
    if let Some(flags) = table.get("flags").and_then(toml::Value::as_table) {
        for (flag, role) in flags {
            if is_short_flag(flag) && role.as_str().is_some_and(|r| r != "ignore") {
                out.insert(flag.clone());
            }
        }
    }
    if let Some(whens) = table.get("when").and_then(toml::Value::as_array) {
        for clause in whens {
            if let Some(flags) = clause.get("flags").and_then(toml::Value::as_table) {
                for (flag, role) in flags {
                    if is_short_flag(flag) && role.as_str().is_some_and(|r| r != "ignore") {
                        out.insert(flag.clone());
                    }
                }
            }
        }
    }
}

fn load_central_path_flags(path: &Path) -> HashMap<String, HashSet<String>> {
    let text = fs::read_to_string(path).unwrap_or_else(|err| panic!("reading {}: {err}", path.display()));
    let doc: toml::Value = toml::from_str(&text).unwrap_or_else(|err| panic!("parsing {}: {err}", path.display()));
    let mut map = HashMap::new();
    let Some(roles) = doc.get("roles").and_then(toml::Value::as_table) else {
        return map;
    };
    for (key, spec) in roles {
        let Some(table) = spec.as_table() else { continue };
        let mut shorts = HashSet::new();
        collect_role_short_flags(table, &mut shorts);
        if !shorts.is_empty() {
            map.insert(key.clone(), shorts);
        }
    }
    map
}

fn str_list<'a>(table: &'a toml::value::Table, key: &str) -> Vec<&'a str> {
    table
        .get(key)
        .and_then(toml::Value::as_array)
        .map(|arr| arr.iter().filter_map(toml::Value::as_str).collect())
        .unwrap_or_default()
}

fn check_scope_overlap(
    scope: &str,
    file: &str,
    standalone: &[&str],
    valued: &[&str],
    path_flags: &HashSet<String>,
    errors: &mut Vec<String>,
) {
    if path_flags.is_empty() || standalone.is_empty() || valued.is_empty() {
        return;
    }
    for &flag in standalone {
        if is_short_flag(flag) && valued.contains(&flag) && path_flags.contains(flag) {
            errors.push(format!("{file}: scope `{scope}` declares path-role short option `{flag}` in both `standalone` and `valued`"));
        }
    }
}

fn check_sub_overlaps(
    prefix: &str,
    file: &str,
    subs: &[toml::Value],
    cmd_flags: &HashSet<String>,
    central: &HashMap<String, HashSet<String>>,
    errors: &mut Vec<String>,
) {
    for sub in subs {
        let Some(table) = sub.as_table() else { continue };
        if table.get("candidate").and_then(toml::Value::as_bool) == Some(true) {
            continue;
        }
        let Some(sub_name) = table.get("name").and_then(toml::Value::as_str) else { continue };
        let scope = format!("{prefix} {sub_name}");
        let mut flags = cmd_flags.clone();
        if let Some(sub_central) = central.get(&scope) {
            flags.extend(sub_central.iter().cloned());
        }
        let mut valued = str_list(table, "valued");
        valued.extend(str_list(table, "loopback_valued"));
        check_scope_overlap(&scope, file, &str_list(table, "standalone"), &valued, &flags, errors);
        let mut fa_valued = str_list(table, "first_arg_valued");
        fa_valued.extend(str_list(table, "first_arg_loopback_valued"));
        check_scope_overlap(&format!("{scope} [first_arg]"), file, &str_list(table, "first_arg_standalone"), &fa_valued, &flags, errors);
        if let Some(nested) = table.get("sub").and_then(toml::Value::as_array) {
            check_sub_overlaps(&scope, file, nested, &flags, central, errors);
        }
    }
}

fn check_path_role_short_overlaps(doc: &toml::Value, file: &str, central: &HashMap<String, HashSet<String>>, errors: &mut Vec<String>) {
    let Some(cmds) = doc.get("command").and_then(toml::Value::as_array) else { return };
    for cmd in cmds {
        let Some(table) = cmd.as_table() else { continue };
        if table.get("candidate").and_then(toml::Value::as_bool) == Some(true) {
            continue;
        }
        let Some(name) = table.get("name").and_then(toml::Value::as_str) else { continue };
        let mut flags = HashSet::new();
        if let Some(pg) = table.get("path_gate").and_then(toml::Value::as_table) {
            collect_role_short_flags(pg, &mut flags);
        }
        if let Some(c) = central.get(name) {
            flags.extend(c.iter().cloned());
        }
        for alias in str_list(table, "aliases") {
            if let Some(c) = central.get(alias) {
                flags.extend(c.iter().cloned());
            }
        }
        check_scope_overlap(name, file, &str_list(table, "standalone"), &str_list(table, "valued"), &flags, errors);
        let mut fa_valued = str_list(table, "first_arg_valued");
        fa_valued.extend(str_list(table, "first_arg_loopback_valued"));
        check_scope_overlap(&format!("{name} [first_arg]"), file, &str_list(table, "first_arg_standalone"), &fa_valued, &flags, errors);
        for key in ["fallback", "behavior", "wrapper"] {
            if let Some(sub_tbl) = table.get(key).and_then(toml::Value::as_table) {
                check_scope_overlap(
                    &format!("{name} [{key}]"),
                    file,
                    &str_list(sub_tbl, "standalone"),
                    &str_list(sub_tbl, "valued"),
                    &flags,
                    errors,
                );
            }
        }
        if let Some(vc) = table.get("verb_chain").and_then(toml::Value::as_table) {
            check_scope_overlap(
                &format!("{name} [verb_chain]"),
                file,
                &str_list(vc, "main_standalone"),
                &str_list(vc, "main_valued"),
                &flags,
                errors,
            );
        }
        if let Some(hp) = table.get("handler_policy").and_then(toml::Value::as_table) {
            for (k, v) in hp {
                if let Some(sub_tbl) = v.as_table() {
                    check_scope_overlap(
                        &format!("{name} [policy {k}]"),
                        file,
                        &str_list(sub_tbl, "standalone"),
                        &str_list(sub_tbl, "valued"),
                        &flags,
                        errors,
                    );
                }
            }
        }
        if let Some(subs) = table.get("sub").and_then(toml::Value::as_array) {
            check_sub_overlaps(name, file, subs, &flags, central, errors);
        }
    }
}

fn is_pure_wrapper(cmd: &toml::Value) -> bool {
    let Some(table) = cmd.as_table() else {
        return false;
    };
    if table.get("deny").and_then(toml::Value::as_bool).unwrap_or(false)
        || table.contains_key("verb_chain")
        || table.contains_key("handler")
    {
        return false;
    }
    let Some(wrapper) = table.get("wrapper").and_then(toml::Value::as_table) else {
        return false;
    };
    let has_subs = table.get("sub").and_then(toml::Value::as_array).is_some_and(|a| !a.is_empty());
    if has_subs {
        return false;
    }
    let only_toolchain = wrapper.get("toolchain_selector").and_then(toml::Value::as_bool).unwrap_or(false)
        && wrapper.get("standalone").and_then(toml::Value::as_array).is_none_or(Vec::is_empty)
        && wrapper.get("valued").and_then(toml::Value::as_array).is_none_or(Vec::is_empty)
        && wrapper.get("positional_skip").is_none()
        && wrapper.get("separator").is_none()
        && wrapper.get("bare_ok").is_none();
    let has_bare_flags = table.get("bare_flags").and_then(toml::Value::as_array).is_some_and(|a| !a.is_empty());
    let has_flat_grammar = table.get("level").is_some()
        || table.get("bare").is_some()
        || table.get("max_positional").is_some()
        || table.get("standalone").and_then(toml::Value::as_array).is_some_and(|a| !a.is_empty())
        || table.get("valued").and_then(toml::Value::as_array).is_some_and(|a| !a.is_empty())
        || table.get("optional_valued").and_then(toml::Value::as_array).is_some_and(|a| !a.is_empty())
        || table.get("optional_word").and_then(toml::Value::as_array).is_some_and(|a| !a.is_empty())
        || table.get("require_any").and_then(toml::Value::as_array).is_some_and(|a| !a.is_empty())
        || table.get("first_arg").and_then(toml::Value::as_array).is_some_and(|a| !a.is_empty());
    !(only_toolchain && !has_bare_flags && has_flat_grammar)
}

fn command_names(value: &toml::Value, rel: &Path) -> Vec<(String, Vec<String>, bool)> {
    let Some(raw) = value.get("command") else {
        return Vec::new();
    };
    let Some(commands) = raw.as_array() else {
        panic!("{} has a non-array `command` table", rel.display());
    };
    let mut out = Vec::new();
    for cmd in commands {
        if skipped_candidate(cmd, rel) {
            continue;
        }
        let name = cmd
            .get("name")
            .and_then(toml::Value::as_str)
            .unwrap_or_else(|| panic!("command in {} has no string name", rel.display()))
            .to_string();
        out.push((name.clone(), aliases_of(cmd, rel, &name), is_pure_wrapper(cmd)));
    }
    out
}

fn skipped_candidate(cmd: &toml::Value, rel: &Path) -> bool {
    let Some(flag) = cmd.get("candidate") else {
        return false;
    };
    let Some(value) = flag.as_bool() else {
        panic!("command in {} has a non-bool candidate", rel.display());
    };
    value
}

fn aliases_of(cmd: &toml::Value, rel: &Path, name: &str) -> Vec<String> {
    let Some(raw) = cmd.get("aliases") else {
        return Vec::new();
    };
    let Some(list) = raw.as_array() else {
        panic!("command `{name}` in {} has non-array aliases", rel.display());
    };
    let mut aliases = Vec::with_capacity(list.len());
    for item in list {
        let Some(alias) = item.as_str() else {
            panic!("command `{name}` in {} has a non-string alias", rel.display());
        };
        if alias.is_empty() || alias == name {
            panic!("command `{name}` in {} has an empty alias or an alias equal to its name", rel.display());
        }
        aliases.push(alias.to_string());
    }
    aliases
}

fn claim(seen: &mut HashMap<String, String>, name: &str, file: &str, errors: &mut Vec<String>) -> bool {
    match builtin_index::claim(seen, name, file) {
        Ok(()) => true,
        Err(err) => {
            errors.push(err);
            false
        }
    }
}

fn file_label(rel: &Path) -> String {
    let text = rel.to_str().unwrap_or_else(|| panic!("non-UTF-8 path {}", rel.display()));
    format!("commands/{}", text.replace('\\', "/"))
}

fn place(by_name: &mut HashMap<String, IndexedName>, entry: IndexedName) {
    by_name.insert(entry.name.clone(), entry);
}

fn category_of(rel: &Path) -> String {
    if let Some(parent) = rel.parent().and_then(|path| path.to_str())
        && !parent.is_empty()
    {
        return parent.to_string();
    }
    rel.file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_else(|| panic!("non-UTF-8 stem {}", rel.display()))
        .to_string()
}

fn include_path(path: &Path) -> String {
    let text = path.to_str().unwrap_or_else(|| panic!("non-UTF-8 path {}", path.display()));
    rust_string(&text.replace('\\', "/"))
}

fn rust_string(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn render(sources: &[SourceFile], names: &[IndexedName], wrappers: &[String]) -> String {
    let mut code = String::from("// Generated by build.rs. Every non-candidate command name and alias.\n");
    code.push_str("pub struct Source {\n    pub text: &'static str,\n    pub category: &'static str,\n    pub file: &'static str,\n}\n\n");
    code.push_str("pub static SOURCES: &[Source] = &[\n");
    for source in sources {
        let line = format!(
            "    Source {{ text: include_str!({}), category: {}, file: {} }},\n",
            source.include,
            rust_string(&source.category),
            rust_string(&source.file),
        );
        code.push_str(&line);
    }
    code.push_str("];\n\n");
    code.push_str("pub struct IndexEntry {\n    pub name: &'static str,\n    pub source: u16,\n");
    // Read by the index test. A non-test build never matches on it; lookup is by name alone.
    code.push_str("    #[allow(dead_code)]\n    pub canonical: bool,\n    pub owner: &'static str,\n}\n\n");
    code.push_str("pub static COMMAND_INDEX: &[IndexEntry] = &[\n");
    for name in names {
        code.push_str(&format!(
            "    IndexEntry {{ name: {}, source: {}, canonical: {}, owner: {} }},\n",
            rust_string(&name.name),
            name.source,
            name.canonical,
            rust_string(&name.owner),
        ));
    }
    code.push_str("];\n\n");
    code.push_str("pub static WRAPPER_NAMES: &[&str] = &[\n");
    for name in wrappers {
        code.push_str(&format!("    {},\n", rust_string(name)));
    }
    code.push_str("];\n");
    code
}
