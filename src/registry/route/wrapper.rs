use crate::parse::Token;
use crate::verdict::{SafetyLevel, Verdict};

pub(super) fn route_wrapper(
    tokens: &[Token],
    standalone: &[String],
    valued: &[String],
    positional_skip: usize,
    separator: Option<&str>,
    bare_ok: bool,
    bare_flags: &[String],
) -> Verdict {
    if !bare_flags.is_empty() && tokens.len() > 1 && tokens[1..].iter().all(|t| bare_flags.iter().any(|f| t == f.as_str())) {
        return Verdict::Allowed(SafetyLevel::Inert);
    }
    let mut i = 1;
    while i < tokens.len() {
        let t = &tokens[i];
        if let Some(sep) = separator
            && t == sep
        {
            i += 1;
            break;
        }
        if !t.starts_with('-') {
            break;
        }
        if valued.iter().any(|f| t == f.as_str()) {
            if i + 1 >= tokens.len() {
                return Verdict::Denied;
            }
            i += 2;
            continue;
        }
        if valued.iter().any(|f| t.as_str().starts_with(&format!("{f}="))) {
            i += 1;
            continue;
        }
        if standalone.iter().any(|f| t == f.as_str()) {
            i += 1;
            continue;
        }
        return Verdict::Denied;
    }
    for _ in 0..positional_skip {
        if i >= tokens.len() {
            return if bare_ok { Verdict::Allowed(SafetyLevel::Inert) } else { Verdict::Denied };
        }
        i += 1;
    }
    if i >= tokens.len() {
        return if bare_ok { Verdict::Allowed(SafetyLevel::Inert) } else { Verdict::Denied };
    }
    let _rails_env = tokens
        .first()
        .is_some_and(|token| token.command_name() == "dotenv")
        .then(crate::pathctx::rails_env::enter_opaque);
    let inner = shell_words::join(tokens[i..].iter().map(|t| t.as_str()));
    crate::argv_verdict(&inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn bare_flags_approve_only_when_every_arg_is_listed(
            listed in prop::collection::vec(prop::sample::select(vec!["--help", "-h", "--version"]), 1..4),
            extra in prop::sample::select(vec!["--preserve-status", "5", "ls", "--help=1", "-hv"]),
        ) {
            let bare_flags = vec!["--help".to_string(), "-h".to_string(), "--version".to_string()];
            let standalone = vec!["--preserve-status".to_string()];
            let valued = vec!["-s".to_string()];
            let mut tokens: Vec<Token> = vec![Token::from_test("timeout")];
            tokens.extend(listed.iter().map(|s| Token::from_test(s)));
            prop_assert_eq!(
                route_wrapper(&tokens, &standalone, &valued, 1, None, false, &bare_flags),
                Verdict::Allowed(SafetyLevel::Inert),
            );
            tokens.push(Token::from_test(extra));
            prop_assert_eq!(
                route_wrapper(&tokens, &standalone, &valued, 1, None, false, &bare_flags),
                Verdict::Denied,
            );
        }

        #[test]
        fn valued_equals_flags_advance_to_the_inner_command(
            flag in prop::sample::select(vec!["--signal", "-s"]),
            value in prop::sample::select(vec!["TERM", "KILL", "9"]),
            inner in prop::sample::select(vec!["ls", "pwd", "true"]),
        ) {
            let bare_flags = vec!["--help".to_string(), "-h".to_string(), "--version".to_string()];
            let standalone = vec!["--preserve-status".to_string()];
            let valued = vec!["--signal".to_string(), "-s".to_string()];
            let tokens = vec![
                Token::from_test("timeout"),
                Token::from_test(&format!("{flag}={value}")),
                Token::from_test("5"),
                Token::from_test(inner),
            ];
            prop_assert_eq!(
                route_wrapper(&tokens, &standalone, &valued, 1, None, false, &bare_flags),
                crate::command_verdict(inner),
            );
        }
    }
}
