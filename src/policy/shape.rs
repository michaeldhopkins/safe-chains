//! Positional shapes a fallback or sub grammar can require, and the path tests they use.
//! Out of `policy.rs`.

use super::package::is_debian_package_operand;

/// Predicate over a positional token of a fallback or sub grammar.
/// Lets a TOML-declared grammar say "the first positional must look
/// like a path" without the handler hardcoding the test. `DebianPackage`
/// is the exception that applies to every operand, not only the first.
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
    /// A Debian package operand: a package name of lowercase letters, digits, `+`, `-`, and `.`
    /// (at least two characters, starting with a letter or digit), optionally `:` plus an
    /// architecture, then at most one of `=` plus a version or `/` plus a release. An apt pattern
    /// (`~i`, `?installed`) is the same kind of operand where the pattern is matched against the
    /// cache and never opened as a file.
    DebianPackage,
}

impl PositionalShape {
    pub fn matches(self, token: &str) -> bool {
        match self {
            Self::Path => looks_like_path(token),
            Self::GoPackage => is_go_local_package(token),
            Self::ToolchainName => crate::envvars::is_toolchain_name(token),
            Self::LocalPath => is_local_path(token),
            Self::DebianPackage => is_debian_package_operand(token),
        }
    }

    /// `DebianPackage` applies to every operand. The other shapes apply to the first only.
    pub fn checks_every_positional(self) -> bool {
        matches!(self, Self::DebianPackage)
    }

    /// One line for the command reference, stating what the shape accepts.
    pub fn doc_sentence(self) -> &'static str {
        match self {
            Self::Path => "First positional must look like a path (contains `/`, `.`, or is `-` for stdin)",
            Self::GoPackage => "First positional must be a local package path (`.`, `./…`, `/…`, or a `*.go` file)",
            Self::ToolchainName => "First positional must be a toolchain name (letters, digits, `.`, `_`, `-`)",
            Self::LocalPath => "First positional must be a local folder, not a repository address",
            Self::DebianPackage => {
                "Each package operand is a Debian package name (lowercase letters, digits, +, -, and ., at least two characters, starting with a letter or digit), optionally followed by :arch, =version, or /release. An apt pattern such as ~i or ?installed is also accepted"
            }
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "path" => Some(Self::Path),
            "go-package" => Some(Self::GoPackage),
            "toolchain-name" => Some(Self::ToolchainName),
            "local-path" => Some(Self::LocalPath),
            "debian-package" => Some(Self::DebianPackage),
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
        assert_eq!(PositionalShape::from_name("debian-package"), Some(PositionalShape::DebianPackage));
    }

    #[test]
    fn a_debian_package_operand_is_a_name_with_one_selector_or_an_apt_pattern() {
        for operand in [
            "bash", "g++", "c++", "libstdc++6", "libfoo.so", "bash:amd64", "bash:linux-any", "src:bash", "bash=1.2.3-1", "bash=2:1.0~rc1",
            "bash=installed", "bash/stable", "bash:amd64/bookworm-security", "~i", "~M", "~nfoo", "~n(.*)", "?installed", "?name(bash)",
            "?name(.*)", "?and(~i,~nfoo)", "?and(~i, ~nfoo)", "~i|~M", "!(~i)", "(~i)",
        ] {
            assert!(PositionalShape::DebianPackage.matches(operand), "{operand} is a package operand");
        }
        for operand in [
            "", "a", "Bash", "./x.deb", "./x.ddeb", "./x.changes", "./x.deb/stable", "/tmp/x.deb", "~/.ssh/id_ed25519", "~/", "~.", "~..",
            "*.deb", "foo?.deb", "bash/../../etc/passwd", "bash=../etc/passwd", "bash/stable=1.0", "bash=", "bash/", "bash:",
            "?not-a-term", "~", "?",
        ] {
            assert!(!PositionalShape::DebianPackage.matches(operand), "{operand} is not a package operand");
        }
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
}
