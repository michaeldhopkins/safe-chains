use crate::engine::resolve::frozen_reach;
use crate::engine::resolve::frozen_walk::Walk;
use crate::parse::Token;
use crate::policy::FlagSet;
use crate::verdict::{SafetyLevel, Verdict};

// find's expression is an ALLOWLIST of READ-ONLY primaries: tests (`-name`/`-type`/`-size`/…),
// read-only actions (`-print`/`-ls`/`-prune`/…), positional + global options, and operators. A
// primary NOT listed — `-ok`/`-okdir`, `-fprint*`/`-fls`, or any new/BSD write primary —
// denies by OMISSION (fail closed), where the old denylist failed open on anything it hadn't
// enumerated. `-exec`/`-execdir` and `-delete` are handled separately (they delegate, so the
// traversal locus decides them). A VALUED
// primary consumes its next token, so a `-`-prefixed VALUE (`-mtime -7`, `-perm -644`) is not
// mistaken for a primary and a filename that looks like an action (`find . -name -delete`) stays a
// value. SAFETY (as in mlr): a value-taking primary MUST be in VALUED, never STANDALONE, or the
// walk would fail to skip its value — over-denying at best, or (if the value were an action)
// swallowing it silently.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExecEnd {
    Certain(usize),
    Ambiguous { at: usize, cont: Option<usize>, plain_tail: bool },
    Unterminated,
}

fn is_certain_terminator(words: &[&str], idx: usize) -> bool {
    let w = words[idx];
    w == ";" || (w == "+" && idx > 0 && words[idx - 1] == "{}")
}

fn is_ambiguous_terminator(words: &[&str], idx: usize) -> bool {
    let w = words[idx];
    w == crate::cst::opaque::TERM_PROBE
        || (w.starts_with(';') && w != ";")
        || (w.starts_with('+') && w != "+" && idx > 0 && words[idx - 1] == "{}")
        || (w == "+" && (idx == 0 || words[idx - 1] != "{}"))
}

fn is_plain_tail_word(words: &[&str], idx: usize) -> bool {
    let w = words[idx];
    !w.starts_with('-')
        && !matches!(w, "(" | ")" | "!" | ",")
        && !crate::cst::check::is_opaque_value(w)
        && w != crate::parse::UNKNOWN_CONTENT
        && !is_certain_terminator(words, idx)
        && !is_ambiguous_terminator(words, idx)
}

pub(crate) fn exec_terminator(words: &[&str]) -> ExecEnd {
    for idx in 0..words.len() {
        if is_certain_terminator(words, idx) {
            return ExecEnd::Certain(idx);
        }
        if is_ambiguous_terminator(words, idx) {
            let cont = ((idx + 1)..words.len()).find(|&j| is_certain_terminator(words, j));
            let (end_check, nothing_after_cont) = match cont {
                Some(c) => (c, c + 1 == words.len()),
                None => (words.len(), true),
            };
            let plain_tail = nothing_after_cont && ((idx + 1)..end_check).all(|j| is_plain_tail_word(words, j));
            return ExecEnd::Ambiguous { at: idx, cont, plain_tail };
        }
    }
    ExecEnd::Unterminated
}

fn judge_exec_group(action: &str, rest: &[&str], bases: &[&str], maxdepth_zero: bool, walk: Walk) -> Option<(SafetyLevel, usize)> {
    let judge_slice = |exec: &[&str], level: &mut SafetyLevel| -> bool {
        if exec.is_empty() || exec.iter().any(|w| crate::cst::check::is_opaque_value(w)) {
            return false;
        }
        match judge_exec_action(exec, bases, action == "-execdir", maxdepth_zero, walk) {
            Verdict::Denied => false,
            Verdict::Allowed(l) => {
                *level = (*level).max(l);
                true
            }
        }
    };
    let mut level = SafetyLevel::Inert;
    match exec_terminator(rest) {
        ExecEnd::Certain(rel_end) => judge_slice(&rest[..rel_end], &mut level).then_some((level, rel_end + 1)),
        ExecEnd::Unterminated => judge_slice(rest, &mut level).then_some((level, rest.len())),
        ExecEnd::Ambiguous { at, cont, plain_tail } => {
            if !plain_tail || at == 0 {
                return None;
            }
            let cont_end = cont.unwrap_or(rest.len());
            if at + 1 == rest.len() && !judge_slice(&rest[..at], &mut level) {
                return None;
            }
            judge_slice(&rest[..cont_end], &mut level).then_some((level, cont.map_or(rest.len(), |end| end + 1)))
        }
    }
}

