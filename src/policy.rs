use crate::parse::{Token, WordSet};
use crate::value_rules::{ValueRules, short_value_words, value_words};

/// Whether unrecognized flag-shaped tokens are denied or silently accepted
/// as positional arguments. The default (Strict) makes the allowlist
/// authoritative — any unrecognized `-X` or `--foo` is denied.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UnknownTolerance {
    /// Deny every unrecognized flag-shaped token. The safe default.
    #[default]
    Strict,
    /// Accept unknown single-dash tokens (`-X`, `-help`, `-mayDie`) as
    /// positional. Reject unknown double-dash. Use for tools like
    /// `pdftotext` that have single-dash long flags.
    Short,
    /// Accept unknown double-dash tokens (`--foo`, `--foo=value`) as
    /// positional. Reject unknown single-dash. Dangerous: most modern
    /// destructive flags are double-dash, so enabling this can silently
    /// accept mutating options. Reserved for tools with genuinely
    /// unbounded long-flag surfaces (AWS CLI service flags).
    Long,
    /// Accept both single-dash and double-dash unknowns as positional.
    /// Most permissive; combines the cost of `Short` and `Long`.
    Both,
}

impl UnknownTolerance {
    pub const fn allows_short(self) -> bool {
        matches!(self, Self::Short | Self::Both)
    }
    pub const fn allows_long(self) -> bool {
        matches!(self, Self::Long | Self::Both)
    }
}

/// How the dispatcher treats tokens that look like flags but aren't in the
/// allowlist. `unknown` controls flag-shaped unknowns; `numeric_dash` opts
/// into `-NUMBER` shorthand (e.g. `head -20`); `single_dash_words` stops a single-dash token
/// being read as a cluster of short flags, for tools whose options are whole words (`exiftool -if`
/// is one option that runs Perl, never `-i -f`). `reads_commands.plus` is for a pager or editor that
/// runs a `+word` operand as its first command (`less +!id`, `vim '+!id'`): only a line number
/// (`+42`) or a bare `+` passes. `reads_commands.stdin` is for one that reads keystrokes from a
/// standard input that is not a terminal (`printf ':!id\n' | vim`): fed anything, it is refused.
#[derive(Clone, Copy, Debug, Default)]
pub struct FlagTolerance {
    pub unknown: UnknownTolerance,
    pub numeric_dash: bool,
    pub single_dash_words: bool,
    pub reads_commands: CommandSources,
    pub values: Option<&'static ValueRules>,
}

/// Where a pager or editor takes commands from besides its options: a `+word` operand, and a
/// standard input that is not a terminal.
#[derive(Clone, Copy, Debug, Default)]
pub struct CommandSources {
    pub plus: bool,
    pub stdin: bool,
}

impl FlagTolerance {
    /// Strict allowlist: deny every unrecognized flag-shaped token.
    /// `const`-callable for use in static `FlagPolicy` literals.
    pub const fn strict() -> Self {
        Self {
            unknown: UnknownTolerance::Strict,
            numeric_dash: false,
            single_dash_words: false,
            reads_commands: CommandSources { plus: false, stdin: false },
            values: None,
        }
    }

    pub(crate) fn doc_lines(self) -> Vec<String> {
        let mut lines = Vec::new();
        if self.unknown != UnknownTolerance::Strict {
            lines.push("- Hyphen-prefixed positional arguments accepted".to_string());
        }
        if self.numeric_dash {
            lines.push("- Numeric shorthand accepted (e.g. -20 for -n 20)".to_string());
        }
        if self.single_dash_words {
            lines.push("- Single-dash words accepted as one option".to_string());
        }
        if self.reads_commands.plus {
            lines.push("- Plus-prefixed line numbers accepted".to_string());
        }
        if self.reads_commands.stdin {
            lines.push("- Runs with a terminal for standard input".to_string());
        }
        lines
    }
}

/// Predicate over the first positional token of a fallback grammar.
/// Lets a TOML-declared fallback say "the first positional must look
/// like a path" without the handler hardcoding the test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PositionalShape {
    /// Looks like a file path: contains `/`, contains `.`, or is `-`
    /// (the conventional stdin marker). Rejects flag-shaped tokens.
    Path,
    /// A go LOCAL package/file argument: `.`/`..`, a `./`-, `../`-, or
    /// `/`-anchored path, or a `*.go` file. This is exactly Go's rule for
    /// "this is a filesystem path, not an import path" — a BARE import path
    /// (`rsc.io/x@latest`, `example.com/cmd`, `bin/tool`) is resolved via the
    /// module system and, with `@version`, DOWNLOADS AND RUNS remote code, so
    /// it must not be treated as a worktree-local executor.
    GoPackage,
    /// A rustup toolchain NAME (`stable`, `nightly-2026-10-01`, `1.97.1`), never a path: rustup
    /// reads a toolchain argument with a path separator as a toolchain directory and runs its
    /// binaries. The shape `cargo +name` admits.
    ToolchainName,
    /// A local folder that cannot be read as a remote address. kustomize clones any target it can
    /// parse as a git repository (`github.com/org/repo`, `https://…`, `git@host:…`, `gh:org/repo`,
    /// `host/org/repo.git`) before it looks for a local folder, so a target with a scheme, a
    /// colon, an `@`, a query, a `//` subpath, a `.git` component, or a host-like first component
    /// is not a local path.
    LocalPath,
}

