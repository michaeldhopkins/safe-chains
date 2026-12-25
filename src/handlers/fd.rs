//! `fd` is a read-only file finder, EXCEPT `-x/--exec` and `-X/--exec-batch`, which run a command
//! per result (or once for all results) — the same arbitrary-command entry point as `find -exec`.
//! So this handler delegates the inner command to the classifier, bound to each search path, and
//! routes the non-exec case to the TOML flag grammar. All flag data lives in
//! `commands/search/fd.toml`; this file is dispatch logic only.
use crate::parse::Token;
use crate::registry;
use crate::verdict::{SafetyLevel, Verdict};

const EXEC_FLAGS: &[&str] = &["-x", "--exec", "-X", "--exec-batch"];

pub fn check_fd(tokens: &[Token]) -> Verdict {
    let Some(xi) = tokens.iter().position(|t| EXEC_FLAGS.contains(&t.as_str())) else {
        // No exec: a plain search — validate flags against the TOML grammar.
        return registry::try_fallback_grammar("fd", tokens).unwrap_or(Verdict::Denied);
    };
    // The pre-exec portion is an ordinary fd search; its flags must still be valid (an unknown
    // flag denies) — reuse the same grammar on just that slice.
    match registry::try_fallback_grammar("fd", &tokens[..xi]) {
        Some(Verdict::Allowed(_)) => {}
        _ => return Verdict::Denied,
    }
    // The exec command runs to a `;`/`+` terminator or the end of the line.
    let cmd_start = xi + 1;
    let cmd_end = tokens[cmd_start..]
        .iter()
        .position(|t| *t == ";" || *t == "+")
        .map(|p| cmd_start + p)
        .unwrap_or(tokens.len());
    let exec: Vec<&str> = tokens[cmd_start..cmd_end].iter().map(Token::as_str).collect();
    // Words after the terminator are not read, and fd runs a second `-x` found among them.
    let trailing = cmd_end + 1 < tokens.len();
    if cmd_start >= cmd_end || trailing || climbs_past_placeholder(&exec) {
        return Verdict::Denied;
    }
    // `{}` is substituted with each matched path, which lives UNDER fd's search path(s). Bind it to
    // a path under each — deny-absorbing, so a system/home search denies. Every bare pre-exec operand
    // is a candidate base (the pattern is benign worktree, `--search-path`/`--base-directory` VALUES
    // are real bases), plus fd's default `.`.
    let mut bases: Vec<&str> = tokens[1..xi].iter().map(Token::as_str).filter(|s| !s.starts_with('-')).collect();
    bases.push(".");
    // With no `{}` placeholder, fd APPENDS each matched path as a trailing argument (`fd -X cat`
    // runs `cat <matches>`), so the path must still be bound in that form or a `/etc` search leaks.
    let has_placeholder = tokens[cmd_start..cmd_end].iter().any(|t| t.as_str().contains('{'));
    let words: Vec<&str> = tokens[1..xi].iter().map(Token::as_str).collect();
    let hidden = crate::engine::resolve::frozen_reach::fd_lists_hidden(&words);
    let follow = crate::engine::resolve::frozen_reach::fd_follows(&words);
    let walk = crate::engine::resolve::frozen_walk::Walk::items(hidden, follow);
    let judge = |bound: &str, shield: bool| {
        let mut words: Vec<String> = tokens[cmd_start..cmd_end]
            .iter()
            .map(|t| {
                let word = bind_placeholders(t.as_str(), bound);
                if shield { synthetic_operand(&word, t.as_str(), bound) } else { word }
            })
            .collect();
        if !has_placeholder {
            words.push(bound.to_string());
        }
        let _mark = crate::cst::netargs::enter(true);
        crate::argv_verdict(&shell_words::join(&words))
    };
    let mut level = SafetyLevel::Inert;
    for base in &bases {
        match crate::engine::resolve::frozen_reach::judged_over(base, walk, |bound| judge(bound, true)) {
            Verdict::Denied => return Verdict::Denied,
            Verdict::Allowed(l) => level = level.max(l),
        }
    }
    let level = refused_as_an_option(
        Verdict::Allowed(level),
        &exec,
        |word| word.starts_with("{/}") || word.starts_with("{/.}"),
        |words| crate::argv_verdict(&shell_words::join(words)),
    );
    // A match's name is text nobody has seen, so the command must also stand one that is code.
    let embedded = exec.iter().any(|w| w.contains('{') && !matches!(*w, "{}" | "{/}" | "{//}" | "{.}" | "{/.}"));
    crate::cst::opaque::refused_as_any_content(level, embedded, |probe| judge(probe, false))
}

