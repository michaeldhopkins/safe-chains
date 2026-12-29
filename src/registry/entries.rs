//! Which definition speaks for a command word, from the word exactly as typed: the person's entry
//! naming it, else a pinned project's, else the built-in one. Each file has its own table, so an
//! entry never edits another file's.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::parse::Token;

use super::custom;
use super::custom::entry_name::{EntryName, EntrySource, ProjectScope};
use super::types::CommandSpec;
use super::user_schema::CustomEntry;
use super::{CUSTOM_REGISTRY, spec_by_name};

/// One file's entries, under each validated name they claim.
pub(crate) type Table = HashMap<EntryName, &'static CommandSpec>;

pub(crate) struct Layer {
    source: EntrySource,
    root: Option<PathBuf>,
    table: Table,
}

impl Layer {
    pub(super) fn new(source: EntrySource, root: Option<PathBuf>, entries: Vec<CustomEntry>) -> Self {
        let mut table = Table::new();
        for entry in entries {
            let spec: &'static CommandSpec = Box::leak(Box::new(entry.spec));
            table.insert(entry.name, spec);
            for alias in entry.aliases {
                table.insert(alias, spec);
            }
        }
        Self { source, root, table }
    }
}

fn layers() -> &'static [Layer; 2] {
    #[cfg(test)]
    if let Some((layers, _)) = TEST_LAYERS.with(|slot| *slot.borrow()) {
        return layers;
    }
    &CUSTOM_REGISTRY
}

pub(super) fn entry_for(word: &str) -> Option<&'static CommandSpec> {
    layers().iter().find_map(|layer| {
        let scope = layer.root.as_deref().map(ProjectScope::at);
        let key = EntryName::new(word, layer.source, scope, &[]).ok()?;
        layer.table.get(&key).copied()
    })
}

fn lookup_in_layer(layer: &Layer, token: &Token) -> Option<&'static CommandSpec> {
    if layer.table.is_empty() {
        return None;
    }
    let inv = crate::engine::resolve::invocation_name(token);
    match layer.source {
        EntrySource::Person => {
            let inv_key = EntryName::new(inv, EntrySource::Person, None, &[]).ok()?;
            if let Some(canon) = custom::canonical_program(token.as_str())
                && let Some(canon_str) = canon.to_str()
            {
                let canon_key = EntryName::new(canon_str, EntrySource::Person, None, &[]).ok()?;
                return layer.table.get(&inv_key).or_else(|| layer.table.get(&canon_key)).copied();
            }
            layer.table.get(&inv_key).copied()
        }
        EntrySource::Project => {
            if crate::pathctx::target_is_remote() && inv.contains('/') {
                return None;
            }
            let cwd = crate::pathctx::cwd()
                .filter(|cwd| cwd.starts_with('/') && !cwd.contains('\0'))
                .map(PathBuf::from)
                .or_else(|| std::env::current_dir().ok());
            let scope = layer.root.as_deref().map(|root| ProjectScope::in_dir(root, cwd.as_deref().unwrap_or(root)));
            let key = EntryName::new(inv, EntrySource::Project, scope, &[]).ok()?;
            layer.table.get(&key).copied()
        }
    }
}

pub(super) fn entry_for_token(token: &Token) -> Option<&'static CommandSpec> {
    layers().iter().find_map(|layer| lookup_in_layer(layer, token))
}

pub(crate) fn spec_for(token: &Token) -> Option<&'static CommandSpec> {
    entry_for_token(token).or_else(|| builtin_spec(token.command_name()))
}

pub(super) fn builtin_spec(word: &str) -> Option<&'static CommandSpec> {
    spec_by_name(builtin_name(word))
}

/// The name the central checks judge this invocation under. No entry changes it.
pub(crate) fn name_of(token: &Token) -> &str {
    builtin_name(token.command_name())
}

/// The built-in name of `word`.
pub(crate) fn builtin_name(word: &str) -> &str {
    spec_by_name(word).map_or(word, |spec| spec.name.as_str())
}

