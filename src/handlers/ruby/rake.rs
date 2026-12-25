use crate::parse::Token;
use crate::verdict::{SafetyLevel, Verdict};

fn policy_standalone(key: &str) -> &'static [String] {
    crate::registry::handler_policy_flag_sets("rake", key).map_or(&[], |(standalone, _)| standalone)
}

fn lists(flags: &[String], token: &str) -> bool {
    flags.iter().any(|flag| flag == token)
}

fn is_plain_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    let starts_ok = chars.next().is_some_and(|ch| ch.is_ascii_alphabetic() || ch == '_');
    starts_ok
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        && !crate::cst::check::is_opaque_value(name)
        && !name.contains("__SAFE_CHAINS_")
}

fn is_test_subtask(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("test:") else {
        return false;
    };
    !rest.is_empty()
        && rest.split(':').all(|segment| {
            !segment.is_empty()
                && segment.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
                && !crate::cst::check::is_opaque_value(segment)
                && !segment.contains("__SAFE_CHAINS_")
        })
}

fn check_inspect(tokens: &[Token]) -> Option<Verdict> {
    let pattern_flags = policy_standalone("inspect_pattern");
    let bare_inspect = policy_standalone("inspect_bare");
    let options = policy_standalone("inspect_options");

    let mut saw_inspect = false;
    let mut pattern_count = 0usize;
    let mut prev_accepts_pattern = false;

    for token in &tokens[1..] {
        let text = token.as_str();
        if text == "--" {
            return Some(Verdict::Denied);
        }
        if lists(pattern_flags, text) || text == "-AT" {
            saw_inspect = true;
            prev_accepts_pattern = true;
            continue;
        }
        if text.split_once('=').is_some_and(|(flag, _)| flag.starts_with("--") && lists(pattern_flags, flag)) {
            saw_inspect = true;
            prev_accepts_pattern = false;
            pattern_count += 1;
            if pattern_count > 1 {
                return Some(Verdict::Denied);
            }
            continue;
        }
        if lists(bare_inspect, text) {
            saw_inspect = true;
            prev_accepts_pattern = false;
            continue;
        }
        if lists(options, text) {
            prev_accepts_pattern = false;
            continue;
        }
        if text.starts_with('-') {
            return saw_inspect.then_some(Verdict::Denied);
        }
        if prev_accepts_pattern && pattern_count == 0 {
            if text.contains('=') {
                return Some(Verdict::Denied);
            }
            pattern_count += 1;
            prev_accepts_pattern = false;
            continue;
        }
        return saw_inspect.then_some(Verdict::Denied);
    }

    saw_inspect.then(|| {
        if crate::pathctx::rails_env::settings_are_safe(&[], crate::pathctx::rails_env::RubySettingsMode::General) {
            Verdict::Allowed(SafetyLevel::Inert)
        } else {
            Verdict::Denied
        }
    })
}

fn rake_task_mode(task_name: &str) -> crate::pathctx::rails_env::RubySettingsMode {
    if task_name == "test" || is_test_subtask(task_name) || matches!(task_name, "spec" | "db:test:prepare" | "db:test:load") {
        crate::pathctx::rails_env::RubySettingsMode::TestOrTestDb
    } else {
        crate::pathctx::rails_env::RubySettingsMode::General
    }
}