/// `verdict`, refused when a flag nobody declares is refused where a word that is a bare file name
/// stands.
pub(crate) fn refused_as_an_option(
    verdict: Verdict,
    exec: &[&str],
    is_bare_name: impl Fn(&str) -> bool,
    judge: impl Fn(&[&str]) -> Verdict,
) -> Verdict {
    if !exec.iter().any(|word| is_bare_name(word)) {
        return verdict;
    }
    [crate::cst::opaque::FLAG_PROBE, crate::cst::opaque::SHORT_PROBE]
        .iter()
        .fold(verdict, |verdict, probe| {
            let words: Vec<&str> = exec.iter().map(|word| if is_bare_name(word) { *probe } else { *word }).collect();
            crate::cst::opaque::refused_as_content(verdict, judge(&words))
        })
}

/// A word built by GLUING a match onto a literal prefix is as unknowable as the bare match.
///
/// `fd -x cat /etc/{}` binds `{}` under the worktree, so the operand reads `/etc/<some worktree
/// filename>` — a path at the machine rung whose last component nobody chose. The shield was
/// asked about the stand-in and cleared it, and a checkout containing a file called `shadow` then
/// read `/etc/shadow`. Only words that actually carried a placeholder are affected; a literal the
/// caller wrote stays literal, so the shield can still be asked about it properly.
pub(crate) fn synthetic_operand(bound_word: &str, original: &str, bound: &str) -> String {
    use crate::engine::resolve::locus::{UNKNOWABLE_ITEM, read_locus};
    let stand_in = bound_word != bound || bound.ends_with("/f") || bound.ends_with(crate::parse::UNKNOWN_CONTENT);
    if stand_in && bound_word != original && read_locus(bound_word) >= crate::engine::facet::LocalLocus::User {
        return UNKNOWABLE_ITEM.to_string();
    }
    bound_word.to_string()
}

/// Whether a `..` follows a match placeholder anywhere in the command it runs.
///
/// The stand-in is a file one level below the search path, but a match can be the search path
/// itself, so `{}/..` and `cd {} && rm -rf ..` reach the directory above it. A `..` after the
/// placeholder, in the same word or a later one (`env -C {} rm -rf ..`), is refused.
pub(crate) fn climbs_past_placeholder(words: &[&str]) -> bool {
    let joined = words.join(" ");
    ["{//}", "{/.}", "{/}", "{.}", "{}"]
        .iter()
        .filter_map(|p| joined.find(p))
        .min()
        .is_some_and(|at| joined[at..].contains(".."))
}

/// fd's placeholders (`{}` full path, `{.}` no-ext, `{/}` basename, `{//}` parent, `{/.}` basename
/// no-ext) all name the matched file — bind each to the traversal-bound path. Longest tokens first
/// so `{//}` isn't partially eaten by `{}`.
fn bind_placeholders(tok: &str, bound: &str) -> String {
    tok.replace("{//}", bound)
        .replace("{/.}", bound)
        .replace("{/}", bound)
        .replace("{.}", bound)
        .replace("{}", bound)
}

#[cfg(test)]
mod tests {
    use crate::is_safe_command;

    fn check(cmd: &str) -> bool {
        is_safe_command(cmd)
    }

    safe! {
        // plain search (the non-exec fallback grammar)
        bare: "fd",
        pattern: "fd pattern",
        flags: "fd --type f --hidden pattern",
        pattern_and_path: "fd pattern src",
        ext_valued: "fd -e rs",
        // exec delegates to a safe inner command, bound under the worktree
        exec_echo: "fd -x echo {}",
        exec_wc: "fd pattern -x wc -l {}",
        exec_batch_cat_worktree: "fd -X cat",
        exec_rm_worktree: "fd -x rm {}", // worktree destroy is editor-level (like `rm ./f`)
        exec_placeholder_variants: "fd -x cat {//}/{/}",
    }

