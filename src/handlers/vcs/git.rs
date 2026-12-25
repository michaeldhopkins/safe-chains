use crate::parse::{Token, WordSet};
use crate::verdict::Verdict;

// `git remote`'s read-only allowlist moved to declarative subs in commands/vcs/git.toml (it was pure
// data, no logic). What stays here is the one piece the TOML shape can't express: the `-c
// <key>=<value>` gate. `git -c` can set ANY config for a single invocation, so this is a strict
// ALLOWLIST — only the settings enumerated below are permitted; every other `-c` (any key we have
// not vetted as harmless) is not allowed, and denies by omission. It is deliberately a positive list
// and not a list of blocked keys: an allowlist that omits a key is simply conservative, whereas a
// denylist would fail OPEN the day git adds another config that runs code. That the safe set has to
// be enumerated by hand, and grown as we vet more keys, is the cost of getting this right.

/// Exact `key=value` settings permitted after `-c`: display/UX toggles and safe protocol/init
/// settings that cannot run code, redirect trust, or reach a program path. Namespaces that are safe
/// for ANY value are handled by prefix in `is_allowed_git_c`.
///
/// Nothing here may switch off one of git's own safety checks. `safe.directory` exempts a
/// repository from the ownership check that keeps git from obeying the config, hooks and pager of a
/// repository someone else owns, and `http.sslVerify=false` drops certificate verification. Both
/// were once listed.
static GIT_C_ALLOWED_KV: WordSet = WordSet::new(&[
    "core.askPass=", "core.askPass=false", "core.askpass=", "core.askpass=false", "core.pager=cat", "core.pager=less",
    "credential.helper=", "http.sslVerify=true", "http.sslverify=true", "init.defaultBranch=main", "init.defaultBranch=master",
    "init.defaultBranch=trunk",
]);

/// Settings safe for ANY value, matched on the KEY alone — display and formatting knobs that only
/// change how a diff is rendered.
///
/// Enumerated as exact keys rather than a `diff.` prefix, because that namespace is NOT uniformly
/// safe: `diff.external` and `diff.textconv` run a program of the caller's choosing, `diff.tool`
/// and `diff.guitool` name one for difftool, and `diff.orderFile` reads an arbitrary file. A prefix
/// rule would hand over all five. Three-part driver keys (`diff.<driver>.command`,
/// `diff.<driver>.textconv`) also execute, and an exact two-part match excludes them by shape.
///
/// Keys are lowercased before lookup: git treats the section and variable names case-insensitively,
/// so `diff.noPrefix` and `diff.noprefix` are one setting. A subsection (the middle component of a
/// three-part name) IS case-sensitive, which costs nothing here — no three-part key is listed.
///
/// Verified against git-scm.com/docs/git-config (git 2.53) — none of these executes a program,
/// reads a file, or reaches the network.
static GIT_C_ALLOWED_KEYS: WordSet = WordSet::new(&[
    "diff.algorithm", "diff.colormoved", "diff.colormovedws", "diff.context", "diff.dstprefix", "diff.indentheuristic",
    "diff.interhunkcontext", "diff.mnemonicprefix", "diff.noprefix", "diff.relative", "diff.renames", "diff.srcprefix",
    "diff.statgraphwidth", "diff.submodule", "diff.wordregex", "diff.wserrorhighlight",
]);

/// Whether a `-c key=value` is on the allowlist. Positive by construction: an exact setting above,
/// a key safe for any value, or one of two namespaces safe for any value — `color.*` (output
/// styling) and `advice.*` (hint toggles). Anything else is not on the list.
fn is_allowed_git_c(kv: &str) -> bool {
    if GIT_C_ALLOWED_KV.contains(kv) {
        return true;
    }
    let Some((key, _)) = kv.split_once('=') else {
        return false;
    };
    let key = key.to_ascii_lowercase();
    GIT_C_ALLOWED_KEYS.contains(key.as_str()) || key.starts_with("advice.") || key.starts_with("color.")
}

pub fn is_safe_git(tokens: &[Token]) -> Verdict {
    let mut filtered: Vec<Token> = Vec::with_capacity(tokens.len());
    if let Some(t) = tokens.first() {
        filtered.push(t.clone());
    } else {
        return Verdict::Denied;
    }
    let mut i = 1;
    let mut saw_c = false;
    while i < tokens.len() {
        let t = &tokens[i];
        if t == "-c" {
            let Some(next) = tokens.get(i + 1) else {
                return Verdict::Denied;
            };
            if !is_allowed_git_c(next.as_str()) {
                return Verdict::Denied;
            }
            saw_c = true;
            i += 2;
            continue;
        }
        filtered.push(t.clone());
        i += 1;
    }
    let verdict =
        if !saw_c { crate::registry::toml_dispatch(tokens) } else { crate::registry::toml_dispatch(&filtered) }.unwrap_or(Verdict::Denied);
    if verdict.is_allowed() && parse_git_init(&filtered).is_some_and(|(_, _, saw_help)| saw_help) {
        return Verdict::Allowed(crate::verdict::SafetyLevel::Inert);
    }
    verdict
}

/// Whether git runs in a folder outside the project, where the repository it finds carries
/// configuration no one reviewed: `core.fsmonitor` and `core.pager` name programs git runs. Only
/// `--version`, which reads no repository, is left to run anywhere. A folder that cannot be placed
/// counts as outside.
pub(crate) fn runs_in_a_repository_outside_the_project(tokens: &[Token], reads_only: bool) -> bool {
    if only_asks_the_version(tokens) {
        return false;
    }
    if is_git_init(tokens) {
        return init_reaches_outside_the_project(tokens);
    }
    if let Some((c_dirs, destination, saw_help)) = parse_git_worktree_add(tokens) {
        return worktree_add_reaches_outside_the_project(tokens, &c_dirs, destination, saw_help);
    }
    lands_outside_the_project(crate::pathgate::chdir::landing("git", tokens), reads_only && is_a_local_observer(tokens))
}

