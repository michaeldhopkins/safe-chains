//! Which definition speaks for a command word, from the word exactly as typed: the person's entry
//! naming it, else a pinned project's, else the built-in one. Each file has its own table, so an
//! entry never edits another file's.

#[cfg(test)]
use std::cell::RefCell;
use std::collections::HashMap;

use crate::parse::Token;

use super::types::CommandSpec;
use super::{CUSTOM_REGISTRY, spec_by_name};
#[cfg(test)]
use super::{custom, deny::DenyRule, user_schema};

/// One file's entries, under each word they name.
pub(crate) type Table = HashMap<String, &'static CommandSpec>;

/// The table of these entries. Specs are handed out as `'static`, so they are leaked.
pub(super) fn table(specs: Vec<CommandSpec>) -> Table {
    let mut table = Table::new();
    for spec in specs {
        let spec: &'static CommandSpec = Box::leak(Box::new(spec));
        for word in std::iter::once(&spec.name).chain(&spec.aliases) {
            table.insert(word.clone(), spec);
        }
    }
    table
}

fn layers() -> &'static [Table; 2] {
    #[cfg(test)]
    if let Some((layers, _)) = TEST_LAYERS.with(|slot| *slot.borrow()) {
        return layers;
    }
    &CUSTOM_REGISTRY
}

/// The entry that names exactly this word: the person's, else a pinned project's.
pub(super) fn entry_for(word: &str) -> Option<&'static CommandSpec> {
    layers().iter().find_map(|layer| layer.get(word)).copied()
}

/// The entry that names this invocation: the word as written wins. A path that names no entry is
/// then the file it leads to, and only an entry stored under that exact path matches it.
pub(super) fn entry_for_token(token: &Token) -> Option<&'static CommandSpec> {
    entry_for(crate::engine::resolve::invocation_name(token)).or_else(|| entry_for(custom::canonical_program(token.as_str())?.to_str()?))
}

#[cfg(not(test))]
use super::custom;

/// The definition that speaks for this invocation: an entry naming it, else the built-in one. A
/// lookup never goes by another command's canonical name.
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

#[cfg(test)]
type TestLayers = (&'static [Table; 2], &'static [DenyRule]);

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
    with_test_custom(&[(source, "test")], body)
}

/// The person's file and a pinned project's.
#[cfg(test)]
pub(crate) fn with_test_layers<R>(person: &str, project: &str, body: impl FnOnce() -> R) -> R {
    with_test_custom(&[(person, "test"), (project, "custom-project")], body)
}

/// Each source loaded as the loader loads it; a `custom-project` one fills the project's table.
#[cfg(test)]
pub(crate) fn with_test_custom<R>(sources: &[(&str, &str)], body: impl FnOnce() -> R) -> R {
    let (mut person, mut project, mut denies) = (Vec::new(), Vec::new(), Vec::new());
    for &(source, category) in sources {
        let loaded = user_schema::load_custom_entries(source, category).unwrap_or_else(|e| panic!("test commands: {e}"));
        let table = if category == "custom-project" { &mut project } else { &mut person };
        table.extend(loaded.specs.into_iter().filter_map(|(spec, deny_only)| (!deny_only).then_some(spec)));
        denies.extend(loaded.denies);
    }
    let layers: &'static [Table; 2] = Box::leak(Box::new([table(person), table(project)]));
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
