//! Interpreter/runner commands (`python3`, `node`, `ruby`) share one shape: a bare
//! `--version`/`--help` is informational, and a first positional is a SCRIPT the
//! interpreter runs. That positional is the EXECUTOR, gated by WHERE it lives through the
//! execution-origin engine — `ruby ./task.rb` (worktree) is the dev loop and allows;
//! `ruby /tmp/x.rb` / `python3 ~/Downloads/x.py` (foreign) deny. Inline code (`python3 -c`,
//! `ruby -e`) is opaque and is simply not in the flag allowlist, so it denies.
//!
//! `ruby -c` is decided here. Ruby applies `-C`, `-X` and `-x` before it reads the script
//! and prints that file on a syntax error, so a syntax check is approved only when every
//! option is on a closed allowlist and the one operand passes the same secret check a read
//! uses. Any other option refuses the command. A script ruby runs (no `-c`) is that same
//! read: the executor grammar allows a workspace file, and a secret name is still refused.
//!
//! Flag data for the other forms lives in each command's TOML `[command.fallback]` (with
//! `executor = "file"`). See docs/design/behavioral-taxonomy-execution-origin.md.
use crate::parse::Token;
use crate::registry;
use crate::verdict::{SafetyLevel, Verdict};

pub fn check_interpreter(tokens: &[Token]) -> Verdict {
    let cmd = registry::canonical_name(tokens[0].command_name());
    if cmd == "ruby"
        && let Some(verdict) = ruby_syntax_verdict(tokens)
    {
        return verdict;
    }
    let verdict = registry::try_fallback_grammar(cmd, tokens).unwrap_or(Verdict::Denied);
    if verdict.is_allowed() && cmd == "ruby" && ruby_script_reads_a_secret(tokens) {
        return Verdict::Denied;
    }
    verdict
}

/// The script word of a ruby command the fallback grammar allowed. Those options are the
/// informational flags, including a cluster (`-hv`). The script is a read, so a secret name
/// refuses the command the executor would otherwise allow.
fn ruby_script_reads_a_secret(tokens: &[Token]) -> bool {
    let mut i = 1;
    while i < tokens.len() {
        let word = tokens[i].as_str();
        if word == "--" {
            i += 1;
            break;
        }
        if word == "-" || !word.starts_with('-') {
            break;
        }
        if matches!(word, "--help" | "--version") || info_cluster(word) {
            i += 1;
            continue;
        }
        return false;
    }
    match tokens.get(i).map(Token::as_str) {
        Some(path) if path != "-" => syntax_operand_refused(path),
        _ => false,
    }
}

/// `Some` when `-c` appears as an option before the first operand. The grammar no longer
/// treats `-c` as valued, so this is what approves the known-good syntax checks.
fn ruby_syntax_verdict(tokens: &[Token]) -> Option<Verdict> {
    let mut i = 1;
    let mut saw_c = false;
    let mut allowlisted = true;
    while i < tokens.len() {
        let word = tokens[i].as_str();
        if word == "--" {
            i += 1;
            break;
        }
        if word == "-" || !word.starts_with('-') {
            break;
        }
        if !syntax_option(word) {
            allowlisted = false;
        }
        if short_option_has_c(word) {
            saw_c = true;
        }
        i += 1;
    }
    if !saw_c {
        return None;
    }
    if !allowlisted {
        return Some(Verdict::Denied);
    }
    match &tokens[i..] {
        [] => Some(stdin_syntax_verdict(tokens)),
        [only] if only.as_str() == "-" => Some(stdin_syntax_verdict(tokens)),
        [file] => Some(file_syntax_verdict(file.as_str())),
        _ => Some(Verdict::Denied),
    }
}

/// `-c`, `-w`, `-v`, clusters of only those letters, `-W`, `-W0`, `-W1`, `-W2`, and
/// `-W:<category>` where the category is a name and not a path.
fn syntax_option(word: &str) -> bool {
    if matches!(word, "-W" | "-W0" | "-W1" | "-W2") {
        return true;
    }
    if let Some(category) = word.strip_prefix("-W:") {
        return !category.is_empty() && category.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'));
    }
    let Some(body) = word.strip_prefix('-') else { return false };
    !body.is_empty() && !body.starts_with('-') && body.bytes().all(|b| matches!(b, b'c' | b'w' | b'v'))
}

