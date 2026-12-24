use crate::parse::Token;

fn strip_regex_literals(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut result = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'/' {
            result.push(b' ');
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'/' {
                    i += 1;
                    break;
                }
                i += 1;
            }
        } else {
            result.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(result).unwrap_or_default()
}

fn has_shell_pipe(code: &str) -> bool {
    let collapsed = code.replace("||", "  ");
    collapsed.contains('|')
}

fn has_redirect(code: &str) -> bool {
    let bytes = code.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'>' && !(i + 1 < bytes.len() && bytes[i + 1] == b'=') {
            if b == b'>' && i > 0 && bytes[i - 1] == b'>' {
                return true;
            }
            let stmt_start = bytes[..i].iter().rposition(|&c| c == b';' || c == b'{').map_or(0, |p| p + 1);
            let before = &code[stmt_start..i];
            if before.contains("printf") || before.contains("print") {
                return true;
            }
        }
    }
    false
}

fn has_dangerous_getline(code: &str) -> bool {
    let mut search = code;
    while let Some(pos) = search.find("getline") {
        let after = &search[pos + 7..];
        let after_trimmed = after.trim_start();
        let skip_var = if !after_trimmed.is_empty() && after_trimmed.as_bytes()[0].is_ascii_alphabetic() {
            let var_end = after_trimmed.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(after_trimmed.len());
            after_trimmed[var_end..].trim_start()
        } else {
            after_trimmed
        };
        if skip_var.starts_with('<') {
            return true;
        }
        let before = &code[..search.as_ptr() as usize - code.as_ptr() as usize + pos];
        let before_trimmed = before.trim_end();
        if before_trimmed.ends_with('|') {
            return true;
        }
        search = &search[pos + 7..];
    }
    false
}

fn reads_the_environment(program: &str) -> bool {
    let name_byte = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let bytes = program.as_bytes();
    program.match_indices("ENVIRON").any(|(at, word)| {
        let end = at + word.len();
        if (at > 0 && name_byte(bytes[at - 1])) || bytes.get(end).copied().is_some_and(name_byte) {
            return false;
        }
        let Some(name) = program[end..].strip_prefix("[\"").and_then(|rest| rest.split_once("\"]")).map(|(name, _)| name) else {
            return true;
        };
        name.is_empty()
            || !name.bytes().all(name_byte)
            || name.as_bytes()[0].is_ascii_digit()
            || crate::cst::secret_vars::is_secret_in_scope(name)
    })
}

pub(super) fn awk_has_dangerous_construct(token: &Token) -> bool {
    let code = token.content_outside_double_quotes();
    if code.contains("system") {
        return true;
    }
    if has_dangerous_getline(&code) || reads_the_environment(token.as_str()) {
        return true;
    }
    let stripped = strip_regex_literals(&code);
    has_shell_pipe(&stripped) || has_redirect(&stripped)
}

/// Whether a `/` at this point opens a regex literal rather than dividing. awk decides by what came
/// before: an operand ends with a name, a number, `)`, `]`, a literal or a postfix `++`/`--`, and
/// after one of those a `/` divides. Every case not recognised as a regex is read as division,
/// which leaves the text after it in view of the checks.
fn regex_may_start(out: &[u8], last: Option<usize>, after_literal: bool) -> bool {
    if after_literal {
        return false;
    }
    let Some(end) = last else {
        return true;
    };
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    match out[end] {
        c @ (b'+' | b'-') => end == 0 || out[end - 1] != c,
        b'(' | b',' | b'{' | b'}' | b';' | b'!' | b'~' | b'&' | b'|' | b'=' | b'<' | b'>' | b'?' | b':' | b'[' | b'\n' | b'*' | b'%'
        | b'^' | b'/' => true,
        c if ident(c) => ["print", "printf", "return", "case"].iter().any(|k| {
            let k = k.as_bytes();
            end + 1 >= k.len() && &out[end + 1 - k.len()..=end] == k && (end + 1 == k.len() || !ident(out[end - k.len()]))
        }),
        _ => false,
    }
}

/// The index just past the string or regex literal opening at `start`. A literal cannot span a
/// line, so an unterminated one ends at the newline and the next line is code again. With
/// `brackets`, a `/` inside a regex bracket expression (`/[/]/`) does not close the regex, as in
/// gawk; without, it does, as in other awks.
fn skip_literal(b: &[u8], start: usize, brackets: bool) -> usize {
    let close = b[start];
    let mut in_bracket = false;
    let mut i = start + 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            b'\n' => return i,
            b'[' if brackets && !in_bracket => {
                in_bracket = true;
                i += 1;
                if b.get(i) == Some(&b'^') {
                    i += 1;
                }
                if b.get(i) != Some(&b']') {
                    continue;
                }
            }
            b'[' if in_bracket && matches!(b.get(i + 1), Some(b':' | b'.' | b'=')) => {
                let delim = b[i + 1];
                i += 2;
                while i < b.len() && !(b[i] == delim && b.get(i + 1) == Some(&b']')) && b[i] != b'\n' {
                    i += 1;
                }
                if b.get(i) != Some(&delim) {
                    return i;
                }
                i += 1;
            }
            b']' if in_bracket => in_bracket = false,
            c if c == close && !in_bracket => return i + 1,
            _ => {}
        }
        i += 1;
    }
    b.len()
}

