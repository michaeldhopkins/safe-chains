//! `cargo doc --config VALUE`, admitted for one key only.
//!
//! `--config` can set keys that run a program (`build.rustc-wrapper`, `build.rustdoc`,
//! `target.<triple>.runner`), and a value that is not TOML is read as a config file that can set any
//! of them. So a value passes only when it is TOML holding `build.rustdocflags` and nothing else,
//! and those flags pass the rule `RUSTDOCFLAGS` is held to.

use crate::parse::Token;

/// Whether a `cargo doc` line carries a `--config` this cannot vouch for. Words after `--` belong
/// to another program.
pub(crate) fn sets_unvetted_config(tokens: &[Token]) -> bool {
    let words: Vec<&str> = tokens.iter().map(Token::as_str).take_while(|w| *w != "--").collect();
    if !words.contains(&"doc") {
        return false;
    }
    words.iter().enumerate().any(|(at, word)| match word.strip_prefix("--config") {
        Some("") => !words.get(at + 1).is_some_and(|value| sets_only_rustdocflags(value)),
        Some(rest) => !rest.strip_prefix('=').is_some_and(sets_only_rustdocflags),
        None => false,
    })
}

fn sets_only_rustdocflags(value: &str) -> bool {
    if value.contains(['\n', '\r']) || crate::parse::has_unknown_content(value) {
        return false;
    }
    rustdocflags(value).is_some_and(|flags| crate::envvars::assignment_verdict("RUSTDOCFLAGS", &flags).is_allowed())
}

fn rustdocflags(value: &str) -> Option<String> {
    let document: toml::Table = value.parse().ok()?;
    match only(only(&document, "build")?.as_table()?, "rustdocflags")? {
        toml::Value::String(flags) => Some(flags.clone()),
        toml::Value::Array(flags) => flags
            .iter()
            .map(|flag| flag.as_str().filter(|f| !f.contains(char::is_whitespace)))
            .collect::<Option<Vec<_>>>()
            .map(|flags| flags.join(" ")),
        _ => None,
    }
}

fn only<'a>(table: &'a toml::Table, key: &str) -> Option<&'a toml::Value> {
    table.get(key).filter(|_| table.len() == 1)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::sets_only_rustdocflags;

    proptest! {
        #[test]
        fn any_other_key_is_refused(section in "[a-z]{1,8}", key in "[a-z-]{1,16}", value in "[a-z/]{1,12}") {
            prop_assume!(section != "build" || key != "rustdocflags");
            let other = format!("{section}.{key}=\"{value}\"");
            prop_assert!(!sets_only_rustdocflags(&other), "{other}");
            let beside = format!("build.rustdocflags=\"-Dwarnings\"\n{other}");
            prop_assert!(!sets_only_rustdocflags(&beside), "{beside}");
        }

        #[test]
        fn a_value_that_is_not_an_assignment_is_refused(file in "[a-zA-Z0-9_./~-]{1,24}") {
            prop_assert!(!sets_only_rustdocflags(&file), "{file}");
        }
    }
}
