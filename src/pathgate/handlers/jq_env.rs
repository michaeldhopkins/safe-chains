use super::{is_name_byte, name_could_start, occurrences};

const ENV_READERS: &[&str] = &["env", "$ENV", "strenv"];

/// Whether `word` reads the process environment other than one named variable that does not look
/// like a secret: `env.HOME`, `$ENV.LANG` and yq's `env(HOME)` and `strenv(HOME)` pass, while
/// `env`, `$ENV`, `env | keys` and `env.GITHUB_TOKEN` do not. The text of a string reads nothing,
/// and neither does an object's key (`{env: .a}`, and `{env}`, which is short for `.env`).
pub(crate) fn reads_the_environment(word: &str) -> bool {
    let code = code_alone(word);
    let text = code.as_deref().unwrap_or(word);
    ENV_READERS.iter().any(|reader| {
        occurrences(text, reader).any(|at| {
            let whole = if reader.starts_with('$') {
                !text.as_bytes().get(at + reader.len()).copied().is_some_and(is_name_byte)
            } else {
                name_could_start(text, at, reader.len()) || (*reader == "env" && text[..at].ends_with("str"))
            };
            let after = &text[at + reader.len()..];
            let key = code.is_some() && *reader == "env" && is_object_key(&text[..at], after);
            whole && !key && !names_one_plain_variable(after)
        })
    })
}

/// The filter with the text of its strings blanked, an interpolation's code kept. `None` when it
/// holds a comment, where a quote opens nothing, or when a string or bracket is left open: what is
/// code cannot then be told, and all of it is read as code.
fn code_alone(word: &str) -> Option<String> {
    let mut code = String::with_capacity(word.len());
    let mut open: Vec<char> = Vec::new();
    let mut chars = word.chars();
    while let Some(c) = chars.next() {
        if open.last() == Some(&'"') {
            match c {
                '"' => {
                    open.pop();
                    code.push(c);
                }
                '\\' => {
                    let escaped = chars.next()?;
                    code.push(' ');
                    if escaped == '(' {
                        open.push(')');
                        code.push('(');
                    } else {
                        code.push(' ');
                    }
                }
                _ => code.push(' '),
            }
            continue;
        }
        match c {
            '#' => return None,
            '"' => open.push('"'),
            '(' => open.push(')'),
            '[' => open.push(']'),
            '{' => open.push('}'),
            ')' | ']' | '}' if open.pop() != Some(c) => return None,
            _ => {}
        }
        code.push(c);
    }
    open.is_empty().then_some(code)
}

/// Whether the name between these two stands where an object takes a key: directly inside `{`, at
/// its start or after a `,`, and followed by `:`, `,` or `}`.
fn is_object_key(before: &str, after: &str) -> bool {
    let mut closed = 0usize;
    let inside = before.chars().rev().find(|c| match c {
        ')' | ']' | '}' => {
            closed += 1;
            false
        }
        '(' | '[' | '{' => {
            let innermost = closed == 0;
            closed = closed.saturating_sub(1);
            innermost
        }
        _ => false,
    });
    inside == Some('{') && before.trim_end().ends_with(['{', ',']) && after.trim_start().starts_with([':', ',', '}'])
}

fn names_one_plain_variable(after: &str) -> bool {
    let (name, close) = if let Some(rest) = after.strip_prefix('.') {
        (rest, None)
    } else if let Some(rest) = after.strip_prefix('(') {
        (rest, Some(')'))
    } else {
        return false;
    };
    let len = name.bytes().take_while(|b| is_name_byte(*b)).count();
    let (name, rest) = name.split_at(len);
    if name.is_empty() || name.as_bytes()[0].is_ascii_digit() || crate::cst::secret_vars::is_secret_in_scope(name) {
        return false;
    }
    match close {
        Some(c) => rest.starts_with(c),
        None => true,
    }
}