    denied! {
        // exec into a SYSTEM search path denies through the inner command's locus
        exec_system_read: "fd /etc -x cat {}",
        exec_batch_system: "fd /etc -X cat",
        exec_system_glued_placeholder: "fd -x rm /etc/{}",
        exec_search_path_flag_system: "fd --search-path /etc -X cat",
        // an unknown search flag before the exec still denies
        unknown_flag: "fd --evil",
        unknown_flag_before_exec: "fd --evil -x echo {}",
        // a dangling exec with no command
        empty_exec: "fd -x",
        // fd reads on after the `;` that ends a command: a second command, or another search path
        second_exec: "fd . -x ls ';' -x rm /etc/hosts",
        second_exec_batch: "fd . -X ls ';' -X rm /etc/hosts",
        search_path_after_exec: "fd . -x ls ';' /etc",
    }

    use proptest::prelude::*;
    proptest! {
        /// Only the first command is judged, so no word may follow the terminator that ends it.
        #[test]
        fn nothing_after_the_exec_terminator_is_approved_unread(
            first in prop::sample::select(vec!["-x", "--exec", "-X", "--exec-batch"]),
            second in prop::sample::select(vec!["-x", "--exec", "-X", "--exec-batch", "--search-path", "-d 1"]),
            tail in "[a-z/]{1,8}",
        ) {
            let line = format!("fd src {first} ls ';' {second} {tail}");
            prop_assert!(!crate::is_safe_command(&line), "{}", line);
            let alone = format!("fd src {first} ls ';'");
            prop_assert!(crate::is_safe_command(&alone), "{}", alone);
        }

        /// fd's `-x`/`-X` is a delegation flag exactly like `find -exec`: the finder's verdict must
        /// FOLLOW the inner command bound to the search path. A read/write inner command over a SYSTEM
        /// base must deny; the same over the worktree must allow. Guards the class the way find's own
        /// exec tests do — a regression that stopped delegating (allowing everything, or denying
        /// everything) fails here.
        #[test]
        fn fd_exec_follows_the_inner_command_locus(
            inner in prop::sample::select(vec!["cat", "od", "base64", "wc -l"]),
        ) {
            // System base → the inner read of a system path denies.
            let sys = format!("fd /etc -x {} {{}}", inner);
            prop_assert!(!crate::is_safe_command(&sys), "system search must deny: {}", sys);
            // Worktree base → the same read allows.
            let wt = format!("fd src -x {} {{}}", inner);
            prop_assert!(crate::is_safe_command(&wt), "worktree search must allow: {}", wt);
        }

        /// A batch exec with NO placeholder (`fd <base> -X <cmd>`) appends the match as a trailing arg;
        /// it must gate the base identically to the placeholder form — never a silent leak.
        #[test]
        fn a_climb_anywhere_after_a_placeholder_is_seen(
            placeholder in prop::sample::select(vec!["{}", "{//}", "{/}", "{.}", "{/.}"]),
            before in "[a-z /]{0,8}",
            between in "[a-z /]{0,8}",
            split in any::<bool>(),
        ) {
            let climb = format!("{between}/..");
            let words: Vec<&str> = if split { vec![&before, placeholder, &climb] } else { vec![placeholder, &climb] };
            prop_assert!(super::climbs_past_placeholder(&words));
            let earlier = format!("../{before}");
            prop_assert!(!super::climbs_past_placeholder(&[&earlier, placeholder, &between]));
        }

        #[test]
        fn fd_batch_without_placeholder_gates_the_base(
            reader in prop::sample::select(vec!["cat", "od", "base64"]),
        ) {
            let sys = format!("fd /etc -X {}", reader);
            prop_assert!(!crate::is_safe_command(&sys), "batch system read must deny: {}", sys);
        }
    }
}