const LOCAL_OBSERVERS: &[&str] =
    &["status", "log", "diff", "show", "rev-parse", "rev-list", "ls-files", "ls-tree", "blame", "describe", "shortlog", "cat-file"];

fn is_a_local_observer(tokens: &[Token]) -> bool {
    tokens.get(1).is_some_and(|sub| LOCAL_OBSERVERS.contains(&sub.as_str()))
}

/// Whether a tool that opens a repository and obeys its configuration opens one outside the
/// project: branchdiff and tig run git there, hg runs the hooks and extensions its `.hg/hgrc`
/// names, git-lfs and gitleaks call git in it, jj reads the repository's own config (which can name
/// a diff tool, a pager or a fix tool), and jjpr runs jj there. The repository is the folder the
/// tool runs in, or the one it is pointed at: branchdiff's operand, every `tig -C` in turn, each
/// `gitleaks --source`, each `jj -R`. Only asking a tool other than hg or jj for its version or
/// help is left to run anywhere, since hg loads the repository's extensions and jj its config
/// before either reads its options.
pub(crate) fn opens_a_repository_outside_the_project(cmd: &str, tokens: &[Token], reads_only: bool) -> bool {
    if !matches!(cmd, "hg" | "jj")
        && tokens.len() == 2
        && matches!(tokens[1].as_str(), "--version" | "-V" | "-v" | "version" | "--help" | "-h")
    {
        return false;
    }
    let words: Vec<&str> = tokens.iter().skip(1).map(Token::as_str).collect();
    let here = crate::pathctx::cwd();
    match cmd {
        "branchdiff" => lands_outside_the_project(
            match words.iter().copied().find(|word| !word.starts_with('-')) {
                Some(dir) => crate::pathgate::chdir::moved_into(here, dir),
                None => here,
            },
            false,
        ),
        "tig" => lands_outside_the_project(flag_values(&words, &["-C"]).into_iter().fold(here, crate::pathgate::chdir::moved_into), false),
        "gitleaks" => any_lands_outside(here, &flag_values(&words, &["-s", "--source"]), false),
        "jj" => any_lands_outside(here, &flag_values(&words, &["-R", "--repository"]), reads_only),
        _ => lands_outside_the_project(here, false),
    }
}

fn any_lands_outside(here: Option<String>, dirs: &[&str], reads_only: bool) -> bool {
    if dirs.is_empty() {
        return lands_outside_the_project(here, reads_only);
    }
    dirs.iter()
        .any(|dir| lands_outside_the_project(crate::pathgate::chdir::moved_into(here.clone(), dir), reads_only))
}

fn flag_values<'a>(words: &[&'a str], names: &[&str]) -> Vec<&'a str> {
    words
        .iter()
        .enumerate()
        .filter_map(|(at, word)| {
            names.iter().find_map(|name| match word.strip_prefix(name) {
                Some("") => words.get(at + 1).copied(),
                Some(rest) => rest.strip_prefix('=').or(if name.starts_with("--") { None } else { Some(rest) }),
                None => None,
            })
        })
        .collect()
}

fn lands_outside_the_project(dir: Option<String>, reads_only: bool) -> bool {
    // `repository_roots` opens a folder only for a consumer whose commands run in the owner's sandbox.
    let reads_only = reads_only && crate::pathctx::consumer::consumer_is_sandboxed();
    let Some(dir) = dir else {
        return false;
    };
    // With no folder the repository could be any, a dotfiles one in `~` included.
    if dir == crate::pathctx::UNRESOLVED_CWD || crate::pathctx::folder::assumes_nothing_in(&dir) {
        return true;
    }
    let crate::pathctx::Root::Known(root) = crate::pathctx::root() else {
        let _here = crate::pathctx::enter_cwd(Some(dir));
        let placed = crate::pathctx::place(".", None).into_judged();
        return !(placed.starts_with('/')
            && !crate::pathctx::folder::is_unknown(&placed)
            && !placed.contains("__SAFE_CHAINS_")
            && (crate::engine::resolve::regions::granted_for_writing(&placed)
                || (reads_only && crate::engine::resolve::regions::opens_for_reads(&placed))));
    };
    if root.is_empty() || crate::pathctx::folder::is_unknown(&dir) {
        return false;
    }
    let _here = crate::pathctx::enter_cwd(Some(dir));
    let placed = crate::pathctx::place(".", None);
    let judged = placed.judged();
    if judged.starts_with('/')
        && !judged.contains("__SAFE_CHAINS_")
        && (crate::pathctx::placed_in_root(&placed)
            || crate::engine::resolve::regions::granted_for_writing(judged)
            || (reads_only && crate::engine::resolve::regions::opens_for_reads(judged)))
    {
        return false;
    }
    judged.starts_with(['/', '~']) || judged.contains("__SAFE_CHAINS_") || judged.split('/').any(|part| part == "..")
}

fn only_asks_the_version(tokens: &[Token]) -> bool {
    let mut asked = false;
    let mut words = tokens.iter().skip(1).map(Token::as_str);
    while let Some(word) = words.next() {
        match word {
            "-C" | "-c" => {
                words.next();
            }
            "--version" => asked = true,
            _ => return false,
        }
    }
    asked
}

fn find_git_sub_and_c_dirs(tokens: &[Token]) -> (Option<usize>, Vec<&str>) {
    let mut dirs = Vec::new();
    let mut i = 1;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        if t == "-C" {
            if let Some(v) = tokens.get(i + 1).map(Token::as_str) {
                dirs.push(v);
            }
            i += 2;
        } else if let Some(v) = t.strip_prefix("-C=") {
            dirs.push(v);
            i += 1;
        } else if t == "-c" {
            i += 2;
        } else if t.starts_with('-') {
            i += 1;
        } else {
            return (Some(i), dirs);
        }
    }
    (None, dirs)
}

