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
//! `node --check` and `-c` are decided here as well, by the same read. Node resolves a
//! directory, a bare name and a missing path through module lookup, so only an existing
//! regular file is approved.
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
    if cmd == "node"
        && let Some(verdict) = node_syntax_check(tokens)
    {
        return verdict;
    }
    let verdict = registry::try_fallback_grammar(cmd, tokens).unwrap_or(Verdict::Denied);
    if verdict.is_allowed() && cmd == "ruby" && ruby_script_reads_a_secret(tokens) {
        return Verdict::Denied;
    }
    verdict
}

fn hides_valued_short(word: &str, letter: u8) -> bool {
    let bytes = word.as_bytes();
    bytes.len() > 2 && bytes[0] == b'-' && bytes[1] != b'-' && bytes.contains(&letter)
}

enum NodeOpt<'a> {
    Check,
    CheckValue(&'a str),
    Bool,
    Unknown,
    UnknownCheck,
}

fn classify_node_opt(word: &str) -> NodeOpt<'_> {
    if let Some((name, value)) = word.split_once('=').filter(|(name, _)| name.starts_with("--")) {
        return if name == "--check" { NodeOpt::CheckValue(value) } else { NodeOpt::Unknown };
    }
    if word == "--check" || word == "-c" {
        return NodeOpt::Check;
    }
    if matches!(word, "--help" | "--version" | "-h" | "-v") {
        return NodeOpt::Bool;
    }
    if hides_valued_short(word, b'c') { NodeOpt::UnknownCheck } else { NodeOpt::Unknown }
}

/// A `--check` or `-c` value anywhere on the line, including after the script and glued onto
/// `-c`. The shared read refuses a secret. An empty `--check=` is not a file.
fn node_check_value_refused(tokens: &[Token]) -> bool {
    tokens.iter().enumerate().skip(1).any(|(i, token)| {
        let word = token.as_str();
        let value = match word {
            "--check" | "-c" => tokens.get(i + 1).map(Token::as_str),
            _ => word
                .strip_prefix("--check=")
                .or_else(|| word.strip_prefix("-c").filter(|rest| !word.starts_with("--") && !rest.is_empty())),
        };
        value.is_some_and(|path| syntax_read_verdict(path) == Verdict::Denied)
    })
}

/// `Some` when `--check` or `-c` is an option before the first operand. A missing file, a
/// directory, a bare name, a glued `-cFILE`, an unknown flag or a second positional is denied:
/// node would open a file other than the spelling the read judged. `-` and no operand read stdin.
fn node_syntax_check(tokens: &[Token]) -> Option<Verdict> {
    if node_check_value_refused(tokens) {
        return Some(Verdict::Denied);
    }
    let mut checking = false;
    let mut unknown = false;
    let mut named: Vec<&str> = Vec::new();
    let mut i = 1;
    while i < tokens.len() {
        let word = tokens[i].as_str();
        if word == "--" {
            i += 1;
            break;
        }
        if word.len() <= 1 || !word.starts_with('-') {
            break;
        }
        match classify_node_opt(word) {
            NodeOpt::Check => checking = true,
            NodeOpt::CheckValue(value) => {
                checking = true;
                if !value.is_empty() {
                    named.push(value);
                }
            }
            NodeOpt::Bool => {}
            NodeOpt::Unknown => unknown = true,
            NodeOpt::UnknownCheck => {
                checking = true;
                unknown = true;
            }
        }
        i += 1;
    }
    if !checking {
        return None;
    }
    if unknown || tokens.len() > i + 1 {
        return Some(Verdict::Denied);
    }
    if let Some(script) = tokens.get(i).map(Token::as_str)
        && script != "-"
    {
        named.push(script);
    }
    Some(read_each(&named))
}

