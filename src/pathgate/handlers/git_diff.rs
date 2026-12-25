use std::collections::HashMap;

use crate::parse::Token;
use crate::pathgate::flag_match::Consumed;
use crate::pathgate::{Role, gate};

pub(in crate::pathgate) fn git_diff(tokens: &[Token]) -> bool {
    let flags: HashMap<String, Role> = crate::pathgate::GATES.roles.get("git diff").map(|spec| spec.flags.clone()).unwrap_or_default();
    let flag_words = |flag: &str, next: Option<&Token>| crate::registry::policy::sub_flag_next_words("git", "diff", flag, next);
    let mut visited = vec![[false; 2]; tokens.len() + 1];
    let mut stack = vec![(1usize, false)];
    while let Some((mut i, mut no_index)) = stack.pop() {
        while i < tokens.len() {
            let slot = usize::from(no_index);
            if visited[i][slot] {
                break;
            }
            visited[i][slot] = true;
            let t = tokens[i].as_str();
            if t == "--" {
                if tokens[i + 1..].iter().any(|tok| gate(Role::Read, tok.as_str())) {
                    return true;
                }
                break;
            }
            if t == "--no-index" {
                no_index = true;
                i += 1;
                continue;
            }
            if let Some((_role, _value, consumed)) = super::super::flag_match::match_flag(&flags, tokens, i, &flag_words) {
                match consumed {
                    Consumed::Fixed(words) => {
                        i += words;
                        continue;
                    }
                    Consumed::Either => {
                        stack.push(((i + 2).min(tokens.len()), no_index));
                        stack.push((i + 1, no_index));
                        break;
                    }
                }
            }
            if t.starts_with('-') && t != "-" {
                i += 1;
                continue;
            }
            let denied = if !no_index && is_git_diff_revision(t) {
                crate::cst::opaque::glob::without_extended_glob(t, || gate(Role::Read, t))
            } else {
                gate(Role::Read, t)
            };
            if denied {
                return true;
            }
            i += 1;
        }
    }
    false
}

fn is_git_diff_revision(token: &str) -> bool {
    if token.is_empty()
        || token.starts_with(['/', '~', '^'])
        || token.starts_with("./")
        || token.starts_with("../")
        || token.contains(['$', '*', '?', '[', '#'])
        || crate::engine::resolve::locus::url::file_url_local(token).is_some()
        || crate::engine::resolve::locus::url::is_whole_address(token)
        || !token.contains(['^', '~'])
    {
        return false;
    }
    let ref_part = token.split(':').next().unwrap_or(token);
    let tail = ref_part.rsplit('/').next().unwrap_or(ref_part);
    !ref_part[..ref_part.len() - tail.len()].contains(['^', '~'])
}

#[cfg(test)]
mod tests {
    use super::is_git_diff_revision;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn revision_suffixes_are_recognised_before_paths_and_slashes(
            name in "[a-zA-Z0-9._-]{1,10}",
            op in prop::sample::select(&["^", "^2", "~1", "~12", "..b^", "^{commit}"][..]),
        ) {
            let rev = format!("{name}{op}");
            let prefixed = format!("origin/{rev}");
            if !name.starts_with(['.', '^', '~']) && !name.contains("..") {
                prop_assert!(is_git_diff_revision(&rev), "{rev}");
                prop_assert!(is_git_diff_revision(&prefixed), "{prefixed}");
            }
            for non_rev in [format!("./{rev}"), format!("/{rev}"), format!("~/{rev}"), format!("{rev}/file")] {
                prop_assert!(!is_git_diff_revision(&non_rev), "{}", non_rev);
            }
        }
    }
}