fn parse_git_init(tokens: &[Token]) -> Option<(Vec<&str>, Option<&str>, bool)> {
    let (Some(sub_at), c_dirs) = find_git_sub_and_c_dirs(tokens) else {
        return None;
    };
    if tokens.get(sub_at).map(Token::as_str) != Some("init") {
        return None;
    }
    let mut pos_dir = None;
    let mut saw_help = false;
    let mut i = sub_at + 1;
    let mut after_sep = false;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        if !after_sep && t == "--" {
            after_sep = true;
            i += 1;
            continue;
        }
        if !after_sep && t.starts_with('-') && t != "-" {
            if matches!(t, "-h" | "--help") {
                saw_help = true;
            }
            let takes_next = matches!(t, "-b" | "--initial-branch" | "--object-format" | "--ref-format");
            i += if takes_next { 2 } else { 1 };
            continue;
        }
        pos_dir = Some(t);
        break;
    }
    Some((c_dirs, pos_dir, saw_help))
}

fn is_git_init(tokens: &[Token]) -> bool {
    parse_git_init(tokens).is_some()
}

fn parse_git_worktree_add(tokens: &[Token]) -> Option<(Vec<&str>, Option<&str>, bool)> {
    let (Some(sub_at), c_dirs) = find_git_sub_and_c_dirs(tokens) else {
        return None;
    };
    let mut words = tokens[sub_at..].iter().map(Token::as_str);
    if words.next() != Some("worktree") || words.next() != Some("add") {
        return None;
    }
    let mut saw_help = false;
    let mut after_sep = false;
    while let Some(word) = words.next() {
        if !after_sep && word == "--" {
            after_sep = true;
        } else if !after_sep && word.starts_with('-') && word != "-" {
            saw_help |= matches!(word, "-h" | "--help");
            if matches!(word, "-b" | "--reason") {
                words.next();
            }
        } else {
            return Some((c_dirs, Some(word), saw_help));
        }
    }
    Some((c_dirs, None, saw_help))
}

fn worktree_add_reaches_outside_the_project(tokens: &[Token], c_dirs: &[&str], destination: Option<&str>, saw_help: bool) -> bool {
    let landing = crate::pathgate::chdir::landing("git", tokens);
    if c_dirs.iter().any(|dir| !crate::engine::resolve::execute_file_verdict(dir).is_allowed())
        || lands_outside_the_project(landing.clone(), false)
    {
        return true;
    }
    let Some(destination) = destination else {
        return !saw_help;
    };
    if !crate::engine::resolve::execute_file_verdict(destination).is_allowed()
        || lands_outside_the_project(crate::pathgate::chdir::moved_into(landing.clone(), destination), false)
    {
        return true;
    }
    let _here = crate::pathctx::enter_cwd(landing);
    !crate::engine::resolve::write_target_verdict(destination).is_allowed()
}

fn init_reaches_outside_the_project(tokens: &[Token]) -> bool {
    let Some((c_dirs, pos_dir, saw_help)) = parse_git_init(tokens) else {
        return true;
    };
    for explicit in c_dirs.into_iter().chain(pos_dir) {
        if !crate::engine::resolve::execute_file_verdict(explicit).is_allowed() {
            return true;
        }
    }
    let landing = crate::pathgate::chdir::landing("git", tokens);
    if let Some(dir) = pos_dir {
        let target = crate::pathgate::chdir::moved_into(landing, dir);
        return lands_outside_the_project(target, false);
    }
    if lands_outside_the_project(landing.clone(), false) {
        return true;
    }
    if !saw_help {
        let _here = crate::pathctx::enter_cwd(landing);
        return !crate::engine::resolve::write_target_verdict(".").is_allowed();
    }
    false
}

#[cfg(test)]
mod tests {
    use crate::is_safe_command;

    fn check(cmd: &str) -> bool {
        is_safe_command(cmd)
    }

