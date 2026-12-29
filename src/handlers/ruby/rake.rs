use crate::parse::Token;
use crate::pathctx::rails_env::{RubySettingsMode, settings_are_safe};
use crate::verdict::{SafetyLevel, Verdict};

fn policy_standalone(key: &str) -> &'static [String] {
    crate::registry::handler_policy_flag_sets("rake", key).map_or(&[], |(standalone, _)| standalone)
}

fn lists(flags: &[String], token: &str) -> bool {
    flags.iter().any(|flag| flag == token)
}

fn is_plain_env_name(name: &str) -> bool {
    let mut c = name.chars();
    c.next().is_some_and(|ch| ch.is_ascii_alphabetic() || ch == '_')
        && c.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        && !crate::cst::check::is_opaque_value(name)
        && !name.contains("__SAFE_CHAINS_")
}

fn is_test_subtask(name: &str) -> bool {
    name.strip_prefix("test:").is_some_and(|rest| {
        !rest.is_empty()
            && rest.split(':').all(|s| {
                !s.is_empty()
                    && s.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
                    && !crate::cst::check::is_opaque_value(s)
                    && !s.contains("__SAFE_CHAINS_")
            })
    })
}

fn check_inspect(tokens: &[Token]) -> Option<Verdict> {
    let (pattern_flags, bare_inspect, options) =
        (policy_standalone("inspect_pattern"), policy_standalone("inspect_bare"), policy_standalone("inspect_options"));
    let (mut saw_inspect, mut pattern_count, mut prev_pattern) = (false, 0usize, false);
    for token in &tokens[1..] {
        let text = token.as_str();
        if text == "--" {
            return Some(Verdict::Denied);
        }
        if lists(pattern_flags, text) || text == "-AT" {
            (saw_inspect, prev_pattern) = (true, true);
        } else if text.split_once('=').is_some_and(|(f, _)| f.starts_with("--") && lists(pattern_flags, f)) {
            (saw_inspect, prev_pattern, pattern_count) = (true, false, pattern_count + 1);
            if pattern_count > 1 {
                return Some(Verdict::Denied);
            }
        } else if lists(bare_inspect, text) {
            (saw_inspect, prev_pattern) = (true, false);
        } else if lists(options, text) {
            prev_pattern = false;
        } else if text.starts_with('-') {
            return saw_inspect.then_some(Verdict::Denied);
        } else if prev_pattern && pattern_count == 0 {
            if text.contains('=') {
                return Some(Verdict::Denied);
            }
            (pattern_count, prev_pattern) = (1, false);
        } else {
            return saw_inspect.then_some(Verdict::Denied);
        }
    }
    saw_inspect
        .then(|| if settings_are_safe(&[], RubySettingsMode::General) { Verdict::Allowed(SafetyLevel::Inert) } else { Verdict::Denied })
}

fn task_mode(name: &str) -> RubySettingsMode {
    if name == "test" || is_test_subtask(name) || matches!(name, "spec" | "db:test:prepare" | "db:test:load") {
        RubySettingsMode::TestOrTestDb
    } else {
        RubySettingsMode::General
    }
}

fn check_task(tokens: &[Token]) -> Verdict {
    let task_options = policy_standalone("task_options");
    let (mut task, mut flags, mut assignments) = (None, Vec::new(), Vec::new());
    for token in &tokens[1..] {
        let text = token.as_str();
        if text == "--" {
            return Verdict::Denied;
        }
        if text.starts_with('-') {
            if !lists(task_options, text) {
                return Verdict::Denied;
            }
            flags.push(token.clone());
        } else if let Some((name, value)) = text.split_once('=') {
            if !is_plain_env_name(name) {
                return Verdict::Denied;
            }
            assignments.push((name, value));
        } else if task.replace(token).is_some() {
            return Verdict::Denied;
        }
    }
    let Some(task) = task else { return Verdict::Denied };
    let task_name = task.as_str();
    if (task_name == "compile" && !assignments.is_empty()) || !settings_are_safe(&assignments, task_mode(task_name)) {
        return Verdict::Denied;
    }
    let env_verdict = assignments.iter().try_fold(Verdict::Allowed(SafetyLevel::Inert), |acc, &(n, v)| {
        let assigned = crate::envvars::assignment_verdict(n, v);
        assigned.is_allowed().then(|| acc.combine(assigned))
    });
    let Some(env_verdict) = env_verdict else { return Verdict::Denied };
    let dispatched = if is_test_subtask(task_name) { "test" } else { task_name };
    let mut probe = Vec::with_capacity(flags.len() + 2);
    probe.extend([tokens[0].clone(), Token::from_raw(dispatched.to_string())]);
    probe.extend(flags);
    crate::registry::try_sub_dispatch("rake", &probe).map_or(Verdict::Denied, |v| v.combine(env_verdict))
}

pub fn check_rake(tokens: &[Token]) -> Verdict {
    if tokens.len() <= 1 {
        return Verdict::Denied;
    }
    if tokens.len() == 2 && lists(policy_standalone("bare"), tokens[1].as_str()) {
        return if settings_are_safe(&[], RubySettingsMode::General) { Verdict::Allowed(SafetyLevel::Inert) } else { Verdict::Denied };
    }
    check_inspect(tokens).unwrap_or_else(|| check_task(tokens))
}

pub(crate) fn rails_settings_refused(tokens: &[Token]) -> bool {
    let sub = tokens.get(1).map_or("", Token::as_str);
    let mode = if sub.starts_with("test:") { RubySettingsMode::TestOrTestDb } else { task_mode(sub) };
    let trailing: Vec<(&str, &str)> = tokens[1..]
        .iter()
        .map(Token::as_str)
        .filter(|w| !w.starts_with('-'))
        .filter_map(|w| w.split_once('='))
        .collect();
    !settings_are_safe(&trailing, mode) || rails_env_flag_refused(tokens, mode) || rails_test_flags_refused(sub, tokens)
}

