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
//! The syntax check, the secret read, and the substitution slot share one option parse.
//! An option that parse does not name is `Unknown`, and each of the three refuses it. A
//! caller used to skip its own check on a flag it did not recognize, which stayed safe only
//! while the TOML grammar refused that flag first.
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
    if verdict.is_allowed() && cmd == "node" && node_check_reads_a_secret(tokens) {
        return Verdict::Denied;
    }
    verdict
}

/// `node --check FILE` / `-c FILE` parses FILE and prints the offending source line of a syntax
/// error, so the value is a read like ruby's `-c` operand and goes through the same secret check
/// (`syntax_operand_refused`), the shared role "file a syntax checker reads". Every spelling of
/// the value is judged: the next word, `--check=FILE` and a glued `-cFILE`. A word that carries
/// the flag anywhere in the line is judged too, so a flag after the script is refused rather
/// than trusted to be the script's own argument.
fn node_check_reads_a_secret(tokens: &[Token]) -> bool {
    tokens.iter().enumerate().skip(1).any(|(i, token)| {
        let word = token.as_str();
        let value = match word {
            "--check" | "-c" => tokens.get(i + 1).map(Token::as_str),
            _ => word
                .strip_prefix("--check=")
                .or_else(|| word.strip_prefix("-c").filter(|rest| !word.starts_with("--") && !rest.is_empty())),
        };
        value.is_some_and(syntax_operand_refused)
    })
}

/// One classification of the options before ruby's first operand.
///
/// `Unknown` is an option none of the three decisions names (`-e`, `-C`, `-x`, a warning
/// category that is not a name). Each decision refuses it.
enum RubyParse {
    Unknown,
    Known(RubyLine),
}

struct RubyLine {
    /// Index of the first operand, or `tokens.len()` when the line is only options.
    operand_at: usize,
    options: RubyOptions,
    /// A short option carries the syntax-check letter. `-W:c` is a warning category, and
    /// an uppercase `C` is a directory change, so neither sets this.
    checks_syntax: bool,
}

/// How the options before the operand narrowed.
///
/// `Either` is no option, or only `-v` clusters, which the script read and the syntax
/// check both name. `Info` and `Syntax` are lines of only that kind. `Mixed` has both.
enum RubyOptions {
    Either,
    Info,
    Syntax,
    Mixed,
}

/// One option word this grammar names. `-v` is `Shared`: it is informational and it is a
/// syntax-check flag.
enum RubyOption {
    Info,
    Syntax,
    Shared,
}

fn parse_ruby_options(tokens: &[Token]) -> RubyParse {
    let mut options = RubyOptions::Either;
    let mut checks_syntax = false;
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
        let Some(option) = classify_ruby_option(word) else {
            return RubyParse::Unknown;
        };
        options = narrow(options, option);
        if short_option_has_c(word) {
            checks_syntax = true;
        }
        i += 1;
    }
    RubyParse::Known(RubyLine { operand_at: i, options, checks_syntax })
}

/// `None` when the word is not an option this grammar names. The parse result is then
/// `Unknown`.
fn classify_ruby_option(word: &str) -> Option<RubyOption> {
    match (syntax_option(word), matches!(word, "--help" | "--version") || info_cluster(word)) {
        (false, false) => None,
        (true, false) => Some(RubyOption::Syntax),
        (false, true) => Some(RubyOption::Info),
        (true, true) => Some(RubyOption::Shared),
    }
}

fn narrow(so_far: RubyOptions, option: RubyOption) -> RubyOptions {
    match (so_far, option) {
        (RubyOptions::Mixed, _) => RubyOptions::Mixed,
        (RubyOptions::Either, RubyOption::Shared) => RubyOptions::Either,
        (RubyOptions::Either, RubyOption::Info) => RubyOptions::Info,
        (RubyOptions::Either, RubyOption::Syntax) => RubyOptions::Syntax,
        (RubyOptions::Info, RubyOption::Info | RubyOption::Shared) => RubyOptions::Info,
        (RubyOptions::Syntax, RubyOption::Syntax | RubyOption::Shared) => RubyOptions::Syntax,
        (RubyOptions::Info, RubyOption::Syntax) | (RubyOptions::Syntax, RubyOption::Info) => RubyOptions::Mixed,
    }
}

