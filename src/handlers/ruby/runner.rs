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
    matches!(
        name,
        "TEST"
            | "TESTOPTS"
            | "TESTOPT"
            | "TEST_OPTS"
            | "TEST_OPT"
            | "SPEC"
            | "SPEC_OPTS"
            | "RSPEC_OPTS"
            | "CUCUMBER_OPTS"
            | "RAILS_ENV"
            | "RACK_ENV"
            | "DATABASE_URL"
            | "RAKEOPT"
            | "RAKE_SYSTEM"
            | "SCHEMA"
            | "FIXTURES_PATH"
            | "N"
    ) || crate::pathctx::rails_env::is_db_client_var(name)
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WalkItem<'a> {
    Option { flag: &'a str, value: Option<&'a str>, glued: bool, prefix: &'a str, start: usize, step: usize },
    Positional { start: usize },
    Separator { start: usize },
}

pub(crate) fn walk_options<'a>(
    tokens: &'a [Token],
    standalone: &'a [String],
    valued: &'a [String],
    takes_dash_value: impl Fn(&str) -> bool,
) -> Result<Vec<WalkItem<'a>>, ()> {
    let find_s = |f: &str| standalone.iter().find(|s| s.as_str() == f).map(String::as_str);
    let find_v = |f: &str| valued.iter().find(|v| v.as_str() == f).map(String::as_str);
    let mut items = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let w = tokens[i].as_str();
        if w == "--" {
            items.push(WalkItem::Separator { start: i });
            break;
        }
        if !w.starts_with('-') || w == "-" {
            items.push(WalkItem::Positional { start: i });
            i += 1;
            continue;
        }
        if w.starts_with("--") {
            if let Some((flag, val)) = w.split_once('=') {
                let decl = find_v(flag).ok_or(())?;
                items.push(WalkItem::Option { flag: decl, value: Some(val), glued: true, prefix: "", start: i, step: 1 });
                i += 1;
                continue;
            }
            if let Some(decl) = find_v(w).filter(|_| find_s(w).is_none()) {
                let next = tokens.get(i + 1).ok_or(())?;
                if !takes_dash_value(decl) && !crate::policy::consumes_next_value(Some(next)) {
                    return Err(());
                }
                items.push(WalkItem::Option { flag: decl, value: Some(next.as_str()), glued: false, prefix: "", start: i, step: 2 });
                i += 2;
                continue;
            }
            let decl = find_s(w).ok_or(())?;
            items.push(WalkItem::Option { flag: decl, value: None, glued: false, prefix: "", start: i, step: 1 });
            i += 1;
            continue;
        }
        if let Some(decl) = find_s(w).filter(|_| w.len() > 2) {
            items.push(WalkItem::Option { flag: decl, value: None, glued: false, prefix: "", start: i, step: 1 });
            i += 1;
            continue;
        }
        let bytes = w.as_bytes();
        let (mut j, mut step, mut saw_valued) = (1, 1, false);
        while j < bytes.len() {
            let short = [b'-', bytes[j]];
            let sf = std::str::from_utf8(&short).map_err(|_| ())?;
            if let Some(decl) = find_v(sf) {
                let (prefix, rest) = (&w[1..j], &w[j + 1..]);
                if !rest.is_empty() {
                    items.push(WalkItem::Option { flag: decl, value: Some(rest), glued: true, prefix, start: i, step: 1 });
                } else {
                    let next = tokens.get(i + 1).ok_or(())?;
                    if !takes_dash_value(decl) && !crate::policy::consumes_next_value(Some(next)) {
                        return Err(());
                    }
                    items.push(WalkItem::Option { flag: decl, value: Some(next.as_str()), glued: false, prefix, start: i, step: 2 });
                    step = 2;
                }
                saw_valued = true;
                break;
            }
            if find_s(sf).is_none() {
                return Err(());
            }
            j += 1;
        }
        if !saw_valued {
            items.push(WalkItem::Option { flag: w, value: None, glued: false, prefix: "", start: i, step: 1 });
        }
        i += step;
    }
    Ok(items)
}

fn is_positive_number(value: &str) -> bool {
    !value.is_empty()
        && value.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && value.bytes().filter(|&b| b == b'.').count() <= 1
        && value.bytes().any(|b| b.is_ascii_digit())
}