    safe! {
        git_log: "git log --oneline -5",
        git_log_graph: "git log --graph --all --oneline",
        git_log_author: "git log --author=foo --since=2024-01-01",
        git_log_format: "git log --format='%H %s' -n 10",
        git_log_stat: "git log --stat --no-merges",
        git_log_grep_i: "git log --all --oneline --grep=pattern -i",
        git_log_bare: "git log",
        git_diff: "git diff --stat",
        git_diff_cached: "git diff --cached --name-only",
        git_diff_algorithm: "git diff --diff-algorithm=patience",
        git_show: "git show HEAD:some/file.rb",
        git_show_stat: "git show --stat HEAD",
        git_status: "git status --porcelain",
        git_status_short: "git status -sb",
        git_fetch: "git fetch origin master",
        git_fetch_all: "git fetch --all --prune",
        git_ls_tree: "git ls-tree HEAD",
        git_ls_tree_r: "git ls-tree -r --name-only HEAD",
        git_grep: "git grep pattern",
        git_grep_flags: "git grep -n -i --count pattern",
        git_rev_parse: "git rev-parse HEAD",
        git_rev_parse_toplevel: "git rev-parse --show-toplevel",
        git_rev_parse_path_format_absolute_common_dir: "git rev-parse --path-format=absolute --git-common-dir",
        git_rev_parse_path_format_absolute_dir_toplevel: "git rev-parse --path-format=absolute --git-dir --show-toplevel",
        git_rev_parse_path_format_relative_toplevel: "git rev-parse --path-format=relative --show-toplevel",
        git_rev_parse_end_of_options: "git rev-parse --verify --end-of-options HEAD",
        git_rev_parse_filtering: "git rev-parse --revs-only --no-revs --flags --no-flags --sq --not HEAD",
        git_rev_parse_output_object_format: "git rev-parse --output-object-format=sha1 HEAD",
        git_rev_parse_exclude_hidden: "git rev-parse --exclude-hidden=fetch --all",
        git_rev_parse_show_object_format: "git rev-parse --show-object-format",
        git_rev_parse_show_object_format_storage: "git rev-parse --show-object-format=storage",
        git_rev_parse_show_ref_format: "git rev-parse --show-ref-format",
        git_merge_base: "git merge-base master HEAD",
        git_merge_tree: "git merge-tree HEAD~1 HEAD master",
        git_version: "git --version",
        git_help: "git help log",
        git_shortlog: "git shortlog -s",
        git_shortlog_ne: "git shortlog -sne",
        git_describe: "git describe --tags",
        git_describe_always: "git describe --always --abbrev=7",
        git_blame: "git blame file.rb",
        git_blame_flags: "git blame -L 10,20 -w file.rb",
        git_reflog: "git reflog",
        git_reflog_n: "git reflog -n 10",
        git_ls_files: "git ls-files",
        git_ls_files_others: "git ls-files --others --exclude-standard",
        git_ls_remote: "git ls-remote origin",
        git_ls_remote_tags: "git ls-remote --tags origin",
        git_diff_tree: "git diff-tree --no-commit-id -r HEAD",
        git_cat_file: "git cat-file -p HEAD",
        git_cat_file_t: "git cat-file -t HEAD",
        git_check_ignore: "git check-ignore .jj/",
        git_check_ignore_v: "git check-ignore -v .gitignore",
        git_name_rev: "git name-rev HEAD",
        git_for_each_ref: "git for-each-ref refs/heads",
        git_for_each_ref_format: "git for-each-ref --format='%(refname)' --sort=-committerdate",
        git_count_objects: "git count-objects -v",
        git_verify_commit: "git verify-commit HEAD",
        git_verify_tag: "git verify-tag v1.0",
        git_merge_base_all: "git merge-base --all HEAD main",
        git_c_flag: "git -C /some/repo diff --stat",
        git_c_nested: "git -C /some/repo -C nested log",
        git_config_askpass_disable: "git -c core.askPass=false ls-remote https://github.com/foo/bar",
        git_config_askpass_empty: "git -c core.askPass= ls-remote https://github.com/foo/bar",
        git_config_askpass_lower: "git -c core.askpass=false fetch origin",
        git_config_credential_helper_empty: "git -c credential.helper= ls-remote origin",
        git_config_advice: "git -c advice.detachedHead=false log HEAD",
        git_config_color_ui: "git -c color.ui=never status",
        git_config_pager_cat: "git -c core.pager=cat log",
        git_config_sslverify_true: "git -c http.sslVerify=true fetch origin",
        git_config_init_default_branch: "git -c init.defaultBranch=main ls-remote origin",
        git_config_multiple_c: "git -c core.askPass=false -c credential.helper= ls-remote origin",
        git_config_lower_c_with_upper_c: "git -C /repo -c core.askPass=false log",
        git_c_diff_mnemonic_prefix: "git -c diff.mnemonicPrefix=false diff main -- src/x.rs",
        git_c_diff_noprefix: "git -c diff.noprefix=false diff main",
        git_c_diff_both_prefixes: "git -c diff.mnemonicPrefix=false -c diff.noprefix=false diff main -- src/x.rs",
        git_c_diff_key_case_insensitive: "git -c DIFF.NOPREFIX=true diff",
        git_c_diff_algorithm: "git -c diff.algorithm=histogram diff",
        git_c_diff_context: "git -c diff.context=10 diff",
        git_c_diff_color_moved: "git -c diff.colorMoved=zebra diff",
        git_c_diff_src_prefix: "git -c diff.srcPrefix=old/ -c diff.dstPrefix=new/ diff",
        git_c_diff_relative: "git -c diff.relative=true diff",
        git_c_diff_renames: "git -c diff.renames=copies diff",
        git_c_diff_indent_heuristic: "git -c diff.indentHeuristic=true diff",
        git_c_diff_word_regex: "git -c diff.wordRegex=. diff --word-diff",
        git_c_diff_submodule: "git -c diff.submodule=log diff",
        git_c_diff_ws_error_highlight: "git -c diff.wsErrorHighlight=all diff",
        git_remote_bare: "git remote",
        git_remote_v: "git remote -v",
        git_remote_get_url: "git remote get-url origin",
        git_remote_show: "git remote show origin",
        git_branch_list: "git branch",
        git_branch_list_all: "git branch -a",
        git_branch_list_verbose: "git branch -v",
        git_branch_contains: "git branch --contains abc123",
        git_stash_list: "git stash list",
        git_stash_show: "git stash show -p",
        git_tag_list: "git tag",
        git_tag_list_pattern: "git tag -l 'v1.*'",
        git_tag_list_long: "git tag --list",
        git_config_get: "git config --get user.name",
        git_config_get_local_after: "git config --get --local user.name",
        git_config_sub_get: "git config get user.name",
        git_config_get_all: "git config --get-all remote.origin.url",
        git_config_local_get: "git config --local --get user.name",
        git_config_gitmodules_list: "git config -f .gitmodules --list",
        git_config_list_gitmodules_after: "git config --list -f .gitmodules",
        git_config_blob_get: "git config --blob HEAD:.gitmodules --get submodule.foo.url",
        git_config_local_help: "git config --local --help",
        git_fsck_bare: "git fsck",
        git_fsck_unreachable_no_reflogs: "git fsck --unreachable --no-reflogs",
        git_init_bare: "git init",
        git_init_branch_sub: "git init -b main .scratch/vcs/git-main",
        git_c_init_quiet: "git -C .scratch/explore/plain init -q",
        git_worktree_list: "git worktree list",
        git_worktree_list_porcelain: "git worktree list --porcelain",
        git_worktree_list_verbose: "git worktree list -v",
        git_notes_show: "git notes show HEAD",
        git_notes_list: "git notes list",
        git_worktree_help: "git worktree --help",
        git_worktree_help_h: "git worktree -h",
        git_rebase_help: "git rebase --help",
    }

