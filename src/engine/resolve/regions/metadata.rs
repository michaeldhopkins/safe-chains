//! The write-frozen metadata directories (`.git`, `.jj`, `.hg`, `.sl`, `.envrc`) win over any
//! admit that would otherwise outrank them by specificity.
//!
//! A segment is the least specific matcher, so `/tmp/` out-ranked `.jj` and a write to
//! `/tmp/r/.jj/repo/config.toml` came out as scratch. The VCS reads that config on its next
//! command against that repository wherever the repository lives, so where the directory sits
//! does not make planting it any less an execution. The same holds for a glob that the shell
//! expands onto one of these names (`.j?/repo/config.toml`).

use super::{Matcher, REGIONS, Role, current_os};
use crate::engine::facet::LocalLocus;

const HOOKS_CONFIG_ROLE: Role = Role {
    read_locus: LocalLocus::WorktreeTrusted,
    write_locus: LocalLocus::WorktreeTrusted,
    rebind_locus: LocalLocus::WorktreeTrusted,
    reads_secret: false,
    frozen: super::Frozen::Nothing,
};

const HOOKS_ROOTS: [(&str, bool); 4] = [(".agents", true), (".agent", true), ("_agents", false), ("_agent", false)];

pub(crate) fn is_hooks_root_component(component: &str) -> bool {
    let fold = current_os() == "macos";
    HOOKS_ROOTS.iter().any(|(root, allow_glob)| {
        if *allow_glob {
            component_may_name(component, root, fold)
        } else if fold {
            component.eq_ignore_ascii_case(root)
                || super::unicode_spelling::wildcard_component(component).is_some_and(|pat| non_ascii_may_match(&pat, root))
        } else {
            component == *root
        }
    })
}

/// A hooks config, or the folder that holds one: whatever puts a tree there (`cp -R`, `mv`,
/// `git worktree add`) supplies the `hooks.json` with it.
pub(super) fn matches_hooks_config(path: &str, fold: bool) -> bool {
    let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty() && *s != ".").collect();
    parts.windows(2).any(|pair| {
        is_hooks_root_component(pair[0]) && (component_may_name(pair[1], "hooks.json", fold) || glob_names_protected(pair[1], "hooks.json"))
    }) || parts.last().is_some_and(|last| is_hooks_root_component(last))
}

fn is_only_home_claude(path: &str, fold: bool) -> bool {
    super::home_spelling::shield_spellings(path).into_iter().any(|spelled| {
        spelled.strip_prefix("~/").is_some_and(|rest| {
            let mut comps = rest.split('/');
            let first_is_claude = comps.next().is_some_and(|c| component_may_name(c, ".claude", fold));
            first_is_claude && !comps.any(|c| component_may_name(c, ".claude", fold))
        })
    })
}

pub(super) fn frozen_metadata_wins(path: &str, role: Role) -> Role {
    let fold = current_os() == "macos";
    let frozen = REGIONS
        .nodes
        .iter()
        .filter(|n| n.applies_here() && n.role.write_locus == LocalLocus::WorktreeTrusted)
        .find(|n| {
            let Matcher::Segment(seg) = &n.matcher else { return false };
            path.split('/').any(|c| component_may_name(c, seg, n.fold && fold))
        });
    if let Some(node) = frozen
        && node.role.write_locus > role.write_locus
    {
        return node.role;
    }
    let nested_claude = !is_only_home_claude(path, fold) && path.split('/').any(|c| component_may_name(c, ".claude", fold));
    if (matches_hooks_config(path, fold) || nested_claude) && HOOKS_CONFIG_ROLE.write_locus > role.write_locus {
        return HOOKS_CONFIG_ROLE;
    }
    role
}

/// The write-frozen names that apply on this system, as the region table spells them.
pub(crate) fn frozen_names() -> Vec<&'static str> {
    REGIONS
        .nodes
        .iter()
        .filter(|n| n.applies_here() && n.role.write_locus == LocalLocus::WorktreeTrusted)
        .filter_map(|n| match &n.matcher {
            Matcher::Segment(seg) => Some(seg.as_str()),
            _ => None,
        })
        .collect()
}

/// Whether `component` could open the folder `name`: a glob that may match a dot-name, a spelling
/// outside ASCII that may fold to it (`unicode_spelling`), or the name itself, in any case when
/// `fold`.
pub(crate) fn component_may_name(component: &str, name: &str, fold: bool) -> bool {
    if let Some(pattern) = super::unicode_spelling::wildcard_component(component) {
        return non_ascii_may_match(&pattern, name);
    }
    if name.starts_with('.') && glob_names_protected(component, name) {
        return true;
    }
    if fold { component.eq_ignore_ascii_case(name) } else { component == name }
}

