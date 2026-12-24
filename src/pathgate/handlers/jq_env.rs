use super::{is_name_byte, name_could_start, occurrences};

const ENV_READERS: &[&str] = &["env", "$ENV", "strenv"];

/// Whether `word` reads the process environment other than one named variable that does not look
/// like a secret: `env.HOME`, `$ENV.LANG` and yq's `env(HOME)` and `strenv(HOME)` pass, while
/// `env`, `$ENV`, `env | keys` and `env.GITHUB_TOKEN` do not.
pub(crate) fn reads_the_environment(word: &str) -> bool {
    ENV_READERS.iter().any(|reader| {
        occurrences(word, reader).any(|at| {
            let whole = if reader.starts_with('$') {
                !word.as_bytes().get(at + reader.len()).copied().is_some_and(is_name_byte)
            } else {
                name_could_start(word, at, reader.len()) || (*reader == "env" && word[..at].ends_with("str"))
            };
            whole && !names_one_plain_variable(&word[at + reader.len()..])
        })
    })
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