fn check_task(tokens: &[Token]) -> Verdict {
    let task_options = policy_standalone("task_options");
    let mut task: Option<&Token> = None;
    let mut flags: Vec<Token> = Vec::new();
    let mut assignments: Vec<(&str, &str)> = Vec::new();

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
            continue;
        }
        if let Some((name, value)) = text.split_once('=') {
            if !is_plain_env_name(name) {
                return Verdict::Denied;
            }
            assignments.push((name, value));
            continue;
        }
        if task.is_some() {
            return Verdict::Denied;
        }
        task = Some(token);
    }

    let Some(task) = task else {
        return Verdict::Denied;
    };
    let task_name = task.as_str();
    if task_name == "compile" && !assignments.is_empty() {
        return Verdict::Denied;
    }

    if !crate::pathctx::rails_env::settings_are_safe(&assignments, rake_task_mode(task_name)) {
        return Verdict::Denied;
    }
    let mut env_verdict = Verdict::Allowed(SafetyLevel::Inert);
    for &(name, value) in &assignments {
        let assigned = crate::envvars::assignment_verdict(name, value);
        if !assigned.is_allowed() {
            return Verdict::Denied;
        }
        env_verdict = env_verdict.combine(assigned);
    }

    let dispatched = if is_test_subtask(task_name) { "test" } else { task_name };
    let mut probe = Vec::with_capacity(flags.len() + 2);
    probe.push(tokens[0].clone());
    probe.push(Token::from_raw(dispatched.to_string()));
    probe.extend(flags);
    let Some(sub_verdict) = crate::registry::try_sub_dispatch("rake", &probe) else {
        return Verdict::Denied;
    };
    sub_verdict.combine(env_verdict)
}

pub fn check_rake(tokens: &[Token]) -> Verdict {
    if tokens.len() <= 1 {
        return Verdict::Denied;
    }
    if tokens.len() == 2 && lists(policy_standalone("bare"), tokens[1].as_str()) {
        return if crate::pathctx::rails_env::settings_are_safe(&[], crate::pathctx::rails_env::RubySettingsMode::General) {
            Verdict::Allowed(SafetyLevel::Inert)
        } else {
            Verdict::Denied
        };
    }
    if let Some(verdict) = check_inspect(tokens) {
        return verdict;
    }
    check_task(tokens)
}

pub(crate) fn rails_settings_refused(tokens: &[Token]) -> bool {
    let mode = match tokens.get(1).map(Token::as_str) {
        Some(sub) if sub == "test" || sub.starts_with("test:") || matches!(sub, "db:test:prepare" | "db:test:load") => {
            crate::pathctx::rails_env::RubySettingsMode::TestOrTestDb
        }
        _ => crate::pathctx::rails_env::RubySettingsMode::General,
    };
    let trailing: Vec<(&str, &str)> = tokens[1..]
        .iter()
        .map(Token::as_str)
        .take_while(|word| *word != "--")
        .filter(|word| !word.starts_with('-'))
        .filter_map(|word| word.split_once('='))
        .collect();
    !crate::pathctx::rails_env::settings_are_safe(&trailing, mode) || rails_test_flags_refused(tokens)
}

fn is_rails_test_sub(tokens: &[Token]) -> bool {
    tokens.get(1).map(Token::as_str).is_some_and(|sub| sub == "test" || sub.starts_with("test:"))
}

fn name_filter_reads_like_path(value: &str) -> bool {
    value.starts_with('/') && !(value.len() >= 2 && value.ends_with('/'))
}