impl PositionalShape {
    pub fn matches(self, token: &str) -> bool {
        match self {
            Self::Path => looks_like_path(token),
            Self::GoPackage => is_go_local_package(token),
            Self::ToolchainName => crate::envvars::is_toolchain_name(token),
            Self::LocalPath => is_local_path(token),
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "path" => Some(Self::Path),
            "go-package" => Some(Self::GoPackage),
            "toolchain-name" => Some(Self::ToolchainName),
            "local-path" => Some(Self::LocalPath),
            _ => None,
        }
    }

    /// A TOML `positional_shape`, absent or a known name; `owner` names where it was written.
    pub fn from_toml(name: Option<&str>, owner: &str) -> Result<Option<Self>, String> {
        name.map(|n| Self::from_name(n).ok_or_else(|| format!("{owner}: unknown positional_shape `{n}`")))
            .transpose()
    }
}

/// Whether `token` names a local folder that no tool could read as a remote address. See
/// [`PositionalShape::LocalPath`].
pub fn is_local_path(token: &str) -> bool {
    if token.is_empty() || token.starts_with('-') || token.contains("//") {
        return false;
    }
    if token.chars().any(|c| matches!(c, ':' | '@' | '?' | '\\')) {
        return false;
    }
    let mut components = token.split('/');
    let first = components.next().unwrap_or_default();
    let host_like = !first.starts_with('.') && !first.starts_with('~') && first.contains('.');
    !host_like && !token.split('/').any(|c| c == "_git" || c.ends_with(".git"))
}

/// Whether `token` is a go LOCAL package/file (a filesystem path), as opposed to a
/// module import path. See [`PositionalShape::GoPackage`].
pub fn is_go_local_package(token: &str) -> bool {
    token == "." || token == ".." || token.starts_with("./") || token.starts_with("../") || token.starts_with('/') || token.ends_with(".go")
}

/// Heuristic for "this token looks like a file path." Used by the
/// `path` `PositionalShape`. Conservative on purpose — a bare word
/// like `Tiltfile` is a valid filename in cwd but the heuristic
/// rejects it to avoid swallowing flag-less subcommands. Callers
/// that want bare-name acceptance should match a sub block instead.
///
/// A leading `~` counts, and its absence was a hole rather than part of the conservatism: the
/// shell expands `~`, `~/x` and `~user` to a home directory, so all four are paths — but a BARE
/// `~` carries neither `/` nor `.`, so it failed the test and every consumer that pre-filters on
/// it skipped the operand entirely. `rg x ~` searched `$HOME` and printed matches to the model
/// while `rg x ~/` denied; `od ~`, `tee ~`, `shred ~` and `awk '{print}' ~` did the same. The
/// commands whose programs legitimately contain `~` (awk's match operator, an rg pattern) exclude
/// it by POSITION before reaching here, so recognizing it costs them nothing.
pub fn looks_like_path(token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    if token.starts_with('-') {
        return token == "-";
    }
    token.starts_with('~') || token.contains('/') || token.contains('.')
}

pub trait FlagSet {
    fn contains_flag(&self, token: &str) -> bool;
    fn contains_short(&self, byte: u8) -> bool;
}

/// Whether `flag`, written without an inline `=value`, takes the next word as its value. An
/// optional-value flag sits in both sets and takes a value only when glued, as getopt reads it.
pub(crate) fn takes_next_word<S: FlagSet + ?Sized, V: FlagSet + ?Sized>(standalone: &S, valued: &V, flag: &str) -> bool {
    valued.contains_flag(flag) && !standalone.contains_flag(flag)
}

impl FlagSet for WordSet {
    fn contains_flag(&self, token: &str) -> bool {
        self.contains(token)
    }
    fn contains_short(&self, byte: u8) -> bool {
        self.contains_short(byte)
    }
}

impl FlagSet for [String] {
    fn contains_flag(&self, token: &str) -> bool {
        self.iter().any(|f| f.as_str() == token)
    }
    fn contains_short(&self, byte: u8) -> bool {
        self.iter().any(|f| f.len() == 2 && f.as_bytes()[0] == b'-' && f.as_bytes()[1] == byte)
    }
}

impl FlagSet for Vec<String> {
    fn contains_flag(&self, token: &str) -> bool {
        self.as_slice().contains_flag(token)
    }
    fn contains_short(&self, byte: u8) -> bool {
        self.as_slice().contains_short(byte)
    }
}

pub struct FlagPolicy {
    pub standalone: WordSet,
    pub valued: WordSet,
    pub bare: bool,
    pub max_positional: Option<usize>,
    pub tolerance: FlagTolerance,
}

impl FlagPolicy {
    pub fn describe(&self) -> String {
        use crate::docs::wordset_items;
        let mut lines = Vec::new();
        let standalone = wordset_items(&self.standalone);
        if !standalone.is_empty() {
            lines.push(format!("- Allowed standalone flags: {standalone}"));
        }
        let valued = wordset_items(&self.valued);
        if !valued.is_empty() {
            lines.push(format!("- Allowed valued flags: {valued}"));
        }
        if self.bare {
            lines.push("- Bare invocation allowed".to_string());
        }
        lines.extend(self.tolerance.doc_lines());
        if lines.is_empty() && !self.bare {
            return "- Positional arguments only".to_string();
        }
        lines.join("\n")
    }
}

