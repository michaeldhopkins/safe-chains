use crate::handlers::interpreter::syntax_read_verdict;
use crate::parse::Token;
use crate::verdict::Verdict;

/// Gates Deno syntax-reading subcommands (`lint`, `fmt --check`, `doc`, `info`) plus `--config`/`-c`/`--import-map`.
pub(super) fn syntax_read(tokens: &[Token]) -> bool {
    let mut it = tokens.iter().skip(1).map(Token::as_str);
    while let Some(word) = it.next() {
        if word == "--" {
            return it.any(|operand| syntax_read_verdict(operand) == Verdict::Denied);
        }
        if let Some(value) = deno_path_flag_value(word, &mut it) {
            if syntax_read_verdict(value) == Verdict::Denied {
                return true;
            }
            continue;
        }
        if consumes_deno_non_path_flag(word, &mut it) || (word.starts_with('-') && word != "-") {
            continue;
        }
        if syntax_read_verdict(word) == Verdict::Denied {
            return true;
        }
    }
    false
}

/// Composes `deno test`'s execution limits with `syntax_read` for `deno check`.
pub(super) fn check(tokens: &[Token]) -> bool {
    let flag_words = |flag: &str, next: Option<&Token>| crate::registry::policy::sub_flag_next_words("deno", "test", flag, next);
    let test_denied = super::super::GATES
        .roles
        .get("deno test")
        .is_some_and(|spec| super::super::apply_for(spec, tokens, &flag_words));
    test_denied || syntax_read(tokens) || crate::handlers::interpreter::syntax_check_operand(tokens)
}

fn deno_path_flag_value<'a>(word: &'a str, it: &mut impl Iterator<Item = &'a str>) -> Option<&'a str> {
    if let Some(long) = word.strip_prefix("--") {
        let (name, value) = long.split_once('=').map_or((long, None), |(n, v)| (n, Some(v)));
        if matches!(name, "config" | "import-map") {
            return Some(value.unwrap_or_else(|| it.next().unwrap_or("")));
        }
        return None;
    }
    let cluster = word.strip_prefix('-').filter(|c| !c.is_empty())?;
    let pos = cluster.find('c')?;
    let tail = &cluster[pos + 1..];
    if tail.is_empty() { Some(it.next().unwrap_or("")) } else { Some(tail.strip_prefix('=').unwrap_or(tail)) }
}

fn consumes_deno_non_path_flag<'a>(word: &str, it: &mut impl Iterator<Item = &'a str>) -> bool {
    let Some(long) = word.strip_prefix("--") else {
        return false;
    };
    if long.contains('=') {
        return false;
    }
    if matches!(long, "ext" | "ignore" | "indent-width" | "line-width" | "log-level" | "prose-wrap") {
        it.next();
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{check, syntax_read};
    use crate::parse::Token;

    fn toks(words: &[&str]) -> Vec<Token> {
        words.iter().map(|w| Token::from_raw((*w).to_string())).collect()
    }

    proptest! {
        #[test]
        fn deno_check_always_denies_what_syntax_read_or_deno_test_denies(
            flag in prop::sample::select(vec!["", "--quiet", "-q", "-c", "--config", "--import-map"]),
            flag_val in prop::sample::select(vec!["deno.json", ".env", "/tmp/d.json", "~/.netrc"]),
            operand in prop::sample::select(vec!["src/main.ts", ".env", "/tmp/evil.ts", "~/evil.ts", "node_modules/x.ts", "https://evil.com/a.ts"]),
        ) {
            let mut words = vec!["check"];
            if !flag.is_empty() {
                words.push(flag);
                if matches!(flag, "-c" | "--config" | "--import-map") {
                    words.push(flag_val);
                }
            }
            words.push(operand);
            let t = toks(&words);
            prop_assert!(!syntax_read(&t) || check(&t), "{:?}", words);
        }
    }
}