pub(in crate::handlers::coreutils) fn is_safe_find(tokens: &[Token]) -> Verdict {
    // find's `{}` placeholder is substituted with each traversed path, which lives UNDER
    // find's path operand. So the nested command's locus is find's traversal scope, not a
    // bare worktree name: `find /etc -exec rm {}` deletes /etc files, not `./file`. Bind `{}`
    // to a path under each find operand and delegate once per operand (deny-absorbing), so a
    // system/home traversal denies. Default operand `.` when none is given (find's default).
    let (expr_start, bases) = leading_bases(tokens);

    // The primary vocabulary is DATA and lives in commands/search/find.toml. Absent it, nothing is
    // recognised, so fail closed rather than fall through to the deny-by-omission arm and pretend
    // every primary was simply unknown.
    let Some((safe_standalone, safe_valued)) = crate::registry::fallback_flag_sets("find") else {
        return Verdict::Denied;
    };

    for exec in commands_run(tokens, safe_standalone, safe_valued) {
        crate::cst::deny_reach::runs(exec.iter().map(Token::as_str));
    }

    let maxdepth_zero = maxdepth_is_zero(tokens.get(expr_start..).unwrap_or(&[]), safe_standalone, safe_valued);
    let words: Vec<&str> = tokens[1..].iter().map(Token::as_str).collect();
    let skip = crate::handlers::coreutils::find_skip::skip_of(&words);
    let walk = Walk { skip: &skip, ..Walk::items(true, frozen_reach::find_follows(&words)) };
    let run_once = || walk_find_expr(tokens, &bases, safe_standalone, safe_valued, maxdepth_zero, walk);
    if words.iter().any(|w| matches!(*w, "-exec" | "-execdir")) {
        let _conc = crate::pathctx::line_links::enter_concurrent();
        return crate::cst::link_effects::judge_twice(run_once, Verdict::combine, || Verdict::Denied);
    }
    run_once()
}

fn walk_find_expr(
    tokens: &[Token],
    bases: &[&str],
    safe_standalone: &[String],
    safe_valued: &[String],
    maxdepth_zero: bool,
    walk: Walk,
) -> Verdict {
    let mut level = SafetyLevel::Inert;
    let mut i = 1;
    while i < tokens.len() {
        let s = tokens[i].as_str();
        // `-exec`/`-execdir`: delegate to the inner command, bound to each traversal base.
        if s == "-exec" || s == "-execdir" {
            let cmd_start = i + 1;
            let rest: Vec<&str> = tokens[cmd_start..].iter().map(Token::as_str).collect();
            let Some((group_level, consumed)) = judge_exec_group(s, &rest, bases, maxdepth_zero, walk) else {
                return Verdict::Denied;
            };
            level = level.max(group_level);
            i = cmd_start + consumed;
            continue;
        }
        if s == "-delete" {
            for base in bases {
                let judge = |bound: &str| crate::argv_verdict(&shell_words::join(["rm", "-r", bound]));
                match frozen_reach::judged_over(base, walk, judge) {
                    Verdict::Denied => return Verdict::Denied,
                    Verdict::Allowed(l) => level = level.max(l),
                }
            }
            i += 1;
            continue;
        }
        if !s.starts_with('-') {
            i += 1;
            continue;
        }
        if s.starts_with("-O") {
            i += 1;
            continue;
        }
        if crate::policy::takes_next_word(safe_standalone, safe_valued, s) || s.starts_with("-newer") {
            i += 2;
            continue;
        }
        if safe_standalone.contains_flag(s) {
            i += 1;
            continue;
        }
        return Verdict::Denied;
    }
    Verdict::Allowed(level)
}

