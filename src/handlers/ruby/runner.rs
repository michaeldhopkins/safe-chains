use crate::parse::Token;
use crate::verdict::Verdict;

fn split_top_commas(text: &str) -> Option<Vec<&str>> {
    let (mut parts, mut depth, mut start) = (Vec::new(), 0usize, 0usize);
    for (idx, b) in text.bytes().enumerate() {
        match b {
            b'{' => depth += 1,
            b'}' => depth = depth.checked_sub(1)?,
            b',' if depth == 0 => {
                parts.push(&text[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    (depth == 0).then(|| {
        parts.push(&text[start..]);
        parts
    })
}

fn expand_braces(text: &str, out: &mut Vec<String>) -> bool {
    let Some(open) = text.find('{') else {
        return out.len() < 64 && {
            out.push(text.to_string());
            true
        };
    };
    let mut depth = 0usize;
    let close = text[open..].bytes().enumerate().find_map(|(rel, b)| {
        depth = if b == b'{' {
            depth + 1
        } else if b == b'}' {
            depth - 1
        } else {
            depth
        };
        (b == b'}' && depth == 0).then_some(open + rel)
    });
    let Some(close) = close else { return false };
    split_top_commas(&text[open + 1..close])
        .is_some_and(|alts| alts.into_iter().all(|a| expand_braces(&format!("{}{a}{}", &text[..open], &text[close + 1..]), out)))
}

pub(crate) fn code_glob_is_safe(pattern: &str) -> bool {
    if pattern.is_empty()
        || pattern.contains("..")
        || pattern.contains("__SAFE_CHAINS_")
        || pattern.contains(['~', '$', '`', ';', '|', '&', '<', '>', '(', ')', '\\', '"', '\'', '\0', '\n', '\r', '\t', ' '])
    {
        return false;
    }
    let Some(top) = split_top_commas(pattern) else { return false };
    let mut expanded = Vec::new();
    !top.iter().any(|p| p.is_empty() || !expand_braces(p, &mut expanded))
        && !expanded.is_empty()
        && expanded.iter().all(|item| {
            let prefix = item.find(['*', '?', '[']).map_or(item.as_str(), |idx| if idx == 0 { "." } else { &item[..idx] });
            !item.is_empty()
                && !item.starts_with('-')
                && !item.contains("..")
                && crate::engine::resolve::execute_file_verdict(prefix).is_allowed()
        })
}

pub(crate) fn rspec_options_are_safe(words: &[&str]) -> bool {
    if words.is_empty() {
        return true;
    }
    if words
        .iter()
        .any(|w| *w == "--" || crate::cst::check::is_opaque_value(w) || w.contains("__SAFE_CHAINS_"))
    {
        return false;
    }
    let tokens: Vec<Token> = std::iter::once("rspec")
        .chain(words.iter().copied())
        .map(|w| Token::from_raw(w.to_string()))
        .collect();
    crate::registry::toml_dispatch(&tokens).is_some_and(Verdict::is_allowed) && !crate::pathgate::should_deny("rspec", &tokens)
}

pub(crate) fn rspec_options_str_is_safe(value: &str) -> bool {
    value.is_empty()
        || (!value.contains(['$', '`', ';', '|', '&', '\n', '\r'])
            && !crate::cst::check::is_opaque_value(value)
            && !value.contains("__SAFE_CHAINS_")
            && shell_words::split(value).is_ok_and(|w| rspec_options_are_safe(&w.iter().map(String::as_str).collect::<Vec<_>>())))
}

pub(crate) fn is_ruby_tool_var(name: &str) -> bool {
    name.ends_with("_OPTS")
        || ["TEST", "SPEC", "RUBY", "BUNDLE_", "GEM_", "PARALLEL_TESTS_"].iter().any(|p| name.starts_with(p))
        || matches!(name, "RAILS_ENV" | "RACK_ENV" | "DATABASE_URL" | "RAKEOPT" | "RAKE_SYSTEM" | "SCHEMA" | "FIXTURES_PATH" | "N")
}

pub(crate) fn is_digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())
}

pub(crate) fn is_valid_test_name_filter(value: &str) -> bool {
    let inner = value.strip_prefix('/').and_then(|s| s.strip_suffix('/')).unwrap_or(value);
    !inner.is_empty() && inner.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

pub(crate) fn testopts_is_safe(value: &str) -> bool {
    let words: Vec<&str> = value.split(' ').filter(|w| !w.is_empty()).collect();
    let mut i = 0;
    while i < words.len() {
        match words[i] {
            "-v" | "--verbose" | "--fail-fast" => i += 1,
            "-s" | "--seed" if words.get(i + 1).is_some_and(|v| is_digits(v)) => i += 2,
            "-n" | "--name" if words.get(i + 1).is_some_and(|v| is_valid_test_name_filter(v)) => i += 2,
            w if w.strip_prefix("--seed=").is_some_and(is_digits) || w.strip_prefix("--name=").is_some_and(is_valid_test_name_filter) => {
                i += 1
            }
            _ => return false,
        }
    }
    true
}

pub(crate) fn plain_word_is_safe(value: &str) -> bool {
    value.is_empty()
        || (!value.starts_with('-') && !value.contains("..") && value.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.:,+@-".contains(&b)))
}

pub(crate) fn ordinary_setting_value(value: &str) -> bool {
    if plain_word_is_safe(value) || value.contains("..") {
        return plain_word_is_safe(value);
    }
    let parts: Vec<&str> = value.split('/').collect();
    let tz = (2..=3).contains(&parts.len())
        && parts[0].starts_with(|c: char| c.is_ascii_uppercase())
        && parts
            .iter()
            .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"_+-".contains(&b)));
    let loopback = value.contains("://")
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || b":/.-_[]?=#+@%".contains(&b))
        && crate::netloc::is_loopback(value);
    let project_rel = !value.starts_with(['/', '-', '~'])
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || b"_./+-".contains(&b))
        && crate::engine::resolve::execute_file_verdict(value).is_allowed();
    tz || loopback || project_rel
}

pub(crate) fn extract_opt<'a>(tokens: &'a [Token], i: usize, short: Option<char>, long: &str) -> Option<(Option<&'a str>, usize)> {
    let (w, next) = (tokens[i].as_str(), tokens.get(i + 1).map(Token::as_str));
    if w == long {
        return Some((next, 2));
    }
    if let Some(v) = w.strip_prefix(long).and_then(|r| r.strip_prefix('=')) {
        return Some((Some(v), 1));
    }
    let s = short?;
    let flag = [b'-', s as u8];
    let sf = std::str::from_utf8(&flag).ok()?;
    if w == sf || (w.starts_with('-') && !w.starts_with("--") && w.len() > 2 && w.ends_with(s)) {
        return Some((next, 2));
    }
    w.strip_prefix(sf).filter(|r| !r.is_empty()).map(|r| (Some(r.strip_prefix('=').unwrap_or(r)), 1))
}