/// Whether the text from a `#` in code to the end of its line is provably a plain comment: it
/// holds no quote, `/` or backslash, so no literal can open in it and none can be mistaken for
/// the start of one. A `#` that fails this may sit inside a regex this scanner read as division
/// (`if (1) /#/ ; system("id")`), and the program is unreadable.
fn plain_comment(rest: &[u8]) -> bool {
    rest.iter().take_while(|&&c| c != b'\n').all(|c| !matches!(c, b'"' | b'/' | b'\\'))
}

/// A backslash before a newline continues the line in awk and is escaped by the shell reading of
/// the program, so the scanner cannot say where the next line starts.
fn has_backslash_newline(src: &str) -> bool {
    src.contains("\\\n") || src.contains("\\\r")
}

/// An awk program with every string and regex literal blanked to one space, leaving the code. The
/// flag is true when a `#` cannot be proved a plain comment (see `plain_comment`): the code is
/// then not trustworthy and the program must be refused.
fn awk_code(src: &str, brackets: bool) -> (String, bool) {
    let b = src.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut last: Option<usize> = None;
    let mut after_literal = false;
    let mut unreadable = false;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'#' && !plain_comment(&b[i + 1..]) {
            unreadable = true;
        }
        if c == b'"' || (c == b'/' && regex_may_start(&out, last, after_literal)) {
            i = skip_literal(b, i, brackets && c == b'/');
            out.push(b' ');
            after_literal = true;
            continue;
        }
        if !matches!(c, b' ' | b'\t') {
            after_literal = false;
            last = Some(out.len());
        }
        out.push(c);
        i += 1;
    }
    (String::from_utf8_lossy(&out).into_owned(), unreadable)
}

/// Drop one shell escape: `\X` is `X`. A trailing `\` is left in place. This is the stricter
/// reading of a program whose backslashes the shell kept (a single-quoted program). The spelled
/// form is judged as well, so a construct that exists only before unescaping still refuses.
fn shell_unescape(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut chars = src.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some(next) => out.push(next),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Whether an awk program can run a command, write a file or load code: `system`, a pipe, a
/// redirect, `getline` from a file or command, or any `@` construct. gawk's `@f()` calls the
/// function NAMED by `f`, `system` included, so the name never appears in the program; `@load`
/// loads a shared library and `@include` reads another program (`@include "inplace"` rewrites the
/// input files). Literals are blanked first, under both readings of a `/` in a bracket
/// expression, so text inside a string or regex never hides code from the checks and code is never
/// mistaken for a literal under either reading.
///
/// A program is judged on the stricter of the spelled text and the shell-unescaped text
/// (`\(` → `(`, `\"` → `"`), which is the text awk receives when the escapes were shell quotes.
/// A program that cannot be read (unknown content, or the untagged substitution placeholder) is
/// refused. `program` is false for a file operand, where an `@` is part of a file name
/// (`icon@2x.txt`); the other checks still apply, so an operand mistaken for a file is not waved
/// through, and a file name is not unescaped.
pub(super) fn awk_program_runs_code(src: &str, program: bool) -> bool {
    fn runs(src: &str, program: bool) -> bool {
        [false, true].into_iter().any(|brackets| {
            let (code, comment_unreadable) = awk_code(src, brackets);
            (program && comment_unreadable)
                || (program && (code.contains('@') || names_reserved_variable(&code)))
                || code.contains("system")
                || has_dangerous_getline(&code)
                || has_shell_pipe(&code)
                || has_redirect(&code)
        })
    }
    let unreadable = |src: &str| {
        program
            && (has_backslash_newline(src)
                || crate::parse::has_unknown_content(src)
                || !crate::cst::eval::substituted_word_may_land(src, crate::cst::eval::Slot::Effect)
                || src.contains(crate::cst::eval::PATH_STANDIN))
    };
    if unreadable(src) || runs(src, program) {
        return true;
    }
    if !program || !src.contains('\\') {
        return false;
    }
    let unescaped = shell_unescape(src);
    unreadable(&unescaped) || runs(&unescaped, true)
}

/// Variables through which a program chooses which files awk reads (`ARGV`, `ARGC`), reaches any
/// variable by name (gawk's `SYMTAB`) or changes the interpreter's behaviour (gawk's `PROCINFO`).
const RESERVED_VARIABLES: &[&str] = &["ARGC", "ARGV", "PROCINFO", "SYMTAB"];

/// Whether awk code (literals already blanked) names a reserved variable as a whole word.
pub(super) fn names_reserved_variable(code: &str) -> bool {
    code.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .any(|word| RESERVED_VARIABLES.contains(&word))
}