/// The words of every `-exec`, `-ok` and their `-dir` forms, whatever else the expression holds.
fn commands_run<'a>(
    tokens: &'a [Token],
    safe_standalone: &(impl FlagSet + ?Sized),
    safe_valued: &(impl FlagSet + ?Sized),
) -> Vec<&'a [Token]> {
    let mut found = Vec::new();
    let mut i = 1;
    while i < tokens.len() {
        let s = tokens[i].as_str();
        if matches!(s, "-exec" | "-execdir" | "-ok" | "-okdir") {
            let start = i + 1;
            let end = tokens[start..].iter().position(|t| *t == ";" || *t == "+").map_or(tokens.len(), |p| start + p);
            found.push(&tokens[start..end]);
            i = end + 1;
        } else {
            let valued = crate::policy::takes_next_word(safe_standalone, safe_valued, s) || s.starts_with("-newer");
            i += if valued { 2 } else { 1 };
        }
    }
    found
}

fn judge_exec(exec: &[&str], base: &str, walk: Walk) -> Verdict {
    let judge = |item: &str, shield: bool| {
        let words: Vec<String> = exec
            .iter()
            .map(|w| {
                let bound = w.replace("{}", item);
                if shield { crate::handlers::fd::synthetic_operand(&bound, w, item) } else { bound }
            })
            .collect();
        let _mark = crate::cst::netargs::enter(true);
        crate::argv_verdict(&shell_words::join(&words))
    };
    let verdict = frozen_reach::judged_over(base, walk, |bound| {
        let item = if bound.ends_with("/f") { format!("{bound}{}", crate::parse::UNKNOWN_CONTENT) } else { bound.to_string() };
        judge(&item, true)
    });
    // A match's name is text nobody has seen, so the command must also stand one that is code.
    let embedded = exec.iter().any(|w| w.contains("{}") && *w != "{}");
    crate::cst::opaque::refused_as_any_content(verdict, embedded, |probe| judge(probe, false))
}

fn leading_bases(tokens: &[Token]) -> (usize, Vec<&str>) {
    let mut i = 1;
    while i < tokens.len() {
        match tokens[i].as_str() {
            "-H" | "-L" | "-P" => i += 1,
            "-D" => i += 2,
            s if s.starts_with("-O") => i += 1,
            _ => break,
        }
    }
    let leading: Vec<&str> = tokens
        .get(i..)
        .unwrap_or(&[])
        .iter()
        .take_while(|t| !t.as_str().starts_with('-') && !matches!(t.as_str(), "(" | ")" | "!" | ","))
        .map(Token::as_str)
        .collect();
    let start = i + leading.len();
    let bases = if leading.is_empty() { vec!["."] } else { leading };
    (start, bases)
}

fn judge_exec_action(exec: &[&str], bases: &[&str], execdir: bool, maxdepth_zero: bool, walk: Walk) -> Verdict {
    if crate::handlers::fd::climbs_past_placeholder(exec) {
        return Verdict::Denied;
    }
    let _execdir_guard = execdir.then(|| crate::handlers::direct_script::enter_execdir(env_path_includes_cwd()));
    let mut level = SafetyLevel::Inert;
    for base in bases {
        let mut runs_in = vec![(crate::pathctx::cwd(), (*base).to_string())];
        if execdir {
            if base.trim_end_matches('/').rsplit('/').next() == Some("..") {
                return Verdict::Denied;
            }
            runs_in.extend(execdir_directories(base));
            if !maxdepth_zero {
                match judge_execdir_unknown_folder(exec, base) {
                    Verdict::Denied => return Verdict::Denied,
                    Verdict::Allowed(l) => level = level.max(l),
                }
            }
        }
        for (dir, item_base) in runs_in {
            let _there = crate::pathctx::enter_cwd(dir);
            let mut verdict = judge_exec(exec, &item_base, walk);
            if execdir {
                verdict = crate::handlers::fd::refused_as_an_option(
                    verdict,
                    exec,
                    |w| w.starts_with("{}"),
                    |words| crate::argv_verdict(&shell_words::join(words)),
                );
            }
            match verdict {
                Verdict::Denied => return Verdict::Denied,
                Verdict::Allowed(l) => level = level.max(l),
            }
        }
    }
    Verdict::Allowed(level)
}

