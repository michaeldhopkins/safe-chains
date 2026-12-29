use std::collections::HashSet;
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ProgramWord(String);

impl ProgramWord {
    pub(crate) fn of(word: &str) -> Self {
        let trimmed = word.trim_end_matches('/');
        if trimmed.starts_with('@') {
            let folded_scoped = trimmed.to_ascii_lowercase();
            let stripped_scoped = strip_exe(&folded_scoped);
            if is_known_exact(stripped_scoped) {
                return Self(stripped_scoped.to_string());
            }
        }
        let base = trimmed.rsplit('/').next().unwrap_or(trimmed);
        let folded = base.to_ascii_lowercase();
        let stripped = strip_exe(&folded);
        if let Some(stem) = strip_version_ending(stripped)
            && is_known_exact(stem)
        {
            return Self(stem.to_string());
        }
        if let Some(stem) = strip_dot_version(stripped) {
            return Self(stem.to_string());
        }
        Self(stripped.to_string())
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

pub(crate) fn is_builtin_exact(lower: &str) -> bool {
    crate::registry::lookup::is_indexed_lower(lower) || crate::handlers::has_builtin_handler(lower)
}

pub(crate) fn runner_commands_set() -> &'static HashSet<&'static str> {
    static RUNNERS: OnceLock<HashSet<&'static str>> = OnceLock::new();
    RUNNERS.get_or_init(|| {
        crate::explain_fix::gate::SHELLS_AND_INTERPRETERS
            .iter()
            .copied()
            .chain(crate::explain_fix::gate::EXTRA_COMMAND_RUNNERS.iter().copied())
            .chain(crate::explain_fix::gate::OPAQUE_COMMAND_RUNNERS.iter().copied())
            .chain(crate::handlers::wrapper_handler_names())
            .chain(crate::registry::lookup::wrapper_command_names().iter().copied())
            .collect()
    })
}

pub(crate) fn all_runner_commands() -> &'static [&'static str] {
    static LIST: OnceLock<Vec<&'static str>> = OnceLock::new();
    LIST.get_or_init(|| {
        let mut names: Vec<&'static str> = runner_commands_set().iter().copied().collect();
        names.sort_unstable();
        names
    })
}

pub(crate) fn is_runner_exact(lower: &str) -> bool {
    runner_commands_set().contains(lower)
}

fn is_known_exact(lower: &str) -> bool {
    is_builtin_exact(lower)
        || lower == "safe-chains"
        || crate::userconfig::agent_commands().contains(&lower)
        || crate::userconfig::elevation_commands().contains(&lower)
        || is_runner_exact(lower)
}

fn strip_exe(s: &str) -> &str {
    s.strip_suffix(".exe").filter(|stem| !stem.is_empty()).unwrap_or(s)
}

fn strip_version_ending(s: &str) -> Option<&str> {
    let bytes = s.as_bytes();
    if bytes.is_empty() || !bytes[bytes.len() - 1].is_ascii_digit() {
        return None;
    }
    let mut i = bytes.len();
    while i > 0 {
        while i > 0 && bytes[i - 1].is_ascii_digit() {
            i -= 1;
        }
        if i > 1 && bytes[i - 1] == b'.' && bytes[i - 2].is_ascii_digit() {
            i -= 1;
        } else {
            break;
        }
    }
    (i > 0 && bytes[i - 1].is_ascii_lowercase()).then_some(&s[..i])
}

fn strip_dot_version(s: &str) -> Option<&str> {
    let mut cur = s;
    while let Some((head, tail)) = cur.rsplit_once('.') {
        if tail.is_empty() || !tail.bytes().all(|b| b.is_ascii_digit()) {
            break;
        }
        if is_known_exact(head) {
            return Some(head);
        }
        cur = head;
    }
    None
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn examples_reduce_as_specified() {
        for (input, expected) in [
            ("python3.12", "python"),
            ("/usr/bin/Python3.12", "python"),
            ("python3", "python"),
            ("bash5", "bash"),
            ("/opt/homebrew/bin/BASH5", "bash"),
            ("tclsh8.6", "tclsh"),
            ("node20", "node"),
            ("GIT", "git"),
            ("/usr/bin/git", "git"),
            ("git2.45", "git"),
            ("php-fpm", "php-fpm"),
            ("g++-14", "g++-14"),
            ("gcc-14", "gcc-14"),
            ("run0", "run0"),
            ("base64", "base64"),
            ("bzip2", "bzip2"),
            ("sqlite3", "sqlite3"),
            ("sqlite3.45", "sqlite3"),
            ("mytool2", "mytool2"),
            ("mytool2.1", "mytool2.1"),
            ("@BIOMEJS/BIOME", "@biomejs/biome"),
            ("@evil/sudo", "sudo"),
            ("sudo.exe", "sudo"),
            ("GIT.EXE", "git"),
            ("python3.12.exe", "python"),
            ("Python3.12.EXE", "python"),
            ("bash5.ExE", "bash"),
            ("safe-chains.exe", "safe-chains"),
            ("claude.exe", "claude"),
            (".", "."),
            ("pnpx", "pnpx"),
            ("uvx", "uvx"),
            ("dlx", "dlx"),
        ] {
            assert_eq!(ProgramWord::of(input).as_str(), expected, "input={input}");
        }
        assert!(is_runner_exact("."));
        assert!(is_runner_exact("pnpx"));
        assert!(is_runner_exact("uvx"));
        assert!(is_runner_exact("dlx"));
    }

    #[test]
    fn every_entry_point_uses_program_word_not_raw_comparisons() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let files = [
            "src/registry/entries.rs", "src/registry/hard_limits.rs", "src/registry/project_scan.rs", "src/registry/custom.rs",
            "src/userconfig/guard.rs", "src/userconfig/edit.rs", "src/userconfig/project.rs", "src/userconfig/list.rs", "src/suggest.rs",
            "src/suggest_cli.rs", "src/trust_cli.rs", "src/explain_fix.rs",
        ];
        for rel in files {
            let text = std::fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"));
            let prod = text.split("#[cfg(test)]").next().unwrap_or(&text);
            assert!(!prod.contains("fn basename_lower("), "{rel} defines raw basename_lower");
            assert!(!prod.contains("fn program("), "{rel} defines raw program()");
            assert!(!prod.contains("fn known_names("), "{rel} defines duplicate known_names()");
            assert!(!prod.contains("SHELLS_AND_INTERPRETERS.contains"), "{rel} checks SHELLS_AND_INTERPRETERS raw");
            assert!(!prod.contains("AGENT_COMMANDS.contains"), "{rel} checks AGENT_COMMANDS raw");
            assert!(!prod.contains("ELEVATION_COMMANDS.contains"), "{rel} checks ELEVATION_COMMANDS raw");
        }
    }