/// A short option that carries the syntax-check letter. `-W:c` is a warning category, and an
/// uppercase `C` is a directory change, so neither counts.
fn short_option_has_c(word: &str) -> bool {
    let Some(body) = word.strip_prefix('-') else { return false };
    !body.is_empty() && !body.starts_with('-') && !body.starts_with('W') && body.contains('c')
}

fn file_syntax_verdict(path: &str) -> Verdict {
    if syntax_operand_refused(path) { Verdict::Denied } else { Verdict::Allowed(SafetyLevel::Inert) }
}

/// No script file, or the operand `-`. The allowlist names options the old no-file grammar
/// refused (`ruby -wc`, `ruby -W2 -c`), so those keep that grammar's verdict.
fn stdin_syntax_verdict(tokens: &[Token]) -> Verdict {
    const STANDALONE: crate::parse::WordSet = crate::parse::WordSet::flags(&["--help", "--version", "-V", "-h", "-v"]);
    const VALUED: crate::parse::WordSet = crate::parse::WordSet::flags(&["-c"]);
    if crate::policy::check_flags(tokens, &STANDALONE, &VALUED, false, Some(0), crate::policy::FlagTolerance::strict()) {
        Verdict::Allowed(SafetyLevel::Inert)
    } else {
        Verdict::Denied
    }
}

/// The slot of word `index`. The first operand is the script. Words after it are the script's
/// argv. An option this grammar does not know, seen before the script, leaves every word unknown
/// so a substitution cannot land in data on a command the grammar already refused.
pub(crate) fn ruby_word_slot(tokens: &[Token], index: usize) -> crate::cst::eval::Slot {
    use crate::cst::eval::Slot;
    let mut i = 1;
    while i < tokens.len() {
        let word = tokens[i].as_str();
        if word == "--" {
            i += 1;
            break;
        }
        if word == "-" || !word.starts_with('-') {
            break;
        }
        if !slot_option(word) {
            return Slot::Unknown;
        }
        i += 1;
    }
    if i >= tokens.len() || tokens[i].as_str() == "-" {
        return Slot::Unknown;
    }
    if index == i {
        Slot::Effect
    } else if index > i {
        Slot::Data
    } else {
        Slot::Unknown
    }
}

fn slot_option(word: &str) -> bool {
    matches!(word, "--help" | "--version") || syntax_option(word) || info_cluster(word)
}

/// Informational short flags the fallback grammar already allows, including clusters (`-hv`).
fn info_cluster(word: &str) -> bool {
    let Some(body) = word.strip_prefix('-') else { return false };
    !body.is_empty() && !body.starts_with('-') && body.bytes().all(|b| matches!(b, b'h' | b'V' | b'v'))
}

fn syntax_operand_refused(path: &str) -> bool {
    if crate::engine::resolve::read_content_verdict(path) == Verdict::Denied {
        return true;
    }
    match crate::pathctx::anchor::normalize(path) {
        Some(segments) => crate::pathctx::anchor::read_is_secret(&segments),
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use crate::is_safe_command;

    fn check(cmd: &str) -> bool {
        is_safe_command(cmd)
    }

    safe! {
        // Informational: no script runs.
        python_version: "python3 --version",
        python_help: "python3 --help",
        python_alias_version: "python --version",
        node_version: "node --version",
        ruby_version: "ruby --version",
        // node --check / ruby -c are parse-only: the script is read, not run.
        node_check: "node --check app.js",
        ruby_syntax_check: "ruby -c script.rb",
        // The dev loop: running the workspace's OWN script.
        python_worktree_script: "python3 ./task.py",
        python_worktree_subdir: "python3 scripts/build.py",
        python_worktree_script_args: "python3 ./task.py --flag arg",
        node_worktree_script: "node server.js",
        ruby_worktree_script: "ruby ./rakefile.rb",
    }

    denied! {
        // Foreign executor — staged, downloaded, home, absolute.
        python_tmp_script: "python3 /tmp/evil.py",
        python_home_script: "python3 ~/Downloads/x.py",
        node_abs_script: "node /usr/local/lib/x.js",
        ruby_parent_escape: "ruby ../x.rb",
        // Opaque inline code (not in the allowlist).
        python_inline: "python3 -c 'import os'",
        node_inline: "node -e 'x()'",
        ruby_inline: "ruby -e 'x'",
        python_module: "python3 -m http.server",
        // Unpinnable executor.
        python_glob: "python3 *.py",
        python_var: "python3 $SCRIPT",
        // A bare REPL launch runs no named script.
        python_bare: "python3",
        node_bare: "node",
    }
}
