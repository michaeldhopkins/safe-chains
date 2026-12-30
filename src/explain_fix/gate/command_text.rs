//! The words of a command, read as the shell names them, and the limits those words name.

/// Whether `word`, read from the working directory, passes through a link on disk and leads to a
/// protected place or out of the workspace. The other checks read a path as written, and `key`
/// committed as a link to `~/.ssh/id_rsa` is written like any file name. A link whose end cannot
/// be found counts as leading out.
pub(super) fn leads_out_through_a_link(word: &str) -> bool {
    // In the unknown folder the command still runs in the folder the harness reported, so that is
    // where its links are met.
    let Some(spelled) = crate::pathctx::folder_on_disk() else {
        return false;
    };
    let physical = crate::pathctx::physical_directory(&spelled);
    // With no known root the working directory is the most that can be taken as the workspace, so a
    // link met in it that leads anywhere else counts as leading out.
    let root = match crate::pathctx::root() {
        crate::pathctx::Root::Known(root) => std::path::PathBuf::from(root),
        crate::pathctx::Root::Unknown => std::path::PathBuf::from(&physical),
    };
    let expanded = expand_home(word);
    // A relative word is read under the folder as the disk has it, where `..` climbs from, and as
    // spelled, which may itself go through a link; either form can meet a link leading out.
    let leads_out = |cwd: &str| leads_out_from(&std::path::Path::new(cwd).join(&expanded), &root);
    leads_out(&physical) || (spelled != physical && leads_out(&spelled))
}

fn leads_out_from(full: &std::path::Path, root: &std::path::Path) -> bool {
    if full.to_str().is_none_or(crate::pathctx::names_data_volume_dotdot) {
        return true;
    }
    // Walked as written, so a path that ends outside the workspace is left to the other checks,
    // which judge it as written; only links met inside the workspace count. The root is held as the
    // disk has it, so another spelling of it is read as it, and its own links are the workspace by
    // definition.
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
                    at.starts_with(root) && at != root && std::fs::symlink_metadata(&at).is_ok_and(|meta| meta.file_type().is_symlink());
                if at != root
                    && at.to_str().is_some_and(|text| {
                        let phys = crate::engine::resolve::regions::Spelled::of(&crate::pathctx::physical_directory(text));
                        root.to_str().is_some_and(|r| phys == crate::engine::resolve::regions::Spelled::of(r))
                    })
                {
                    at = root.to_path_buf();
                }
            }
            _ => {}
        }
    }
    if !crossed || !at.starts_with(root) {
        return false;
    }
    let (Ok(real), Ok(workspace)) = (std::fs::canonicalize(full), std::fs::canonicalize(root)) else {
        return true;
    };
    let text = real.to_string_lossy();
    names_a_protected_place(&text)
        || !(real.starts_with(&workspace) || crate::pathctx::under_temp_root(&text) || crate::pathctx::in_session_scratchpad(&text))
}

/// Characters after which the shell, not the text, decides what a word names.
const OPAQUE: &[char] = &['$', '`', '*', '?', '[', ']', '{', '}'];

pub(crate) const SHELLS_AND_INTERPRETERS: &[&str] = &[
    ".", "ash", "awk", "bash", "bun", "csh", "dash", "deno", "eval", "exec", "expect", "fish", "gawk", "ksh", "lua", "luajit", "mawk",
    "mksh", "nawk", "node", "osascript", "perl", "php", "powershell", "pwsh", "pypy", "python", "python3", "ruby", "sh", "source", "tclsh",
    "tcsh", "wish", "zsh",
];

pub(crate) const EXTRA_COMMAND_RUNNERS: &[&str] = &["builtin", "chronic", "gstdbuf", "gtime", "nocorrect", "noglob", "watch"];

pub(crate) const OPAQUE_COMMAND_RUNNERS: &[&str] =
    &["xargs", "env", "nohup", "timeout", "nice", "npx", "bunx", "pnpx", "uvx", "pipx", "dlx"];

