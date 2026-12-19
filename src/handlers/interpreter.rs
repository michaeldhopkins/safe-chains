//! Interpreter/runner commands (`python3`, `node`, `ruby`) share one shape: a bare
//! `--version`/`--help` is informational, and a first positional is a SCRIPT the
//! interpreter runs. That positional is the EXECUTOR, gated by WHERE it lives through the
//! execution-origin engine — `ruby ./task.rb` (worktree) is the dev loop and allows;
//! `ruby /tmp/x.rb` / `python3 ~/Downloads/x.py` (foreign) deny. Inline code (`python3 -c`,
//! `ruby -e`) is opaque and is simply not in the flag allowlist, so it denies.
//!
//! All flag/grammar data lives in each command's TOML `[command.fallback]` (with
//! `executor = true`); this file is pure dispatch. See
//! docs/design/behavioral-taxonomy-execution-origin.md.
use crate::parse::Token;
use crate::registry;
use crate::verdict::Verdict;

pub fn check_interpreter(tokens: &[Token]) -> Verdict {
    let cmd = registry::canonical_name(tokens[0].command_name());
    let verdict = registry::try_fallback_grammar(cmd, tokens).unwrap_or(Verdict::Denied);
    // `ruby -c FILE` reads FILE. The fallback grammar consumes the file as a flag value, so the
    // read never reaches the path gate. The operand takes the same read verdict `cat` uses
    // (`read_content_verdict`) and the same secret-name test a read uses (`read_is_secret`), which
    // is what refuses a key file, `~/.ssh`, and a relative `.env`. An operand that cannot be read
    // off the command line is unknown and refuses.
    if verdict.is_allowed() && cmd == "ruby" && ruby_script_reads_a_secret(tokens) {
        return Verdict::Denied;
    }
    verdict
}

/// Ruby's own option parse, enough to name the script file.
///
/// Short flags cluster (`-cw` is `-c` and `-w`). `-e`, `-r`, `-I`, `-E`, `-C` and `-X` take the
/// rest of the cluster or the next word. `-F`, `-i` and `-x` take only the rest of the cluster.
/// `-0`, `-W` and `-K` consume their optional argument inside the cluster. `--` ends options, and
/// the next word is the script even when it looks like a flag. `-e` means there is no script
/// file. A lone `-` is stdin.
struct RubyWords {
    inline: bool,
    /// First word that is not an option. With `-e` it is ARGV; otherwise it is the script.
    positional: Option<usize>,
    /// Words ruby reads as code or as a path (`-e`, `-r`, `-I`, `-C`, `-X`), glued or separate.
    reads: Vec<usize>,
}

fn ruby_words(tokens: &[Token]) -> RubyWords {
    let mut inline = false;
    let mut reads = Vec::new();
    let mut i = 1;
    while i < tokens.len() {
        let word = tokens[i].as_str();
        if word == "--" {
            i += 1;
            break;
        }
        if word == "-" {
            return RubyWords { inline, positional: None, reads };
        }
        if let Some(body) = word.strip_prefix("--") {
            i += long_option_width(body, i + 1 < tokens.len());
            continue;
        }
        if word.starts_with('-') {
            i += short_cluster(word, tokens.get(i + 1).is_some(), i, &mut inline, &mut reads);
            continue;
        }
        break;
    }
    let positional = (i < tokens.len() && tokens[i].as_str() != "-").then_some(i);
    RubyWords { inline, positional, reads }
}

fn long_option_width(body: &str, has_next: bool) -> usize {
    let (name, glued) = match body.split_once('=') {
        Some((name, _)) => (name, true),
        None => (body, false),
    };
    const TAKES_ARG: &[&str] = &["dump", "enable", "disable", "encoding", "external-encoding", "internal-encoding", "backtrace-limit"];
    if TAKES_ARG.contains(&name) && !glued && has_next { 2 } else { 1 }
}

/// How many tokens this short cluster consumes. Records a separate argument word ruby will read.
fn short_cluster(word: &str, has_next: bool, at: usize, inline: &mut bool, reads: &mut Vec<usize>) -> usize {
    let bytes = word.as_bytes();
    let mut k = 1;
    while k < bytes.len() {
        match bytes[k] {
            b'e' => {
                *inline = true;
                return take_argument(bytes, k, has_next, at, reads, true);
            }
            b'r' | b'I' | b'C' | b'X' => return take_argument(bytes, k, has_next, at, reads, true),
            b'E' => return take_argument(bytes, k, has_next, at, reads, false),
            b'F' | b'i' | b'x' => return 1,
            b'0' => {
                k += 1;
                let mut digits = 1;
                while digits < 4 && k < bytes.len() && bytes[k].is_ascii_digit() && bytes[k] < b'8' {
                    k += 1;
                    digits += 1;
                }
            }
            b'W' => {
                if k + 1 < bytes.len() && bytes[k + 1] == b':' {
                    return 1;
                }
                k += 1;
                if k < bytes.len() && bytes[k].is_ascii_digit() {
                    k += 1;
                }
            }
            b'K' => {
                k += 1;
                if k < bytes.len() {
                    k += 1;
                }
            }
            _ => k += 1,
        }
    }
    1
}

fn take_argument(bytes: &[u8], k: usize, has_next: bool, at: usize, reads: &mut Vec<usize>, record: bool) -> usize {
    if k + 1 < bytes.len() {
        if record {
            reads.push(at);
        }
        1
    } else if has_next {
        if record {
            reads.push(at + 1);
        }
        2
    } else {
        1
    }
}

fn ruby_script_reads_a_secret(tokens: &[Token]) -> bool {
    let words = ruby_words(tokens);
    if words.inline {
        return false;
    }
    let Some(at) = words.positional else { return false };
    syntax_operand_refused(tokens[at].as_str())
}

/// The slot of word `index` once ruby's options have been parsed. The script and any path or code
/// ruby itself reads are effects. Words after the script (or after `-e`) are the script's argv.
pub(crate) fn ruby_word_slot(tokens: &[Token], index: usize) -> crate::cst::eval::Slot {
    use crate::cst::eval::Slot;
    let words = ruby_words(tokens);
    if words.reads.contains(&index) {
        return Slot::Effect;
    }
    let Some(positional) = words.positional else {
        return Slot::Unknown;
    };
    if words.inline {
        return if index >= positional { Slot::Data } else { Slot::Unknown };
    }
    if index == positional {
        Slot::Effect
    } else if index > positional {
        Slot::Data
    } else {
        Slot::Unknown
    }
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
        // node --check / ruby -c are parse-only (the script is the flag's value, not run).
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