fn rails_env_flag_refused(tokens: &[Token], mode: RubySettingsMode) -> bool {
    let allowed = |val: &str| match mode {
        RubySettingsMode::TestOrTestDb => val == "test",
        RubySettingsMode::General => matches!(val, "development" | "test"),
    };
    let mut i = 2;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        if t == "--" {
            break;
        }
        if matches!(t, "-e" | "--environment") {
            if !tokens.get(i + 1).is_some_and(|v| allowed(v.as_str())) {
                return true;
            }
            i += 2;
            continue;
        }
        if let Some(val) = t.strip_prefix("--environment=").or_else(|| t.strip_prefix("-e=")).or_else(|| t.strip_prefix("-e"))
            && !allowed(val)
        {
            return true;
        }
        i += 1;
    }
    false
}

fn name_filter_reads_like_path(value: &str) -> bool {
    if value.is_empty() || value.contains("..") || value.starts_with('~') {
        return true;
    }
    value.contains('/')
        && !value
            .strip_prefix('/')
            .and_then(|s| s.strip_suffix('/'))
            .is_some_and(|inner| !inner.is_empty() && !inner.contains('/'))
}

fn rails_test_flags_refused(sub: &str, tokens: &[Token]) -> bool {
    if sub != "test" && !sub.starts_with("test:") {
        return false;
    }
    let Some((standalone, valued)) = crate::registry::sub_flag_sets("rails", sub) else {
        return true;
    };
    let Ok(items) = super::runner::walk_options(&tokens[2..], standalone, valued, |_| false) else {
        return true;
    };
    items.into_iter().any(|item| match item {
        super::runner::WalkItem::Option { flag: "-e" | "--environment", value, .. } => value != Some("test"),
        super::runner::WalkItem::Option { flag: "-n" | "--name" | "-i" | "--include" | "-x" | "--exclude", value, glued, .. } => {
            value.is_none_or(|v| name_filter_reads_like_path(v) || (glued && v.strip_prefix('=').is_some_and(name_filter_reads_like_path)))
        }
        super::runner::WalkItem::Option { flag: "-s" | "--seed" | "-j" | "--jobs", value, .. } => {
            !value.is_some_and(super::runner::is_digits)
        }
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn any_plain_test_subtask_is_safe_read_and_invalid_ones_deny(segment in "[a-zA-Z0-9_-]{1,12}") {
            prop_assert_eq!(crate::command_verdict(&format!("rake test:{segment}")), Verdict::Allowed(SafetyLevel::SafeRead));
            prop_assert_eq!(crate::command_verdict(&format!("bundle exec rake test:{segment}")), Verdict::Allowed(SafetyLevel::SafeRead));
            prop_assert_eq!(crate::command_verdict(&format!("rake test:{segment} db:drop")), Verdict::Denied);
        }

        #[test]
        fn pattern_inspection_flags_accept_at_most_one_plain_pattern(
            flag in prop::sample::select(vec!["-T", "--tasks", "-W", "--where", "-AT"]),
            pattern in "[a-zA-Z0-9_:-]{1,12}",
        ) {
            prop_assume!(!pattern.starts_with('-'));
            prop_assert_eq!(crate::command_verdict(&format!("rake {flag} {pattern}")), Verdict::Allowed(SafetyLevel::Inert));
            prop_assert_eq!(crate::command_verdict(&format!("rake {flag} {pattern} extra")), Verdict::Denied);
        }

        #[test]
        fn code_loading_flags_and_joined_spellings_always_deny(
            flag in prop::sample::select(vec![
                "-f", "-r", "-R", "-I", "-e", "-p", "-E", "-C", "--rakefile", "--require", "--execute",
                "--execute-print", "--execute-continue", "--rakelibdir", "--rakelib", "--libdir", "--directory",
            ]),
            arg in "[a-zA-Z0-9_./]{1,10}",
            base in prop::sample::select(vec!["-T", "test", "spec", "db:test:prepare"]),
        ) {
            prop_assert_eq!(crate::command_verdict(&format!("rake {flag} {arg} {base}")), Verdict::Denied);
            let joined = if flag.starts_with("--") { format!("rake {flag}={arg} {base}") } else { format!("rake {flag}{arg} {base}") };
            prop_assert_eq!(crate::command_verdict(&joined), Verdict::Denied);
            prop_assert_eq!(crate::command_verdict(&format!("rake {base} {flag} {arg}")), Verdict::Denied);
        }

        #[test]
        fn db_test_prepare_only_approves_with_test_or_unset_env_and_no_database_url(
            env_val in "[a-zA-Z0-9_]{1,12}",
            db_url in "[a-zA-Z0-9:/_.-]{1,16}",
        ) {
            let expected = if env_val == "test" { Verdict::Allowed(SafetyLevel::SafeRead) } else { Verdict::Denied };
            prop_assert_eq!(crate::command_verdict(&format!("RAILS_ENV={env_val} bundle exec rake db:test:prepare")), expected);
            prop_assert_eq!(crate::command_verdict(&format!("RAILS_ENV=test DATABASE_URL={db_url} bundle exec rake db:test:prepare")), Verdict::Denied);
            prop_assert_eq!(crate::command_verdict(&format!("rake db:test:prepare DATABASE_URL={db_url}")), Verdict::Denied);
        }
    }
}