pub fn check(tokens: &[Token], policy: &FlagPolicy) -> bool {
    check_flags(tokens, &policy.standalone, &policy.valued, policy.bare, policy.max_positional, policy.tolerance)
}

pub(crate) fn consumes_next_value(next: Option<&Token>) -> bool {
    match next {
        None => false,
        Some(t) if crate::cst::opaque::is_flag_probe(t.as_str()) => true,
        Some(t) => {
            let b = t.as_bytes();
            // An option-like token (starts with `-` and isn't a negative
            // number) is never the value of a preceding valued flag. Consuming
            // it would let an execution-enabling flag ride in as a bogus
            // "value" — e.g. `node --check --require=evil.js`, where node runs
            // the `--require` preload even in syntax-check mode. Negative
            // numbers (`head -n -5`) and a lone `-` (stdin) are real values.
            !(b.len() > 1 && b[0] == b'-' && !b[1].is_ascii_digit())
        }
    }
}

pub fn check_flags<S: FlagSet + ?Sized, V: FlagSet + ?Sized>(
    tokens: &[Token],
    standalone: &S,
    valued: &V,
    bare: bool,
    max_positional: Option<usize>,
    tolerance: FlagTolerance,
) -> bool {
    if tokens.len() == 1 {
        return bare;
    }
    count_positionals(tokens, standalone, valued, tolerance).is_some_and(|n| max_positional.is_none_or(|max| n <= max))
}

