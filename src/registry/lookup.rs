//! Built-in command specs, parsed the first time a name is used.
//!
//! `build.rs` emits one sorted index of every non-candidate name and alias. [`spec_by_name`] is
//! the only function that reads it. A miss is an unknown command: callers refuse it, they never
//! allow it. The first use of a name parses that name's file once and caches every name the file
//! defines. A file that does not load panics with its path. [`lookup_spec`] is the custom-then-built-in
//! lookup the decision paths share.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use super::build::load_toml;
use super::insert::SpecRegistry;
use super::types::CommandSpec;

#[cfg(test)]
#[path = "builtin_index.rs"]
mod builtin_index;

mod generated {
    include!(concat!(env!("OUT_DIR"), "/command_index.rs"));
}

struct SourceSlot {
    loaded: OnceLock<Result<HashMap<String, CommandSpec>, String>>,
}

fn slots() -> &'static [SourceSlot] {
    static SLOTS: OnceLock<Box<[SourceSlot]>> = OnceLock::new();
    SLOTS.get_or_init(|| (0..generated::SOURCES.len()).map(|_| SourceSlot { loaded: OnceLock::new() }).collect())
}

/// The built-in spec for `name`, or `None` when the index has no such name.
///
/// `None` means the command is unknown. This is the only function that reads the generated index.
/// A file that does not load panics with its path. The name stays indexed, and the panic is not a miss.
pub(crate) fn spec_by_name(name: &str) -> Option<&'static CommandSpec> {
    let entry = find_entry(name)?;
    let loaded = load_cached(entry.source);
    loaded
        .get(entry.name)
        .or_else(|| panic!("built-in `{}` missing from {}", entry.name, source_file(entry.source)))
}

/// Custom spec for this key, otherwise the built-in spec.
///
/// Custom wins for the key it defines and no other. A custom `git` leaves a built-in alias of
/// `git` in place when the custom spec did not claim that alias.
pub(crate) fn lookup_spec(name: &str) -> Option<&'static CommandSpec> {
    super::entries::entry_for(name).or_else(|| spec_by_name(name))
}

pub(crate) fn builtin_path_gate(cmd: &str) -> Option<&'static crate::pathgate::RoleSpec> {
    spec_by_name(cmd).and_then(|spec| spec.path_gate.as_ref())
}

pub(super) fn index_names() -> impl Iterator<Item = &'static str> {
    generated::COMMAND_INDEX.iter().map(|entry| entry.name)
}

pub(crate) fn is_indexed_lower(lower: &str) -> bool {
    static LOWER_NAMES: OnceLock<HashSet<String>> = OnceLock::new();
    LOWER_NAMES.get_or_init(|| index_names().map(str::to_ascii_lowercase).collect()).contains(lower)
}

pub(crate) fn wrapper_command_names() -> &'static [&'static str] {
    generated::WRAPPER_NAMES
}

/// Facade so existing `.get` / `.iter` / `.values` / `.contains_key` call sites keep compiling.
/// `get` parses one file. `iter` and `values` are the full walk tests and docs use.
pub(super) struct BuiltinRegistry;

pub(super) static TOML_REGISTRY: BuiltinRegistry = BuiltinRegistry;

impl BuiltinRegistry {
    #[cfg(test)]
    pub(super) fn get(&self, name: &str) -> Option<&'static CommandSpec> {
        spec_by_name(name)
    }

    #[cfg(test)]
    pub(super) fn contains_key(&self, name: &str) -> bool {
        find_entry(name).is_some()
    }

    pub(super) fn iter(&self) -> std::collections::hash_map::Iter<'_, String, CommandSpec> {
        owned_registry().iter()
    }

    #[cfg(test)]
    pub(super) fn values(&self) -> std::collections::hash_map::Values<'_, String, CommandSpec> {
        owned_registry().values()
    }
}

pub fn toml_command_names() -> Vec<&'static str> {
    index_names().collect()
}

pub fn toml_command_docs() -> Vec<crate::docs::CommandDoc> {
    TOML_REGISTRY
        .iter()
        .filter(|(key, spec)| *key == &spec.name)
        .map(|(_, spec)| spec.to_command_doc())
        .collect()
}

