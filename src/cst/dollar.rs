//! One `$` token, consumed as the shell consumes it. A special parameter takes the character after
//! its `$`: in `$$(` the second `$` belongs to the process id and opens no substitution, and in
//! `$$'…'` the quote is not an ANSI-C one.

use winnow::ModalResult;

/// The parameters named by one character that cannot begin a longer name.
pub(super) fn names_a_special_parameter(c: u8) -> bool {
    c.is_ascii_digit() || b"$#?!-@*".contains(&c)
}

/// Consume a literal `$` (not one opening `$(`) and the special parameter it names. Outside quotes
/// bash and zsh disagree about what follows `$$` and `$#`, so a bracket or quote there refuses.
pub(super) fn token<'a>(input: &mut &'a str, quoted: bool) -> ModalResult<&'a str> {
    let from = *input;
    super::zsh::dollar(input)?;
    if let Some(&name) = input.as_bytes().first().filter(|&&c| names_a_special_parameter(c)) {
        *input = &input[1..];
        if !quoted && matches!(name, b'$' | b'#') && input.starts_with(['(', '{', '\'']) {
            super::escape::refuse();
        }
    }
    Ok(&from[..from.len() - input.len()])
}