const OPAQUE_NON_RUNNERS: &[&str] = &["cd", "pushd", "popd", "-exec", "-execdir", "-ok", "-okdir", "-P", "--absolute-names"];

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
        || has_dot_command(text)
        || words(text).any(|word| {
            let name = word.rsplit('/').next().unwrap_or(&word);
            (word.starts_with('~') && word != "~" && !word.starts_with("~/"))
                || OPAQUE_COMMAND_RUNNERS.contains(&name)
                || OPAQUE_NON_RUNNERS.contains(&name)
                || (word != "." && crate::userconfig::runs_text(&word))
                || DIRECTORY_OPTIONS.contains(&word.as_str())
                || DIRECTORY_PREFIXES.iter().any(|prefix| word.starts_with(prefix))
                || keeps_absolute_names(&word)
        })
}

fn has_dot_command(text: &str) -> bool {
    let dequoted: String = text.chars().filter(|c| !matches!(c, '\'' | '"' | '\\')).collect();
    dequoted.split([';', '|', '&', '(', ')']).any(|segment| {
        segment
            .split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | ','))
            .find(|w| !w.is_empty() && !crate::engine::resolve::locus::url::is_env_assignment(w))
            == Some(".")
    })
}

fn split_preserving_urls(pos: crate::engine::resolve::locus::WordPosition<'_>, chunk: &str, out: &mut Vec<String>) {
    use crate::engine::resolve::locus::{WordReading, classify_word};
    let mut rest = chunk;
    let mut first = true;
    while !rest.is_empty() {
        let cur_pos = if first { pos } else { crate::engine::resolve::locus::WordPosition::Local };
        first = false;
        match classify_word(cur_pos, rest) {
            WordReading::DualLocal(local, raw) => {
                split_colon_pieces(local, out);
                if raw != local {
                    for part in raw.split(':').filter(|s| !s.is_empty() && s.contains('/')) {
                        out.push(part.to_string());
                    }
                }
                return;
            }
            WordReading::AddressAllowed | WordReading::AddressDenied { clean: true } => {
                out.push(rest.to_string());
                return;
            }
            WordReading::AddressOrLocal { .. } if !rest.contains("://") => {
                out.push(rest.to_string());
                return;
            }
            WordReading::Local(_) | WordReading::AddressDenied { clean: false } | WordReading::AddressOrLocal { .. } => {}
        }
        // Splitting a whole address at its colon would leave `//host/path`, which reads as a path
        // from the root that nobody wrote.
        let Some(colon) = rest.find(':').filter(|_| !crate::engine::resolve::locus::url::is_whole_address(rest)) else {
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

pub(super) fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    use crate::engine::resolve::locus::url::{WordPosition, is_env_assignment};
    let dequoted: String = text.chars().filter(|c| !matches!(c, '\'' | '"' | '\\')).collect();
    let mut out = Vec::new();
    for segment in dequoted.split([';', '|', '&', '(', ')']) {
        let chunks: Vec<&str> = segment
            .split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | ','))
            .filter(|w| !w.is_empty())
            .collect();
        let verb_start = chunks.iter().position(|w| !is_env_assignment(w)).unwrap_or(chunks.len());
        let cmd_parts: Vec<&str> = chunks[verb_start..].iter().flat_map(|c| c.split('=').filter(|p| !p.is_empty())).collect();
        let verb = cmd_parts.first().map(|v| v.rsplit('/').next().unwrap_or(v)).unwrap_or_default();
        for chunk in &chunks[..verb_start] {
            for piece in chunk.split('=').filter(|p| !p.is_empty()) {
                split_preserving_urls(WordPosition::Local, piece, &mut out);
            }
        }
        let mut p_idx = 0;
        for chunk in &chunks[verb_start..] {
            for piece in chunk.split('=').filter(|p| !p.is_empty()) {
                let pos = if p_idx == 0 { WordPosition::Local } else { WordPosition::CommandWord { verb, args: &cmd_parts, index: p_idx } };
                split_preserving_urls(pos, piece, &mut out);
                p_idx += 1;
            }
        }
    }
    out.into_iter()
}

fn word_hits_hard_limit(pos: crate::engine::resolve::locus::WordPosition<'_>, word: &str) -> bool {
    if matches!(crate::engine::resolve::locus::classify_word(pos, word), crate::engine::resolve::locus::WordReading::AddressAllowed) {
        return false;
    }
    let name = word.rsplit('/').next().unwrap_or(word);
    name == "safe-chains"
        || agent_command_in_command_position(pos, name)
        || names_an_agent_package(word)
        || path_parts(word).any(names_a_protected_place)
        || path_parts(word).any(names_a_place_that_runs_later_here)
        || path_parts(word).chain(option_cluster_suffixes(word)).any(leads_out_through_a_link)
}