fn find_entry(name: &str) -> Option<&'static generated::IndexEntry> {
    let index = generated::COMMAND_INDEX;
    let found = index.binary_search_by(|entry| entry.name.cmp(name)).ok()?;
    Some(&index[found])
}

fn load_cached(source: u16) -> &'static HashMap<String, CommandSpec> {
    let stored = slots()[usize::from(source)].loaded.get_or_init(|| load_source(source));
    match stored {
        Ok(loaded) => loaded,
        Err(err) => panic!("built-in {}: {err}", source_file(source)),
    }
}

fn load_source(source: u16) -> Result<HashMap<String, CommandSpec>, String> {
    let mut registry = SpecRegistry::default();
    for spec in parse_source(source)? {
        registry.insert(spec);
    }
    let loaded = registry.into_map();
    assert_index_matches(source, &loaded);
    Ok(loaded)
}

fn parse_source(source: u16) -> Result<Vec<CommandSpec>, String> {
    let src = &generated::SOURCES[usize::from(source)];
    load_toml(source_text(source), src.category)
}

fn source_file(source: u16) -> &'static str {
    generated::SOURCES[usize::from(source)].file
}

fn source_text(source: u16) -> &'static str {
    #[cfg(any(test, feature = "test-home"))]
    if let Some(text) = broken_builtin_text(source) {
        return text;
    }
    generated::SOURCES[usize::from(source)].text
}

#[cfg(any(test, feature = "test-home"))]
fn broken_builtin_text(source: u16) -> Option<&'static str> {
    static BROKEN: OnceLock<Option<u16>> = OnceLock::new();
    let wanted = BROKEN.get_or_init(|| {
        let name = std::env::var("SAFE_CHAINS_TEST_BROKEN_BUILTIN").ok()?;
        find_entry(&name).map(|entry| entry.source)
    });
    (*wanted == Some(source)).then_some("[[command]]\nname = \"x\"\nlevel = \"not-a-level\"\n")
}

fn assert_index_matches(source: u16, loaded: &HashMap<String, CommandSpec>) {
    let mut missing = Vec::new();
    let mut indexed = 0usize;
    for entry in generated::COMMAND_INDEX {
        if entry.source != source {
            continue;
        }
        indexed += 1;
        match loaded.get(entry.name) {
            Some(spec) if spec.name == entry.owner => {}
            _ => missing.push(entry.name),
        }
    }
    let mut extra = Vec::new();
    for name in loaded.keys() {
        match find_entry(name) {
            Some(entry) if entry.source == source => {}
            _ => extra.push(name.as_str()),
        }
    }
    if missing.is_empty() && extra.is_empty() && indexed == loaded.len() {
        return;
    }
    panic!("built-in {}: command index does not match the parsed file (missing {missing:?}, extra {extra:?})", source_file(source));
}

fn owned_registry() -> &'static HashMap<String, CommandSpec> {
    static FULL: OnceLock<Result<HashMap<String, CommandSpec>, String>> = OnceLock::new();
    match FULL.get_or_init(load_all_owned) {
        Ok(map) => map,
        Err(err) => panic!("{err}"),
    }
}