fn env_path_includes_cwd() -> bool {
    std::env::var_os("PATH").is_some_and(|raw| raw.is_empty() || std::env::split_paths(&raw).any(|dir| !dir.is_absolute()))
}

fn maxdepth_is_zero(expr: &[Token], safe_standalone: &(impl FlagSet + ?Sized), safe_valued: &(impl FlagSet + ?Sized)) -> bool {
    let mut last_maxdepth: Option<&str> = None;
    let mut i = 0;
    while i < expr.len() {
        let s = expr[i].as_str();
        if matches!(s, "-exec" | "-execdir" | "-ok" | "-okdir") {
            let rest: Vec<&str> = expr[i + 1..].iter().map(Token::as_str).collect();
            let ExecEnd::Certain(rel_end) = exec_terminator(&rest) else {
                return false;
            };
            i = i + 1 + rel_end + 1;
            continue;
        }
        if s == "-maxdepth" {
            let Some(val) = expr.get(i + 1) else {
                return false;
            };
            last_maxdepth = Some(val.as_str());
            i += 2;
            continue;
        }
        if !s.starts_with('-') || s.starts_with("-O") {
            i += 1;
            continue;
        }
        if crate::policy::takes_next_word(safe_standalone, safe_valued, s) || s.starts_with("-newer") {
            i += 2;
            continue;
        }
        i += 1;
    }
    last_maxdepth == Some("0")
}

fn judge_execdir_unknown_folder(exec: &[&str], base: &str) -> Verdict {
    let has_placeholder = exec.iter().any(|w| w.contains("{}"));
    if !has_placeholder {
        let _there = crate::pathctx::enter_unresolved_cwd(None);
        let _mark = crate::cst::netargs::enter(true);
        return crate::command_verdict(&shell_words::join(exec));
    }
    let cwd = crate::pathctx::cwd();
    let resolved_base = if base.starts_with('/') {
        Some(base.to_string())
    } else if let Some(cur) = cwd
        .as_deref()
        .filter(|c| c.starts_with('/') && !crate::pathctx::folder::is_unknown(c) && *c != crate::pathctx::UNRESOLVED_CWD)
    {
        crate::pathctx::join_cwd_chdir(Some(cur), base)
    } else {
        None
    };
    const VIRTUAL_WORK: &str = "/__SAFE_CHAINS_EXECDIR_WORK__";
    const PLACEHOLDER_NAME: &str = "__safe_chains_execdir_placeholder";
    let (virtual_root, placeholder) = match resolved_base.as_deref() {
        Some(b) if !b.starts_with(['~', '$']) && b != crate::pathctx::UNRESOLVED_CWD && !crate::pathctx::folder::is_unknown(b) => {
            let prefix = b.trim_end_matches('/');
            (None, format!("{prefix}/{PLACEHOLDER_NAME}"))
        }
        _ if !base.starts_with(['/', '~', '$']) => (Some(VIRTUAL_WORK), format!("{VIRTUAL_WORK}/{PLACEHOLDER_NAME}")),
        _ => (None, format!("{}/{PLACEHOLDER_NAME}", base.trim_end_matches('/'))),
    };
    let words: Vec<String> = exec.iter().map(|w| without_dot_before_placeholder(w).replace("{}", &placeholder)).collect();
    let _there = crate::pathctx::enter_unresolved_cwd(virtual_root);
    let _mark = crate::cst::netargs::enter(true);
    crate::command_verdict(&shell_words::join(&words))
}

/// `./{}` names the same file as `{}`. The stand-in put where `{}` stands is a whole path, so a
/// `./` left in front of it would turn it back into a relative one.
fn without_dot_before_placeholder(word: &str) -> &str {
    let mut rest = word;
    while let Some(shorter) = rest.strip_prefix("./").filter(|shorter| shorter.starts_with("{}") || shorter.starts_with("./")) {
        rest = shorter;
    }
    rest
}

