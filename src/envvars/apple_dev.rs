use crate::verdict::{SafetyLevel, Verdict};

/// Judges Apple developer-toolchain values (`SDKROOT`, `DEVELOPER_DIR`, `TOOLCHAINS` and their
/// flag/build-setting twins). Plain names, worktree-local paths, and paths inside an installed
/// Xcode bundle (`/Applications/Xcode*.app`) or Command Line Tools
/// (`/Library/Developer/CommandLineTools`) follow the same trust level as `execute_file_verdict`;
/// paths elsewhere deny.
pub(crate) fn apple_dev_path_verdict(value: &str) -> Verdict {
    if value.is_empty() {
        return Verdict::Allowed(SafetyLevel::Inert);
    }
    if value.bytes().any(|b| b.is_ascii_whitespace()) && value.split_whitespace().any(|word| !single_apple_dev_verdict(word).is_allowed()) {
        return Verdict::Denied;
    }
    single_apple_dev_verdict(value)
}

fn single_apple_dev_verdict(value: &str) -> Verdict {
    if value.bytes().any(|b| matches!(b, b'\0' | b'$' | b'`')) {
        return Verdict::Denied;
    }
    let verdict = crate::engine::resolve::execute_file_verdict(value);
    if verdict.is_allowed() {
        return verdict;
    }
    if is_installed_xcode_or_clt_path(value) {
        return crate::engine::resolve::execute_file_verdict("macosx");
    }
    Verdict::Denied
}

fn is_installed_xcode_or_clt_path(value: &str) -> bool {
    if value.is_empty()
        || value
            .bytes()
            .any(|b| b.is_ascii_whitespace() || matches!(b, b'\0' | b'$' | b'`' | b'*' | b'?' | b'[' | b'~'))
        || value.contains("__SAFE_CHAINS_")
    {
        return false;
    }
    let placed = crate::pathctx::place(value, None);
    if value.starts_with('/') {
        lexical_xcode_or_clt(value) && lexical_xcode_or_clt(placed.spelled()) && lexical_xcode_or_clt(placed.judged())
    } else {
        stays_in_worktree(value) && lexical_xcode_or_clt(placed.judged())
    }
}

fn stays_in_worktree(path: &str) -> bool {
    let mut depth = 0usize;
    for seg in path.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            if depth == 0 {
                return false;
            }
            depth -= 1;
        } else {
            depth += 1;
        }
    }
    true
}

fn lexical_xcode_or_clt(path: &str) -> bool {
    if !path.starts_with('/') || crate::pathctx::names_data_volume_dotdot(path) {
        return false;
    }
    let fold_case = crate::engine::resolve::regions::current_os() == "macos";
    let mut segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty() && *s != ".").collect();
    while segs.len() >= 4
        && eq_seg(segs[0], "System", fold_case)
        && eq_seg(segs[1], "Volumes", fold_case)
        && eq_seg(segs[2], "Data", fold_case)
        && (eq_seg(segs[3], "Applications", fold_case) || eq_seg(segs[3], "Library", fold_case))
    {
        segs.drain(..3);
    }
    let root_depth = if segs.len() >= 2 && eq_seg(segs[0], "Applications", fold_case) && is_xcode_app_bundle(segs[1], fold_case) {
        2
    } else if segs.len() >= 3
        && eq_seg(segs[0], "Library", fold_case)
        && eq_seg(segs[1], "Developer", fold_case)
        && eq_seg(segs[2], "CommandLineTools", fold_case)
    {
        3
    } else {
        return false;
    };
    let mut depth = root_depth;
    for &seg in &segs[root_depth..] {
        if seg == ".." {
            if depth == root_depth {
                return false;
            }
            depth -= 1;
        } else {
            depth += 1;
        }
    }
    true
}

fn eq_seg(actual: &str, expected: &str, fold_case: bool) -> bool {
    if fold_case { actual.eq_ignore_ascii_case(expected) } else { actual == expected }
}

fn is_xcode_app_bundle(bundle: &str, fold_case: bool) -> bool {
    let stem = if fold_case {
        if !bundle
            .len()
            .checked_sub(4)
            .and_then(|cut| bundle.get(cut..))
            .is_some_and(|end| end.eq_ignore_ascii_case(".app"))
        {
            return false;
        }
        &bundle[..bundle.len() - 4]
    } else {
        let Some(s) = bundle.strip_suffix(".app") else {
            return false;
        };
        s
    };
    if !(if fold_case { stem.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("Xcode")) } else { stem.starts_with("Xcode") }) {
        return false;
    }
    let suffix = &stem[5..];
    suffix.is_empty()
        || (suffix.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '_'))
            && suffix.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')))
}

#[cfg(test)]
#[path = "apple_dev_tests.rs"]
mod tests;
