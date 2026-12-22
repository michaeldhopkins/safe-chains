use std::str::FromStr;

use crate::parse::Token;
use crate::verdict::Verdict;

const UI_COLOR_VALUES: &[&str] = &["auto", "always", "never", "debug"];
const UI_GRAPH_STYLES: &[&str] = &["curved", "square", "ascii", "ascii-large"];
const DIFF_CONFLICT_MODES: &[&str] = &["materialize", "pair"];
const STREAMPAGER_INTERFACES: &[&str] = &["quit-if-one-page", "full-screen-clear-output", "quit-quickly-or-clear-output"];
const STREAMPAGER_WRAPPING: &[&str] = &["anywhere", "word", "none"];
const STYLE_BOOL_FIELDS: &[&str] = &["bold", "dim", "italic", "underline", "reverse"];
const STYLE_COLOR_FIELDS: &[&str] = &["fg", "bg", "background"];

enum ConfigValue<'a> {
    Str(&'a str),
    Toml(toml_edit::Value),
}

/// Evaluates a `jj` invocation after stripping validated display-only `--config` flags.
///
/// Any unrecognized, quoted/dotted, or unvetted `--config` key keeps asking. `--config-file`,
/// `--config-toml`, and `--tool` stay untouched so the registry definition denies them.
pub fn is_safe_jj(tokens: &[Token]) -> Verdict {
    let Some(first) = tokens.first() else {
        return Verdict::Denied;
    };
    let mut filtered = Vec::with_capacity(tokens.len());
    filtered.push(first.clone());
    let mut i = 1;
    let mut saw_config = false;
    while i < tokens.len() {
        let word = tokens[i].as_str();
        if word == "--" {
            filtered.extend(tokens[i..].iter().cloned());
            break;
        }
        if word == "--config" {
            let Some(next) = tokens.get(i + 1) else {
                return Verdict::Denied;
            };
            if !is_allowed_jj_config(next.as_str()) {
                return Verdict::Denied;
            }
            saw_config = true;
            i += 2;
            continue;
        }
        if let Some(kv) = word.strip_prefix("--config=") {
            if !is_allowed_jj_config(kv) {
                return Verdict::Denied;
            }
            saw_config = true;
            i += 1;
            continue;
        }
        filtered.push(tokens[i].clone());
        i += 1;
    }
    if !saw_config {
        return crate::registry::toml_dispatch(tokens).unwrap_or(Verdict::Denied);
    }
    crate::registry::toml_dispatch(&filtered).unwrap_or(Verdict::Denied)
}

/// Checks whether one `NAME=VALUE` argument to `jj --config` belongs to the closed set of
/// display/formatting keys (verified against jj 0.47.1 `jj help -k config`).
pub(crate) fn is_allowed_jj_config(kv: &str) -> bool {
    if kv.contains(['\n', '\r', '\0']) {
        return false;
    }
    let Some((raw_name, raw_value)) = kv.split_once('=') else {
        return false;
    };
    let Ok(parsed_keys) = toml_edit::Key::parse(raw_name) else {
        return false;
    };
    let segments: Vec<&str> = parsed_keys.iter().map(toml_edit::Key::get).collect();
    if segments.is_empty() {
        return false;
    }
    let Some(value) = parse_config_value(raw_value) else {
        return false;
    };
    matches_allowed_key(&segments, &value)
}

fn parse_config_value(raw: &str) -> Option<ConfigValue<'_>> {
    if raw.is_empty() {
        return None;
    }
    if let Ok(val) = toml_edit::Value::from_str(raw) {
        return Some(ConfigValue::Toml(val));
    }
    if raw.starts_with(['"', '\'', '[', '{', ' ', '\t']) {
        return None;
    }
    Some(ConfigValue::Str(raw))
}

fn as_str<'a>(value: &'a ConfigValue<'a>) -> Option<&'a str> {
    match value {
        ConfigValue::Str(s) => Some(s),
        ConfigValue::Toml(toml_edit::Value::String(s)) => Some(s.value().as_str()),
        _ => None,
    }
}

fn as_bool(value: &ConfigValue<'_>) -> Option<bool> {
    match value {
        ConfigValue::Toml(toml_edit::Value::Boolean(b)) => Some(*b.value()),
        _ => None,
    }
}

fn as_nonneg_int(value: &ConfigValue<'_>) -> Option<i64> {
    match value {
        ConfigValue::Toml(toml_edit::Value::Integer(n)) if *n.value() >= 0 => Some(*n.value()),
        _ => None,
    }
}

fn matches_allowed_key(segments: &[&str], value: &ConfigValue<'_>) -> bool {
    match segments {
        ["ui", "paginate"] => as_str(value) == Some("never"),
        ["ui", "color"] => as_str(value).is_some_and(|s| UI_COLOR_VALUES.contains(&s)),
        ["ui", "graph", "style"] => as_str(value).is_some_and(|s| UI_GRAPH_STYLES.contains(&s)),
        ["ui", "log-word-wrap" | "log-synthetic-elided-nodes" | "quiet"] => as_bool(value).is_some(),
        ["ui", "streampager", "interface"] => as_str(value).is_some_and(|s| STREAMPAGER_INTERFACES.contains(&s)),
        ["ui", "streampager", "wrapping"] => as_str(value).is_some_and(|s| STREAMPAGER_WRAPPING.contains(&s)),
        ["ui", "streampager", "show-ruler"] => as_bool(value).is_some(),
        ["ui", "bookmark-list-sort-keys" | "tag-list-sort-keys"] => is_sort_key_array(value),
        ["diff", "color-words", "conflict"] => as_str(value).is_some_and(|s| DIFF_CONFLICT_MODES.contains(&s)),
        ["diff", "color-words", "max-inline-alternation" | "context"] => as_nonneg_int(value).is_some(),
        ["diff", "git", "context"] | ["diff", "stat", "max-bar-width"] => as_nonneg_int(value).is_some(),
        ["diff", "git", "show-path-prefix"] | ["hints", "resolving-conflicts"] => as_bool(value).is_some(),
        ["colors", rest @ ..] if !rest.is_empty() => is_allowed_color_value(rest, value),
        _ => false,
    }
}

fn is_sort_key_array(value: &ConfigValue<'_>) -> bool {
    let ConfigValue::Toml(toml_edit::Value::Array(arr)) = value else {
        return false;
    };
    arr.iter().all(|item| {
        item.as_str()
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')))
    })
}

fn is_allowed_color_value(rest: &[&str], value: &ConfigValue<'_>) -> bool {
    if rest.last().is_some_and(|last| STYLE_BOOL_FIELDS.contains(last)) {
        return as_bool(value).is_some();
    }
    if as_str(value).is_some() {
        return true;
    }
    let ConfigValue::Toml(toml_edit::Value::InlineTable(table)) = value else {
        return false;
    };
    table.iter().all(|(k, v)| {
        if STYLE_COLOR_FIELDS.contains(&k) {
            v.as_str().is_some()
        } else if STYLE_BOOL_FIELDS.contains(&k) {
            v.as_bool().is_some()
        } else {
            false
        }
    })
}