/// The directories `-execdir` runs its command in for one search path: the directory holding the
/// path itself (`dirname`, as find spells it, so `..` and `.` both run in `.`), and the path, which
/// holds its first level of matches. Deeper matches run further down the same tree. A path whose
/// parent cannot be named gives a directory no relative path resolves in.
/// The caller also judges from the working directory, since implementations differ on where the
/// search path itself runs.
fn execdir_directories(base: &str) -> Vec<(Option<String>, String)> {
    let cwd = crate::pathctx::cwd();
    let unnamed = || Some(crate::pathctx::UNRESOLVED_CWD.to_string());
    let trimmed = base.trim_end_matches('/');
    let parent = match trimmed.rfind('/') {
        _ if trimmed.is_empty() => Some("/"),
        None if trimmed.starts_with('~') || trimmed.contains('$') || trimmed.contains(crate::cst::eval::TAGGED_PREFIX) => None,
        None => Some("."),
        Some(at) if trimmed[at..].contains('$') || trimmed[at..].contains(crate::cst::eval::TAGGED_PREFIX) => None,
        Some(at) => Some(match trimmed[..at].trim_end_matches('/') {
            "" => "/",
            head => head,
        }),
    };
    let parent = parent.map_or_else(unnamed, |p| crate::pathctx::join_cwd_chdir(cwd.as_deref(), p).or_else(|| cwd.clone()));
    let own = crate::pathctx::join_cwd_chdir(cwd.as_deref(), base).or_else(|| cwd.clone());
    if base.starts_with(['/', '~', '$']) {
        vec![(parent, base.to_string()), (own, base.to_string())]
    } else {
        let leaf = trimmed.rsplit('/').next().unwrap_or(".");
        let parent_item = if leaf.is_empty() || leaf == "." { "." } else { leaf };
        vec![(parent, parent_item.to_string()), (own, ".".to_string())]
    }
}

pub(in crate::handlers::coreutils) fn dispatch(cmd: &str, tokens: &[Token]) -> Option<Verdict> {
    match cmd {
        "find" => Some(is_safe_find(tokens)),
        _ => None,
    }
}

pub(in crate::handlers::coreutils) fn command_docs() -> Vec<crate::docs::CommandDoc> {
    vec![crate::docs::CommandDoc::handler(
        "find",
        "https://www.gnu.org/software/findutils/manual/html_mono/find.html",
        "Read-only predicates and actions allowed (tests like -name/-type/-size, -print/-ls/-prune, \
             operators, positional and global options). -exec/-execdir allowed when the executed \
             command is itself safe (each `{}` binds to the traversal path).",
        "fs",
    )]
}

#[cfg(test)]
mod tests {
    use crate::is_safe_command;
    fn check(cmd: &str) -> bool {
        is_safe_command(cmd)
    }

    safe! {
        find_name: "find . -name '*.rb'",
        find_type_name: "find . -type f -name '*.py'",
        find_maxdepth: "find /tmp -maxdepth 2",
        find_print: "find . -name '*.log' -print",
        find_print0: "find . -name '*.log' -print0",
        find_exec_grep_l: "find . -name '*.rb' -exec grep -l pattern {} \\;",
        find_exec_grep_l_plus: "find . -name '*.rb' -exec grep -l pattern {} +",
        find_exec_cat: "find . -exec cat {} \\;",
        find_execdir_cat: "find . -execdir cat -- {} \\;",
        find_execdir_grep: "find . -execdir grep pattern ./{} \\;",
        find_exec_grep_safe: "find . -name '*.py' -exec grep pattern {} +",
        find_exec_nested_bash_safe: "find . -exec bash -c 'git status' \\;",
        // engine-authoritative: deleting WORKTREE files via -exec is admitted at developer
        // ({} binds to the find path, so these stay inside the worktree).
        find_exec_rm: "find . -exec rm {} \\;",
        find_exec_rm_rf: "find . -exec rm -rf {} +",
        // `-delete` delegates like `-exec rm -r {}`, so a WORKTREE base is admitted for the same
        // reason and an out-of-worktree base still refuses (see the denied list).
        find_delete: "find . -name '*.tmp' -delete",
        find_type_delete: "find . -type f -name '*.bak' -delete",
        find_delete_after_valued: "find . -mtime -7 -delete",
        find_execdir_unsafe: "find . -execdir rm -- {} \\;",
        // Allowlist coverage: `-`-prefixed VALUES of valued primaries aren't mistaken for primaries.
        find_size_negative: "find . -size -1M",
        find_mtime_negative: "find . -mtime -7 -type f",
        find_perm_dash: "find . -perm -644",
        find_newer: "find . -newer ref.txt",
        find_newermt: "find . -newermt 2024-01-01",
        find_mindepth_maxdepth: "find . -mindepth 1 -maxdepth 3 -type d",
        find_empty: "find . -empty",
        find_not_operator: "find . -not -name '*.tmp'",
        find_or_operator: "find . -name '*.rb' -o -name '*.py'",
        find_printf: "find . -printf '%p\\n'",
        find_help: "find --help",
        // A filename that looks like an action is just the value of `-name` (the old denylist
        // false-DENIED this; the allowlist skips the value correctly).
        find_name_dash_delete_value: "find . -name -delete",
        // Regression (fuzzer, crash-*): a TRAILING `-D` (advances the leading-option scan by 2)
        // overran `tokens[i..]` and panicked the hook. All 6 crash inputs minimize to a bare `-D`
        // (or global opts) as the last token; each is a harmless no-op find that must not panic.
        find_trailing_D: "find -D",
        find_global_L_trailing_D: "find -L -D",
        find_global_H_P_trailing_D: "find -H -P -D",
    }