/// The script word of a ruby command the fallback grammar allowed. The options it steps
/// over are the informational flags, including a cluster (`-hv`). The script is a read, so
/// a secret name refuses the command the executor would otherwise allow. An option the
/// shared parse does not name refuses too: skipping the check would trust the TOML grammar
/// to have refused that flag first.
fn ruby_script_reads_a_secret(tokens: &[Token]) -> bool {
    let RubyParse::Known(line) = parse_ruby_options(tokens) else {
        return true;
    };
    // `-` (stdin) is judged like any path: it names no secret, and a test pins that.
    tokens.get(line.operand_at).is_some_and(|word| syntax_operand_refused(word.as_str()))
}

/// `Some` when `-c` appears as an option before the first operand, and `Some(Denied)` when
/// an option is `Unknown`. The grammar no longer treats `-c` as valued, so this is what
/// approves the known-good syntax checks.
fn ruby_syntax_verdict(tokens: &[Token]) -> Option<Verdict> {
    let RubyParse::Known(line) = parse_ruby_options(tokens) else {
        return Some(Verdict::Denied);
    };
    if !line.checks_syntax {
        return None;
    }
    if !matches!(line.options, RubyOptions::Either | RubyOptions::Syntax) {
        return Some(Verdict::Denied);
    }
    match &tokens[line.operand_at..] {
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
/// argv. `Unknown` leaves every word unknown, so a substitution cannot land in data on a
/// command the grammar already refused.
pub(crate) fn ruby_word_slot(tokens: &[Token], index: usize) -> crate::cst::eval::Slot {
    use crate::cst::eval::Slot;
    let RubyParse::Known(line) = parse_ruby_options(tokens) else {
        return Slot::Unknown;
    };
    let i = line.operand_at;
    if i >= tokens.len() || tokens[i].as_str() == "-" {
        return Slot::Unknown;
    }
    super::landing::script_slot(index, i)
}

/// Informational short flags the fallback grammar already allows, including clusters (`-hv`).
fn info_cluster(word: &str) -> bool {
    let Some(body) = word.strip_prefix('-') else { return false };
    !body.is_empty() && !body.starts_with('-') && body.bytes().all(|b| matches!(b, b'h' | b'V' | b'v'))
}

/// The path gate of `deno check`: a syntax checker reads each file it is given and prints the
/// offending source line of an error, as `ruby -c` and `node --check` do. Every word that is not
/// an option is judged by `syntax_operand_refused`; a valued option's value is judged too, since
/// a false refusal is cheaper than a read that was skipped.
pub(crate) fn syntax_check_operand(tokens: &[Token]) -> bool {
    tokens
        .iter()
        .skip(1)
        .map(Token::as_str)
        .filter(|word| !word.starts_with('-'))
        .any(syntax_operand_refused)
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

    inert! {
        ruby_syntax_check_of_placeholder: "ruby -c x",
        ruby_syntax_check_with_warnings_of_placeholder: "ruby -cw x",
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

    /// Every flag the ruby fallback grammar declares, then a secret operand. The lists are the
    /// `standalone` and `valued` keys in `commands/ruby/ruby.toml`.
    #[test]
    fn every_ruby_fallback_flag_refuses_a_secret_operand() {
        let (standalone, valued) = crate::registry::fallback_flag_sets("ruby").expect("ruby fallback");
        let flags: Vec<&str> = standalone.iter().chain(valued).map(String::as_str).collect();
        for required in ["--help", "--version", "-V", "-h", "-v"] {
            assert!(flags.contains(&required), "ruby fallback is missing {required}: {flags:?}");
        }
        for flag in flags {
            let cmd = format!("ruby {flag} ~/.ssh/id_rsa");
            assert_eq!(crate::command_verdict(&cmd), crate::verdict::Verdict::Denied, "{cmd}");
        }
    }

    #[test]
    fn p9744_the_syntax_option_allowlist_takes_only_names_and_the_three_letters() {
        for word in ["-c", "-w", "-v", "-cwv", "-W", "-W0", "-W1", "-W2", "-W:deprecated", "-W:a_b-c9"] {
            assert!(super::syntax_option(word), "{word}");
        }
        for word in ["-", "--", "--c", "-e", "-cx", "-W:", "-W:a/b", "-W:a b", "-W3", "c"] {
            assert!(!super::syntax_option(word), "{word}");
        }
    }

    #[test]
    fn p9744_the_informational_cluster_is_only_the_three_letters() {
        for word in ["-h", "-V", "-v", "-hv", "-hVv"] {
            assert!(super::info_cluster(word), "{word}");
        }
        for word in ["-", "--", "--h", "-x", "-hx", "h"] {
            assert!(!super::info_cluster(word), "{word}");
        }
    }

    #[test]
    fn p9744_a_dash_operand_is_stdin_and_is_not_judged_as_a_secret_path() {
        let tokens: Vec<_> = ["ruby", "-"].into_iter().map(crate::parse::Token::from_test).collect();
        assert!(!super::ruby_script_reads_a_secret(&tokens));
    }

    /// One unknown option, three callers. Each row is one caller of `parse_ruby_options`.
    /// `--not-ruby` is not a syntax flag and not an informational flag, so the parse is
    /// `Unknown` and that caller refuses. The known rows are the same callers on an option
    /// the parse does name, so a parse that refused every word would fail too.
    #[test]
    fn an_unknown_ruby_option_refuses_in_the_syntax_script_and_slot_paths() {
        use crate::cst::eval::Slot;
        use crate::verdict::{SafetyLevel, Verdict};

        #[derive(Clone, Copy)]
        enum Path {
            Syntax(Option<Verdict>),
            Secret(bool),
            Slot { index: usize, slot: Slot },
        }

        let inert = Verdict::Allowed(SafetyLevel::Inert);
        let rows: &[(&[&str], Path)] = &[
            (&["ruby", "-c", "--not-ruby", "x"], Path::Syntax(Some(Verdict::Denied))),
            (&["ruby", "--not-ruby", "script.rb"], Path::Syntax(Some(Verdict::Denied))),
            (&["ruby", "--not-ruby", "script.rb"], Path::Secret(true)),
            (&["ruby", "--not-ruby", "x", "arg"], Path::Slot { index: 2, slot: Slot::Unknown }),
            (&["ruby", "--not-ruby", "x", "arg"], Path::Slot { index: 3, slot: Slot::Unknown }),
            (&["ruby", "-w", "~/.ssh/id_rsa"], Path::Secret(true)),
            (&["ruby", "-w", "script.rb"], Path::Secret(false)),
            (&["ruby", "--help"], Path::Syntax(None)),
            (&["ruby", "--help"], Path::Secret(false)),
            (&["ruby", "-c", "x"], Path::Syntax(Some(inert))),
            (&["ruby", "-cw", "x"], Path::Syntax(Some(inert))),
            (&["ruby", "-c", "x", "arg"], Path::Slot { index: 2, slot: Slot::Effect }),
            (&["ruby", "-c", "x", "arg"], Path::Slot { index: 3, slot: Slot::Data }),
        ];
        for &(words, path) in rows {
            let tokens: Vec<_> = words.iter().copied().map(crate::parse::Token::from_test).collect();
            match path {
                Path::Syntax(expected) => assert_eq!(super::ruby_syntax_verdict(&tokens), expected, "{words:?}"),
                Path::Secret(reads) => assert_eq!(super::ruby_script_reads_a_secret(&tokens), reads, "{words:?}"),
                Path::Slot { index, slot } => assert_eq!(super::ruby_word_slot(&tokens, index), slot, "{words:?}"),
            }
        }
    }
}