/// Node resolves a directory (through its package.json `main`), a bare name and a missing path
/// through module lookup, so the file it opens is not the operand as typed. Only an existing
/// regular file is a read of exactly the spelling the read policy judged.
fn names_regular_file(path: &str) -> bool {
    let on_disk = if path.starts_with('/') {
        path.to_string()
    } else if let Some(below) = path.strip_prefix("~/") {
        match std::env::var("HOME") {
            Ok(home) if home.starts_with('/') => format!("{home}/{below}"),
            _ => return false,
        }
    } else {
        match crate::pathctx::folder_on_disk().filter(|folder| folder.starts_with('/') && folder != crate::pathctx::UNRESOLVED_CWD) {
            Some(folder) => format!("{folder}/{path}"),
            None => return false,
        }
    };
    std::fs::metadata(on_disk).is_ok_and(|meta| meta.is_file())
}

fn read_each(paths: &[&str]) -> Verdict {
    let mut verdict = Verdict::Allowed(SafetyLevel::Inert);
    for path in paths {
        if !names_regular_file(path) {
            return Verdict::Denied;
        }
        verdict = verdict.combine(syntax_read_verdict(path));
    }
    verdict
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
    tokens
        .get(line.operand_at)
        .is_some_and(|word| syntax_read_verdict(word.as_str()) == Verdict::Denied)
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
    if syntax_read_verdict(path) == Verdict::Denied { Verdict::Denied } else { Verdict::Allowed(SafetyLevel::Inert) }
}