    denied! {
        git_grep_open_files_in_pager_denied: "git grep -Otouch pat",
        git_grep_open_files_in_pager_spaced_denied: "git grep -O touch pat",
        git_grep_open_files_in_pager_long_denied: "git grep --open-files-in-pager=touch pat",
        git_grep_no_index_denied: "git grep --no-index x /etc/passwd",
        git_grep_no_index_dash_c_denied: "git -C /tmp grep --no-index x",
        // The `diff.` namespace is NOT uniformly safe, which is why the display keys are listed
        // exactly rather than by prefix. Each of these runs a program or reads a file, and each
        // would be reachable the moment `diff.*` became a prefix rule.
        git_c_diff_external_denied: "git -c diff.external=/tmp/evil.sh diff",
        git_c_diff_textconv_denied: "git -c diff.textconv=/tmp/evil.sh diff",
        git_c_diff_tool_denied: "git -c diff.tool=evil difftool",
        git_c_diff_guitool_denied: "git -c diff.guitool=evil difftool",
        git_c_diff_order_file_denied: "git -c diff.orderFile=/etc/shadow diff",
        // A three-part driver key executes too, and must not be reached by the two-part match.
        git_c_diff_driver_command_denied: "git -c diff.mydriver.command=/tmp/evil.sh diff",
        git_c_diff_driver_textconv_denied: "git -c diff.myDriver.textconv=/tmp/evil.sh diff",
        // Vetting display keys must not have widened `-c` generally.
        git_c_core_ssh_command_denied: "git -c core.sshCommand=/tmp/evil.sh diff",
        git_c_alias_shell_denied: "git -c alias.x=!/tmp/evil.sh diff",
        git_c_core_editor_denied: "git -c core.editor=/tmp/evil.sh diff",
        git_c_unvetted_diff_key_denied: "git -c diff.notARealKey=1 diff",
        // (`git rebase --help` moved to the safe set when rebase gained a facet profile — it is a
        // supported sub now, so its help form is an ordinary read.)
        git_push_help_denied: "git push --help",
        git_fetch_upload_pack_denied: "git fetch --upload-pack=malicious origin",
        git_ls_remote_upload_pack_denied: "git ls-remote --upload-pack malicious origin",
        git_tag_delete_denied: "git tag -d v1.0",
        git_tag_annotate_denied: "git tag -a v1.0 -m 'release'",
        git_tag_sign_denied: "git tag -s v1.0",
        git_tag_force_denied: "git tag -f v1.0",
        git_config_set_denied: "git config user.name foo",
        git_config_list_denied: "git config --list",
        git_config_local_list_denied: "git config --list --local",
        git_config_name_only_list_denied: "git config --name-only --list",
        git_config_http_extraheader_denied: "git config --get http.extraheader",
        git_config_url_insteadof_denied: "git config --get url.https://example.com/.insteadOf",
        git_config_get_regexp_denied: "git config --get-regexp '^remote\\.'",
        git_config_sub_regexp_denied: "git config get --regexp '^user\\.'",
        git_fsck_lost_found_denied: "git fsck --lost-found",
        git_init_template_denied: "git init --template=/tmp/tmpl .scratch/repo",
        git_init_separate_git_dir_denied: "git init --separate-git-dir=/tmp/g .scratch/repo",
        git_config_unset_denied: "git config --unset user.name",
        git_config_local_set_denied: "git config --local user.name foo",
        git_config_local_unset_denied: "git config --local --unset user.name",
        git_config_local_evil_list_denied: "git config --local --evil --list",
        git_config_list_trailing_flag_denied: "git config --list --evil",
        git_config_get_trailing_flag_denied: "git config --get user.name --evil",
        git_worktree_add_denied: "git worktree add ../new-branch",
        git_worktree_list_trailing_denied: "git worktree list --evil",
        git_notes_list_trailing_flag_denied: "git notes list --evil",
        git_branch_d_denied: "git branch -D feature",
        git_branch_delete_denied: "git branch --delete feature",
        git_branch_move_denied: "git branch -m old new",
        git_branch_copy_denied: "git branch -c old new",
        git_branch_set_upstream_denied: "git branch --set-upstream-to=origin/main",
        git_remote_add_denied: "git remote add upstream https://github.com/foo/bar",
        git_remote_remove_denied: "git remote remove upstream",
        git_remote_rename_denied: "git remote rename origin upstream",
        // Allowlist conversion closes the fail-open holes the old denylist had:
        git_remote_rm_alias_denied: "git remote rm upstream",   // alias of `remove`, was allowed
        git_remote_set_head_denied: "git remote set-head origin -a",
        git_remote_set_url_denied: "git remote set-url origin https://x",
        git_remote_prune_denied: "git remote prune origin",
        git_remote_update_denied: "git remote update",
        git_remote_unknown_sub_denied: "git remote frobnicate",
        git_config_flag_denied: "git -c user.name=foo log",
        git_config_editor_denied: "git -c core.editor=vim commit",
        git_config_ssh_command_denied: "git -c core.sshCommand=evil ls-remote origin",
        git_config_alias_denied: "git -c alias.evil=push log",
        git_config_hooks_path_denied: "git -c core.hooksPath=/tmp log",
        git_config_pager_arbitrary_denied: "git -c core.pager=evil log",
        git_config_no_value_denied: "git -c log",
        git_config_safe_directory_denied: "git -c safe.directory=/repo status",
        git_config_safe_directory_star_denied: "git -c safe.directory=* log",
        git_config_sslverify_false_denied: "git -c http.sslVerify=false fetch origin",
        git_config_parameters_env_denied: "GIT_CONFIG_PARAMETERS=\"'safe.directory'='*'\" git log",
        git_help_bypass_denied: "git push -- --help",
        git_rev_parse_path_format_space_denied: "git rev-parse --path-format relative --show-toplevel",
        git_rev_parse_path_format_wrong_value_denied: "git rev-parse --path-format=canonical --show-toplevel",
        git_rev_parse_path_format_empty_value_denied: "git rev-parse --path-format= --show-toplevel",
        git_rev_parse_path_format_last_no_value_denied: "git rev-parse --show-toplevel --path-format",
        git_rev_parse_path_format_before_word_denied: "git rev-parse --path-format --show-toplevel",
        git_rev_parse_output_object_format_space_denied: "git rev-parse --output-object-format sha1 HEAD",
        git_rev_parse_output_object_format_wrong_denied: "git rev-parse --output-object-format=md5 HEAD",
        git_rev_parse_exclude_hidden_space_denied: "git rev-parse --exclude-hidden fetch --all",
        git_rev_parse_exclude_hidden_wrong_denied: "git rev-parse --exclude-hidden=push --all",
        git_rev_parse_show_object_format_wrong_denied: "git rev-parse --show-object-format=sha1",
    }
}

