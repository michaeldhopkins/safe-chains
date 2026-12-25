//! Command registration that replaces a definition in time proportional to the aliases it touches.
//!
//! The old `insert_spec` called `HashMap::retain` on every insert, so building the registry scanned
//! the whole map once per command. `SpecRegistry` remembers which keys belong to each canonical
//! name and drops only those. A key stolen by a later command is taken off the previous owner's
//! list, which is the same end state as the retain: retain deleted every entry whose `spec.name`
//! was the name being inserted, and a stolen key's `spec.name` is already the new owner's.

use std::collections::HashMap;

use super::build::ArchetypeFlags;
use super::types::CommandSpec;

#[derive(Default)]
pub(super) struct SpecRegistry {
    map: HashMap<String, CommandSpec>,
    /// Map keys whose stored spec is named by this canonical name.
    keys: HashMap<String, Vec<String>>,
}

impl SpecRegistry {
    #[cfg(test)]
    pub(super) fn from_map(map: HashMap<String, CommandSpec>) -> Self {
        let mut keys: HashMap<String, Vec<String>> = HashMap::new();
        for (key, spec) in &map {
            keys.entry(spec.name.clone()).or_default().push(key.clone());
        }
        Self { map, keys }
    }

    pub(super) fn into_map(self) -> HashMap<String, CommandSpec> {
        self.map
    }

    pub(super) fn insert(&mut self, spec: CommandSpec) {
        self.drop_named(&spec.name);
        let mut owned = Vec::with_capacity(spec.aliases.len() + 1);
        for alias in &spec.aliases {
            owned.push(alias.clone());
            self.place(alias.clone(), alias_view(&spec));
        }
        owned.push(spec.name.clone());
        let name = spec.name.clone();
        self.place(name.clone(), spec);
        self.keys.insert(name, owned);
    }

    fn drop_named(&mut self, name: &str) {
        let Some(old) = self.keys.remove(name) else { return };
        for key in old {
            self.map.remove(&key);
        }
    }

    fn place(&mut self, key: String, spec: CommandSpec) {
        // Clone the previous owner's name before borrowing `keys`: the spec still sits in `map`.
        let previous_name = self
            .map
            .get(&key)
            .filter(|previous| previous.name != spec.name)
            .map(|previous| previous.name.clone());
        if let Some(previous_name) = previous_name
            && let Some(their_keys) = self.keys.get_mut(&previous_name)
        {
            their_keys.retain(|existing| existing != &key);
        }
        self.map.insert(key, spec);
    }
}

