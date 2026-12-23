//! The words of a command, read as the shell names them, and the limits those words name.

/// Whether `word`, read from the working directory, passes through a link on disk and leads to a
/// protected place or out of the workspace. The other checks read a path as written, and `key`
/// committed as a link to `~/.ssh/id_rsa` is written like any file name. A link whose end cannot
/// be found counts as leading out.
pub(super) fn leads_out_through_a_link(word: &str) -> bool {
    // In the unknown folder the command still runs in the folder the harness reported, so that is
    // where its links are met.
    let Some(cwd) = crate::pathctx::folder_on_disk() else {
        return false;
    };
    // With no known root the working directory is the most that can be taken as the workspace, so a
    // link met in it that leads anywhere else counts as leading out.
    let root = match crate::pathctx::root() {
        crate::pathctx::Root::Known(root) => std::path::PathBuf::from(root),
        crate::pathctx::Root::Unknown => std::path::PathBuf::from(&cwd),
    };
    let expanded = expand_home(word);
    let full = std::path::Path::new(&cwd).join(&expanded);
    // Walked as written, so a path that ends outside the workspace is left to the other checks,
    // which judge it as written; only links met inside the workspace count. The root's own place
    // on disk is the workspace by definition.
    let mut at = std::path::PathBuf::from("/");
    let mut crossed = false;
    for part in full.components() {
        match part {
            std::path::Component::ParentDir => {
                at.pop();
            }
            std::path::Component::Normal(name) => {
                at.push(name);
                crossed |=
                    at.starts_with(&root) && at != root && std::fs::symlink_metadata(&at).is_ok_and(|meta| meta.file_type().is_symlink());
            }
            _ => {}
        }
    }
    if !crossed || !at.starts_with(&root) {
        return false;
    }
    let (Ok(real), Ok(workspace)) = (std::fs::canonicalize(&full), std::fs::canonicalize(&root)) else {
        return true;
    };
    let text = real.to_string_lossy();
    names_a_protected_place(&text)
        || !(real.starts_with(&workspace) || crate::pathctx::under_temp_root(&text) || crate::pathctx::in_session_scratchpad(&text))
}

/// Characters after which the shell, not the text, decides what a word names.
const OPAQUE: &[char] = &['$', '`', '*', '?', '[', ']', '{', '}'];

/// Programs that change the directory later words are read against, run code handed to them, or
/// run a program named by their input or by a package.
const OPAQUE_PROGRAMS: &[&str] = &[
    "cd", "pushd", "popd", "eval", "source", "exec", "sh", "bash", "zsh", "dash", "ksh", "mksh", "fish", "csh", "tcsh", "python",
    "python3", "perl", "ruby", "node", "deno", "bun", "php", "lua", "osascript", "tclsh", "xargs", "env", "nohup", "timeout", "nice",
    "awk", "gawk", "mawk", "nawk", "npx", "bunx", "pnpx", "uvx", "pipx", "dlx", "-exec", "-execdir", "-ok", "-okdir", "-P",
    "--absolute-names",
];

/// Option prefixes, attached or not, that change the directory later words are read against.
const DIRECTORY_PREFIXES: &[&str] = &["-C"];

/// Options that change the directory later words are read against.
const DIRECTORY_OPTIONS: &[&str] = &["-C", "--directory", "--chdir", "--cwd", "--work-tree", "--git-dir"];

/// A cluster of short options holding `-P`, which makes `tar` (and others) keep absolute names.
fn keeps_absolute_names(word: &str) -> bool {
    word.strip_prefix('-')
        .is_some_and(|flags| !flags.starts_with('-') && flags.chars().all(|c| c.is_ascii_alphabetic()) && flags.contains('P'))
}

/// Whether `text` holds anything that makes what its words name unknowable from the text alone.
pub(super) fn text_is_opaque(text: &str) -> bool {
    text.contains(OPAQUE)
        || words(text).any(|word| {
            let name = word.rsplit('/').next().unwrap_or(&word);
            (word.starts_with('~') && word != "~" && !word.starts_with("~/"))
                || OPAQUE_PROGRAMS.contains(&name)
                || DIRECTORY_OPTIONS.contains(&word.as_str())
                || DIRECTORY_PREFIXES.iter().any(|prefix| word.starts_with(prefix))
                || keeps_absolute_names(&word)
        })
}