/// No script file, or the operand `-`. The allowlist names options the old no-file grammar
/// refused (`ruby -wc`, `ruby -W2 -c`), so those keep that grammar's verdict.
fn stdin_syntax_verdict(tokens: &[Token]) -> Verdict {
    const STANDALONE: crate::parse::WordSet = crate::parse::WordSet::flags(&["--help", "--version", "-V", "-h", "-v"]);
    const VALUED: crate::parse::WordSet = crate::parse::WordSet::flags(&["-c"]);
    let words = match tokens.split_last() {
        Some((last, head)) if *last == "--" => head,
        _ => tokens,
    };
    if crate::policy::check_flags(words, &STANDALONE, &VALUED, false, Some(0), crate::policy::FlagTolerance::strict()) {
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
        .any(|word| syntax_read_verdict(word) == Verdict::Denied)
}

/// The one read a syntax checker is judged by. A secret name, an unreadable spelling, or a read
/// the content policy refuses is denied. A link is judged where it lands as well as by the name it
/// was given, so `notes.txt` that leads to `id_rsa` is the key. Anything else is that read's verdict.
pub(crate) fn syntax_read_verdict(path: &str) -> Verdict {
    if syntax_operand_refused(path) { Verdict::Denied } else { crate::engine::resolve::read_content_verdict(path) }
}

fn syntax_operand_refused(path: &str) -> bool {
    if crate::engine::resolve::read_content_verdict(path) == Verdict::Denied {
        return true;
    }
    let landed = crate::pathctx::place(path, Some(crate::pathctx::anchor::Use::Read));
    names_a_secret(path) || names_a_secret(landed.judged())
}

fn names_a_secret(path: &str) -> bool {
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
        // ruby -c is still the flag's value on this handler. node --check is tested below on real files.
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

    fn verdict(cmd: &str) -> crate::verdict::Verdict {
        crate::command_verdict(cmd)
    }

    fn safe_read() -> crate::verdict::Verdict {
        crate::verdict::Verdict::Allowed(crate::verdict::SafetyLevel::SafeRead)
    }

    /// The project the CLI would use: both the working directory and the root, in the spelling
    /// placement uses (`/var`, not `/private/var`).
    fn enter_project(dir: &std::path::Path) -> (String, crate::pathctx::Guard) {
        let spelled = crate::pathctx::system_spelling(dir.canonicalize().expect("canonical").to_string_lossy().into_owned());
        let guard = crate::pathctx::enter(crate::pathctx::PathCtx {
            cwd: Some(spelled.clone()),
            root: Some(spelled.clone()),
            ..Default::default()
        });
        (spelled, guard)
    }

    /// A folder holding the regular files the syntax-check rows name, entered as the project.
    fn workspace() -> (tempfile::TempDir, crate::pathctx::Guard) {
        let dir = tempfile::tempdir().expect("tempdir");
        let at = dir.path().canonicalize().expect("canonical");
        std::fs::create_dir_all(at.join("src")).expect("mkdir");
        for file in ["app.js", "x", "src/index.js", "src/ok.js", "script.zsh", "app.ts"] {
            std::fs::write(at.join(file), "let x = 1;\n").expect("write");
        }
        let (_root, guard) = enter_project(&at);
        (dir, guard)
    }

    /// Syntax check reads the named file, so each spelling agrees with a content read and a
    /// workspace file stays a read. Stdin (no file, or `-`) stays inert. A glued `-cFILE` is not
    /// a node spelling.
    #[test]
    fn syntax_check_spellings_track_the_file_cat_would_read() {
        let (_dir, _cwd) = workspace();
        for cmd in [
            "node --check app.js", "node -c src/index.js", "node --check=app.js", "node --check -- app.js", "node -v --check app.js",
            "node --check -v app.js", "node --help --check x", "node --check=app.js src/ok.js", "zsh -n ~/.zshrc", "zsh -n x",
            "zsh --help -n x", "zsh -n -- script.zsh", "deno check src/main.ts", "deno check x", "deno check src/a.ts src/b.ts",
            "deno check app.ts",
        ] {
            assert_eq!(verdict(cmd), safe_read(), "{cmd}");
        }
        let inert = crate::verdict::Verdict::Allowed(crate::verdict::SafetyLevel::Inert);
        for cmd in ["node --check", "node --check -", "node -c", "zsh -n", "zsh -n -"] {
            assert_eq!(verdict(cmd), inert, "{cmd}");
        }
        assert!(!check("node --check /tmp/safe-chains-no-such-file.js"), "a missing file is not a read of the operand");
        for cmd in [
            "node --check ~/.netrc", "node -c ~/.pgpass", "node --check=~/.netrc", "node -c /etc/master.passwd",
            "node --check ~/.ssh/id_rsa", "node -capp.js", "node -c~/.netrc", "node -c=~/.netrc", "node --check=",
            "node --check ~/.netrc app.js", "node --check=app.js ~/.netrc", "node --check -- ~/.netrc", "node --check -v ~/.netrc",
            "node --check file.js /tmp/extra.js", "node --require=./evil.js --check app.js", "node app.js --check ~/.netrc",
            "zsh -n ~/.netrc", "zsh -n ~/.ssh/id_rsa", "zsh -nfile", "zsh -n ~/.zshrc extra", "zsh +n file", "zsh -c 'evil'",
            "deno check ~/.netrc", "deno check ~/.ssh/id_ed25519", "deno check src/main.ts ~/.netrc",
            "deno check --config ~/.netrc app.ts", "deno check --config ~/.ssh/id_ed25519 x.ts", "deno check -c ~/.ssh/id_ed25519 x.ts",
            "deno check --import-map ~/.ssh/id_ed25519 x.ts",
        ] {
            assert!(!check(cmd), "{cmd}");
        }
        assert_eq!(verdict("node server.js"), crate::verdict::Verdict::Allowed(crate::verdict::SafetyLevel::SafeWrite));
        assert!(!check("node /tmp/evil.js"));
        assert!(check("ruby -c script.rb"));
        assert!(check("zsh --help"));
        assert!(check("deno test src/app_test.ts"));
    }

    /// Node resolves a directory, a bare name or a missing path through package.json and module
    /// lookup, so only an existing regular file is a read of exactly the operand.
    #[test]
    fn a_syntax_check_approves_only_an_existing_regular_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let at = dir.path().canonicalize().expect("canonical");
        std::fs::create_dir_all(at.join("pkg")).expect("mkdir");
        std::fs::write(at.join("pkg/package.json"), r#"{"main":"../outside/secret"}"#).expect("write");
        std::fs::write(at.join("app.js"), "let x = 1;\n").expect("write");
        let (root, _cwd) = enter_project(&at);
        for cmd in ["node --check app.js", "node -c ./app.js", "node --check=app.js", "node --check -- app.js"] {
            assert_eq!(verdict(cmd), safe_read(), "{cmd}");
        }
        let abs = format!("{root}/app.js");
        assert_eq!(verdict(&format!("node --check {abs}")), safe_read(), "an absolute regular file");
        assert_eq!(verdict(&format!("cat {abs}")), safe_read(), "cat reads the same absolute file");
        for cmd in [
            "node --check pkg", "node -c ./pkg", "node --check pkg/", "node --check .", "node --check missing.js", "node --check app",
            "node --check=pkg", "node --check app.js pkg",
        ] {
            assert!(!check(cmd), "{cmd}");
        }
    }

    /// A project link whose target is a secret is the secret, whatever the link is called.
    #[test]
    fn a_syntax_check_refuses_a_link_to_a_secret() {
        let dir = tempfile::tempdir().expect("tempdir");
        let at = dir.path().canonicalize().expect("canonical");
        let secret = at.join("id_rsa");
        std::fs::write(&secret, "key\n").expect("write");
        let project = at.join("proj");
        std::fs::create_dir(&project).expect("mkdir");
        std::fs::write(project.join("app.js"), "let x = 1;\n").expect("write");
        std::os::unix::fs::symlink(&secret, project.join("notes.txt")).expect("symlink");
        let (_root, _cwd) = enter_project(&project);
        assert!(!check("node --check notes.txt"), "node follows the link to id_rsa");
        assert!(!check("deno check notes.txt"), "deno follows the link to id_rsa");
        assert!(!check("zsh -n notes.txt"), "zsh follows the link to id_rsa");
        assert!(!check("node --check missing.js"), "a missing file");
        assert_eq!(verdict("node --check app.js"), safe_read());
    }

    fn region_probes(raw: &str) -> Vec<String> {
        if raw.starts_with('~') || raw.starts_with('/') {
            let trimmed = raw.trim_end_matches('/');
            if raw.ends_with('/') { vec![format!("{trimmed}/x")] } else { vec![trimmed.to_string()] }
        } else {
            vec![format!("~/{raw}"), format!("~/{raw}/x")]
        }
    }

    /// For every region path `cat` refuses, each syntax-check spelling refuses it too.
    /// The paths come from the region table, not a list kept beside the command.
    #[test]
    fn a_syntax_check_refuses_every_path_cat_refuses() {
        let mut refused = 0usize;
        for raw in crate::engine::resolve::regions::declared_region_paths() {
            for path in region_probes(&raw) {
                let cat = shell_words::join(["cat", path.as_str()]);
                if check(&cat) {
                    continue;
                }
                refused += 1;
                let spellings = [
                    shell_words::join(["node", "--check", path.as_str()]),
                    shell_words::join(["node", &format!("--check={path}")]),
                    shell_words::join(["node", "-c", path.as_str()]),
                    shell_words::join(["node", "--check", "--", path.as_str()]),
                    shell_words::join(["node", "-v", "--check", path.as_str()]),
                    shell_words::join(["node", &format!("-c{path}")]),
                    shell_words::join(["zsh", "-n", path.as_str()]),
                    shell_words::join(["deno", "check", path.as_str()]),
                    shell_words::join(["deno", "check", "--config", path.as_str(), "x.ts"]),
                    shell_words::join(["deno", "check", "-c", path.as_str(), "x.ts"]),
                    shell_words::join(["deno", "check", "--import-map", path.as_str(), "x.ts"]),
                ];
                for line in spellings {
                    assert!(!check(&line), "{line} while `{cat}` is refused");
                }
            }
        }
        assert!(refused > 5, "only {refused} paths cat refuses were probed");
        let (_dir, _cwd) = workspace();
        assert_eq!(verdict("node --check app.js"), safe_read());
        assert!(check("cat app.js"));
    }
}
