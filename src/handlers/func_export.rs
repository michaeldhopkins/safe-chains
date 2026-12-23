use crate::parse::Token;

/// Whether `tokens` invokes `export -f` or `declare`/`typeset` with both `-f`/`-F` and `-x` in any flag order.
pub(crate) fn exports_a_function(tokens: &[Token]) -> bool {
    let Some(first) = tokens.first() else {
        return false;
    };
    let canonical = crate::registry::canonical_name(first.command_name());
    if canonical == "export" {
        return has_short_flag(option_words(&tokens[1..]), |c| c == 'f');
    }
    if canonical == "declare" {
        let opts = option_words(&tokens[1..]);
        let has_f = has_short_flag(opts.clone(), |c| matches!(c, 'f' | 'F'));
        let has_x = has_short_flag(opts, |c| c == 'x');
        return has_f && has_x;
    }
    false
}

/// Whether `tokens` is `typeset`/`declare` with both `-f` and `-u`, which in zsh autoloads each name
/// from a file in `fpath`, as `autoload` does.
pub(crate) fn defines_a_function_from_a_file(tokens: &[Token]) -> bool {
    let Some(first) = tokens.first() else {
        return false;
    };
    if crate::registry::canonical_name(first.command_name()) != "declare" {
        return false;
    }
    let options = option_words(&tokens[1..]);
    has_short_flag(options.clone(), |c| c == 'f') && has_short_flag(options, |c| c == 'u')
}

fn option_words(arguments: &[Token]) -> impl Iterator<Item = &str> + Clone {
    let end = arguments.iter().position(|t| matches!(t.as_str(), "--" | "-" | "+")).unwrap_or(arguments.len());
    arguments[..end].iter().map(Token::as_str).filter(|word| word.len() > 1 && word.starts_with('-'))
}

fn has_short_flag<'a>(mut options: impl Iterator<Item = &'a str>, predicate: impl Fn(char) -> bool) -> bool {
    options.any(|word| word[1..].chars().any(&predicate))
}

#[cfg(test)]
mod tests {
    use super::exports_a_function;
    use crate::parse::Token;
    use proptest::prelude::*;

    fn toks(words: &[&str]) -> Vec<Token> {
        words.iter().map(|w| Token::from_test(w)).collect()
    }

    proptest! {
        #[test]
        fn export_f_and_declare_fx_deny_in_every_flag_order(
            cmd in prop::sample::select(&["declare", "typeset"][..]),
            f_flag in prop::sample::select(&['f', 'F'][..]),
            extra in prop::collection::vec(prop::sample::select(&['g', 'r', 't'][..]), 0..3),
            split_flags in any::<bool>(),
            x_first in any::<bool>(),
            name in "[a-z][a-z0-9_]{0,6}",
        ) {
            let extra_str: String = extra.iter().collect();
            let mut f_then_x = vec![cmd.to_string()];
            if split_flags {
                if x_first {
                    f_then_x.push(format!("-x{extra_str}"));
                    f_then_x.push(format!("-{f_flag}"));
                } else {
                    f_then_x.push(format!("-{f_flag}{extra_str}"));
                    f_then_x.push("-x".to_string());
                }
            } else if x_first {
                f_then_x.push(format!("-x{f_flag}{extra_str}"));
            } else {
                f_then_x.push(format!("-{f_flag}x{extra_str}"));
            }
            f_then_x.push(name.clone());
            let token_refs: Vec<&str> = f_then_x.iter().map(String::as_str).collect();
            prop_assert!(exports_a_function(&toks(&token_refs)), "{:?}", token_refs);

            let no_x = [cmd, &format!("-{f_flag}"), &name];
            prop_assert!(!exports_a_function(&toks(&no_x)), "{:?}", no_x);

            prop_assert!(exports_a_function(&toks(&["export", "-f", &name])));
            let assign = format!("{name}=1");
            prop_assert!(!exports_a_function(&toks(&["export", &assign])));
        }
    }
}