#[cfg(test)]
mod properties {
    use super::{GIT_C_ALLOWED_KEYS, GIT_C_ALLOWED_KV, is_allowed_git_c};
    use crate::is_safe_command;
    use proptest::prelude::*;

    /// git settings that switch off one of git's own safety checks, with values that do it. The
    /// middle component of a three-part key is a subsection, which git matches case-sensitively, so
    /// only the section and the variable are re-cased below.
    const SAFETY_SWITCHES: &[(&str, &[&str])] = &[
        ("safe.directory", &["*", "/repo", ".", "/tmp/x", "%(prefix)/repo"]),
        ("safe.bareRepository", &["all"]),
        ("http.sslVerify", &["false", "0", "no", "off"]),
        ("http.https://example.com.sslVerify", &["false"]),
        ("http.sslCAInfo", &["/tmp/ca.pem"]),
        ("protocol.allow", &["always"]),
        ("protocol.ext.allow", &["always"]),
        ("protocol.file.allow", &["always"]),
        ("core.fsmonitor", &["/tmp/x", "true"]),
        ("core.hooksPath", &["/tmp/hooks"]),
        ("core.protectNTFS", &["false"]),
        ("core.protectHFS", &["false"]),
        ("transfer.fsckObjects", &["false"]),
        ("fetch.fsckObjects", &["false"]),
        ("receive.fsckObjects", &["false"]),
    ];

    /// Every way a caller can hand git one setting for one invocation.
    const ROUTES: &[&str] = &[
        "git -c {kv} {sub}",
        "git -c '{kv}' {sub}",
        "git -C . -c {kv} {sub}",
        "git -c color.ui=never -c {kv} {sub}",
        "git --config-env={k}=SC_V {sub}",
        "git --config-env {k}=SC_V {sub}",
        "SC_V='{v}' git --config-env={k}=SC_V {sub}",
        "GIT_CONFIG_PARAMETERS=\"'{k}'='{v}'\" git {sub}",
        "export GIT_CONFIG_PARAMETERS=\"'{k}'='{v}'\"; git {sub}",
        "env GIT_CONFIG_PARAMETERS=\"'{k}'='{v}'\" git {sub}",
        "GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0={k} GIT_CONFIG_VALUE_0='{v}' git {sub}",
        "export GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0={k} GIT_CONFIG_VALUE_0='{v}'; git {sub}",
    ];

    const SUBS: &[&str] = &["log", "status", "diff", "show HEAD", "fetch origin", "ls-remote origin", "rev-parse HEAD"];

    fn recase(key: &str, flips: &[bool]) -> String {
        let parts: Vec<&str> = key.split('.').collect();
        let last = parts.len() - 1;
        let mut flip = flips.iter().cycle();
        let mut out: Vec<String> = Vec::with_capacity(parts.len());
        for (i, part) in parts.iter().enumerate() {
            if i == 0 || i == last {
                out.push(
                    part.chars()
                        .map(|c| if *flip.next().unwrap_or(&false) { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() })
                        .collect(),
                );
            } else {
                out.push((*part).to_string());
            }
        }
        out.join(".")
    }

    proptest! {
        /// No spelling of a setting that switches off a git safety check is approved, whatever its
        /// case, its value, the route that carries it or the subcommand it rides on.
        #[test]
        fn no_route_to_git_config_switches_off_a_safety_check(
            switch in proptest::sample::select(SAFETY_SWITCHES.to_vec()),
            value_pick in any::<proptest::sample::Index>(),
            flips in proptest::collection::vec(any::<bool>(), 1..24),
            route in proptest::sample::select(ROUTES.to_vec()),
            sub in proptest::sample::select(SUBS.to_vec()),
        ) {
            let (key, values) = switch;
            let k = recase(key, &flips);
            let v = values[value_pick.index(values.len())];
            let kv = format!("{k}={v}");
            let line = route.replace("{kv}", &kv).replace("{k}", &k).replace("{v}", v).replace("{sub}", sub);
            prop_assert!(!is_allowed_git_c(&kv), "`-c {}` is on the -c allowlist", kv);
            prop_assert!(!is_safe_command(&line), "a git safety check can be switched off: `{}`", line);
        }
    }