fn split_preserving_urls(chunk: &str, out: &mut Vec<String>) {
    use crate::engine::resolve::locus::{file_url_local, is_network_url};
    let mut rest = chunk;
    while !rest.is_empty() {
        if let Some(local) = file_url_local(rest) {
            split_colon_pieces(local, out);
            return;
        }
        if is_network_url(rest) {
            out.push(rest.to_string());
            return;
        }
        let Some(colon) = rest.find(':') else {
            out.push(rest.to_string());
            return;
        };
        if colon > 0 {
            out.push(rest[..colon].to_string());
        }
        rest = &rest[colon + 1..];
    }
}

fn split_colon_pieces(chunk: &str, out: &mut Vec<String>) {
    for part in chunk.split(':').filter(|s| !s.is_empty()) {
        out.push(part.to_string());
    }
}

/// The words of `text` as the shell would see their names: quotes and backslashes removed, then
/// split on whitespace and on the operators, redirections and separators that end a word.
pub(super) fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    let dequoted: String = text.chars().filter(|c| !matches!(c, '\'' | '"' | '\\')).collect();
    let mut out = Vec::new();
    for chunk in dequoted.split(|c: char| c.is_whitespace() || matches!(c, ';' | '|' | '&' | '(' | ')' | '<' | '>' | '=' | ',')) {
        if !chunk.is_empty() {
            split_preserving_urls(chunk, &mut out);
        }
    }
    out.into_iter()
}

fn word_hits_hard_limit(word: &str) -> bool {
    if crate::engine::resolve::locus::is_non_escaping_network_url(word) {
        return false;
    }
    let name = word.rsplit('/').next().unwrap_or(word);
    name == "safe-chains"
        || crate::userconfig::runs_an_agent(name)
        || names_an_agent_package(word)
        || path_parts(word).any(names_a_protected_place)
        || path_parts(word).any(names_a_place_that_runs_later_here)
        || path_parts(word).chain(option_cluster_suffixes(word)).any(leads_out_through_a_link)
}

fn word_hits_boundary(word: &str) -> bool {
    word_hits_hard_limit(word) || path_parts(word).any(leaves_the_workspace)
}

fn piece_matches(piece: &str, check_word: fn(&str) -> bool) -> bool {
    if crate::engine::resolve::locus::is_non_escaping_network_url(piece) {
        return false;
    }
    let mut expanded = Vec::new();
    split_preserving_urls(piece, &mut expanded);
    expanded.iter().any(|word| check_word(word))
}

fn any_command_piece(text: &str, check_word: fn(&str) -> bool) -> bool {
    use crate::engine::resolve::locus::url::{is_command_remote_operand, is_env_assignment};
    let dequoted: String = text.chars().filter(|c| !matches!(c, '\'' | '"' | '\\')).collect();
    let chunks: Vec<&str> = dequoted
        .split(|c: char| c.is_whitespace() || matches!(c, ';' | '|' | '&' | '(' | ')' | '<' | '>' | ','))
        .filter(|w| !w.is_empty())
        .collect();
    let verb_start = chunks.iter().position(|w| !is_env_assignment(w)).unwrap_or(chunks.len());
    let cmd_parts: Vec<&str> = chunks[verb_start..].iter().flat_map(|c| c.split('=').filter(|p| !p.is_empty())).collect();
    let verb = cmd_parts.first().map(|v| v.rsplit('/').next().unwrap_or(v)).unwrap_or_default();
    let cmd_hit = cmd_parts
        .iter()
        .enumerate()
        .any(|(cidx, &piece)| !(cidx > 0 && is_command_remote_operand(verb, &cmd_parts, piece, cidx)) && piece_matches(piece, check_word));
    cmd_hit
        || chunks[..verb_start]
            .iter()
            .flat_map(|c| c.split('=').filter(|p| !p.is_empty()))
            .any(|piece| piece_matches(piece, check_word))
}

/// Whether any word of `text` names a protected place, a place outside the workspace, an AI agent
/// (by its command or a package name holding it), or safe-chains itself.
pub(super) fn words_name_a_boundary(text: &str) -> bool {
    any_command_piece(text, word_hits_boundary)
}

