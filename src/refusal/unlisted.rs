use super::{Cause, Outcome, is_assignment};

pub(super) fn unlisted_sub(subject: &str, command: &str) -> Option<Cause> {
    let found = crate::registry::custom::listed_command(command)?;
    let tails = sub_tails(&found.entries, &found.name);
    if tails.is_empty() {
        return None;
    }
    let words = sub_words(subject)?;
    if on_listed_leaf(&words, &tails) {
        return None;
    }
    let path = format!("{command} {}", words.join(" "));
    Some(Cause::UnlistedSub { path, entries: found.entries })
}

fn sub_tails(entries: &[String], name: &str) -> Vec<Vec<String>> {
    let prefix = format!("{name} ");
    entries
        .iter()
        .filter_map(|entry| entry.strip_prefix(&prefix).map(|rest| rest.split(' ').map(str::to_string).collect()))
        .collect()
}

fn sub_words(subject: &str) -> Option<Vec<String>> {
    let words = shell_words::split(subject).unwrap_or_default();
    let mut seen_program = false;
    let mut path = Vec::new();
    for word in words {
        if !seen_program {
            if is_assignment(&word) {
                continue;
            }
            seen_program = true;
            continue;
        }
        if word.starts_with('-') && word != "-" {
            break;
        }
        path.push(word);
    }
    if path.is_empty() { None } else { Some(path) }
}

fn on_listed_leaf(words: &[String], tails: &[Vec<String>]) -> bool {
    tails.iter().any(|tail| words.len() >= tail.len() && words[..tail.len()] == tail[..])
}

fn listed_sentence(entries: &[String]) -> String {
    let mut sorted: Vec<&str> = entries.iter().map(String::as_str).collect();
    sorted.sort_unstable();
    sorted.dedup();
    let shown = sorted.len().min(5);
    let extra = sorted.len() - shown;
    let quoted: Vec<String> = sorted[..shown].iter().map(|entry| format!("`{entry}`")).collect();
    let body = if extra > 0 {
        format!("{}, and {extra} more", quoted.join(", "))
    } else {
        match quoted.as_slice() {
            [one] => one.clone(),
            [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
            [] => String::new(),
        }
    };
    format!("It has {body}.")
}

pub(super) fn unlisted_lead(outcome: Outcome, path: &str, entries: &[String]) -> String {
    let fact = match outcome {
        Outcome::DidNotRun => {
            format!("safe-chains did not approve this, and the command did not run. safe-chains has no entry for `{path}`.")
        }
        Outcome::GoesToHuman => format!("safe-chains has no entry for `{path}`, so it did not auto-approve this."),
        Outcome::Unknown => format!("safe-chains has no entry for `{path}`, so it did not approve it."),
        Outcome::Boundary => format!("safe-chains stopped `{path}`, and the command did not run."),
        Outcome::BoundaryNotStopped => format!("safe-chains did not auto-approve `{path}`."),
    };
    format!("{fact} {}", listed_sentence(entries))
}
