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

fn entry_with_source(word: &str) -> Option<(custom::hard_limits::EntrySource, &'static CommandSpec)> {
    let sources = [custom::hard_limits::EntrySource::Person, custom::hard_limits::EntrySource::Project];
    layers().iter().zip(sources).find_map(|(layer, source)| {
        let spec = *layer.get(word)?;
        (!custom::hard_limits::blocks_override(source, word) && custom::hard_limits::spec_blocked(source, spec).is_none())
            .then_some((source, spec))
    })
}

pub(super) fn entry_for(word: &str) -> Option<&'static CommandSpec> {
    entry_with_source(word).map(|(_, spec)| spec)
}

pub(super) fn entry_for_token_with_source(token: &Token) -> Option<(custom::hard_limits::EntrySource, &'static CommandSpec)> {
    let inv = crate::engine::resolve::invocation_name(token);
    let canon = custom::canonical_program(token.as_str());
    let canon_str = canon.as_deref().and_then(|p| p.to_str());
    let (source, spec) = entry_with_source(inv).or_else(|| entry_with_source(canon_str?))?;
    if custom::hard_limits::blocks_override(source, inv)
        || canon_str.is_some_and(|c| custom::hard_limits::blocks_override(source, c))
        || custom::hard_limits::spec_blocked(source, spec).is_some()
    {
        return None;
    }
    Some((source, spec))
}

pub(super) fn entry_for_token(token: &Token) -> Option<&'static CommandSpec> {
    entry_for_token_with_source(token).map(|(_, spec)| spec)
}

#[cfg(not(test))]
use super::custom;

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