    /// The allowlist itself, entry by entry, so a later addition cannot name a safety switch the
    /// table above does not know: no listed setting turns off a check by name (`*verify*`,
    /// `*fsck*`, `*protect*`) or touches the `safe.` and `protocol.` sections that hold them.
    #[test]
    fn the_c_allowlist_names_no_safety_switch() {
        let disabling = ["false", "0", "no", "off"];
        for kv in GIT_C_ALLOWED_KV.iter() {
            let (key, value) = kv.split_once('=').unwrap_or((kv, ""));
            let key = key.to_ascii_lowercase();
            let checks = key.contains("verify") || key.contains("fsck") || key.contains("protect");
            assert!(!(checks && disabling.contains(&value)), "`{kv}` switches off a check");
            assert!(!key.starts_with("safe.") && !key.starts_with("protocol."), "`{kv}` is in a safety section");
        }
        for key in GIT_C_ALLOWED_KEYS.iter() {
            assert!(
                !["verify", "fsck", "protect", "safe.", "protocol.", "fsmonitor", "hookspath"]
                    .iter()
                    .any(|n| key.contains(n)),
                "`{key}` is allowed for any value and names a safety switch"
            );
        }
        for (key, _) in SAFETY_SWITCHES {
            assert!(!is_allowed_git_c(&format!("{key}=x")), "`{key}` is allowed for any value");
        }
    }

    #[test]
    fn rev_parse_equals_only_enum_flags_reject_space_empty_and_unknown_values() {
        let required_specs: &[(&str, &[&str])] = &[
            ("--path-format", &["absolute", "relative"]),
            ("--output-object-format", &["sha1", "sha256", "storage"]),
            ("--exclude-hidden", &["fetch", "receive", "uploadpack"]),
        ];
        for (flag, valid) in required_specs {
            for value in *valid {
                assert!(is_safe_command(&format!("git rev-parse {flag}={value} --show-toplevel")), "{flag}={value}");
                assert!(!is_safe_command(&format!("git rev-parse {flag} {value} --show-toplevel")), "{flag} {value}");
            }
            for bad in [
                format!("git rev-parse {flag}= --show-toplevel"),
                format!("git rev-parse {flag}=bogus --show-toplevel"),
                format!("git rev-parse --show-toplevel {flag}"),
                format!("git rev-parse {flag} --show-toplevel"),
                format!("git rev-parse {flag} --evil"),
            ] {
                assert!(!is_safe_command(&bad), "{bad}");
            }
        }
        for value in ["storage", "input", "output", "compat"] {
            assert!(is_safe_command(&format!("git rev-parse --show-object-format={value} --show-toplevel")));
        }
        for bad in [
            "git rev-parse --show-object-format= --show-toplevel",
            "git rev-parse --show-object-format=bogus --show-toplevel",
            "git rev-parse --show-object-format --evil",
        ] {
            assert!(!is_safe_command(bad), "{bad}");
        }
    }
}

#[cfg(test)]
mod repository_roots {
    use crate::engine::resolve::regions::with_repository_roots;
    use crate::pathctx::{PathCtx, enter};

    struct Scratch {
        base: String,
        outside: String,
    }

    impl Scratch {
        fn new(tag: &str) -> Self {
            let home = crate::process_home::var().expect("HOME");
            let base = format!("{home}/zz-sc-repo-roots-{tag}-{}", std::process::id());
            let outside = format!("{base}-outside");
            std::fs::create_dir_all(format!("{base}/run-1/ws/.git")).unwrap();
            std::fs::create_dir_all(format!("{base}/run-1/ws/sub")).unwrap();
            std::fs::create_dir_all(format!("{base}-evil/run-1/ws")).unwrap();
            std::fs::create_dir_all(&outside).unwrap();
            std::os::unix::fs::symlink(&outside, format!("{base}/run-1/link")).unwrap();
            Scratch { base, outside }
        }

        fn root(&self) -> String {
            self.base.replacen(&crate::process_home::var().unwrap(), "~", 1)
        }

        fn approved(&self, cwd: &str, command: &str) -> bool {
            let _sandboxed = crate::pathctx::consumer::enter_sandboxed_consumer();
            self.approved_unsandboxed(cwd, command)
        }

        fn approved_unsandboxed(&self, cwd: &str, command: &str) -> bool {
            let _ctx = enter(PathCtx::new(Some(cwd.to_string()), crate::pathctx::Root::Unknown, None));
            crate::is_safe_command(command)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
            let _ = std::fs::remove_dir_all(format!("{}-evil", self.base));
            let _ = std::fs::remove_dir_all(&self.outside);
        }
    }

    const READS: &[&str] = &[
        "git status", "git log -5 --oneline", "git diff --stat", "git show HEAD", "jj --ignore-working-copy log -r @-",
        "jj --ignore-working-copy st",
    ];

    #[test]
    fn a_listed_root_lets_git_and_jj_read_below_it_and_nowhere_else() {
        let s = Scratch::new("reads");
        let ws = format!("{}/run-1/ws", s.base);
        for command in READS {
            assert!(!s.approved(&ws, command), "unlisted: {command}");
        }
        with_repository_roots(&[s.root().as_str()], || {
            for command in READS {
                assert!(s.approved(&ws, command), "listed: {command}");
                assert!(s.approved(&format!("{ws}/sub"), command), "listed, below: {command}");
            }
            assert!(s.approved(&ws, &format!("jj --ignore-working-copy -R {ws} log")));
            for refused in [
                s.base.clone(),
                format!("{}-evil/run-1/ws", s.base),
                format!("{}/run-1/ws/.git", s.base),
                format!("{}/run-1/link", s.base),
                format!("{}/run-1/ws/../../../{}-outside", s.base, s.base.rsplit('/').next().unwrap()),
            ] {
                for command in READS {
                    assert!(!s.approved(&refused, command), "{refused}: {command}");
                }
            }
            assert!(!s.approved(&ws, &format!("jj --ignore-working-copy -R {}/run-1/link log", s.base)));
            assert!(!s.approved(&ws, &format!("jj --ignore-working-copy -R {} log", s.outside)));
            assert!(!s.approved(&ws, "git -C ../../../ status"));
            assert!(!s.approved(&ws, &format!("git -C {}/run-1/link status", s.base)));
        });
    }

