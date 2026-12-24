//! The two optional-value forms, and the only statement of what they mean.
//!
//! `optional_valued` is joined only: `--flag` and `--flag=value`. The next word is an operand.
//! `optional_word` takes the next word when [`consumes_next_value`] says that word is not a flag
//! (`--flag value`, and still `--flag=value`). Its verdict is the stricter of two readings of
//! every such word on the line: the word is the value (`flag=value`), and the word is an operand.
//! A flag in `valued` but not `standalone` still takes the next word even when that word starts
//! with a dash. A short flag glued to a positive count (`-j4`, `-nj4`) is that count: the cluster
//! walk would otherwise read the digits as more flags. A remainder that is not a count (`-jn`,
//! `-j0`) stays in the cluster.

use crate::parse::Token;
use crate::policy::consumes_next_value;
use crate::verdict::Verdict;

use super::policy::OwnedPolicy;
use super::types::DispatchKind;

pub(super) fn remember(policy: &mut OwnedPolicy, flags: Vec<String>) {
    for flag in &flags {
        policy.standalone.push(flag.clone());
        policy.valued.push(flag.clone());
    }
    policy.optional_word.extend(flags);
}

/// The line with each short `optional_word` flag's attached positive count written as `flag=count`.
///
/// `-j` is in both lists, and the cluster walk consults `standalone` first, so `-j4` was `-j` plus
/// an unknown flag `4`. GNU make takes the rest of that same argv element as the optional argument
/// (`decode_switches`, `positive_int`), and a following word is the count only when it is all
/// digits. The `=` spelling is the one the valued-flag walk already accepts. Letters before the
/// flag stay flags (`-nj4` is `-n` and jobs `4`). Zero and a non-digit remainder are not a count.
pub(super) fn with_attached_count(tokens: &[Token], optional_word: &[String]) -> Option<Vec<Token>> {
    let shorts: Vec<u8> = optional_word
        .iter()
        .filter_map(|flag| {
            let bytes = flag.as_bytes();
            (bytes.len() == 2 && bytes[0] == b'-' && bytes[1].is_ascii_alphabetic()).then_some(bytes[1])
        })
        .collect();
    if shorts.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(tokens.len());
    let mut changed = false;
    for (index, token) in tokens.iter().enumerate() {
        if index > 0 && token.as_str() == "--" {
            out.extend_from_slice(&tokens[index..]);
            break;
        }
        if index > 0 && push_attached_count(token.as_str(), &shorts, &mut out) {
            changed = true;
            continue;
        }
        out.push(token.clone());
    }
    changed.then_some(out)
}

fn push_attached_count(word: &str, shorts: &[u8], out: &mut Vec<Token>) -> bool {
    let Some((head, letter, count)) = attached_count(word, shorts) else {
        return false;
    };
    if !head.is_empty() {
        out.push(Token::from_raw(format!("-{head}")));
    }
    out.push(Token::from_raw(format!("-{letter}={count}")));
    true
}

fn attached_count<'a>(word: &'a str, shorts: &[u8]) -> Option<(&'a str, &'a str, &'a str)> {
    let cluster = word.strip_prefix('-').filter(|rest| !rest.is_empty() && !rest.starts_with('-'))?;
    let bytes = cluster.as_bytes();
    let at = bytes
        .iter()
        .enumerate()
        .find(|(i, b)| shorts.contains(b) && is_positive_count(&cluster[i + 1..]))
        .map(|(i, _)| i)?;
    Some((&cluster[..at], &cluster[at..at + 1], &cluster[at + 1..]))
}

fn is_positive_count(rest: &str) -> bool {
    let mut bytes = rest.bytes();
    matches!(bytes.next(), Some(b'1'..=b'9')) && bytes.all(|b| b.is_ascii_digit())
}

pub(crate) fn value_reading(tokens: &[Token], flags: &[String]) -> Option<Vec<Token>> {
    if flags.is_empty() || tokens.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(tokens.len());
    out.push(tokens[0].clone());
    let mut i = 1;
    let mut changed = false;
    while i < tokens.len() {
        let word = tokens[i].as_str();
        if word == "--" {
            out.extend_from_slice(&tokens[i..]);
            break;
        }
        if flags.iter().any(|flag| flag == word)
            && let Some(next) = tokens.get(i + 1)
            && consumes_next_value(Some(next))
        {
            out.push(Token::from_raw(format!("{word}={}", next.as_str())));
            i += 2;
            changed = true;
            continue;
        }
        out.push(tokens[i].clone());
        i += 1;
    }
    changed.then_some(out)
}