/// Every `deny` rule of either file.
pub(crate) fn deny_rules() -> impl Iterator<Item = &'static super::deny::DenyRule> {
    #[cfg(test)]
    let under_test = test_rules();
    #[cfg(not(test))]
    let under_test: &[super::deny::DenyRule] = &[];
    super::CUSTOM_STATE.1.iter().chain(under_test)
}

pub(crate) fn has_deny_rules() -> bool {
    deny_rules().next().is_some()
}

#[cfg(test)]
impl Layer {
    pub(super) fn iter(&self) -> impl Iterator<Item = (&str, &'static CommandSpec)> {
        self.table.iter().map(|(name, spec)| (name.as_str(), *spec))
    }

    pub(super) fn values(&self) -> impl Iterator<Item = &'static CommandSpec> + '_ {
        self.table.values().copied()
    }
}

#[cfg(test)]
use super::deny::DenyRule;
#[cfg(test)]
use super::user_schema;
#[cfg(test)]
use std::cell::RefCell;

#[cfg(test)]
type TestLayers = (&'static [Layer; 2], &'static [DenyRule]);

#[cfg(test)]
thread_local! {
    static TEST_LAYERS: RefCell<Option<TestLayers>> = const { RefCell::new(None) };
}

#[cfg(test)]
pub(super) fn test_rules() -> &'static [DenyRule] {
    TEST_LAYERS.with(|slot| *slot.borrow()).map_or(&[], |(_, denies)| denies)
}

#[cfg(test)]
pub(super) fn test_denied(tokens: &[Token]) -> bool {
    TEST_LAYERS
        .with(|slot| *slot.borrow())
        .is_some_and(|(_, denies)| super::deny::is_custom_denied_in(denies, tokens))
}

/// `source` as the person's file.
#[cfg(test)]
pub(crate) fn with_test_commands<R>(source: &str, body: impl FnOnce() -> R) -> R {
    with_test_custom(&[(source, "test")], None, body)
}

/// The person's file and a pinned project's.
#[cfg(test)]
pub(crate) fn with_test_layers<R>(person: &str, project: &str, body: impl FnOnce() -> R) -> R {
    with_test_custom(&[(person, "test"), (project, "custom-project")], None, body)
}

/// Each source loaded as the loader loads it; a `custom-project` one fills the project's table.
#[cfg(test)]
pub(crate) fn with_test_custom<R>(sources: &[(&str, &str)], project_root: Option<&std::path::Path>, body: impl FnOnce() -> R) -> R {
    let (mut person, mut project, mut denies) = (Vec::new(), Vec::new(), Vec::new());
    for &(source, category) in sources {
        let is_project = category == "custom-project";
        let entry_source = if is_project { EntrySource::Project } else { EntrySource::Person };
        let scope = is_project.then_some(project_root).flatten().map(ProjectScope::at);
        let loaded =
            user_schema::load_custom_entries(source, category, entry_source, scope).unwrap_or_else(|e| panic!("test commands: {e}"));
        let dest = if is_project { &mut project } else { &mut person };
        dest.extend(loaded.entries);
        denies.extend(loaded.denies);
    }
    let layers: &'static [Layer; 2] = Box::leak(Box::new([
        Layer::new(EntrySource::Person, None, person),
        Layer::new(EntrySource::Project, project_root.map(std::path::Path::to_path_buf), project),
    ]));
    let denies: &'static [DenyRule] = Box::leak(denies.into_boxed_slice());
    TEST_LAYERS.with(|slot| *slot.borrow_mut() = Some((layers, denies)));
    let _guard = TestCommandGuard;
    body()
}

#[cfg(test)]
struct TestCommandGuard;

#[cfg(test)]
impl Drop for TestCommandGuard {
    fn drop(&mut self) {
        TEST_LAYERS.with(|slot| *slot.borrow_mut() = None);
    }
}