/// The agent-command rule applies to the first word of a segment, and to every later word when
/// that first word is a program that runs its arguments. An argument of any other program is not
/// that command.
fn agent_command_in_command_position(pos: crate::engine::resolve::locus::WordPosition<'_>, name: &str) -> bool {
    use crate::engine::resolve::locus::WordPosition;
    let in_command_position = match pos {
        WordPosition::CommandWord { verb, .. } => runner_starts_its_arguments(verb),
        WordPosition::Local | WordPosition::Flag { .. } => true,
    };
    in_command_position && crate::userconfig::runs_an_agent(name)
}

fn runner_starts_its_arguments(verb: &str) -> bool {
    let word = crate::registry::custom::program_word::ProgramWord::of(verb);
    crate::registry::custom::program_word::is_runner_exact(word.as_str())
}

fn word_hits_boundary(pos: crate::engine::resolve::locus::WordPosition<'_>, word: &str) -> bool {
    word_hits_hard_limit(pos, word) || path_parts(word).any(leaves_the_workspace)
}

fn piece_matches(
    pos: crate::engine::resolve::locus::WordPosition<'_>,
    piece: &str,
    check_word: fn(crate::engine::resolve::locus::WordPosition<'_>, &str) -> bool,
) -> bool {
    use crate::engine::resolve::locus::{WordPosition, WordReading, classify_word};
    let reading = classify_word(pos, piece);
    if matches!(reading, WordReading::AddressAllowed) {
        return false;
    }
    let mut expanded = Vec::new();
    split_preserving_urls(pos, piece, &mut expanded);
    expanded.iter().enumerate().any(|(i, word)| {
        let wpos = if i == 0 && !matches!(reading, WordReading::AddressOrLocal { .. }) { pos } else { WordPosition::Local };
        check_word(wpos, word)
    })
}

fn any_command_piece(text: &str, check_word: fn(crate::engine::resolve::locus::WordPosition<'_>, &str) -> bool) -> bool {
    use crate::engine::resolve::locus::url::{WordPosition, classify_word, is_env_assignment};
    let dequoted: String = text.chars().filter(|c| !matches!(c, '\'' | '"' | '\\')).collect();
    for segment in dequoted.split([';', '|', '&', '(', ')']) {
        let chunks: Vec<&str> = segment
            .split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | ','))
            .filter(|w| !w.is_empty())
            .collect();
        let verb_start = chunks.iter().position(|w| !is_env_assignment(w)).unwrap_or(chunks.len());
        let cmd_parts: Vec<&str> = chunks[verb_start..].iter().flat_map(|c| c.split('=').filter(|p| !p.is_empty())).collect();
        let verb = cmd_parts.first().map(|v| v.rsplit('/').next().unwrap_or(v)).unwrap_or_default();
        let cmd_hit = cmd_parts.iter().enumerate().any(|(cidx, &piece)| {
            let pos = if cidx == 0 { WordPosition::Local } else { WordPosition::CommandWord { verb, args: &cmd_parts, index: cidx } };
            let skip = cidx > 0 && classify_word(pos, piece).skip_for_operands(piece);
            !skip && piece_matches(pos, piece, check_word)
        });
        let env_hit = chunks[..verb_start]
            .iter()
            .flat_map(|c| c.split('=').filter(|p| !p.is_empty()))
            .any(|piece| piece_matches(WordPosition::Local, piece, check_word));
        if cmd_hit || env_hit {
            return true;
        }
    }
    false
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
    "opencode.json", "opencode.jsonc", "yt-dlp.conf", ".vscode", ".idea", ".husky", ".mise.toml", "mise.toml", ".tool-versions", ".github",
    ".devcontainer",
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
    let spelled = crate::engine::resolve::regions::Spelled::of;
    if trimmed.is_empty() || trimmed == "~" || (!home.is_empty() && spelled(trimmed) == spelled(home.trim_end_matches('/'))) {
        return true;
    }
    matches!(crate::userconfig::grantable_path(&path), Err(crate::userconfig::EditError::Protected(_, _)))
}