pub(crate) fn parallel_dispatch_prepared(cmd: &str, tokens: &[Token], dispatch: impl FnOnce(&[Token]) -> Verdict) -> Verdict {
    if cmd != "parallel_test" {
        return dispatch(tokens);
    }
    let Some((standalone, valued)) = crate::registry::command_flag_sets("parallel_test") else {
        return Verdict::Denied;
    };
    let Ok(items) = walk_options(&tokens[1..], standalone, valued, |f| matches!(f, "-o" | "--test-options")) else {
        return Verdict::Denied;
    };
    let mut all_test = tokens[0].command_name() == "parallel_test";
    for item in &items {
        match *item {
            WalkItem::Option { flag: "-t" | "--type", value, .. } => {
                let Some(v) = value else { return Verdict::Denied };
                if !matches!(v, "test" | "rspec" | "cucumber" | "spinach") {
                    return Verdict::Denied;
                }
                all_test &= v == "test";
            }
            WalkItem::Option { flag: "-m" | "--multiply-processes", value, glued, .. } => {
                let Some(v) = value else { return Verdict::Denied };
                let num = if glued { v.strip_prefix('=').unwrap_or(v) } else { v };
                if !is_positive_number(num) {
                    return Verdict::Denied;
                }
            }
            WalkItem::Option { flag: "-r" | "--runtime-log", value, glued, .. } => {
                let Some(v) = value else { return Verdict::Denied };
                let path = if glued { v.strip_prefix('=').unwrap_or(v) } else { v };
                if crate::pathgate::judge_operand(crate::pathgate::Role::Write, path) {
                    return Verdict::Denied;
                }
            }
            WalkItem::Positional { start } if crate::pathgate::judge_operand(crate::pathgate::Role::Exec, tokens[start + 1].as_str()) => {
                return Verdict::Denied;
            }
            _ => {}
        }
    }
    let opt_ok = |v: &str| rspec_options_str_is_safe(v) || (all_test && testopts_is_safe(v));
    let mut out = vec![tokens[0].clone()];
    for item in items {
        match item {
            WalkItem::Separator { start } => {
                let sep = start + 1;
                let rest: Vec<&str> = tokens[sep + 1..].iter().map(Token::as_str).collect();
                if !rest.split(|w| *w == "--").all(|c| {
                    if c.iter().any(|w| w.starts_with('-')) {
                        rspec_options_are_safe(c)
                    } else {
                        c.iter().all(|w| !crate::pathgate::judge_operand(crate::pathgate::Role::Exec, w))
                    }
                }) {
                    return Verdict::Denied;
                }
                out.extend_from_slice(&tokens[sep..]);
            }
            WalkItem::Positional { start } => out.push(tokens[start + 1].clone()),
            WalkItem::Option { flag: flag @ ("-o" | "--test-options"), value, glued, prefix, .. } => {
                let Some(v) = value else { return Verdict::Denied };
                let val = if glued { v.strip_prefix('=').unwrap_or(v) } else { v };
                if (glued && v.starts_with('=') && val.starts_with('=')) || !opt_ok(val) {
                    return Verdict::Denied;
                }
                if !prefix.is_empty() {
                    out.push(Token::from_raw(format!("-{prefix}")));
                }
                out.extend([Token::from_raw(flag.to_string()), Token::from_raw("ok".to_string())]);
            }
            WalkItem::Option { start, step, .. } => out.extend_from_slice(&tokens[start + 1..start + 1 + step]),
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

        #[test]
        fn walk_options_hands_first_valued_letter_the_rest_or_next_word_and_rejects_undeclared(
            prefix in prop::collection::vec(prop::sample::select(vec!['i', 'q']), 0..3),
            valued_ch in prop::sample::select(vec!['o', 't']),
            rest in "[a-zA-Z0-9./_-]{1,12}",
            bad_ch in prop::sample::select(vec!['x', 'z', 'I', 'e']),
        ) {
            let standalone = vec!["-i".to_string(), "-q".to_string()];
            let valued = vec!["-o".to_string(), "-t".to_string()];
            let pref: String = prefix.into_iter().collect();
            let glued_tok = vec![Token::from_raw(format!("-{pref}{valued_ch}{rest}"))];
            let glued = walk_options(&glued_tok, &standalone, &valued, |f| f == "-o").expect("glued cluster parses");
            prop_assert_eq!(
                glued,
                vec![WalkItem::Option {
                    flag: if valued_ch == 'o' { "-o" } else { "-t" },
                    value: Some(rest.as_str()),
                    glued: true,
                    prefix: pref.as_str(),
                    start: 0,
                    step: 1,
                }]
            );
            let bad_tok = vec![Token::from_raw(format!("-{pref}{bad_ch}{valued_ch}{rest}"))];
            prop_assert!(walk_options(&bad_tok, &standalone, &valued, |f| f == "-o").is_err());
        }
    }
}