    denied! {
        find_delete_outside_denied: "find /etc -name '*.tmp' -delete",
        // a leading global option must not hide the real path: base is /etc, not the cwd.
        find_global_opt_L_system: "find -L /etc -exec rm -rf {} \\;",
        find_global_opt_P_system: "find -P / -exec rm {} \\;",
        find_global_opt_O_system: "find -O3 /etc -exec rm {} \\;",
        find_global_opt_D_system: "find -D tree /etc -exec rm {} \\;",
        find_ok_denied: "find . -ok rm {} \\;",
        find_okdir_denied: "find . -okdir rm {} \\;",
        find_exec_nested_bash_chain_denied: "find . -exec bash -c 'ls && rm -rf /' \\;",
        find_type_delete_home_denied: "find ~ -type f -name '*.bak' -delete",
        find_fprint_denied: "find . -fprint /tmp/list.txt",
        find_fprint0_denied: "find . -fprint0 /tmp/list.txt",
        find_fls_denied: "find . -fls /tmp/list.txt",
        find_fprintf_denied: "find . -fprintf /tmp/list.txt '%p'",
        // Allowlist fail-closed wins: an unknown/newer/BSD primary denies by OMISSION (the old
        // denylist would have allowed anything it hadn't enumerated).
        find_unknown_primary_denied: "find . -frobnicate",
        find_delete_after_valued_outside_denied: "find /etc -mtime -7 -delete",
        find_unknown_action_after_test_denied: "find . -type f -flushcache",
    }
}

#[cfg(test)]
mod proptests {
    // Property tests for the pure-logic functions in this file: `dispatch` and `is_safe_find`.
    // Each property asserts a real invariant of one of those functions:
    //   - `dispatch` is a thin router: a property states its exact routing contract.
    //   - `is_safe_find` is the read-only allowlist walk; properties state the deny-by-omission
    //     arm (a non-allow-listed primary forces Denied), and the read-only-monotone case
    //     (a known-safe primary appended to an already-allowed expression does not flip it).
    use super::{dispatch, is_safe_find};
    use crate::parse::Token;
    use crate::verdict::Verdict;
    use proptest::prelude::*;