fn alias_view(spec: &CommandSpec) -> CommandSpec {
    CommandSpec {
        name: spec.name.clone(),
        description: spec.description.clone(),
        aliases: vec![],
        url: spec.url.clone(),
        category: spec.category.clone(),
        researched_version: spec.researched_version.clone(),
        examples_safe: vec![],
        examples_denied: vec![],
        eval_safe: spec.eval_safe,
        eval_safe_flags: spec.eval_safe_flags.clone(),
        eval_safe_flag_values: spec.eval_safe_flag_values.clone(),
        eval_safe_required_flags: spec.eval_safe_required_flags.clone(),
        // Aliases are canonicalized (`registry::canonical_name`) before `should_deny` and
        // before the engine's behavior lookup, so the canonical spec's `path_gate` /
        // `behavior` is what's consulted — the alias entry never needs either.
        path_gate: None,
        archetype_flags: ArchetypeFlags::default(),
        behavior: None,
        output: None,
        writes_cwd: None,
        // Carried, not defaulted: `typeset` is an alias of `declare`, and dropping this here
        // would let the alias put a variable into the environment unclassified while the
        // canonical spelling denied.
        line_checks: spec.line_checks.clone(),
        hooks: spec.hooks,
        kind: spec.kind.clone(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::super::types::CommandSpec;
    use super::{SpecRegistry, alias_view};

    const ALPHA: &str = r#"
[[command]]
name = "alpha"
aliases = ["a", "aa"]
description = "first"
url = "x"
bare_flags = ["--help"]
eval_safe = true
researched_version = "1"
examples_safe = ["alpha --help"]
"#;

    const ALPHA_AGAIN: &str = r#"
[[command]]
name = "alpha"
aliases = ["aa"]
description = "third"
url = "x"
bare_flags = ["--help"]
eval_safe = true
researched_version = "1"
examples_safe = ["alpha --help"]
"#;

    const BETA: &str = r#"
[[command]]
name = "beta"
aliases = ["a"]
description = "second"
url = "x"
bare_flags = ["--help"]
"#;

    const BETA_STEALS_NAME: &str = r#"
[[command]]
name = "beta"
aliases = ["alpha"]
description = "thief"
url = "x"
bare_flags = ["--help"]
"#;

    fn one(source: &str) -> CommandSpec {
        super::super::build::load_toml(source, "test")
            .expect("valid test definition")
            .into_iter()
            .next()
            .expect("one command")
    }

    /// The old retain body. It calls the same `alias_view` as production, so a mismatch here is
    /// key ownership, not which fields an alias entry copies.
    fn retain_insert(map: &mut HashMap<String, CommandSpec>, spec: CommandSpec) {
        map.retain(|_, stored| stored.name != spec.name);
        for alias in &spec.aliases {
            map.insert(alias.clone(), alias_view(&spec));
        }
        map.insert(spec.name.clone(), spec);
    }

    fn three(sources: &[&str]) -> [HashMap<String, CommandSpec>; 3] {
        let mut retained = HashMap::new();
        for source in sources {
            retain_insert(&mut retained, one(source));
        }
        let mut registry = SpecRegistry::default();
        for source in sources {
            registry.insert(one(source));
        }
        let mut via_fn = HashMap::new();
        for source in sources {
            super::super::build::insert_spec(&mut via_fn, one(source));
        }
        [retained, registry.into_map(), via_fn]
    }

    /// Key, name, description, aliases, safe and denied example counts, `eval_safe`, and which
    /// of behavior, path gate, output, and cwd writes are present.
    type SpecFingerprint = (String, String, String, Vec<String>, usize, usize, bool, [u8; 4]);

    fn fingerprint(map: &HashMap<String, CommandSpec>) -> Vec<SpecFingerprint> {
        let mut rows = Vec::new();
        for (key, spec) in map {
            rows.push((
                key.clone(),
                spec.name.clone(),
                spec.description.clone(),
                spec.aliases.clone(),
                spec.examples_safe.len(),
                spec.examples_denied.len(),
                spec.eval_safe,
                [
                    u8::from(spec.behavior.is_some()),
                    u8::from(spec.path_gate.is_some()),
                    u8::from(spec.output.is_some()),
                    u8::from(spec.writes_cwd.is_some()),
                ],
            ));
        }
        rows.sort();
        rows
    }

    fn assert_agree(maps: &[HashMap<String, CommandSpec>; 3]) {
        let retained = fingerprint(&maps[0]);
        let indexed = fingerprint(&maps[1]);
        let via_fn = fingerprint(&maps[2]);
        assert_eq!(retained, indexed, "retain oracle vs SpecRegistry");
        assert_eq!(indexed, via_fn, "SpecRegistry vs insert_spec");
    }

    #[test]
    fn same_name_override_drops_aliases_the_new_definition_does_not_claim() {
        let maps = three(&[ALPHA, ALPHA_AGAIN]);
        assert_agree(&maps);
        let map = &maps[1];
        assert!(!map.contains_key("a"), "stale alias `a` must be removed");
        let alias = &map["aa"];
        assert_eq!(alias.name, "alpha");
        assert!(alias.aliases.is_empty());
        assert!(alias.examples_safe.is_empty());
        assert!(alias.examples_denied.is_empty());
        assert!(alias.eval_safe, "alias copies eval_safe");
        assert_eq!(alias.description, "third");
        assert!(alias.behavior.is_none());
        assert!(alias.path_gate.is_none());
        assert!(alias.output.is_none());
        assert!(alias.writes_cwd.is_none());
        assert!(alias.archetype_flags.flags.is_empty());
        assert!(alias.archetype_flags.valued.is_empty());
        let full = &map["alpha"];
        assert_eq!(full.description, "third");
        assert_eq!(full.aliases, vec!["aa".to_string()]);
        assert!(!full.examples_safe.is_empty());
        assert!(full.eval_safe);
    }

    #[test]
    fn a_later_command_steals_one_alias_and_leaves_the_rest() {
        let maps = three(&[ALPHA, BETA]);
        assert_agree(&maps);
        let map = &maps[1];
        assert_eq!(map["a"].name, "beta");
        assert_eq!(map["a"].description, "second");
        assert!(map["a"].aliases.is_empty());
        assert_eq!(map["aa"].name, "alpha");
        assert_eq!(map["aa"].description, "first");
        assert_eq!(map["alpha"].description, "first");
        assert_eq!(map["beta"].description, "second");
    }

    #[test]
    fn reinserting_a_command_does_not_delete_an_alias_another_command_owns() {
        let maps = three(&[ALPHA, BETA, ALPHA_AGAIN]);
        assert_agree(&maps);
        let map = &maps[1];
        assert_eq!(map["a"].name, "beta", "stolen alias `a` stays with beta");
        assert_eq!(map["aa"].name, "alpha");
        assert_eq!(map["aa"].description, "third");
        assert!(map["aa"].aliases.is_empty());
        assert_eq!(map["alpha"].description, "third");
        assert_eq!(map["alpha"].aliases, vec!["aa".to_string()]);
        assert_eq!(map["beta"].name, "beta");
    }

    #[test]
    fn reinserting_reclaims_a_canonical_name_another_command_took_as_an_alias() {
        let maps = three(&[ALPHA, BETA_STEALS_NAME, ALPHA_AGAIN]);
        assert_agree(&maps);
        let map = &maps[1];
        assert!(!map.contains_key("a"));
        assert_eq!(map["alpha"].name, "alpha");
        assert_eq!(map["alpha"].description, "third");
        assert_eq!(map["alpha"].aliases, vec!["aa".to_string()]);
        assert_eq!(map["aa"].name, "alpha");
        assert_eq!(map["aa"].description, "third");
        assert!(map["aa"].aliases.is_empty());
        assert_eq!(map["beta"].name, "beta");
        assert_eq!(map["beta"].description, "thief");
    }
}
