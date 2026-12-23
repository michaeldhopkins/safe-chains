//! What `$((…))` and `((…))` may hold. The grammar reads `((` as two subshells, and `$((…))` as
//! arithmetic by counting parentheses; each shell decides for itself, so the texts on which their
//! reading would run something else than what is judged refuse the parse.

use super::sub_close::find_sub_close;

/// The body of a `$((…))` read as arithmetic. zsh reads it as a command substitution instead when
/// its square brackets do not pair, quoted or not, and then runs what it holds.
pub(super) fn expansion(body: &str) {
    let mut open = 0usize;
    let paired = body.bytes().all(|b| match b {
        b'[' => {
            open += 1;
            true
        }
        b']' => open.checked_sub(1).map(|left| open = left).is_some(),
        _ => true,
    });
    if !paired || open != 0 {
        super::escape::refuse();
    }
}

/// Text parsed as nested subshells that begins `((`. A shell that reads it as arithmetic runs the
/// substitutions even inside single quotes, and evaluates the value of every variable it names,
/// which may itself hold a substitution. A value from outside the line is the environment's, which
/// is trusted, so a variable is refused only where the line could have written one.
pub(super) fn command(text: &str) {
    let Some(inner) = text.strip_prefix("((") else {
        return;
    };
    let close = find_sub_close(inner);
    // The search does not know `$'…'` escapes, so with one its answer is not relied on.
    if !text.contains("$'") && close.is_some_and(|close| !inner[close + 1..].starts_with(')')) {
        return;
    }
    let hides = text.contains(['\'', '"', '\\']) && text.contains(['$', '`']);
    let written = super::escape::with_input(text, |line, _| line.contains(['$', '`', '\'', '"', '\\', '<'])).unwrap_or(true);
    if hides || (written && reads_a_variable(close.map_or(inner, |close| &inner[..close]))) {
        super::escape::refuse();
    }
}

/// Whether arithmetic reads any variable: a name or a `$` anywhere but as the target of a plain
/// assignment at its start.
fn reads_a_variable(body: &str) -> bool {
    let body = body.trim_start();
    let after_name = body.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_').trim_start();
    let value = after_name.strip_prefix('=').filter(|v| !v.starts_with('=')).unwrap_or(body);
    value.contains(|c: char| c.is_ascii_alphabetic() || matches!(c, '_' | '$' | '`'))
}