/// Whether any word of `text` names a hard boundary limit (protected place, agent, or link out).
pub(super) fn names_a_hard_limit(text: &str) -> bool {
    any_command_piece(text, word_hits_hard_limit)
}

/// Names, as one part of a path, of what runs later from inside a project without anyone being
/// asked: git's hooks and config, direnv, task runners' and agents' project settings.
const RUNS_LATER_HERE: &[&str] = &[
    ".git", ".envrc", ".env", ".claude", ".grok", ".gemini", ".codex", ".qwen", ".cursor", ".factory", ".agy", ".antigravity", ".opencode",
    ".vscode", ".idea", ".husky", ".mise.toml", "mise.toml", ".tool-versions", ".github", ".devcontainer",
];

fn names_a_place_that_runs_later_here(path: &str) -> bool {
    path.split('/').any(|part| RUNS_LATER_HERE.contains(&part))
}

/// Agent names long enough to look for inside a word (`@anthropic-ai/claude-code`, `aider-chat`).
fn names_an_agent_package(word: &str) -> bool {
    let word = word.to_ascii_lowercase();
    crate::userconfig::agent_commands()
        .iter()
        .filter(|name| name.len() >= 5)
        .any(|name| word.contains(name))
}

/// A short-option cluster's glued value can start at any letter after the first (`sort -orc`
/// writes `rc`, `grep -fkey` reads `key`), so each such suffix is a name the command may open.
fn option_cluster_suffixes(word: &str) -> impl Iterator<Item = &str> {
    let cluster = word.strip_prefix('-').filter(|rest| !rest.starts_with('-')).unwrap_or("");
    cluster.char_indices().skip(1).map(move |(at, _)| &cluster[at..])
}

/// The parts of a word that may be a path: the word; for an option with its value attached
/// (`-o../x`, `-t/usr/bin`) the value, from its first `/`, `.` or `~`; and whatever follows each `@`,
/// which curl, gcc and many others read as a file to open (`curl -d @key`).
pub(super) fn path_parts(word: &str) -> impl Iterator<Item = &str> {
    let attached = word
        .strip_prefix('-')
        .filter(|rest| !rest.starts_with('-'))
        .and_then(|rest| rest.find(['/', '.', '~']).map(|at| &rest[at..]));
    // `pkg@~4.17` is a version range, not a home: nothing expands `~user` after an `@`.
    let after_at = word
        .match_indices('@')
        .map(|(at, _)| &word[at + 1..])
        .filter(|part| !part.starts_with('~') || part.starts_with("~/"));
    std::iter::once(word).chain(attached).chain(after_at)
}

/// Whether `word`, read as a path, names somewhere outside the workspace other than a temporary
/// folder. [`crate::pathctx::resolve`] returns a path inside the workspace relative to it.
pub(super) fn leaves_the_workspace(word: &str) -> bool {
    if !(word.starts_with(['~', '/', '.']) || word.contains('/')) {
        return false;
    }
    let expanded = expand_home(word);
    let resolved = crate::pathctx::place(&expanded, None).into_judged();
    let outside = resolved.starts_with(['/', '~']) || resolved == ".." || resolved.starts_with("../");
    outside && !crate::pathctx::under_temp_root(&resolved) && !crate::pathctx::in_session_scratchpad(&resolved)
}

/// `word` with a leading `~` or `~/` read as the home folder, as the shell reads it.
pub(super) fn expand_home(word: &str) -> String {
    let home = crate::pathctx::home_dir().unwrap_or_default();
    match word.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("{home}{rest}"),
        _ => word.to_string(),
    }
}

pub(super) fn names_a_protected_place(word: &str) -> bool {
    let path = if word.starts_with('~') || word.starts_with('/') {
        word.to_string()
    } else if word.contains('/') || word.starts_with('.') {
        crate::pathctx::place(word, None).into_judged()
    } else {
        return false;
    };
    let home = crate::pathctx::home_dir().unwrap_or_default();
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() || trimmed == "~" || (!home.is_empty() && trimmed == home.trim_end_matches('/')) {
        return true;
    }
    matches!(crate::userconfig::grantable_path(&path), Err(crate::userconfig::EditError::Protected(_, _)))
}
