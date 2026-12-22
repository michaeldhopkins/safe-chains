#[path = "src/registry/builtin_index.rs"]
mod builtin_index;

use std::collections::HashMap;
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

    let (sources, names) = index_files(&commands_dir, &files);
    fs::write(&dest, render(&sources, &names)).unwrap_or_else(|err| panic!("failed to write command_index.rs: {err}"));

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

fn index_files(commands_dir: &Path, files: &[PathBuf]) -> (Vec<SourceFile>, Vec<IndexedName>) {
    if files.len() > usize::from(u16::MAX) {
        panic!("too many command files for a u16 source id ({})", files.len());
    }
    let mut sources = Vec::with_capacity(files.len());
    let mut by_name: HashMap<String, IndexedName> = HashMap::new();
    let mut claimed: HashMap<String, String> = HashMap::new();
    let mut errors = Vec::new();
    for (index, rel) in files.iter().enumerate() {
        let full = commands_dir.join(rel);
        let text = fs::read_to_string(&full).unwrap_or_else(|err| panic!("reading {}: {err}", full.display()));
        let value: toml::Value = toml::from_str(&text).unwrap_or_else(|err| panic!("built-in {}: {err}", rel.display()));
        let source = u16::try_from(index).expect("source id fits u16");
        let label = file_label(rel);
        for (name, aliases) in command_names(&value, rel) {
            if claim(&mut claimed, &name, &label, &mut errors) {
                place(&mut by_name, IndexedName { name: name.clone(), source, canonical: true, owner: name.clone() });
            }
            for alias in aliases {
                if claim(&mut claimed, &alias, &label, &mut errors) {
                    place(&mut by_name, IndexedName { name: alias, source, canonical: false, owner: name.clone() });
                }
            }
        }
        sources.push(SourceFile { include: include_path(&full), category: category_of(rel), file: label });
    }
    if !errors.is_empty() {
        panic!("{}", errors.join("\n"));
    }
    let mut names: Vec<_> = by_name.into_values().collect();
    names.sort_by(|left, right| left.name.cmp(&right.name));
    (sources, names)
}

fn command_names(value: &toml::Value, rel: &Path) -> Vec<(String, Vec<String>)> {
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
        out.push((name.clone(), aliases_of(cmd, rel, &name)));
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

fn render(sources: &[SourceFile], names: &[IndexedName]) -> String {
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
    code.push_str("];\n");
    code
}