    /// A token composed solely of read-only allow-listed standalone primaries (`-print`,
    /// `-print0`, `-ls`, `-prune`, `-quit`, `-readable`, `-writable`, `-executable`, `-empty`,
    /// `-true`, `-false`, `-depth`, `-xdev`, …) and a benign `-`-free tail. None of these
    /// performs a write that crosses the worktree, none takes a value, and none changes the
    /// predicate's verdict beyond the read-only band. Composing them is the property the
    /// walk's "standalone advances by 1" branch promises.
    fn arb_read_only_primary() -> impl Strategy<Value = String> {
        prop_oneof![
            Just("-print".to_string()),
            Just("-print0".to_string()),
            Just("-ls".to_string()),
            Just("-prune".to_string()),
            Just("-quit".to_string()),
            Just("-readable".to_string()),
            Just("-writable".to_string()),
            Just("-executable".to_string()),
            Just("-empty".to_string()),
            Just("-true".to_string()),
            Just("-false".to_string()),
            Just("-depth".to_string()),
            Just("-xdev".to_string()),
        ]
    }

    /// A token that the deny-by-omission arm catches: starts with `-`, is NOT a leading global
    /// option (`-H`/`-L`/`-P`/`-D`/`-O*`), is NOT `-exec`/`-execdir`/`-delete` (which have
    /// dedicated delegation branches), and is NOT in the standalone or valued allowlists in
    /// `commands/search/find.toml`. Such a token is a primary the registry doesn't know, so
    /// the walk must hit the explicit `Verdict::Denied` arm at the bottom of the loop.
    fn arb_unknown_primary() -> impl Strategy<Value = String> {
        prop_oneof![
            // outright unknowns (the BSD/macOS `-fprint` family is in the engine's interceptor
            // layer too, but here we hit the handler's own allowlist-fail-closed branch).
            Just("-frobnicate".to_string()),
            Just("-flushcache".to_string()),
            Just("-z".to_string()),
            Just("-E".to_string()),
            // well-known deny-by-omission primaries documented in find's toml `[command.output]`.
            Just("-fprint".to_string()),
            Just("-fprint0".to_string()),
            Just("-fprintf".to_string()),
            Just("-fls".to_string()),
            Just("-ok".to_string()),
            Just("-okdir".to_string()),
        ]
    }

    /// An arbitrary token the walk must accept as a benign operand: arbitrary-but-non-empty text
    /// that does not start with `-`, so it gets classified as a path operand or a valued
    /// primary's value rather than a primary. Used to vary the suffix without forcing the walk
    /// into a deny branch.
    fn arb_benign_operand() -> impl Strategy<Value = String> {
        "[a-zA-Z0-9_./]{1,16}".prop_filter("must not start with a dash", |s| !s.starts_with('-'))
    }

