use crate::parse::Token;
use crate::pathgate::{Role, judge_operand};
use crate::registry;
use crate::verdict::{SafetyLevel, Verdict};

enum ValueKind {
    Entitlements,
    Requirements,
    TestRequirement,
}

fn check_value(kind: ValueKind, value: &str, writes_file: &mut bool) -> bool {
    match kind {
        ValueKind::Entitlements => {
            if value == "-" || value == ":-" {
                return true;
            }
            *writes_file = true;
            !judge_operand(Role::Write, value)
        }
        ValueKind::Requirements => {
            if value == "-" {
                return true;
            }
            *writes_file = true;
            !judge_operand(Role::Write, value)
        }
        ValueKind::TestRequirement => {
            if value == "-" || value.starts_with('=') {
                return true;
            }
            !judge_operand(Role::Read, value)
        }
    }
}

pub fn check_codesign(tokens: &[Token]) -> Verdict {
    let Some(base) = registry::try_fallback_grammar("codesign", tokens) else {
        return Verdict::Denied;
    };
    if !base.is_allowed() {
        return Verdict::Denied;
    }
    if tokens.len() == 2 && matches!(tokens[1].as_str(), "--help" | "-h") {
        return Verdict::Allowed(SafetyLevel::Inert);
    }

    let mut saw_mode = false;
    let mut writes_file = false;
    let mut after_sep = false;
    let mut i = 1;

    while i < tokens.len() {
        let s = tokens[i].as_str();
        if after_sep {
            if judge_operand(Role::Read, s) {
                return Verdict::Denied;
            }
            i += 1;
            continue;
        }
        if s == "--" {
            after_sep = true;
            i += 1;
            continue;
        }
        if s == "--display" || s == "--verify" {
            saw_mode = true;
            i += 1;
            continue;
        }
        if let Some((flag, value)) = split_long_valued(s) {
            let kind = match flag {
                "--entitlements" => ValueKind::Entitlements,
                "--requirements" => ValueKind::Requirements,
                "--test-requirement" => ValueKind::TestRequirement,
                _ => return Verdict::Denied,
            };
            if !check_value(kind, value, &mut writes_file) {
                return Verdict::Denied;
            }
            i += 1;
            continue;
        }
        if matches!(s, "--entitlements" | "--requirements" | "--test-requirement") {
            let Some(next) = tokens.get(i + 1) else {
                return Verdict::Denied;
            };
            let kind = match s {
                "--entitlements" => ValueKind::Entitlements,
                "--requirements" => ValueKind::Requirements,
                _ => ValueKind::TestRequirement,
            };
            if !check_value(kind, next.as_str(), &mut writes_file) {
                return Verdict::Denied;
            }
            i += 2;
            continue;
        }
        if s.starts_with("--") {
            i += 1;
            continue;
        }
        if let Some(cluster) = s.strip_prefix('-').filter(|c| !c.is_empty()) {
            let Some(advance) = check_short_cluster(cluster, tokens.get(i + 1), &mut saw_mode, &mut writes_file) else {
                return Verdict::Denied;
            };
            i += advance;
            continue;
        }
        if judge_operand(Role::Read, s) {
            return Verdict::Denied;
        }
        i += 1;
    }

    if !saw_mode {
        return Verdict::Denied;
    }
    Verdict::Allowed(if writes_file { SafetyLevel::SafeWrite } else { SafetyLevel::Inert })
}

fn check_short_cluster(cluster: &str, next: Option<&Token>, saw_mode: &mut bool, writes_file: &mut bool) -> Option<usize> {
    let mut advance = 1;
    for (pos, ch) in cluster.char_indices() {
        match ch {
            'd' | 'v' => *saw_mode = true,
            'r' | 'R' => {
                let kind = if ch == 'r' { ValueKind::Requirements } else { ValueKind::TestRequirement };
                let rest = &cluster[pos + ch.len_utf8()..];
                let val = if let Some(after_eq) = rest.strip_prefix('=') {
                    after_eq
                } else if !rest.is_empty() {
                    rest
                } else {
                    advance = 2;
                    next?.as_str()
                };
                if !check_value(kind, val, writes_file) {
                    return None;
                }
                break;
            }
            _ => {}
        }
    }
    Some(advance)
}

fn split_long_valued(token: &str) -> Option<(&str, &str)> {
    let (flag, value) = token.split_once('=')?;
    matches!(flag, "--entitlements" | "--requirements" | "--test-requirement").then_some((flag, value))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use crate::command_verdict;
    use crate::verdict::{SafetyLevel, Verdict};

    proptest! {
        #[test]
        fn output_options_never_write_outside_workspace_or_stay_inert(
            flag in prop::sample::select(&["--entitlements", "--requirements", "-r"][..]),
            target in prop::sample::select(&["~/.zshrc", "/etc/hosts", ".git/hooks/pre-commit", "~/.ssh/authorized_keys"][..]),
            joined in any::<bool>(),
        ) {
            let arg = if joined { format!("{flag}={target}") } else { format!("{flag} {target}") };
            let cmd = format!("codesign -d {arg} /bin/ls");
            prop_assert_eq!(command_verdict(&cmd), Verdict::Denied, "must deny: {}", cmd);
        }

        #[test]
        fn worktree_output_options_promote_to_safe_write(
            flag in prop::sample::select(&["--entitlements", "--requirements", "-r"][..]),
            name in "[a-z]{1,8}\\.plist",
        ) {
            let cmd = format!("codesign -d {flag} ./{name} /bin/ls");
            prop_assert_eq!(command_verdict(&cmd), Verdict::Allowed(SafetyLevel::SafeWrite), "must be SafeWrite: {}", cmd);
        }
    }

    #[test]
    fn stdout_and_literal_requirement_forms_stay_inert() {
        for cmd in [
            "codesign -d --entitlements - /bin/ls", "codesign -d --entitlements :- /bin/ls", "codesign -d --requirements - /bin/ls",
            "codesign -d -r - /bin/ls", "codesign -v -R '=designated => true' /bin/ls", "codesign -dv MyApp.app",
        ] {
            assert_eq!(command_verdict(cmd), Verdict::Allowed(SafetyLevel::Inert), "{cmd}");
        }
        assert_eq!(command_verdict("codesign -d -r :- /bin/ls"), Verdict::Allowed(SafetyLevel::SafeWrite));
        assert_eq!(command_verdict("codesign -v -R ~/.ssh/id_rsa /bin/ls"), Verdict::Denied);
        assert_eq!(command_verdict("codesign -v ~/.ssh/id_rsa"), Verdict::Denied);
    }
}