fn rails_test_flags_refused(tokens: &[Token]) -> bool {
    if !is_rails_test_sub(tokens) {
        return false;
    }
    let mut i = 2;
    while i < tokens.len() {
        let word = tokens[i].as_str();
        if word == "--" {
            break;
        }
        if matches!(word, "-e" | "--environment") {
            if tokens.get(i + 1).map(Token::as_str) != Some("test") {
                return true;
            }
            i += 2;
            continue;
        }
        if let Some(val) = word.strip_prefix("--environment=").or_else(|| word.strip_prefix("-e=")) {
            if val != "test" {
                return true;
            }
        } else if let Some(val) = word.strip_prefix("-e").filter(|rest| !rest.is_empty())
            && val != "test"
        {
            return true;
        }
        if matches!(word, "-n" | "--name") {
            if tokens.get(i + 1).map(Token::as_str).is_some_and(name_filter_reads_like_path) {
                return true;
            }
            i += 2;
            continue;
        }
        if let Some(val) = word.strip_prefix("--name=").or_else(|| word.strip_prefix("-n=")) {
            if name_filter_reads_like_path(val) {
                return true;
            }
        } else if let Some(val) = word.strip_prefix("-n").filter(|rest| !rest.is_empty()) {
            if name_filter_reads_like_path(val) {
                return true;
            }
        } else if word.starts_with('-')
            && !word.starts_with("--")
            && word.ends_with('n')
            && tokens.get(i + 1).map(Token::as_str).is_some_and(name_filter_reads_like_path)
        {
            return true;
        }
        i += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn any_plain_test_subtask_is_safe_read_and_invalid_ones_deny(
            segment in "[a-zA-Z0-9_-]{1,12}",
        ) {
            let command = format!("rake test:{segment}");
            prop_assert_eq!(crate::command_verdict(&command), Verdict::Allowed(SafetyLevel::SafeRead));
            let bundled = format!("bundle exec rake test:{segment}");
            prop_assert_eq!(crate::command_verdict(&bundled), Verdict::Allowed(SafetyLevel::SafeRead));
            let with_second = format!("rake test:{segment} db:drop");
            prop_assert_eq!(crate::command_verdict(&with_second), Verdict::Denied);
        }

        #[test]
        fn pattern_inspection_flags_accept_at_most_one_plain_pattern(
            flag in prop::sample::select(vec!["-T", "--tasks", "-W", "--where", "-AT"]),
            pattern in "[a-zA-Z0-9_:-]{1,12}",
        ) {
            prop_assume!(!pattern.starts_with('-'));
            let single = format!("rake {flag} {pattern}");
            prop_assert_eq!(crate::command_verdict(&single), Verdict::Allowed(SafetyLevel::Inert));
            let doubled = format!("rake {flag} {pattern} extra");
            prop_assert_eq!(crate::command_verdict(&doubled), Verdict::Denied);
        }

        #[test]
        fn code_loading_flags_and_joined_spellings_always_deny(
            flag in prop::sample::select(vec![
                "-f", "-r", "-R", "-I", "-e", "-p", "-E", "-C",
                "--rakefile", "--require", "--execute", "--execute-print", "--execute-continue",
                "--rakelibdir", "--rakelib", "--libdir", "--directory",
            ]),
            arg in "[a-zA-Z0-9_./]{1,10}",
            base in prop::sample::select(vec!["-T", "test", "spec", "db:test:prepare"]),
        ) {
            let separate = format!("rake {flag} {arg} {base}");
            prop_assert_eq!(crate::command_verdict(&separate), Verdict::Denied);
            let joined = if flag.starts_with("--") {
                format!("rake {flag}={arg} {base}")
            } else {
                format!("rake {flag}{arg} {base}")
            };
            prop_assert_eq!(crate::command_verdict(&joined), Verdict::Denied);
            let trailing = format!("rake {base} {flag} {arg}");
            prop_assert_eq!(crate::command_verdict(&trailing), Verdict::Denied);
        }

        #[test]
        fn db_test_prepare_only_approves_with_test_or_unset_env_and_no_database_url(
            env_val in "[a-zA-Z0-9_]{1,12}",
            db_url in "[a-zA-Z0-9:/_.-]{1,16}",
        ) {
            let prefixed = format!("RAILS_ENV={env_val} bundle exec rake db:test:prepare");
            let expected = if env_val == "test" { Verdict::Allowed(SafetyLevel::SafeRead) } else { Verdict::Denied };
            prop_assert_eq!(crate::command_verdict(&prefixed), expected);
            let with_db = format!("RAILS_ENV=test DATABASE_URL={db_url} bundle exec rake db:test:prepare");
            prop_assert_eq!(crate::command_verdict(&with_db), Verdict::Denied);
            let trailing_db = format!("rake db:test:prepare DATABASE_URL={db_url}");
            prop_assert_eq!(crate::command_verdict(&trailing_db), Verdict::Denied);
        }
    }
}