/// The positional operands `check_flags` counts, or `None` where it would refuse a flag.
pub fn count_positionals<S: FlagSet + ?Sized, V: FlagSet + ?Sized>(
    tokens: &[Token],
    standalone: &S,
    valued: &V,
    tolerance: FlagTolerance,
) -> Option<usize> {
    let mut i = 1;
    let mut positionals: usize = 0;
    while i < tokens.len() {
        let t = &tokens[i];

        if *t == "--" {
            positionals += tokens.len() - i - 1;
            break;
        }

        if tolerance.reads_commands.plus && t.starts_with('+') && !t[1..].bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }

        if !t.starts_with('-') || (*t == "-" && !standalone.contains_flag(t)) {
            positionals += 1;
            i += 1;
            continue;
        }

        if tolerance.numeric_dash && t.len() > 1 && t[1..].bytes().all(|b| b.is_ascii_digit()) {
            i += 1;
            continue;
        }

        if standalone.contains_flag(t) {
            i += 1;
            continue;
        }

        if valued.contains_flag(t) {
            i += 1 + value_words(tolerance.values, t.as_str(), tokens.get(i + 1))?;
            continue;
        }

        if let Some((flag, value)) = t.as_str().split_once('=')
            && (tolerance.values.is_none() || flag.starts_with("--"))
        {
            if valued.contains_flag(flag) {
                if tolerance.values.is_some_and(|rules| !rules.accepts(flag, value)) {
                    return None;
                }
                i += 1;
                continue;
            }
            // `--foo=value` forms are governed by the long-flag tolerance.
            if tolerance.unknown.allows_long() {
                positionals += 1;
                i += 1;
                continue;
            }
            return None;
        }

        if t.starts_with("--") {
            if tolerance.unknown.allows_long() {
                positionals += 1;
                i += 1;
                continue;
            }
            return None;
        }

        if tolerance.single_dash_words && t.len() > 1 {
            if tolerance.unknown.allows_short() {
                positionals += 1;
                i += 1;
                continue;
            }
            return None;
        }

        let bytes = t.as_bytes();
        let mut j = 1;
        while j < bytes.len() {
            let b = bytes[j];
            if tolerance.values.is_some_and(|rules| rules.glued_number.contains_short(b)) {
                j += 1 + bytes[j + 1..].iter().take_while(|d| d.is_ascii_digit()).count();
                continue;
            }
            let glued = tolerance.values.is_some_and(|rules| rules.glued.contains_short(b));
            if !glued && standalone.contains_short(b) {
                j += 1;
                continue;
            }
            if valued.contains_short(b) {
                if !glued {
                    i += short_value_words(tolerance.values, t.as_str(), j, tokens.get(i + 1))?;
                }
                break;
            }
            if tolerance.unknown.allows_short() {
                positionals += 1;
                break;
            }
            return None;
        }
        i += 1;
    }
    Some(positionals)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_path_refuses_an_empty_word_a_flag_and_a_double_slash() {
        for refused in ["", "-x", "a//b"] {
            assert!(!is_local_path(refused), "{refused:?} is not a local folder");
        }
        for local in ["src", "./docs", "a/b"] {
            assert!(is_local_path(local), "{local} is a local folder");
        }
    }

    #[test]
    fn go_local_package_each_alternative_alone() {
        for local in [".", "..", "./x", "../x", "/x", "x.go"] {
            assert!(is_go_local_package(local), "{local} is local");
        }
        for module in ["fmt", "github.com/a/b", "a/../b", "~/x", ""] {
            assert!(!is_go_local_package(module), "{module} is a module path");
        }
    }

    static TEST_POLICY: FlagPolicy = FlagPolicy {
        standalone: WordSet::flags(&[
            "--color", "--count", "--help", "--recursive", "--version", "-H", "-c", "-i", "-l", "-n", "-o", "-r", "-s", "-v", "-w",
        ]),
        valued: WordSet::flags(&["--after-context", "--before-context", "--max-count", "-A", "-B", "-m"]),
        bare: false,
        max_positional: None,
        tolerance: FlagTolerance::strict(),
    };

    fn toks(words: &[&str]) -> Vec<Token> {
        words.iter().map(|s| Token::from_test(s)).collect()
    }

    #[test]
    fn a_valued_letter_in_a_cluster_looks_at_the_word_after_it() {
        assert_eq!(
            count_positionals(&toks(&["grep", "x", "-nm", "--"]), &TEST_POLICY.standalone, &TEST_POLICY.valued, TEST_POLICY.tolerance),
            None
        );
    }

    #[test]
    fn a_glued_number_is_stepped_over_and_the_letters_after_it_are_read() {
        let rules = Box::leak(Box::new(ValueRules { glued_number: vec!["-b".into()], ..ValueRules::default() }));
        let tolerance = FlagTolerance { values: Some(rules), ..FlagTolerance::strict() };
        let count = |word: &str| count_positionals(&toks(&["grep", word]), &TEST_POLICY.standalone, &TEST_POLICY.valued, tolerance);
        assert_eq!(count("-b12n"), Some(0));
        assert_eq!(count("-b12x"), None);
    }

    #[test]
    fn bare_denied_when_bare_false() {
        assert!(!check(&toks(&["grep"]), &TEST_POLICY));
    }

    #[test]
    fn bare_allowed_when_bare_true() {
        let policy = FlagPolicy {
            standalone: WordSet::flags(&[]),
            valued: WordSet::flags(&[]),
            bare: true,
            max_positional: None,
            tolerance: FlagTolerance::strict(),
        };
        assert!(check(&toks(&["uname"]), &policy));
    }

    #[test]
    fn a_lone_dash_is_an_operand_and_counts_toward_max_positional() {
        for max in 0..3usize {
            let policy = FlagPolicy {
                standalone: WordSet::flags(&["--version", "-V"]),
                valued: WordSet::flags(&["-e"]),
                bare: true,
                max_positional: Some(max),
                tolerance: FlagTolerance::strict(),
            };
            for dashes in 0..5usize {
                let mut words = vec!["Rscript", "--version"];
                words.extend(std::iter::repeat_n("-", dashes));
                assert_eq!(check(&toks(&words), &policy), dashes <= max, "max {max}, {dashes} dashes");
                assert_eq!(count_positionals(&toks(&words), &policy.standalone, &policy.valued, policy.tolerance), Some(dashes));
            }
        }
    }

    /// What a flag declared in BOTH lists actually does — measured, because the answer decides
    /// whether an optional-value flag needs new machinery or only a name.
    ///
    /// TODO.md recorded that the two declarations "contradict each other and only one can be
    /// honoured". That is not what the walk does. `standalone` is consulted first, so the BARE
    /// spelling matches there and cannot swallow the next token; the `=` branch below it consults
    /// `valued`, so the GLUED spelling matches too. Both are honoured, for different spellings —
    /// which is exactly optional-value semantics, and matches getopt, where an optional argument
    /// must be glued (`--flag=x`, never `--flag x`).
    ///
    /// The gap is the SHORT glued form: `-r0` reaches the cluster loop, which walks byte by byte
    /// and has no notion of "the rest of this token is my value", so it fails on `0`.
    #[test]
    fn a_flag_declared_in_both_lists_already_takes_an_optional_value() {
        static BOTH: FlagPolicy = FlagPolicy {
            standalone: WordSet::flags(&["--long", "-r"]),
            valued: WordSet::flags(&["--long", "-r"]),
            bare: true,
            max_positional: Some(0),
            tolerance: FlagTolerance::strict(),
        };
        assert!(check(&toks(&["zstd", "--long"]), &BOTH), "bare long form");
        assert!(check(&toks(&["zstd", "--long=27"]), &BOTH), "glued long form");
        assert!(check(&toks(&["zstd", "-r"]), &BOTH), "bare short form");

        // The bare form must NOT eat the next token — that swallow is how a path becomes a
        // positional and slips the flag gate.
        assert!(!check(&toks(&["zstd", "--long", "somefile"]), &BOTH), "the bare form must not consume the following token as its value");

        // The short glued form is the one shape this does not cover.
        assert!(!check(&toks(&["7z", "-r0"]), &BOTH), "short-glued is NOT handled today");
    }

    #[test]
    fn only_a_flag_that_requires_a_value_takes_the_next_word() {
        let standalone: Vec<String> = ["--toc", "--both"].map(String::from).to_vec();
        let valued: Vec<String> = ["--to", "--both"].map(String::from).to_vec();
        assert!(super::takes_next_word(&standalone, &valued, "--to"));
        assert!(!super::takes_next_word(&standalone, &valued, "--both"));
        assert!(!super::takes_next_word(&standalone, &valued, "--toc"));
        assert!(!super::takes_next_word(&standalone, &valued, "--unknown"));
    }

    #[test]
    fn standalone_long_flag() {
        assert!(check(&toks(&["grep", "--recursive", "pattern", "."]), &TEST_POLICY));
    }

    #[test]
    fn standalone_short_flag() {
        assert!(check(&toks(&["grep", "-r", "pattern", "."]), &TEST_POLICY));
    }

    #[test]
    fn valued_long_flag_space() {
        assert!(check(&toks(&["grep", "--max-count", "5", "pattern"]), &TEST_POLICY));
    }

    #[test]
    fn valued_long_flag_eq() {
        assert!(check(&toks(&["grep", "--max-count=5", "pattern"]), &TEST_POLICY));
    }

    #[test]
    fn valued_short_flag_space() {
        assert!(check(&toks(&["grep", "-m", "5", "pattern"]), &TEST_POLICY));
    }

    #[test]
    fn combined_standalone_short() {
        assert!(check(&toks(&["grep", "-rn", "pattern", "."]), &TEST_POLICY));
    }

    #[test]
    fn combined_short_with_valued_last() {
        assert!(check(&toks(&["grep", "-rnm", "5", "pattern"]), &TEST_POLICY));
    }

    #[test]
    fn combined_short_valued_mid_consumes_rest() {
        assert!(check(&toks(&["grep", "-rmn", "pattern"]), &TEST_POLICY));
    }

    #[test]
    fn unknown_long_flag_denied() {
        assert!(!check(&toks(&["grep", "--exec", "cmd"]), &TEST_POLICY));
    }

    #[test]
    fn unknown_short_flag_denied() {
        assert!(!check(&toks(&["grep", "-z", "pattern"]), &TEST_POLICY));
    }

    #[test]
    fn unknown_combined_short_denied() {
        assert!(!check(&toks(&["grep", "-rz", "pattern"]), &TEST_POLICY));
    }

    #[test]
    fn unknown_long_eq_denied() {
        assert!(!check(&toks(&["grep", "--output=file.txt", "pattern"]), &TEST_POLICY));
    }

    #[test]
    fn double_dash_stops_checking() {
        assert!(check(&toks(&["grep", "--", "--not-a-flag", "file"]), &TEST_POLICY));
    }

    #[test]
    fn positional_args_allowed() {
        assert!(check(&toks(&["grep", "pattern", "file.txt", "other.txt"]), &TEST_POLICY));
    }

    #[test]
    fn mixed_flags_and_positional() {
        assert!(check(&toks(&["grep", "-rn", "--color", "--max-count", "10", "pattern", "."]), &TEST_POLICY,));
    }

    #[test]
    fn valued_short_in_explicit_form() {
        assert!(check(&toks(&["grep", "-A", "3", "-B", "3", "pattern"]), &TEST_POLICY));
    }

    #[test]
    fn bare_dash_allowed_as_stdin() {
        assert!(check(&toks(&["grep", "pattern", "-"]), &TEST_POLICY));
    }

    #[test]
    fn valued_flag_at_end_without_value() {
        assert!(check(&toks(&["grep", "--max-count"]), &TEST_POLICY));
    }

    #[test]
    fn single_short_in_wordset_and_byte_array() {
        assert!(check(&toks(&["grep", "-c", "pattern"]), &TEST_POLICY));
    }

    static SYNTAX_CHECK_POLICY: FlagPolicy = FlagPolicy {
        standalone: WordSet::flags(&["--help", "-h"]),
        valued: WordSet::flags(&["--check", "-c"]),
        bare: false,
        max_positional: Some(0),
        tolerance: FlagTolerance::strict(),
    };

    #[test]
    fn valued_flag_consumes_path_value() {
        assert!(check(&toks(&["node", "--check", "app.js"]), &SYNTAX_CHECK_POLICY));
        assert!(check(&toks(&["node", "-c", "app.js"]), &SYNTAX_CHECK_POLICY));
    }

    #[test]
    fn valued_flag_does_not_swallow_following_long_option() {
        assert!(!check(&toks(&["node", "--check", "--require=./evil.js"]), &SYNTAX_CHECK_POLICY,));
    }

    #[test]
    fn valued_short_does_not_swallow_following_option() {
        assert!(!check(&toks(&["node", "-c", "-r./evil.js"]), &SYNTAX_CHECK_POLICY));
    }

    #[test]
    fn valued_flag_still_consumes_negative_number() {
        let policy = FlagPolicy {
            standalone: WordSet::flags(&[]),
            valued: WordSet::flags(&["-n"]),
            bare: false,
            max_positional: Some(1),
            tolerance: FlagTolerance::strict(),
        };
        assert!(check(&toks(&["head", "-n", "-5", "file"]), &policy));
    }

    static LIMITED_POLICY: FlagPolicy = FlagPolicy {
        standalone: WordSet::flags(&["--count", "-c", "-d", "-i", "-u"]),
        valued: WordSet::flags(&["--skip-fields", "-f", "-s"]),
        bare: true,
        max_positional: Some(1),
        tolerance: FlagTolerance::strict(),
    };

    #[test]
    fn max_positional_within_limit() {
        assert!(check(&toks(&["uniq", "input.txt"]), &LIMITED_POLICY));
    }

    #[test]
    fn max_positional_exceeded() {
        assert!(!check(&toks(&["uniq", "input.txt", "output.txt"]), &LIMITED_POLICY));
    }

    #[test]
    fn max_positional_with_flags_within_limit() {
        assert!(check(&toks(&["uniq", "-c", "-f", "3", "input.txt"]), &LIMITED_POLICY));
    }

    #[test]
    fn max_positional_with_flags_exceeded() {
        assert!(!check(&toks(&["uniq", "-c", "input.txt", "output.txt"]), &LIMITED_POLICY));
    }

    #[test]
    fn max_positional_after_double_dash() {
        assert!(!check(&toks(&["uniq", "--", "input.txt", "output.txt"]), &LIMITED_POLICY));
    }

    #[test]
    fn max_positional_bare_allowed() {
        assert!(check(&toks(&["uniq"]), &LIMITED_POLICY));
    }

    static BOTH_TOLERANCES_POLICY: FlagPolicy = FlagPolicy {
        standalone: WordSet::flags(&["-E", "-e", "-n"]),
        valued: WordSet::flags(&[]),
        bare: true,
        max_positional: None,
        tolerance: FlagTolerance {
            unknown: UnknownTolerance::Both,
            numeric_dash: false,
            single_dash_words: false,
            ..FlagTolerance::strict()
        },
    };

    #[test]
    fn both_tolerances_accept_unknown_long() {
        assert!(check(&toks(&["echo", "--unknown", "hello"]), &BOTH_TOLERANCES_POLICY));
    }

    #[test]
    fn both_tolerances_accept_unknown_short() {
        assert!(check(&toks(&["echo", "-x", "hello"]), &BOTH_TOLERANCES_POLICY));
    }

    #[test]
    fn both_tolerances_accept_triple_dash() {
        assert!(check(&toks(&["echo", "---"]), &BOTH_TOLERANCES_POLICY));
    }

    #[test]
    fn both_tolerances_known_flags_still_work() {
        assert!(check(&toks(&["echo", "-n", "hello"]), &BOTH_TOLERANCES_POLICY));
    }

    #[test]
    fn both_tolerances_combo_known_short() {
        assert!(check(&toks(&["echo", "-ne", "hello"]), &BOTH_TOLERANCES_POLICY));
    }

    #[test]
    fn both_tolerances_combo_unknown_short_byte() {
        assert!(check(&toks(&["echo", "-nx", "hello"]), &BOTH_TOLERANCES_POLICY));
    }

    #[test]
    fn both_tolerances_unknown_eq_form() {
        assert!(check(&toks(&["echo", "--foo=bar"]), &BOTH_TOLERANCES_POLICY));
    }

    // Narrow tolerance: short-only
    // tolerate_unknown_short = true accepts unknown single-dash tokens
    // (-X, -mayDie, -help) as positional, while leaving double-dash unknowns
    // strict. This is the safer setting because most modern destructive
    // flags are double-dash.

    static SHORT_ONLY_POLICY: FlagPolicy = FlagPolicy {
        standalone: WordSet::flags(&["--help"]),
        valued: WordSet::flags(&[]),
        bare: false,
        max_positional: None,
        tolerance: FlagTolerance {
            unknown: UnknownTolerance::Short,
            numeric_dash: false,
            single_dash_words: false,
            ..FlagTolerance::strict()
        },
    };

    #[test]
    fn short_only_accepts_unknown_dash_letter() {
        assert!(check(&toks(&["sample", "-mayDie"]), &SHORT_ONLY_POLICY));
    }

    #[test]
    fn short_only_accepts_single_dash_long_word() {
        // pdftotext-style: `-help`, `-layout`, `-version` (single dash + word)
        assert!(check(&toks(&["pdftotext", "-layout"]), &SHORT_ONLY_POLICY));
    }

    #[test]
    fn short_only_denies_unknown_double_dash() {
        // The whole point of the narrow split: --evil-flag must not slip
        // through when only short-tolerance is on.
        assert!(!check(&toks(&["sample", "--evil-flag"]), &SHORT_ONLY_POLICY));
    }

    #[test]
    fn short_only_denies_unknown_eq_form() {
        assert!(!check(&toks(&["sample", "--evil=value"]), &SHORT_ONLY_POLICY));
    }

    #[test]
    fn short_only_known_long_flag_still_works() {
        assert!(check(&toks(&["sample", "--help"]), &SHORT_ONLY_POLICY));
    }

    // Narrow tolerance: long-only
    // tolerate_unknown_long = true accepts unknown double-dash tokens as
    // positional. This is the dangerous form; reserved for tools like AWS
    // CLI whose long-flag surface is genuinely unbounded.

    static LONG_ONLY_POLICY: FlagPolicy = FlagPolicy {
        standalone: WordSet::flags(&["--help"]),
        valued: WordSet::flags(&[]),
        bare: false,
        max_positional: None,
        tolerance: FlagTolerance {
            unknown: UnknownTolerance::Long,
            numeric_dash: false,
            single_dash_words: false,
            ..FlagTolerance::strict()
        },
    };

    #[test]
    fn long_only_accepts_unknown_double_dash() {
        assert!(check(&toks(&["aws", "--some-aws-flag"]), &LONG_ONLY_POLICY));
    }

    #[test]
    fn long_only_accepts_unknown_eq_form() {
        assert!(check(&toks(&["aws", "--filter=Name=tag,Values=foo"]), &LONG_ONLY_POLICY,));
    }

    #[test]
    fn long_only_denies_unknown_short_dash() {
        assert!(!check(&toks(&["aws", "-x"]), &LONG_ONLY_POLICY));
    }

    // Both tolerances false: strict

    static STRICT_POLICY: FlagPolicy = FlagPolicy {
        standalone: WordSet::flags(&["--help"]),
        valued: WordSet::flags(&[]),
        bare: false,
        max_positional: None,
        tolerance: FlagTolerance::strict(),
    };

    #[test]
    fn strict_denies_unknown_short() {
        assert!(!check(&toks(&["foo", "-evil"]), &STRICT_POLICY));
    }

    #[test]
    fn strict_denies_unknown_long() {
        assert!(!check(&toks(&["foo", "--evil"]), &STRICT_POLICY));
    }

    #[test]
    fn strict_known_flag_passes() {
        assert!(check(&toks(&["foo", "--help"]), &STRICT_POLICY));
    }

    #[test]
    fn both_tolerances_with_max_positional() {
        let policy = FlagPolicy {
            standalone: WordSet::flags(&["-n"]),
            valued: WordSet::flags(&[]),
            bare: true,
            max_positional: Some(2),
            tolerance: FlagTolerance {
                unknown: UnknownTolerance::Both,
                numeric_dash: false,
                single_dash_words: false,
                ..FlagTolerance::strict()
            },
        };
        assert!(check(&toks(&["echo", "--unknown", "hello"]), &policy));
        assert!(!check(&toks(&["echo", "--a", "--b", "--c"]), &policy));
    }

    static NUMERIC_DASH_POLICY: FlagPolicy = FlagPolicy {
        standalone: WordSet::flags(&["--help", "--quiet", "--verbose", "--version", "-V", "-h", "-q", "-v", "-z"]),
        valued: WordSet::flags(&["--bytes", "--lines", "-c", "-n"]),
        bare: true,
        max_positional: None,
        tolerance: FlagTolerance { numeric_dash: true, ..FlagTolerance::strict() },
    };

    #[test]
    fn numeric_dash_single_digit() {
        assert!(check(&toks(&["head", "-5"]), &NUMERIC_DASH_POLICY));
    }

    #[test]
    fn numeric_dash_multi_digit() {
        assert!(check(&toks(&["head", "-20"]), &NUMERIC_DASH_POLICY));
    }

    #[test]
    fn numeric_dash_large_number() {
        assert!(check(&toks(&["head", "-1000"]), &NUMERIC_DASH_POLICY));
    }

    #[test]
    fn numeric_dash_with_file_arg() {
        assert!(check(&toks(&["head", "-20", "file.txt"]), &NUMERIC_DASH_POLICY));
    }

    #[test]
    fn numeric_dash_with_other_flags() {
        assert!(check(&toks(&["head", "-q", "-20", "file.txt"]), &NUMERIC_DASH_POLICY));
    }

    #[test]
    fn numeric_dash_zero() {
        assert!(check(&toks(&["head", "-0"]), &NUMERIC_DASH_POLICY));
    }

    #[test]
    fn numeric_dash_still_rejects_unknown_flags() {
        assert!(!check(&toks(&["head", "-x"]), &NUMERIC_DASH_POLICY));
    }

    #[test]
    fn numeric_dash_rejects_mixed_alpha_num() {
        assert!(!check(&toks(&["head", "-20x"]), &NUMERIC_DASH_POLICY));
    }

    #[test]
    fn numeric_dash_disabled_rejects_multi_digit() {
        assert!(!check(&toks(&["grep", "-20", "pattern"]), &TEST_POLICY));
    }

    static WORDS_POLICY: FlagPolicy = FlagPolicy {
        standalone: WordSet::flags(&["-a", "-f", "-i", "-ifd0"]),
        valued: WordSet::flags(&["-ext"]),
        bare: false,
        max_positional: None,
        tolerance: FlagTolerance { single_dash_words: true, ..FlagTolerance::strict() },
    };

    #[test]
    fn single_dash_words_never_split_a_word_into_letters() {
        assert!(!check(&toks(&["exiftool", "-if", "system(1)", "a.jpg"]), &WORDS_POLICY));
        assert!(!check(&toks(&["exiftool", "-fa", "a.jpg"]), &WORDS_POLICY));
        assert!(check(&toks(&["exiftool", "-fa", "a.jpg"]), &FlagPolicy { tolerance: FlagTolerance::strict(), ..WORDS_POLICY }));
    }

    #[test]
    fn single_dash_words_accept_listed_words_values_and_stdin() {
        assert!(check(&toks(&["exiftool", "-ifd0", "-a", "-ext", "jpg", "a.jpg"]), &WORDS_POLICY));
        assert!(check(&toks(&["exiftool", "-i", "-f", "-"]), &WORDS_POLICY));
    }

    #[test]
    fn single_dash_words_under_short_tolerance_count_unknowns_as_positionals() {
        let policy = FlagPolicy {
            max_positional: Some(1),
            tolerance: FlagTolerance {
                unknown: UnknownTolerance::Short,
                single_dash_words: true,
                numeric_dash: false,
                ..FlagTolerance::strict()
            },
            ..WORDS_POLICY
        };
        assert!(check(&toks(&["exiftool", "-if"]), &policy));
        assert!(!check(&toks(&["exiftool", "-if", "-zz"]), &policy));
    }

    #[test]
    fn looks_like_path_accepts_relative() {
        assert!(looks_like_path("./Tiltfile"));
        assert!(looks_like_path("path/to/file"));
    }

    #[test]
    fn looks_like_path_accepts_dotted() {
        assert!(looks_like_path("Tiltfile.dev"));
        assert!(looks_like_path("file.rb"));
    }

    #[test]
    fn looks_like_path_accepts_stdin_dash() {
        assert!(looks_like_path("-"));
    }

    #[test]
    fn looks_like_path_rejects_flag() {
        assert!(!looks_like_path("--help"));
        assert!(!looks_like_path("-x"));
    }

    #[test]
    fn looks_like_path_rejects_bare_word() {
        assert!(!looks_like_path("Tiltfile"));
        assert!(!looks_like_path("up"));
    }

    #[test]
    fn looks_like_path_rejects_empty() {
        assert!(!looks_like_path(""));
    }

    #[test]
    fn positional_shape_path_matches() {
        assert!(PositionalShape::Path.matches("./file.rb"));
        assert!(!PositionalShape::Path.matches("--flag"));
    }

    #[test]
    fn positional_shape_from_name() {
        assert_eq!(PositionalShape::from_name("path"), Some(PositionalShape::Path));
        assert_eq!(PositionalShape::from_name("nope"), None);
        assert_eq!(PositionalShape::from_name("local-path"), Some(PositionalShape::LocalPath));
    }

    proptest::proptest! {
        /// Every spelling kustomize reads as a git repository is refused as a local folder, and a
        /// folder spelled with plain words, anchored or not, is accepted.
        #[test]
        fn a_repository_address_is_never_a_local_path(
            host in proptest::string::string_regex("[a-z]{1,8}\\.(com|org|io)").unwrap(),
            parts in proptest::collection::vec(proptest::string::string_regex("[a-z][a-z0-9_-]{0,7}").unwrap(), 1..4),
            anchor in proptest::sample::select(vec!["", "./", "../", "~/", "/"]),
            form in proptest::sample::select(vec![
                "{h}/{p}", "https://{h}/{p}", "ssh://git@{h}/{p}", "git@{h}:{p}", "gh:{p}",
                "{h}/{p}?ref=v1", "{h}/{p}//sub", "local/{p}.git", "{p}/_git/x", "file:///{p}",
            ]),
        ) {
            let path = parts.join("/");
            let remote = form.replace("{h}", &host).replace("{p}", &path);
            proptest::prop_assert!(!is_local_path(&remote), "{}", remote);
            let local = format!("{anchor}{path}");
            proptest::prop_assert!(is_local_path(&local), "{}", local);
        }
    }

    #[test]
    fn a_vec_of_flags_answers_short_lookups_as_its_slice_does() {
        let lists: [&[&str]; 4] = [&[], &["-x", "--long", "-y"], &["--x", "-", "-xy"], &["id", "if", "-i"]];
        for list in lists {
            let flags: Vec<String> = list.iter().map(|s| (*s).to_string()).collect();
            for byte in 0..=u8::MAX {
                let expected = list.iter().any(|f| f.len() == 2 && f.as_bytes()[0] == b'-' && f.as_bytes()[1] == byte);
                assert_eq!(flags.contains_short(byte), expected, "{list:?} byte {byte}");
                assert_eq!(flags.as_slice().contains_short(byte), expected, "{list:?} byte {byte}");
            }
        }
    }

    #[test]
    fn an_opaque_probe_is_consumed_as_a_flag_value_where_other_options_are_not() {
        let next = |w: &str| consumes_next_value(Some(&Token::from_test(w)));
        assert!(next(crate::cst::opaque::FLAG_PROBE));
        assert!(next(crate::cst::opaque::SHORT_PROBE));
        assert!(!next("--require=evil.js"));
        assert!(!next("-%x"));
        assert!(next("-5"));
        assert!(next("-"));
        assert!(!consumes_next_value(None));
    }

    fn described(standalone: &'static [&'static str], valued: &'static [&'static str], bare: bool, tolerance: FlagTolerance) -> String {
        FlagPolicy { standalone: WordSet::flags(standalone), valued: WordSet::flags(valued), bare, max_positional: None, tolerance }
            .describe()
    }

    #[test]
    fn describe_lists_each_flag_group_on_its_own_line() {
        assert_eq!(
            described(&["--all"], &["--max"], true, FlagTolerance::strict()),
            "- Allowed standalone flags: --all\n- Allowed valued flags: --max\n- Bare invocation allowed"
        );
    }

    #[test]
    fn describe_names_every_flag_of_a_group() {
        let text = described(&["--all", "-a"], &[], false, FlagTolerance::strict());
        assert!(text.starts_with("- Allowed standalone flags: "));
        assert!(text.contains("--all") && text.contains("-a"));
        assert!(!text.contains("valued"));
    }

    #[test]
    fn describe_an_empty_strict_policy_says_positional_only() {
        assert_eq!(described(&[], &[], false, FlagTolerance::strict()), "- Positional arguments only");
    }

    #[test]
    fn describe_an_empty_bare_policy_says_bare_only() {
        assert_eq!(described(&[], &[], true, FlagTolerance::strict()), "- Bare invocation allowed");
    }

    #[test]
    fn describe_reports_tolerances() {
        let lenient =
            FlagTolerance { unknown: UnknownTolerance::Short, numeric_dash: true, single_dash_words: false, ..FlagTolerance::strict() };
        assert_eq!(
            described(&[], &[], false, lenient),
            "- Hyphen-prefixed positional arguments accepted\n- Numeric shorthand accepted (e.g. -20 for -n 20)"
        );
        let numeric_only = FlagTolerance { numeric_dash: true, ..FlagTolerance::strict() };
        assert_eq!(described(&[], &[], false, numeric_only), "- Numeric shorthand accepted (e.g. -20 for -n 20)");
    }

    #[test]
    fn describe_of_the_shared_test_policy_names_its_flags() {
        let text = TEST_POLICY.describe();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("- Allowed standalone flags: ") && lines[0].contains("--recursive"));
        assert!(lines[1].starts_with("- Allowed valued flags: ") && lines[1].contains("--max-count"));
    }
}
