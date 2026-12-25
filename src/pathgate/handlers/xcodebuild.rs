use crate::parse::Token;

pub(super) fn xcodebuild_settings(tokens: &[Token]) -> bool {
    let mut i = 1;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        if t == "--" {
            return tokens[i + 1..].iter().any(|token| xcodebuild_word_refused(token.as_str()));
        }
        if t.strip_prefix("-defaultPackageRegistryURL")
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('='))
        {
            return true;
        }
        if let Some(glued) = valued_assignment(t, super::XCODEBUILD_VALUED) {
            i += if glued { 1 } else { 2 };
            continue;
        }
        if t.starts_with('-') && t != "-" {
            if t.split_once('=').is_some_and(|(flag, value)| flag_assignment_refused(flag, value)) {
                return true;
            }
            i += 1;
            continue;
        }
        if xcodebuild_word_refused(t) {
            return true;
        }
        i += 1;
    }
    false
}

fn flag_assignment_refused(flag: &str, value: &str) -> bool {
    if matches!(flag, "-sdk" | "-toolchain") {
        !crate::envvars::apple_dev_path_verdict(value).is_allowed()
    } else {
        leaves_the_project(value)
    }
}

fn xcodebuild_word_refused(word: &str) -> bool {
    if matches!(word, "install" | "installsrc") {
        return true;
    }
    if let Some((key, prefix, value)) = setting_key_value(word) {
        if names_a_tool_or_install_root(key) || leaves_the_project(prefix) {
            return true;
        }
        if matches!(key, "SDKROOT" | "DEVELOPER_DIR" | "TOOLCHAINS") {
            return !crate::envvars::apple_dev_path_verdict(value).is_allowed();
        }
    }
    leaves_the_project(word)
}

fn setting_key_value(word: &str) -> Option<(&str, &str, &str)> {
    let end = word.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(word.len());
    let key = &word[..end];
    if key.is_empty() || key.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let mut rest = &word[end..];
    while let Some(inner) = rest.strip_prefix('[') {
        rest = &inner[inner.find(']')? + 1..];
    }
    let value = rest.strip_prefix('=')?;
    let prefix = &word[..word.len() - value.len()];
    Some((key, prefix, value))
}

fn names_a_tool_or_install_root(key: &str) -> bool {
    matches!(key, "CC" | "CXX" | "CPLUSPLUS" | "LD" | "LDPLUSPLUS" | "LIBTOOL" | "DSTROOT") || key.ends_with("_EXEC")
}

fn leaves_the_project(text: &str) -> bool {
    text.contains(['/', '~', '$', '`']) || text.contains("..")
}

/// `Some(true)` when `token` is `flag=value`; `Some(false)` when it is a valued flag whose
/// value is the next token.
fn valued_assignment(token: &str, valued: &[&str]) -> Option<bool> {
    valued.iter().find_map(|flag| {
        if token == *flag { Some(false) } else { token.strip_prefix(flag).filter(|rest| rest.starts_with('=')).map(|_| true) }
    })
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn toks(args: &[&str]) -> Vec<Token> {
        args.iter().map(|s| Token::from_test(s)).collect()
    }

    proptest! {
        #[test]
        fn build_settings_for_apple_dev_paths_match_apple_dev_path_verdict(
            key in prop::sample::select(&["SDKROOT", "DEVELOPER_DIR", "TOOLCHAINS"]),
            cond in prop::sample::select(&["", "[sdk=macosx*]", "[arch=arm64][sdk=iphoneos*]"]),
            value in "(macosx|iphoneos|../evil|/tmp/evil|/Applications/Xcode\\.app/Contents/Developer|/Library/Developer/CommandLineTools/SDKs/MacOSX\\.sdk|/Applications/XcodeEvil\\.app|/Applications/Xcode\\.app/\\.\\./evil|\\./Local\\.sdk)",
        ) {
            let expected_refused = !crate::envvars::apple_dev_path_verdict(&value).is_allowed();
            let word = format!("{key}{cond}={value}");
            prop_assert_eq!(xcodebuild_settings(&toks(&["xcodebuild", "build", &word])), expected_refused, "{}", word);
        }
    }
}