    #[test]
    fn a_listed_root_makes_no_write_a_read() {
        let s = Scratch::new("writes");
        let ws = format!("{}/run-1/ws", s.base);
        with_repository_roots(&[s.root().as_str()], || {
            for command in [
                "git commit -m x", "git commit -am x", "git add .", "git checkout .", "git reset --hard", "git fetch origin", "jj new",
                "jj describe -m x", "jj abandon", "touch x", "git -c core.fsmonitor=/tmp/x status",
            ] {
                assert!(!s.approved(&ws, command), "{command}");
            }
        });
    }

    #[test]
    fn an_unsandboxed_consumer_never_honours_the_key() {
        let s = Scratch::new("unsandboxed");
        let ws = format!("{}/run-1/ws", s.base);
        with_repository_roots(&[s.root().as_str()], || {
            for command in READS {
                assert!(s.approved(&ws, command), "sandboxed: {command}");
                assert!(!s.approved_unsandboxed(&ws, command), "unsandboxed: {command}");
            }
        });
    }

    #[test]
    fn under_the_key_nothing_beyond_plain_local_observation_is_approved() {
        let s = Scratch::new("forms");
        let ws = format!("{}/run-1/ws", s.base);
        let forms = [
            "jj --ignore-working-copy --config ui.pager=x log",
            "jj --ignore-working-copy --config=ui.pager=x log",
            "jj --ignore-working-copy --config-file x.toml log",
            "jj --ignore-working-copy --config-file=x.toml log",
            "jj --ignore-working-copy diff --tool x",
            "jj --ignore-working-copy diff --tool=x",
            "jj util exec -- true",
            "jj workspace update-stale",
            "jj log",
            "jj st",
            "jj git fetch",
            "git fetch",
            "git fetch origin",
            "git --no-pager log",
            "git -C sub status",
            "git -c core.pager=x log",
            "git --git-dir=.git status",
            "GIT_DIR=.git git status",
            "GIT_EXTERNAL_DIFF=x git diff",
            "GIT_CONFIG_GLOBAL=x git status",
            "GIT_PAGER=x git log",
            "GIT_WORK_TREE=. git status",
            "git diff --ext-diff",
            "git log --output=x",
            "git log -g",
            "git rev-list --all",
            "git stash",
            "git verify-commit HEAD",
        ];
        with_repository_roots(&[s.root().as_str()], || {
            for form in forms {
                assert!(!s.approved(&ws, form), "{form}");
            }
        });
    }

    #[test]
    fn a_missing_engine_profile_is_not_observe_only() {
        let s = Scratch::new("noprofile");
        let ws = format!("{}/run-1/ws", s.base);
        with_repository_roots(&[s.root().as_str()], || {
            for command in ["jj frobnicate", "jj --ignore-working-copy frobnicate"] {
                assert!(!s.approved(&ws, command), "{command}");
            }
        });
    }

    #[test]
    fn a_secret_place_is_never_a_repository_root() {
        let home = crate::process_home::var().expect("HOME");
        with_repository_roots(&["~/.ssh", "~/.aws"], || {
            for dir in [format!("{home}/.ssh/x"), format!("{home}/.aws/x")] {
                assert!(!crate::engine::resolve::regions::opens_for_reads(&dir), "{dir}");
            }
        });
    }
}

#[cfg(test)]
mod repository_folder_reason {
    use crate::ReachReason;
    use crate::pathctx::{PathCtx, enter};

    #[test]
    fn a_refused_repository_command_names_its_folder_and_nothing_else_does() {
        let home = crate::process_home::var().expect("HOME");
        let dir = format!("{home}/zz-sc-repo-folder-{}", std::process::id());
        std::fs::create_dir_all(&dir).unwrap();
        let _ctx = enter(PathCtx::new(Some(dir.clone()), crate::pathctx::Root::Unknown, None));
        let placed = crate::pathctx::place(".", None).judged().to_string();
        for command in ["git status", "git log -5 --oneline", "jj --ignore-working-copy log"] {
            assert_eq!(crate::workspace_overreach(command), Some((placed.clone(), ReachReason::RepositoryFolder)), "{command}");
        }
        for command in ["cat notes.txt", "frobnicate status", "git --version", "echo git status"] {
            assert!(!matches!(crate::workspace_overreach(command), Some((_, ReachReason::RepositoryFolder))), "{command}");
        }
        std::fs::create_dir_all(format!("{dir}/sub")).unwrap();
        let sub = crate::pathctx::enter_cwd(Some(format!("{dir}/sub")));
        let named = crate::pathctx::place(".", None).judged().to_string();
        drop(sub);
        assert_eq!(crate::workspace_overreach("git -C sub status"), Some((named.clone(), ReachReason::RepositoryFolder)));
        assert_eq!(crate::workspace_overreach("git -c core.pager=cat -C sub status"), Some((named.clone(), ReachReason::RepositoryFolder)));
        assert_eq!(crate::workspace_overreach("jj -R sub --ignore-working-copy log"), Some((named, ReachReason::RepositoryFolder)));
        let plain = ReachReason::RepositoryFolder.message(&placed);
        assert!(plain.contains(&placed) && !plain.contains("repository_roots"), "{plain}");
        let _sandboxed = crate::pathctx::consumer::enter_sandboxed_consumer();
        let sandboxed = ReachReason::RepositoryFolder.message(&placed);
        assert!(
            sandboxed.contains(&placed) && sandboxed.starts_with(&plain[..plain.len() - 1]) && sandboxed.contains("repository_roots"),
            "{sandboxed}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