    proptest! {
        #[test]
        fn path_case_and_version_reduce_known_programs_identically(
            base in prop::sample::select(&[
                "python", "bash", "tclsh", "node", "ruby", "perl", "php", "lua",
                "git", "cat", "sudo", "env", "xargs", "timeout", "watch", "builtin", "claude", "safe-chains",
                "pnpx", "uvx", "dlx",
            ][..]),
            prefix in prop::sample::select(&["", "/usr/bin/", "/usr/local/bin/", "./bin/"][..]),
            version in prop::sample::select(&["", "2", "3", "5", "20", "3.12", "8.6", "5.38.1"][..]),
            exe in prop::sample::select(&["", ".exe", ".EXE", ".Exe"][..]),
            upper in any::<bool>(),
            slash in any::<bool>(),
        ) {
            let mut spelled = format!("{base}{version}{exe}");
            if upper {
                spelled = spelled.to_ascii_uppercase();
            }
            let raw = format!("{prefix}{spelled}{}", if slash { "/" } else { "" });
            let reduced = ProgramWord::of(&raw);
            prop_assert_eq!(reduced.as_str(), base, "raw={}", raw);
            prop_assert_eq!(ProgramWord::of(reduced.as_str()), reduced);
        }

        #[test]
        fn hyphenated_suffixes_never_collapse_into_known_programs(
            base in prop::sample::select(&["php", "python", "bash", "git", "g++", "gcc", "node", "sudo", "env"][..]),
            tail in prop_oneof!("[a-z]{2,6}", "[0-9]{1,3}"),
        ) {
            let word = format!("{base}-{tail}");
            let reduced = ProgramWord::of(&word);
            prop_assert_eq!(reduced.as_str(), word.as_str());
        }

        #[test]
        fn unknown_names_keep_their_folded_basename_and_digits(
            stem in "zz[a-z]{3,8}",
            version in prop::sample::select(&["", "2", "14", "2.1"][..]),
            prefix in prop::sample::select(&["", "/opt/acme/", "./scripts/"][..]),
            upper in any::<bool>(),
        ) {
            let expected = format!("{stem}{version}");
            let spelled = if upper { expected.to_ascii_uppercase() } else { expected.clone() };
            let raw = format!("{prefix}{spelled}");
            let reduced = ProgramWord::of(&raw);
            prop_assert_eq!(reduced.as_str(), expected.as_str(), "raw={}", raw);
            prop_assert_eq!(ProgramWord::of(reduced.as_str()), reduced);
        }
    }
}