/// Whether an ASCII shell glob `pattern` could expand onto `protected`.
pub(crate) fn glob_names_protected(pattern: &str, protected: &str) -> bool {
    pattern.contains(['*', '?', '[']) && glob_may_match(pattern, protected)
}

/// Whether a shell pattern could expand onto a path that a write must ask about, whatever is there
/// now: a write-frozen folder, an agent hooks config or an OpenCode config.
pub(crate) fn pattern_may_name_protected(pattern: &str) -> bool {
    let fold = current_os() == "macos";
    pattern.split('/').any(|component| {
        crate::engine::resolve::frozen_reach::is_protected_child(component)
            || is_hooks_root_component(component)
            || [".opencode", "opencode.json", "opencode.jsonc"]
                .iter()
                .any(|name| component_may_name(component, name, fold) || glob_names_protected(component, name))
    }) || matches_hooks_config(pattern, fold)
}

/// [`component_may_name`] for a folder name that may itself be outside ASCII, so either side can be
/// the folded spelling of the other.
pub(crate) fn could_be_the_component(spelled: &str, protected: &str, fold: bool) -> bool {
    if !fold {
        return component_may_name(spelled, protected, fold);
    }
    let (spelled, protected) = (super::unicode_spelling::nfc(spelled), super::unicode_spelling::nfc(protected));
    spelled.to_lowercase() == protected.to_lowercase()
        || component_may_name(&spelled, &protected, fold)
        || (!protected.is_ascii() && component_may_name(&protected, &spelled, fold))
}

pub(super) fn non_ascii_may_match(pattern: &str, name: &str) -> bool {
    glob_may_match(pattern, name) && (name.starts_with('.') || non_ascii_has_ascii_stem(pattern))
}

fn non_ascii_has_ascii_stem(pattern: &str) -> bool {
    let stem = pattern.split('.').next().unwrap_or(pattern);
    collapse_brackets(stem).into_iter().filter(|c| c.is_ascii_alphanumeric()).count() >= 2
}

pub(crate) fn glob_may_match(pattern: &str, name: &str) -> bool {
    if name.starts_with('.') && !pattern.starts_with('.') && !crate::cst::opaque::glob::dot_names_matched() {
        return false;
    }
    let pattern = collapse_brackets(&pattern.to_ascii_lowercase());
    let name: Vec<char> = name.to_ascii_lowercase().chars().collect();
    wildcard_match(&pattern, &name)
}

