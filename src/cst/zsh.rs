//! The parameter expansions only zsh has that may run, or re-split, what a variable holds. None
//! of them is modeled, so one anywhere refuses the whole parse. bash reads them as text or rejects
//! them, so the zsh reading, the stricter one, stands.

use winnow::ModalResult;
use winnow::combinator::not;
use winnow::prelude::*;

/// The `$` of a parameter expansion (not of a `$(`), refusing the parse under way when what
/// follows is one of these forms.
pub(super) fn dollar(input: &mut &str) -> ModalResult<()> {
    ('$', not('(')).void().parse_next(input)?;
    if reads_the_value_again(input) {
        super::escape::refuse();
    }
    Ok(())
}

/// Whether the expansion written after a `$` is one of them: `~` reads the value as a pattern,
/// whose glob qualifiers run code; `=` splits it; `^` distributes over it; a parenthesized flag
/// can expand it again (`(e)`, `(P)`, `(%)`), so only the flags known to reshape the value pass;
/// and `::=` assigns, which can switch on an option that does the same to every later `$x`.
fn reads_the_value_again(after_dollar: &str) -> bool {
    let braced = after_dollar.strip_prefix('{');
    let mut body = braced.unwrap_or(after_dollar);
    if braced.is_some() {
        if let Some(flags) = body.strip_prefix('(') {
            let Some(rest) = after_reshaping_flags(flags) else {
                return true;
            };
            body = rest;
        }
        if assigns_always(body) {
            return true;
        }
    }
    let target = body.trim_start_matches(['#', '+', '^', '=', '~']);
    body[..body.len() - target.len()].contains(['^', '=', '~'])
        && (braced.is_some() || target.starts_with(|c: char| c.is_ascii_alphanumeric() || "_{*@$".contains(c)))
}

/// What follows the `)` of a `${(flags)…}` whose flags only change case, order, quoting, joining,
/// splitting or padding, or `None` for any other flag.
fn after_reshaping_flags(mut flags: &str) -> Option<&str> {
    loop {
        let flag = flags.chars().next()?;
        flags = &flags[flag.len_utf8()..];
        match flag {
            ')' => return Some(flags),
            '@' | '0' | '-' | '+' | 'a' | 'c' | 'C' | 'f' | 'F' | 'i' | 'k' | 'L' | 'n' | 'o' | 'O' | 'q' | 'Q' | 't' | 'u' | 'U' | 'v'
            | 'w' | 'W' | 'z' => {}
            'j' | 's' => flags = after_flag_argument(flags)?,
            // Padding takes one to three arguments, each between the same delimiters.
            'l' | 'r' => {
                let delimiter = flags.chars().next()?;
                flags = after_flag_argument(flags)?;
                while flags.starts_with(delimiter) {
                    flags = after_flag_argument(flags)?;
                }
            }
            _ => return None,
        }
    }
}

/// What follows a flag's delimited argument, such as `:,:` or `(,)`.
fn after_flag_argument(argument: &str) -> Option<&str> {
    let open = argument.chars().next()?;
    let close = match open {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '<' => '>',
        other => other,
    };
    argument[open.len_utf8()..].split_once(close).map(|(_, rest)| rest)
}

/// Whether a `${…}` body is `name::=value` or `name[key]::=value`.
fn assigns_always(body: &str) -> bool {
    let after_name = body.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
    let after_key = after_name
        .strip_prefix('[')
        .and_then(|key| key.split_once(']'))
        .map_or(after_name, |(_, rest)| rest);
    after_key.starts_with("::=")
}

#[cfg(test)]
mod tests {
    use super::reads_the_value_again;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn a_pattern_split_or_distribute_flag_is_seen_among_any_others(
            before in "[#+^=~]{0,3}",
            flag in "[\\^=~]",
            after in "[#+^=~]{0,3}",
            name in "[a-z_][a-z0-9_]{0,6}",
        ) {
            let flags = format!("{before}{flag}{after}");
            prop_assert!(reads_the_value_again(&format!("{flags}{name}")), "${flags}{name}");
            prop_assert!(reads_the_value_again(&format!("{{{flags}{name}}}")), "${{{flags}{name}}}");
            prop_assert!(!reads_the_value_again(&name), "${name}");
            prop_assert!(!reads_the_value_again(&format!("{{{name}}}")), "${{{name}}}");
            prop_assert!(!reads_the_value_again(&format!("{{{name}#{flags}}}")), "a pattern after the name is not a flag");
        }

        #[test]
        fn a_parenthesized_flag_passes_only_when_every_flag_reshapes(
            flags in "[@ULCfFoOuinakvtqQzwW]{0,4}",
            other in "[ePXpAMRBSIbghmxdyE%#~=^]",
            name in "[a-z]{1,4}",
        ) {
            prop_assert!(!reads_the_value_again(&format!("{{({flags}){name}}}")), "{flags}");
            prop_assert!(reads_the_value_again(&format!("{{({flags}{other}){name}}}")), "{flags}{other}");
        }
    }
}
