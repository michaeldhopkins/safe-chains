//! One `$` token, consumed as the shell consumes it. A special parameter takes the character after
//! its `$`: in `$$(` the second `$` belongs to the process id and opens no substitution, and in
//! `$$'…'` the quote is not an ANSI-C one.

use super::{Redir, Word, WordPart};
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
    if !quoted && input.starts_with(['{', '[']) && splits_apart(input) {
        super::escape::refuse();
    }
    Ok(&from[..from.len() - input.len()])
}

/// Whether an unquoted `${…}` or `$[…]` holds what the grammar, which reads it as ordinary words,
/// would take differently from the shell: a `#` that would start a comment, or a substitution
/// quoted inside a subscript, which the shell's arithmetic still runs. One never closed counts.
fn splits_apart(at_bracket: &str) -> bool {
    let Some(body) = enclosed(at_bracket) else {
        return true;
    };
    let comment = body.as_bytes().windows(2).any(|w| b" \t\n;&|()<>".contains(&w[0]) && w[1] == b'#');
    let subscript = at_bracket.starts_with('[') || body.contains('[');
    comment || (subscript && body.contains(['\'', '\\']) && body.contains(['$', '`']))
}

/// What lies between the bracket `text` begins with and the one that closes it, stepping over
/// quoted text. Nested ones are counted, as zsh counts them.
fn enclosed(text: &str) -> Option<&str> {
    let b = text.as_bytes();
    let (open, close) = if b.first() == Some(&b'{') { (b'{', b'}') } else { (b'[', b']') };
    let mut depth = 0usize;
    let mut quote = None;
    let mut i = 0;
    while i < b.len() {
        match (quote, b[i]) {
            (Some(q), c) if c == q => quote = None,
            (Some(b'\''), _) => {}
            (_, b'\\') => i += 1,
            (Some(_), _) => {}
            (None, c @ (b'\'' | b'"' | b'`')) => quote = Some(c),
            (None, c) if c == open => depth += 1,
            (None, c) if c == close => {
                depth -= 1;
                if depth == 0 {
                    return text.get(1..i);
                }
            }
            (None, _) => {}
        }
        i += 1;
    }
    None
}

/// Where a blank inside `${…}` or `$[…]` would move what is run or written: an assigned value, the
/// command's name and a redirect's target must hold the whole of one.
pub(super) fn require_closed<'a>(words: impl IntoIterator<Item = &'a Word>) {
    let open = |word: &Word| {
        // A `${…}` held whole for its blanks is still refused in these places.
        if word
            .0
            .iter()
            .any(|part| matches!(part, WordPart::Lit(s) if s.starts_with("${") && s.contains([' ', '\t'])))
        {
            return true;
        }
        let text: String = word
            .0
            .iter()
            .filter_map(|part| if let WordPart::Lit(s) = part { Some(s.as_str()) } else { None })
            .collect();
        ["${", "$["]
            .iter()
            .zip(['}', ']'])
            .any(|(opener, closer)| text.match_indices(opener).any(|(at, _)| !text[at..].contains(closer)))
    };
    if words.into_iter().any(open) {
        super::escape::refuse();
    }
}

/// The word a redirect opens or reads.
pub(super) fn target(redir: &Redir) -> Option<&Word> {
    match redir {
        Redir::Write { target, .. } | Redir::Read { target, .. } | Redir::ReadWrite { target, .. } | Redir::HereStr(target) => Some(target),
        Redir::HereDoc { .. } | Redir::DupFd { .. } => None,
    }
}