fn collapse_brackets(pattern: &str) -> Vec<char> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = Vec::with_capacity(chars.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '[' {
            let body = i + 1 + usize::from(matches!(chars.get(i + 1), Some('!' | '^')));
            let close = chars.iter().skip(body + 1).position(|c| *c == ']').map(|p| p + body + 1);
            if let Some(close) = close {
                out.push('?');
                i = close + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn wildcard_match(p: &[char], n: &[char]) -> bool {
    let (mut pi, mut ni, mut star, mut mark) = (0, 0, None, 0);
    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ni;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|c| *c == '*')
}

#[cfg(test)]
mod tests {
    use super::super::classify_text;
    use super::*;
    use proptest::prelude::*;

    const FROZEN: [&str; 5] = [".git", ".jj", ".hg", ".sl", ".envrc"];

    #[test]
    fn metadata_under_temp_is_write_frozen() {
        for dir in [".git", ".jj", ".hg", ".sl"] {
            for base in ["/tmp/r", "/var/tmp/r", "/private/tmp/r", "/tmp"] {
                let path = format!("{base}/{dir}/config");
                assert_eq!(classify_text(&path).write_locus, LocalLocus::WorktreeTrusted, "{path}");
                assert!(classify_text(&path).read_locus <= LocalLocus::WorktreeTrusted, "{path} stays readable");
            }
        }
        assert_eq!(classify_text("/tmp/r/.envrc").write_locus, LocalLocus::WorktreeTrusted);
        assert!(classify_text("/tmp/r/src/a.rs").write_locus < LocalLocus::Worktree);
    }

    #[test]
    fn agy_hooks_configs_are_write_frozen_without_widening_workspace_agents_dirs() {
        for path in [
            ".agents/hooks.json", ".agent/hooks.json", "_agents/hooks.json", "_agent/hooks.json", ".a*/hooks.json", ".agents/hook*.json",
            "/tmp/r/.agents/hooks.json", ".agents/./hooks.json",
        ] {
            assert_eq!(classify_text(path).write_locus, LocalLocus::WorktreeTrusted, "{path}");
        }
        // Case folds only on macOS. `.AGENTS` is `.agents` there and a different directory on Linux.
        super::super::with_os("macos", || {
            assert_eq!(classify_text(".AGENTS/hooks.json").write_locus, LocalLocus::WorktreeTrusted, ".AGENTS/hooks.json");
        });
        super::super::with_os("linux", || {
            assert_ne!(classify_text(".AGENTS/hooks.json").write_locus, LocalLocus::WorktreeTrusted, ".AGENTS/hooks.json");
        });
        super::super::with_os("macos", || {
            for path in [
                ".agent\u{17F}/hooks.json", ".\u{FF41}gents/hooks.json", "_agent\u{17F}/hooks.json", "_\u{FF41}gents/hooks.json",
                "_\u{FF41}gent/hooks.json", ".agents/hook\u{17F}.json", ".agents/hooks.j\u{17F}on",
            ] {
                assert_eq!(classify_text(path).write_locus, LocalLocus::WorktreeTrusted, "macos unicode: {path}");
            }
        });
        for path in
            ["~/work/.agents/agent-1", "src/.agents/notes.txt", "target/*", "*/config", "*/hooks.json", "docs/r\u{E9}sum\u{E9}/notes.txt"]
        {
            assert_ne!(classify_text(path).write_locus, LocalLocus::WorktreeTrusted, "{path}");
        }
    }

    #[test]
    fn a_stricter_region_keeps_its_own_answer() {
        let shielded = classify_text("/root/.ssh/.git/config");
        assert!(shielded.reads_secret && shielded.write_locus > LocalLocus::WorktreeTrusted);
    }

    #[test]
    fn globs_that_could_expand_onto_metadata_are_frozen() {
        for path in [
            ".j?/repo/config.toml", ".[j]j/repo/config.toml", ".gi[t]/hooks/pre-commit", ".en?rc", ".*/config", "/tmp/r/.g*/config",
            ".[!x]it/config",
        ] {
            assert_eq!(classify_text(path).write_locus, LocalLocus::WorktreeTrusted, "{path}");
        }
    }

    #[test]
    fn globs_the_shell_cannot_expand_onto_a_dot_name_stay_ordinary() {
        for path in ["target/*", "src/*.rs", "*/config", "build/?", "x[.]git/config", ".gx?/config"] {
            assert_eq!(classify_text(path).write_locus, LocalLocus::Worktree, "{path}");
        }
    }

    #[test]
    fn brackets_collapse_to_one_character() {
        assert_eq!(collapse_brackets(".gi[tx]"), ".gi?".chars().collect::<Vec<_>>());
        assert_eq!(collapse_brackets("[!a]b"), "?b".chars().collect::<Vec<_>>());
        assert_eq!(collapse_brackets("a[]]b"), "a?b".chars().collect::<Vec<_>>());
        assert_eq!(collapse_brackets("a[b"), "a[b".chars().collect::<Vec<_>>());
    }

    proptest! {
        #[test]
        fn a_pattern_masking_any_letters_of_a_frozen_name_matches_it(
            which in 0..FROZEN.len(),
            mask in proptest::collection::vec(0u8..4, 8),
        ) {
            let name = FROZEN[which];
            let pattern: String = name
                .chars()
                .enumerate()
                .map(|(i, c)| match (i, mask[i % mask.len()]) {
                    (0, _) | (_, 0) => c.to_string(),
                    (_, 1) => "?".to_string(),
                    (_, 2) => format!("[{c}]"),
                    _ => "*".to_string(),
                })
                .collect();
            prop_assert!(component_may_name(&pattern, name, false), "{} should match {}", pattern, name);
        }

        #[test]
        fn a_literal_component_matches_only_itself(component in "[a-z.]{1,6}", which in 0..FROZEN.len()) {
            let name = FROZEN[which];
            prop_assert_eq!(component_may_name(&component, name, false), component == name);
        }

        #[test]
        fn any_shell_glob_matching_a_protected_name_makes_a_write_ask(
            which in 0usize..10,
            mask in proptest::collection::vec(0u8..5, 16),
            verb in 0usize..4,
        ) {
            let names = [
                ("hooks.json", Some(".agents")),
                ("hooks.json", Some("_agents")),
                ("opencode.json", None),
                ("opencode.jsonc", None),
                (".git", None),
                (".jj", None),
                (".hg", None),
                (".sl", None),
                (".envrc", None),
                (".opencode", None),
            ];
            let (name, parent) = names[which];
            let pattern: String = name
                .chars()
                .enumerate()
                .map(|(i, c)| match (i, mask[i % mask.len()]) {
                    (0, _) if name.starts_with('.') => c.to_string(),
                    (_, 0) => c.to_string(),
                    (_, 1) => "?".to_string(),
                    (_, 2) => format!("[{c}]"),
                    (_, 3) => "*".to_string(),
                    _ => format!("[!{}]", if c == 'z' { 'a' } else { 'z' }),
                })
                .collect();
            let shell_matched = (!name.starts_with('.') || pattern.starts_with('.'))
                && crate::cst::opaque::glob::matches(pattern.as_bytes(), name.as_bytes()) == Some(true);
            prop_assume!(shell_matched);

            let tmp = tempfile::tempdir().expect("tempdir");
            let proj = tmp.path().canonicalize().expect("canon").join("projects/app");
            std::fs::create_dir_all(&proj).expect("mkdir proj");
            // The protected name exists. A glob that matches nothing protected may still expand to
            // `..`, which is a writable folder when the project is under a temporary root.
            match (parent, name) {
                (Some(dir), _) => {
                    std::fs::create_dir_all(proj.join(dir)).expect("mkdir hooks root");
                }
                (None, "opencode.json" | "opencode.jsonc" | ".envrc") => {
                    std::fs::write(proj.join(name), "{}").expect("write config");
                }
                (None, _) => std::fs::create_dir_all(proj.join(name)).expect("mkdir protected"),
            }
            let proj_str = proj.to_str().expect("utf8").to_string();
            let _ctx = crate::pathctx::enter(crate::pathctx::PathCtx::new(
                Some(proj_str.clone()),
                crate::pathctx::Root::Known(proj_str),
                None,
            ));

            let target = match parent {
                Some(dir) => format!("{dir}/{pattern}"),
                None => pattern.clone(),
            };
            prop_assert!(
                crate::engine::resolve::locus::write_locus(&target) >= LocalLocus::WorktreeTrusted,
                "`{target}` matched `{name}` as a shell glob but write_locus stayed below WorktreeTrusted"
            );
            let cmd = match verb {
                0 => format!("cp a.json {target}"),
                1 => format!("sed -i s/a/b/ {target}"),
                2 => format!("tee {target}"),
                _ => format!("echo x > {target}"),
            };
            prop_assert!(!crate::is_safe_command(&cmd), "`{cmd}` matched `{name}` as a shell glob but was allowed");
        }
    }

    /// `.*?` also matches `..`, which under a temporary root is a folder a write may enter.
    #[test]
    fn a_dot_glob_reaching_both_a_protected_folder_and_the_parent_asks() {
        let tmp = tempfile::tempdir_in("/tmp").expect("tempdir");
        let proj = tmp.path().canonicalize().expect("canon").join("projects/app");
        std::fs::create_dir_all(proj.join(".jj")).expect("mkdir");
        let proj = proj.to_str().expect("utf8").to_string();
        let _ctx = crate::pathctx::enter(crate::pathctx::PathCtx::new(Some(proj.clone()), crate::pathctx::Root::Known(proj), None));
        for command in ["cp a.json .*?", "tee .*?", "sed -i s/a/b/ .*?", "echo x > .*?"] {
            assert!(!crate::is_safe_command(command), "{command}");
        }
    }

    /// Off macOS the plain hooks names match only themselves. A case fold is the other branch;
    /// this one is the exact compare, so a directory that merely shares some of the letters
    /// (`notes`, `_agentsX`) stays an ordinary worktree file.
    #[test]
    fn linux_hooks_roots_are_only_the_plain_names() {
        super::super::with_os("linux", || {
            for (path, frozen) in [
                ("_agents/hooks.json", true),
                ("_agent/hooks.json", true),
                (".agents/hooks.json", true),
                ("notes/hooks.json", false),
                ("_agentsX/hooks.json", false),
                ("agents/hooks.json", false),
            ] {
                let got = classify_text(path).write_locus == LocalLocus::WorktreeTrusted;
                assert_eq!(got, frozen, "{path}");
            }
        });
    }

    /// `.git` freezes a write only when the path's own write is weaker. An equal write keeps the
    /// other faces (a secret read, a stricter rebind): the metadata role must not overwrite them.
    #[test]
    fn a_metadata_directory_replaces_only_a_weaker_write() {
        let path = "repo/.git/config";
        let equal = Role {
            read_locus: LocalLocus::Machine,
            write_locus: LocalLocus::WorktreeTrusted,
            rebind_locus: LocalLocus::SystemIntegrity,
            reads_secret: true,
            frozen: super::super::Frozen::Write,
        };
        let kept = frozen_metadata_wins(path, equal);
        assert!(kept.reads_secret, "an equal write keeps the secret face");
        assert_eq!(kept.read_locus, LocalLocus::Machine);
        assert_eq!(kept.rebind_locus, LocalLocus::SystemIntegrity);
        assert_eq!(kept.write_locus, LocalLocus::WorktreeTrusted);
        assert!(matches!(kept.frozen, super::super::Frozen::Write));

        let weaker = Role { write_locus: LocalLocus::Worktree, reads_secret: true, ..equal };
        let replaced = frozen_metadata_wins(path, weaker);
        assert!(!replaced.reads_secret);
        assert_eq!(replaced.write_locus, LocalLocus::WorktreeTrusted);
        assert_eq!(replaced.read_locus, LocalLocus::WorktreeTrusted);

        let stricter = Role { write_locus: LocalLocus::SystemIntegrity, ..equal };
        let own = frozen_metadata_wins(path, stricter);
        assert!(own.reads_secret);
        assert_eq!(own.write_locus, LocalLocus::SystemIntegrity);
    }

    /// `.` and an empty segment are not names. Dropping both is what keeps
    /// `.agents/./hooks.json` and `.agents//hooks.json` the hooks config, so a weaker write is
    /// still replaced. `classify_text` collapses those spellings before it calls here, which is
    /// why a path fed through `classify_text` never exercises this filter.
    #[test]
    fn a_dot_or_empty_segment_still_freezes_a_hooks_config() {
        let weaker = Role {
            read_locus: LocalLocus::Worktree,
            write_locus: LocalLocus::Worktree,
            rebind_locus: LocalLocus::Worktree,
            reads_secret: true,
            frozen: super::super::Frozen::Write,
        };
        for path in [".agents/./hooks.json", ".agents//hooks.json", "/.agents/./hooks.json"] {
            let won = frozen_metadata_wins(path, weaker);
            assert!(!won.reads_secret, "{path}");
            assert_eq!(won.write_locus, LocalLocus::WorktreeTrusted, "{path}");
            assert_eq!(won.read_locus, LocalLocus::WorktreeTrusted, "{path}");
        }
    }

    /// The hooks config freezes a write only when that write is weaker. An equal write keeps the
    /// incoming faces: the hooks role would drop a secret read, a stricter rebind, and a freeze.
    /// A `.git` path returns on the metadata node and never reaches this comparison, and
    /// `classify_text` always arrives with a weaker worktree write, so both miss the equal case.
    #[test]
    fn a_hooks_config_replaces_only_a_weaker_write() {
        let path = ".agents/hooks.json";
        let equal = Role {
            read_locus: LocalLocus::Machine,
            write_locus: LocalLocus::WorktreeTrusted,
            rebind_locus: LocalLocus::SystemIntegrity,
            reads_secret: true,
            frozen: super::super::Frozen::Write,
        };
        let kept = frozen_metadata_wins(path, equal);
        assert!(kept.reads_secret, "an equal write keeps the secret face");
        assert_eq!(kept.read_locus, LocalLocus::Machine);
        assert_eq!(kept.rebind_locus, LocalLocus::SystemIntegrity);
        assert_eq!(kept.write_locus, LocalLocus::WorktreeTrusted);
        assert!(matches!(kept.frozen, super::super::Frozen::Write));

        let weaker = Role { write_locus: LocalLocus::Worktree, reads_secret: true, ..equal };
        let replaced = frozen_metadata_wins(path, weaker);
        assert!(!replaced.reads_secret);
        assert_eq!(replaced.write_locus, LocalLocus::WorktreeTrusted);
        assert_eq!(replaced.read_locus, LocalLocus::WorktreeTrusted);

        let stricter = Role { write_locus: LocalLocus::SystemIntegrity, ..equal };
        let own = frozen_metadata_wins(path, stricter);
        assert!(own.reads_secret);
        assert_eq!(own.write_locus, LocalLocus::SystemIntegrity);
    }

    #[test]
    fn opencode_configs_and_plugin_dirs_are_write_frozen_everywhere_while_globs_stay_narrow() {
        for path in [
            "opencode.json", "opencode.jsonc", "sub/opencode.json", "sub/opencode.jsonc", "/tmp/r/opencode.json",
            "/tmp/r/sub/opencode.jsonc", ".opencode", ".opencode/plugins/p.js", ".opencode/plugin/p.ts",
            "packages/a/.opencode/plugins/p.js", "/tmp/r/.opencode/plugins/p.js", ".opencod?/plugins/p.js",
        ] {
            let role = classify_text(path);
            assert_eq!(role.write_locus, LocalLocus::WorktreeTrusted, "{path}");
            assert_eq!(role.rebind_locus, LocalLocus::WorktreeTrusted, "{path}");
            assert!(role.read_locus <= LocalLocus::WorktreeTrusted, "{path} stays readable");
        }
        super::super::with_os("macos", || {
            for path in
                ["OPENCODE.JSON", "Opencode.Jsonc", ".OPENCODE/plugins/p.js", "opencode.j\u{17F}on", ".\u{FF4F}pencode/plugins/p.js"]
            {
                assert_eq!(classify_text(path).write_locus, LocalLocus::WorktreeTrusted, "macos: {path}");
            }
        });
        for ordinary in ["target/*", "dist/*.json", "build/?", "other.json", "sub/config.jsonc", "o*.json", "*.json"] {
            assert_eq!(classify_text(ordinary).write_locus, LocalLocus::Worktree, "{ordinary}");
        }
        for hooks_glob in [".agents/h*.json", ".agents/*.json", ".agents/*", "_agents/h*.json", "_agent/*.json"] {
            assert_eq!(classify_text(hooks_glob).write_locus, LocalLocus::WorktreeTrusted, "{hooks_glob}");
        }
    }

    #[test]
    fn non_dot_protections_ignore_wildcards_without_an_ascii_stem() {
        for name in ["opencode.json", "opencode.jsonc", "node_modules"] {
            for candidate in ["\u{1F600}", "\u{66F8}\u{985E}", "\u{1F600}.json", "a\u{1F600}.json", "*", "*.json", "?", "[!x]*.json"] {
                assert!(!component_may_name(candidate, name, true), "{candidate} matched {name}");
            }
        }
        super::super::with_os("macos", || {
            for ordinary in
                ["\u{1F600}/hooks.json", "\u{66F8}\u{985E}/hooks.json", "\u{1F600}.json", "a\u{1F600}.json", "\u{1F600}/notes.txt"]
            {
                assert_eq!(classify_text(ordinary).write_locus, LocalLocus::Worktree, "{ordinary}");
            }
            assert!(classify_text("/Users/someone/\u{66F8}\u{985E}/notes.txt").reads_secret);
            assert!(!crate::engine::resolve::frozen_reach::is_packaged("\u{1F600}"));
            assert!(crate::engine::resolve::frozen_reach::is_packaged("node_modules"));
            assert_eq!(classify_text("\u{FF4F}pencode.json").write_locus, LocalLocus::WorktreeTrusted);
            assert_eq!(classify_text("_agent\u{17F}/hooks.json").write_locus, LocalLocus::WorktreeTrusted);
        });
    }

    #[test]
    fn yt_dlp_conf_is_write_frozen_everywhere_while_other_conf_stays_ordinary() {
        for path in ["yt-dlp.conf", "downloads/yt-dlp.conf", "a/b/yt-dlp.conf", "/tmp/r/yt-dlp.conf"] {
            let role = classify_text(path);
            assert_eq!(role.write_locus, LocalLocus::WorktreeTrusted, "{path}");
            assert_eq!(role.rebind_locus, LocalLocus::WorktreeTrusted, "{path}");
            assert!(role.read_locus <= LocalLocus::WorktreeTrusted, "{path} stays readable");
        }
        super::super::with_os("macos", || {
            for path in ["YT-DLP.CONF", "Yt-Dlp.Conf", "downloads/YT-DLP.CONF", "yt-dlp.c\u{FF4F}nf"] {
                assert_eq!(classify_text(path).write_locus, LocalLocus::WorktreeTrusted, "macos: {path}");
            }
        });
        for ordinary in ["app.conf", "downloads/app.conf", "*.conf", "yt-dlp.txt"] {
            assert_eq!(classify_text(ordinary).write_locus, LocalLocus::Worktree, "{ordinary}");
        }
    }
}