pub(crate) fn parallel_dispatch_prepared(cmd: &str, tokens: &[Token], dispatch: impl FnOnce(&[Token]) -> Verdict) -> Verdict {
    if cmd != "parallel_test" {
        return dispatch(tokens);
    }
    let (mut out, mut i) = (vec![tokens[0].clone()], 1);
    while i < tokens.len() {
        if tokens[i].as_str() == "--" {
            let rest: Vec<&str> = tokens[i + 1..].iter().map(Token::as_str).collect();
            if !rest
                .split(|w| *w == "--")
                .all(|c| !c.iter().any(|w| w.starts_with('-')) || rspec_options_are_safe(c))
            {
                return Verdict::Denied;
            }
            out.extend_from_slice(&tokens[i..]);
            break;
        }
        if let Some((val, step)) = extract_opt(tokens, i, Some('t'), "--type") {
            if !val.is_some_and(|v| matches!(v, "test" | "rspec" | "cucumber" | "spinach")) {
                return Verdict::Denied;
            }
            out.extend_from_slice(&tokens[i..i + step]);
            i += step;
        } else if let Some((val, step)) = extract_opt(tokens, i, Some('o'), "--test-options") {
            if !val.is_some_and(rspec_options_str_is_safe) {
                return Verdict::Denied;
            }
            if step == 2 {
                out.extend([tokens[i].clone(), Token::from_raw("ok".to_string())]);
            } else {
                out.push(Token::from_raw("-o=ok".to_string()));
            }
            i += step;
        } else {
            out.push(tokens[i].clone());
            i += 1;
        }
    }
    dispatch(&out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn code_glob_refuses_outside_alternative_in_comma_or_braces(
            safe_dir in prop::sample::select(vec!["spec", "test", "spec/models", "test/unit"]),
            bad in prop::sample::select(vec!["/tmp/evil", "/etc/x", "../outside", "~/evil"]),
        ) {
            for ok in [format!("{safe_dir}/**/*_spec.rb"), format!("{safe_dir}/{{a,b}}/*_spec.rb")] {
                prop_assert!(code_glob_is_safe(&ok), "{ok}");
            }
            for no in [format!("{safe_dir}/a.rb,{bad}.rb"), format!("{{{bad},{safe_dir}/a}}_spec.rb"), format!("{{{safe_dir}/a,{bad}}}_spec.rb")] {
                prop_assert!(!code_glob_is_safe(&no), "{no}");
            }
        }
    }
}