    proptest! {
        // Differential. `dispatch`'s contract is a one-arm router on `cmd`: it forwards
        // `find` to `is_safe_find` and returns `None` for anything else. Wrapping the
        // forward in `Some(_)` must therefore mirror `is_safe_find` exactly. A regression
        // that lost the `Some(...)` wrapper, swapped arms, or skipped the call would fail
        // here on the very first generated input.
        #[test]
        fn dispatch_routes_find_to_is_safe_find_with_some_wrapper(
            args in proptest::collection::vec(any::<String>(), 0..16),
        ) {
            let mut tokens: Vec<Token> = Vec::with_capacity(args.len() + 1);
            tokens.push(Token::from_test("find"));
            for a in &args {
                tokens.push(Token::from_test(a));
            }
            proptest::prop_assert_eq!(
                dispatch("find", &tokens),
                Some(is_safe_find(&tokens)),
                "tokens after program name: {:?}",
                &args[..],
            );
        }

        // Differential (complement). The non-`find` arm of `dispatch` returns `None` for
        // every input — there is no path by which a non-`find` command name ever reaches a
        // verdict. A regression that defaulted to `Some(Allowed(Inert))` instead of `None`
        // would let every command through `find.rs` and silently bypass the rest of the
        // classifier. The cmd list is built as `String` (`select` over `&str` would yield
        // `&str` and trip `needless_borrow`); `cmd.as_str()` then gives the uniform `&str`
        // both consumers need.
        #[test]
        fn dispatch_returns_none_for_every_non_find_command(
            cmd in proptest::sample::select(vec![
                "".to_string(), "ls".to_string(), "cat".to_string(),
                "grep".to_string(), "tar".to_string(),
                "FIND".to_string(), "FIND ".to_string(), "Find".to_string(),
                "findutils".to_string(), "-find".to_string(), "_find".to_string(),
                "find-extra".to_string(), "xfind".to_string(),
            ]),
            args in proptest::collection::vec(any::<String>(), 0..8),
        ) {
            let mut tokens: Vec<Token> = Vec::with_capacity(args.len() + 1);
            tokens.push(Token::from_test(cmd.as_str()));
            for a in &args {
                tokens.push(Token::from_test(a));
            }
            proptest::prop_assert_eq!(
                dispatch(cmd.as_str(), &tokens),
                None,
                "non-find cmd `{}` must return None, got Some",
                cmd,
            );
        }

        // Invariant (allowlist fail-closed). The walk's terminal branch is the explicit
        // `return Verdict::Denied` for any primary the registry doesn't list. Promising
        // that branch is reachable is the *point* of the allowlist — the old denylist
        // falsely admitted primaries it hadn't enumerated. For any expression made of
        // a benign worktree base plus a deny-by-omission primary (anywhere — leading,
        // middle, trailing), `is_safe_find` must deny. A regression that accidentally
        // swallowed the primary, treated it as a value, or added it to the allowlist
        // would surface here.
        #[test]
        fn is_safe_find_denies_any_unknown_primary_regardless_of_position(
            unknown in arb_unknown_primary(),
            position in 0usize..=2,
            suffix in proptest::collection::vec(arb_read_only_primary(), 0..4),
        ) {
            // Build the expression: `find . [read-only prefix] <unknown> [read-only suffix]`.
            // `position` selects whether the unknown primary sits first, second, or last
            // (position 0/1 within the test primaries), so a position-sensitive bug in the
            // walk (off-by-one after a valued primary, e.g.) fails the property.
            let mut tokens: Vec<Token> = vec![Token::from_test("find"), Token::from_test(".")];
            match position {
                0 => {
                    tokens.push(Token::from_test(&unknown));
                    tokens.extend(suffix.iter().map(|s| Token::from_test(s)));
                }
                _ => {
                    tokens.push(Token::from_test("-print"));
                    if position == 1 {
                        tokens.push(Token::from_test(&unknown));
                    }
                    tokens.extend(suffix.iter().map(|s| Token::from_test(s)));
                    if position == 2 {
                        tokens.push(Token::from_test(&unknown));
                    }
                }
            }
            proptest::prop_assert_eq!(
                is_safe_find(&tokens),
                Verdict::Denied,
                "deny-by-omission primary `{}` at position {} of {:?} was not denied",
                unknown,
                position,
                &tokens[..],
            );
        }

        // Metamorphic. Once `is_safe_find` has classified an expression as Allowed, appending
        // a read-only standalone primary (one whose allowlist presence advances the cursor
        // by exactly one token and adds no destructive capacity) must keep the verdict
        // unchanged. The test composes a benign worktree expression with an arbitrary
        // read-only primary tail and asserts the tail-appended expression classifies
        // identically — Allowed iff Allowed, exactly the property the walk's
        // `safe_standalone.contains_flag(s)` branch implements. A regression that, say,
        // re-classified the expression from scratch on every primary (or made the tail's
        // safety decision depend on what came before) would flip the verdict here.
        #[test]
        fn is_safe_find_verdict_is_invariant_under_appending_a_read_only_standalone_primary(
            prefix_primaries in proptest::collection::vec(arb_read_only_primary(), 0..4),
            tail_primary in arb_read_only_primary(),
            operand in arb_benign_operand(),
        ) {
            let base = {
                let mut tokens: Vec<Token> = vec![Token::from_test("find"), Token::from_test(".")];
                for p in &prefix_primaries {
                    tokens.push(Token::from_test(p));
                }
                tokens.push(Token::from_test(&operand));
                tokens
            };
            let tail = {
                let mut tokens = base.clone();
                tokens.push(Token::from_test(&tail_primary));
                tokens
            };
            proptest::prop_assert_eq!(
                is_safe_find(&base),
                is_safe_find(&tail),
                "appending `{}` to {:?} flipped the verdict: base -> {:?}, tail -> {:?}",
                tail_primary,
                &base[..],
                is_safe_find(&base),
                is_safe_find(&tail),
            );
        }
    }
}
