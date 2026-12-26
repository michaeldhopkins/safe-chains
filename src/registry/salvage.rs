//! What a user config that does not validate still says that only limits. Read from the raw table,
//! so that a mistake in one place lifts no limit stated in another.

use super::deny::{DenyRule, extract_deny_rules};
use super::types::TomlCommand;
use super::user_schema::TrustedEntry;

/// The `level` the file states, read from the raw table so that no other mistake in it loses the
/// ceiling. A value that is not a string comes back empty, which is no level's name.
pub(super) fn parse_level(source: &str) -> Option<String> {
    let level = toml::from_str::<toml::Table>(source).ok()?.remove("level")?;
    Some(level.as_str().unwrap_or_default().to_string())
}

/// What an invalid user file still says that only limits: its deny rules, and its pins, which are
/// read for the deny rules of the pinned project file and grant nothing.
pub(super) fn limits_of_an_invalid_file(source: &str) -> (Vec<DenyRule>, Vec<TrustedEntry>) {
    let Ok(file) = toml::from_str::<toml::Table>(source) else {
        return Default::default();
    };
    let text = |entry: &toml::Value, key: &str| Some(entry.get(key)?.as_str()?.to_string());
    let pins = file
        .get("trusted")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(TrustedEntry { path: text(entry, "path")?, sha256: text(entry, "sha256")? }))
        .collect();
    (deny_rules_of_an_invalid_file(&file), pins)
}
/// The deny rules of a file that does not validate. Each entry is read on its own and only the
/// keys that shape a refusal, so a mistake beside a `deny` cannot lift it.
fn deny_rules_of_an_invalid_file(file: &toml::Table) -> Vec<DenyRule> {
    let entries = file.get("command").and_then(toml::Value::as_array);
    entries
        .into_iter()
        .flatten()
        .filter_map(|entry| refusing_part(entry.as_table()?).try_into::<TomlCommand>().ok())
        .flat_map(|command| extract_deny_rules(&command))
        .collect()
}

/// An entry or sub with everything but its refusing keys left out. A `deny` that is anything but
/// `false` refuses, and a key of the wrong type is left out rather than failing the entry.
fn refusing_part(entry: &toml::Table) -> toml::Table {
    let mut kept = toml::Table::new();
    for (key, value) in entry {
        let part = match key.as_str() {
            "name" => value.is_str().then(|| value.clone()),
            "candidate" | "per_database" | "toolchain_selector" => value.is_bool().then(|| value.clone()),
            "deny" => Some(toml::Value::Boolean(value.as_bool() != Some(false))),
            "aliases" | "standalone" | "valued" => value
                .as_array()
                .map(|words| words.iter().filter(|w| w.is_str()).cloned().collect::<Vec<_>>().into()),
            "wrapper" => value.as_table().map(|wrapper| refusing_part(wrapper).into()),
            "sub" => value.as_array().map(|subs| {
                subs.iter()
                    .filter_map(toml::Value::as_table)
                    .map(|s| refusing_part(s).into())
                    .collect::<Vec<toml::Value>>()
                    .into()
            }),
            _ => None,
        };
        if let Some(part) = part {
            kept.insert(key.clone(), part);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// Whatever else the file says, the level and the denied names are still read from it.
        #[test]
        fn a_stray_key_lifts_no_limit(key in "x[a-z]{1,8}", number in any::<i64>(), name in "[a-z]{1,8}") {
            let source = format!(
                "level = \"reader\"\n{key} = {number}\n[[command]]\nname = \"{name}\"\ndeny = true\n{key} = {number}\n"
            );
            prop_assert_eq!(parse_level(&source), Some("reader".to_string()));
            let (denies, pins) = limits_of_an_invalid_file(&source);
            prop_assert_eq!(denies.len(), 1);
            prop_assert_eq!(&denies[0].commands, &vec![name]);
            prop_assert!(pins.is_empty());
        }
    }
}