fn apply(tokens: &[Token], flags: &[String], once: impl Fn(&[Token]) -> Verdict) -> Verdict {
    let operand = once(tokens);
    match value_reading(tokens, flags) {
        Some(as_value) => operand.combine(once(&as_value)),
        None => operand,
    }
}

pub(crate) fn judge(tokens: &[Token], once: impl Fn(&[Token]) -> Verdict) -> Verdict {
    apply(tokens, &active_flags(tokens), once)
}

fn active_flags(tokens: &[Token]) -> Vec<String> {
    let Some(first) = tokens.first() else {
        return Vec::new();
    };
    let name = crate::engine::resolve::invocation_name(first);
    super::custom::spec_for(&super::CUSTOM_REGISTRY, name, first.as_str())
        .or_else(|| super::spec_by_name(name))
        .map(|spec| flags_in(&spec.kind, tokens))
        .unwrap_or_default()
}

fn flags_in(kind: &DispatchKind, tokens: &[Token]) -> Vec<String> {
    match kind {
        DispatchKind::Policy { policy, .. }
        | DispatchKind::RequireAny { policy, .. }
        | DispatchKind::WriteFlagged { policy, .. }
        | DispatchKind::Executor { policy, .. } => policy.optional_word.clone(),
        DispatchKind::Branching { subs, pre_standalone, pre_valued, toolchain_selector, .. } => {
            let at = super::route::pre_flags::skip_pre_flags(tokens, pre_standalone, pre_valued, *toolchain_selector, 1);
            let Some(name) = tokens.get(at).map(Token::as_str) else {
                return Vec::new();
            };
            subs.iter()
                .find(|sub| sub.name == name)
                .map(|sub| flags_in(&sub.kind, &tokens[at..]))
                .unwrap_or_default()
        }
        DispatchKind::Custom { subs, fallback, .. } => {
            if let Some(name) = tokens.get(1).map(Token::as_str)
                && let Some(sub) = subs.iter().find(|sub| sub.name == name)
            {
                return flags_in(&sub.kind, &tokens[1..]);
            }
            fallback.as_ref().map(|fb| fb.policy.optional_word.clone()).unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handlers::{dispatch, dispatch_leaf};
    use crate::is_safe_command;
    use crate::verdict::SafetyLevel;
    use proptest::prelude::*;

    fn line(words: &[&str]) -> Vec<Token> {
        words.iter().copied().map(Token::from_test).collect()
    }

    fn allows(command: &str) -> bool {
        is_safe_command(command)
    }

    #[test]
    fn the_rechecked_lines_are_approved_and_a_dangerous_word_where_the_value_would_sit_still_asks() {
        for command in [
            "codesign --verbose --verify x",
            "codesign --verify -R requirement x",
            "make -j -n",
            "make -j 4 -n",
            "make -j4 -n",
            "make -n -j4",
            "make -nj4",
            "make --jobs -n",
            "make --jobs 4 -n",
            "npx @johnnymorganz/stylua-bin --search-parent-directories --check src",
            "@johnnymorganz/stylua-bin --search-parent-directories --check src",
            "ansible-playbook -C --list-hosts play.yml",
            "ansible-playbook --check --list-hosts play.yml",
            "git-cliff --bump --no-exec",
            "git-cliff --bump major --no-exec",
            "git cliff --bump --no-exec",
            "env make -n",
            "env make -j -n",
            "command make -n",
            "command make -j -n",
            "command -v git",
            "command -V git",
        ] {
            assert!(allows(command), "{command}");
        }
        for command in [
            "codesign --verbose --sign --verify x",
            "codesign -R --verify x",
            "make -f -n",
            "make -j A=1 -n",
            "make --jobs A=1 -n",
            "make -jn",
            "make -jn4",
            "make -n -j0",
            "make -n -j4 -C /tmp/x",
            "make -n -j4 -f /tmp/x/Makefile",
            "npx @johnnymorganz/stylua-bin --search-parent-directories --foo --check src",
            "ansible-playbook -C --become --list-hosts play.yml",
            "ansible-playbook --check --become --list-hosts play.yml",
            "git-cliff --bump --output --no-exec",
            "git cliff --bump --output --no-exec",
            "env make A=1 -n",
            "env make -j A=1 -n",
            "command make A=1 -n",
            "command make -j A=1 -n",
            "command rm -rf /",
            "command cat /etc/shadow",
        ] {
            assert!(!allows(command), "{command}");
        }
    }

    #[test]
    fn an_assignment_after_an_optional_job_count_is_denied_even_though_the_value_reading_allows_it() {
        let tokens = line(&["make", "-j", "A=1", "-n"]);
        let rewritten = value_reading(&tokens, &active_flags(&tokens)).expect("next word is not a flag");
        assert!(
            dispatch_leaf(&rewritten).is_allowed(),
            "value reading of {}",
            rewritten.iter().map(Token::as_str).collect::<Vec<_>>().join(" ")
        );
        assert!(!dispatch_leaf(&tokens).is_allowed(), "operand reading");
        assert!(!dispatch(&tokens).is_allowed(), "stricter of the two");
    }

    #[test]
    fn every_optional_word_site_answers_with_the_stricter_of_its_two_readings() {
        fn collect(prefix: &[String], kind: &DispatchKind, out: &mut Vec<(Vec<String>, Vec<String>, Vec<String>)>) {
            match kind {
                DispatchKind::RequireAny { policy, require_any, .. } if !policy.optional_word.is_empty() => {
                    out.push((prefix.to_vec(), policy.optional_word.clone(), require_any.clone()));
                }
                DispatchKind::Policy { policy, .. } | DispatchKind::WriteFlagged { policy, .. } | DispatchKind::Executor { policy, .. }
                    if !policy.optional_word.is_empty() =>
                {
                    out.push((prefix.to_vec(), policy.optional_word.clone(), Vec::new()));
                }
                DispatchKind::Branching { subs, .. } | DispatchKind::Custom { subs, .. } => {
                    for sub in subs {
                        let mut words = prefix.to_vec();
                        words.push(sub.name.clone());
                        collect(&words, &sub.kind, out);
                    }
                }
                _ => {}
            }
        }
        let mut sites = Vec::new();
        for (name, spec) in super::super::TOML_REGISTRY.iter().filter(|(key, spec)| *key == &spec.name) {
            collect(std::slice::from_ref(name), &spec.kind, &mut sites);
        }
        assert!(
            sites
                .iter()
                .any(|(prefix, flags, _)| prefix == &["make".to_string()] && flags.iter().any(|f| f == "-j"))
        );
        assert!(
            sites
                .iter()
                .any(|(prefix, flags, _)| prefix == &["git-cliff".to_string()] && flags.iter().any(|f| f == "--bump"))
        );
        assert!(
            sites
                .iter()
                .any(|(prefix, flags, _)| prefix == &["git".to_string(), "cliff".to_string()] && flags.iter().any(|f| f == "--bump"))
        );
        for (prefix, flags, guards) in &sites {
            for flag in flags {
                for word in ["k", "A=1"] {
                    let mut words = prefix.clone();
                    words.push(flag.clone());
                    words.push(word.to_string());
                    if let Some(guard) = guards.first() {
                        words.push(guard.clone());
                    }
                    let tokens: Vec<Token> = words.iter().cloned().map(Token::from_raw).collect();
                    let operand = dispatch_leaf(&tokens);
                    let expected = match value_reading(&tokens, flags) {
                        Some(as_value) => operand.combine(dispatch_leaf(&as_value)),
                        None => operand,
                    };
                    assert_eq!(dispatch(&tokens), expected, "{}", words.join(" "));
                }
            }
        }
    }

    proptest! {
        #[test]
        fn the_optional_form_never_approves_what_either_reading_refuses(
            word in "-?[A-Za-z0-9=._]{1,6}",
            operand_allows in any::<bool>(),
            value_allows in any::<bool>(),
        ) {
            let word = word.as_str();
            let tokens = line(&["tool", "--opt", word, "--guard"]);
            let flags = ["--opt".to_string()];
            let once = |ts: &[Token]| {
                let as_value = ts.iter().any(|token| token.as_str().starts_with("--opt="));
                let allows = if as_value { value_allows } else { operand_allows };
                if allows { Verdict::Allowed(SafetyLevel::Inert) } else { Verdict::Denied }
            };
            let verdict = apply(&tokens, &flags, once);
            if consumes_next_value(tokens.get(2)) {
                prop_assert_eq!(verdict.is_allowed(), operand_allows && value_allows);
            } else {
                prop_assert_eq!(verdict.is_allowed(), operand_allows);
            }
        }
    }
}