fn load_all_owned() -> Result<HashMap<String, CommandSpec>, String> {
    let mut registry = SpecRegistry::default();
    for source in 0..generated::SOURCES.len() {
        let source = u16::try_from(source).expect("source id fits u16");
        let specs = parse_source(source).map_err(|err| format!("built-in {}: {err}", source_file(source)))?;
        for spec in specs {
            registry.insert(spec);
        }
    }
    Ok(registry.into_map())
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};
    use std::path::{Path, PathBuf};

    use super::{generated, spec_by_name};

    #[test]
    fn an_unknown_name_is_absent_and_refused() {
        for name in ["not-a-real-safe-chains-command", "gitk"] {
            assert!(spec_by_name(name).is_none(), "{name}");
            assert!(super::super::lookup_spec(name).is_none(), "{name}");
            assert!(!super::super::TOML_REGISTRY.contains_key(name), "{name}");
            assert_eq!(crate::command_verdict(name), crate::verdict::Verdict::Denied, "{name}");
        }
    }

    #[test]
    fn an_alias_lookup_returns_the_stripped_spec() {
        let alias = spec_by_name("godot4").expect("godot4");
        let canonical = spec_by_name("godot").expect("godot");
        assert_eq!(alias.name, "godot");
        assert!(alias.aliases.is_empty());
        assert!(alias.examples_safe.is_empty());
        assert!(alias.examples_denied.is_empty());
        assert!(alias.behavior.is_none());
        assert!(alias.path_gate.is_none());
        assert!(alias.output.is_none());
        assert!(alias.writes_cwd.is_none());
        assert!(alias.archetype_flags.flags.is_empty());
        assert_eq!(alias.description, canonical.description);
        assert_eq!(alias.eval_safe, canonical.eval_safe);
        assert!(canonical.aliases.iter().any(|item| item == "godot4"));
        assert!(!canonical.aliases.is_empty());
        let via_lookup = super::super::lookup_spec("godot4").expect("lookup godot4");
        assert!(std::ptr::eq(via_lookup, alias));
    }

    #[test]
    fn the_index_lists_each_toml_name_and_alias_once() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("commands");
        let mut files = Vec::new();
        collect(&root, &root, &mut files);
        files.sort();
        assert_eq!(generated::SOURCES.len(), files.len(), "index file count");
        let mut expected: BTreeMap<String, (u16, bool, String)> = BTreeMap::new();
        let mut claimed: HashMap<String, String> = HashMap::new();
        for (index, rel) in files.iter().enumerate() {
            let source = &generated::SOURCES[index];
            let text = std::fs::read_to_string(root.join(rel)).unwrap_or_else(|err| panic!("reading {}: {err}", rel.display()));
            assert_eq!(source.text, text, "{}", rel.display());
            assert_eq!(source.category, category_of(rel), "{}", rel.display());
            let label = format!("commands/{}", rel.to_string_lossy().replace('\\', "/"));
            assert_eq!(source.file, label, "{}", rel.display());
            let specs = super::super::build::load_toml(&text, source.category).unwrap_or_else(|err| panic!("{}: {err}", rel.display()));
            let source_id = u16::try_from(index).expect("source id");
            for spec in specs {
                super::builtin_index::claim(&mut claimed, &spec.name, &label).unwrap_or_else(|err| panic!("{err}"));
                let owner = spec.name.clone();
                expected.insert(spec.name.clone(), (source_id, true, owner.clone()));
                for alias in spec.aliases {
                    super::builtin_index::claim(&mut claimed, &alias, &label).unwrap_or_else(|err| panic!("{err}"));
                    expected.insert(alias, (source_id, false, owner.clone()));
                }
            }
        }
        let actual: Vec<(String, u16, bool, String)> = generated::COMMAND_INDEX
            .iter()
            .map(|entry| (entry.name.to_string(), entry.source, entry.canonical, entry.owner.to_string()))
            .collect();
        let wanted: Vec<(String, u16, bool, String)> = expected
            .into_iter()
            .map(|(name, (source, canonical, owner))| (name, source, canonical, owner))
            .collect();
        assert_eq!(actual, wanted);
    }

    #[test]
    fn every_built_in_file_loads_through_the_real_loader() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("commands");
        let mut files = Vec::new();
        collect(&root, &root, &mut files);
        assert!(!files.is_empty());
        for rel in files {
            let text = std::fs::read_to_string(root.join(&rel)).unwrap_or_else(|err| panic!("reading {}: {err}", rel.display()));
            super::super::build::load_toml(&text, &category_of(&rel)).unwrap_or_else(|err| panic!("{}: {err}", rel.display()));
        }
    }

    #[test]
    fn a_broken_rule_is_rejected_by_the_loader() {
        let cases = [
            ("level", "[[command]]\nname = \"x\"\nlevel = \"not-a-level\"\n", "not-a-level"),
            (
                "field",
                "[[command]]\nname = \"x\"\n[command.behavior]\noperation = \"observe\"\npositionals = \"none\"\nnot_a_field = true\n",
                "not_a_field",
            ),
            (
                "hook",
                "[[command]]\nname = \"x\"\n[command.behavior]\noperation = \"observe\"\npositionals = \"none\"\nhook = \"no-such-hook\"\n",
                "no-such-hook",
            ),
        ];
        for (label, text, token) in cases {
            let err = super::super::build::load_toml(text, "test").unwrap_err();
            assert!(err.contains(token), "{label}: {err}");
        }
    }

    #[test]
    fn every_spelling_matches_the_fully_loaded_rule() {
        let owned = super::owned_registry();
        for entry in generated::COMMAND_INDEX {
            let lazy = spec_by_name(entry.name).unwrap_or_else(|| panic!("missing {}", entry.name));
            let eager = owned.get(entry.name).unwrap_or_else(|| panic!("eager missing {}", entry.name));
            assert_eq!(stable_debug(lazy), stable_debug(eager), "{}", entry.name);
        }
        for key in owned.keys() {
            assert!(super::find_entry(key).is_some(), "eager key {key} is not indexed");
        }
    }

    #[test]
    fn wrapper_index_matches_loaded_wrapper_specs() {
        let owned = super::owned_registry();
        let mut expected: Vec<String> = owned
            .iter()
            .filter(|(_, spec)| matches!(spec.kind, super::super::types::DispatchKind::Wrapper { .. }))
            .map(|(name, _)| name.to_ascii_lowercase())
            .collect();
        expected.sort();
        expected.dedup();
        let actual: Vec<String> = super::wrapper_command_names().iter().map(|n| (*n).to_string()).collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn map_debug_order_does_not_change_the_fingerprint() {
        let left = r#"Foo { flags: {"b": 1, "a": 2}, name: "n" }"#;
        let right = r#"Foo { flags: {"a": 2, "b": 1}, name: "n" }"#;
        assert_eq!(stable_debug_str(left), stable_debug_str(right));
        assert_ne!(stable_debug_str(left), stable_debug_str(r#"Foo { flags: {"a": 3, "b": 1}, name: "n" }"#));
        assert_eq!(stable_debug_str(r#"{"a,b": 1, "c": 2}"#), stable_debug_str(r#"{"c": 2, "a,b": 1}"#));
    }

    fn stable_debug(spec: &super::super::types::CommandSpec) -> String {
        stable_debug_str(&format!("{spec:?}"))
    }

    fn stable_debug_str(input: &str) -> String {
        let chars: Vec<char> = input.chars().collect();
        let mut out = String::new();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '"' {
                let next = skip_string(&chars, i);
                out.extend(chars[i..next].iter());
                i = next;
                continue;
            }
            if chars[i] == '{' && is_map_brace(&chars, i) {
                let end = matching_brace(&chars, i);
                let body: String = chars[i + 1..end].iter().collect();
                let mut parts = split_top(&stable_debug_str(&body));
                parts.sort();
                out.push('{');
                out.push_str(&parts.join(", "));
                out.push('}');
                i = end + 1;
                continue;
            }
            out.push(chars[i]);
            i += 1;
        }
        out
    }

    fn is_map_brace(chars: &[char], index: usize) -> bool {
        let mut cursor = index;
        while cursor > 0 && chars[cursor - 1] == ' ' {
            cursor -= 1;
        }
        if cursor == 0 {
            return true;
        }
        let previous = chars[cursor - 1];
        !previous.is_ascii_alphanumeric() && previous != '_'
    }

    fn matching_brace(chars: &[char], start: usize) -> usize {
        let mut depth = 0usize;
        let mut i = start;
        while i < chars.len() {
            if chars[i] == '"' {
                i = skip_string(chars, i);
                continue;
            }
            if chars[i] == '{' {
                depth += 1;
            } else if chars[i] == '}' {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            i += 1;
        }
        panic!("unbalanced brace in {chars:?}");
    }

    fn skip_string(chars: &[char], start: usize) -> usize {
        let mut i = start + 1;
        while i < chars.len() {
            if chars[i] == '\\' {
                i += 2;
                continue;
            }
            if chars[i] == '"' {
                return i + 1;
            }
            i += 1;
        }
        chars.len()
    }

    fn split_top(input: &str) -> Vec<String> {
        let chars: Vec<char> = input.chars().collect();
        let mut parts = Vec::new();
        let mut start = 0usize;
        let mut braces = 0i32;
        let mut parens = 0i32;
        let mut brackets = 0i32;
        let mut i = 0usize;
        while i < chars.len() {
            if chars[i] == '"' {
                i = skip_string(&chars, i);
                continue;
            }
            match chars[i] {
                '{' => braces += 1,
                '}' => braces -= 1,
                '(' => parens += 1,
                ')' => parens -= 1,
                '[' => brackets += 1,
                ']' => brackets -= 1,
                ',' if braces == 0 && parens == 0 && brackets == 0 => {
                    let piece: String = chars[start..i].iter().collect();
                    let piece = piece.trim();
                    if !piece.is_empty() {
                        parts.push(piece.to_string());
                    }
                    start = i + 1;
                }
                _ => {}
            }
            i += 1;
        }
        let tail: String = chars[start..].iter().collect();
        let tail = tail.trim();
        if !tail.is_empty() {
            parts.push(tail.to_string());
        }
        parts
    }

    #[test]
    fn only_spec_by_name_reads_the_command_index() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        collect_rs(&src, &mut files);
        files.sort();
        let definition = concat!("fn ", "spec_by_name");
        let mut definitions = 0usize;
        let mut defined_in = Vec::new();
        for path in &files {
            let text = std::fs::read_to_string(path).unwrap_or_else(|err| panic!("reading {}: {err}", path.display()));
            let hits = text.matches(definition).count();
            if hits > 0 {
                definitions += hits;
                defined_in.push(rel_to_manifest(path));
            }
        }
        assert_eq!(definitions, 1, "definitions in {defined_in:?}");
        assert_eq!(defined_in, vec!["src/registry/lookup.rs".to_string()]);

        let index_needle = concat!("COMMAND_", "INDEX");
        assert_eq!(files_containing(&files, index_needle), vec!["src/registry/lookup.rs".to_string()]);
        let include_needle = "include!(concat!(env!(\"OUT_DIR\")";
        assert_eq!(files_containing(&files, include_needle), vec!["src/registry/lookup.rs".to_string()]);
        let eager_needle = concat!("toml_includes", ".rs");
        assert!(files_containing(&files, eager_needle).is_empty(), "the eager include is still named under src");
    }

    fn files_containing(files: &[PathBuf], needle: &str) -> Vec<String> {
        files
            .iter()
            .filter(|path| std::fs::read_to_string(path).is_ok_and(|text| text.contains(needle)))
            .map(|path| rel_to_manifest(path))
            .collect()
    }

    fn rel_to_manifest(path: &Path) -> String {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        path.strip_prefix(manifest)
            .expect("path under the manifest")
            .components()
            .map(|component| component.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/")
    }

    fn category_of(rel: &Path) -> String {
        if let Some(parent) = rel.parent().and_then(|path| path.to_str())
            && !parent.is_empty()
        {
            return parent.to_string();
        }
        rel.file_stem().and_then(|stem| stem.to_str()).expect("utf-8 stem").to_string()
    }

    fn collect(base: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
        let read = std::fs::read_dir(dir).unwrap_or_else(|err| panic!("reading {}: {err}", dir.display()));
        for entry in read {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                collect(base, &path, out);
                continue;
            }
            if path.extension().is_none_or(|ext| ext != "toml") {
                continue;
            }
            let name = path.file_name().and_then(|file| file.to_str()).expect("utf-8 filename");
            if name == "SAMPLE.toml" {
                continue;
            }
            out.push(path.strip_prefix(base).expect("under commands").to_path_buf());
        }
    }

    fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
        let read = std::fs::read_dir(dir).unwrap_or_else(|err| panic!("reading {}: {err}", dir.display()));
        for entry in read {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                collect_rs(&path, out);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                out.push(path);
            }
        }
    }
}
