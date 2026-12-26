//! `fd` is a read-only file finder, EXCEPT `-x/--exec` and `-X/--exec-batch`, which run a command
//! per result (or once for all results) — the same arbitrary-command entry point as `find -exec`.
//! So this handler delegates the inner command to the classifier, bound to each search path, and
//! routes the non-exec case to the TOML flag grammar. All flag data lives in
//! `commands/search/fd.toml`; this file is dispatch logic only.
mod nesting;

use crate::parse::Token;
use crate::policy::FlagSet;
use crate::registry;
use crate::verdict::{SafetyLevel, Verdict};

const PLACEHOLDERS: [&str; 5] = ["{//}", "{/.}", "{/}", "{.}", "{}"];

struct FdWord {
    text: String,
    placeholder: bool,
    embedded: bool,
    leading: Option<&'static str>,
}

fn expand_fd_word(word: &str, bound: &str) -> FdWord {
    let (mut text, mut placeholder, mut leading, mut i) = (String::new(), false, None, 0);
    while i < word.len() {
        let rest = &word[i..];
        if let Some(ch) = rest.starts_with("{{").then_some('{').or_else(|| rest.starts_with("}}").then_some('}')) {
            text.push(ch);
            i += 2;
        } else if let Some(&p) = PLACEHOLDERS.iter().find(|&&p| rest.starts_with(p) && !rest[p.len()..].starts_with('}')) {
            if i == 0 {
                leading = Some(p);
            }
            text.push_str(bound);
            placeholder = true;
            i += p.len();
        } else {
            let ch = rest.chars().next().unwrap_or_default();
            text.push(ch);
            i += ch.len_utf8();
        }
    }
    FdWord { text, placeholder, embedded: placeholder && leading.is_none_or(|p| word != p), leading }
}

fn strips_cwd_prefix(words: &[&str]) -> bool {
    words.iter().any(|w| {
        *w == "--strip-cwd-prefix"
            || (w.starts_with("--strip-cwd-prefix=") && !matches!(*w, "--strip-cwd-prefix=auto" | "--strip-cwd-prefix=never"))
    })
}

struct FdParsed<'a> {
    own: Vec<Token>,
    groups: Vec<Vec<&'a str>>,
    bases: Vec<&'a str>,
    base_dirs: Vec<&'a str>,
}

fn exec_kind_of(word: &str) -> Option<bool> {
    match word {
        "-x" | "--exec" => Some(false),
        "-X" | "--exec-batch" => Some(true),
        _ => None,
    }
}

fn fd_takes_next_word(word: &str) -> bool {
    let Some((standalone, valued)) = registry::fallback_flag_sets("fd") else {
        return true;
    };
    if crate::policy::takes_next_word(standalone, valued, word) {
        return true;
    }
    if !word.starts_with('-') || word.starts_with("--") || word.len() <= 2 {
        return false;
    }
    let letters: Vec<char> = word[1..].chars().collect();
    letters
        .iter()
        .position(|c| valued.iter().any(|v| v.len() == 2 && v.ends_with(*c) && !standalone.contains_flag(v)))
        .is_some_and(|at| at + 1 == letters.len())
}

fn push_fd_group<'a>(group: Vec<&'a str>, at_line_end: bool, groups: &mut Vec<Vec<&'a str>>, bases: &mut Vec<&'a str>) -> bool {
    if group.is_empty() || climbs_past_placeholder(&group) || group.iter().any(|w| crate::cst::check::is_opaque_value(w)) {
        return false;
    }
    if let Some(first_term) = group.iter().position(|w| *w == crate::cst::opaque::TERM_PROBE) {
        let tail = &group[first_term + 1..];
        if first_term == 0
            || !at_line_end
            || tail
                .iter()
                .any(|w| w.starts_with('-') || *w == crate::cst::opaque::TERM_PROBE || *w == crate::parse::UNKNOWN_CONTENT)
        {
            return false;
        }
        groups.push(group[..first_term].to_vec());
        bases.extend_from_slice(tail);
    }
    groups.push(group);
    true
}

fn parse_fd(tokens: &[Token]) -> Option<FdParsed<'_>> {
    let mut own = vec![tokens.first()?.clone()];
    let mut groups = Vec::new();
    let mut bases = Vec::new();
    let mut base_dirs = Vec::new();
    let mut exec_kind: Option<bool> = None;
    let mut after_dd = false;
    let mut prev_takes_value = false;
    let mut i = 1;
    while i < tokens.len() {
        let s = tokens[i].as_str();
        if after_dd {
            own.push(tokens[i].clone());
            bases.push(s);
            i += 1;
            continue;
        }
        if s == "--" {
            if prev_takes_value {
                return None;
            }
            after_dd = true;
            own.push(tokens[i].clone());
            i += 1;
            continue;
        }
        if let Some(batch) = exec_kind_of(s) {
            if prev_takes_value || exec_kind.is_some_and(|prev| prev != batch) {
                return None;
            }
            exec_kind = Some(batch);
            let cmd_start = i + 1;
            let terminator = tokens[cmd_start..].iter().position(|t| *t == ";");
            let cmd_end = terminator.map_or(tokens.len(), |p| cmd_start + p);
            let at_line_end = terminator.is_none() || cmd_end + 1 == tokens.len();
            let group: Vec<&str> = tokens[cmd_start..cmd_end].iter().map(Token::as_str).collect();
            if !push_fd_group(group, at_line_end, &mut groups, &mut bases) {
                return None;
            }
            prev_takes_value = false;
            i = terminator.map_or(tokens.len(), |_| cmd_end + 1);
            continue;
        }
        if let Some(val) = s.strip_prefix("--search-path=") {
            bases.push(val);
            prev_takes_value = false;
        } else if let Some(val) = s.strip_prefix("--base-directory=") {
            bases.push(val);
            base_dirs.push(val);
            prev_takes_value = false;
        } else if s == "--base-directory" || s == "--search-path" {
            own.push(tokens[i].clone());
            if let Some(next) = tokens.get(i + 1)
                && !next.as_str().starts_with('-')
            {
                own.push(next.clone());
                bases.push(next.as_str());
                if s == "--base-directory" {
                    base_dirs.push(next.as_str());
                }
                prev_takes_value = false;
                i += 2;
                continue;
            }
            prev_takes_value = true;
            i += 1;
            continue;
        } else {
            if !s.starts_with('-') {
                bases.push(s);
            }
            prev_takes_value = fd_takes_next_word(s);
        }
        own.push(tokens[i].clone());
        i += 1;
    }
    Some(FdParsed { own, groups, bases, base_dirs })
}

fn judge_group(exec: &[&str], bases: &[&str], walk: crate::engine::resolve::frozen_walk::Walk, strip_cwd_prefix: bool) -> Verdict {
    let scanned: Vec<FdWord> = exec.iter().map(|t| expand_fd_word(t, "")).collect();
    let has_placeholder = scanned.iter().any(|w| w.placeholder);
    let judge = |bound: &str, shield: bool| {
        let mut words: Vec<String> = exec
            .iter()
            .map(|orig| {
                let expanded = expand_fd_word(orig, bound);
                if shield && expanded.placeholder { synthetic_operand(&expanded.text, orig, bound) } else { expanded.text }
            })
            .collect();
        if !has_placeholder {
            words.push(bound.to_string());
        }
        let _mark = crate::cst::netargs::enter(true);
        crate::argv_verdict(&shell_words::join(&words))
    };
    let _conc = crate::pathctx::line_links::enter_concurrent();
    let run_once = || {
        let mut level = SafetyLevel::Inert;
        for base in bases {
            match crate::engine::resolve::frozen_reach::judged_over(base, walk, |bound| judge(bound, true)) {
                Verdict::Denied => return Verdict::Denied,
                Verdict::Allowed(l) => level = level.max(l),
            }
        }
        let option_words: Vec<&str> =
            if !has_placeholder && strip_cwd_prefix { exec.iter().copied().chain(["{}"]).collect() } else { exec.to_vec() };
        let level = refused_as_an_option(
            Verdict::Allowed(level),
            &option_words,
            |word| expand_fd_word(word, "").leading.is_some_and(|p| p == "{/}" || p == "{/.}" || strip_cwd_prefix),
            |words| crate::argv_verdict(&shell_words::join(words)),
        );
        let embedded = scanned.iter().any(|w| w.embedded);
        crate::cst::opaque::refused_as_any_content(level, embedded, |probe| judge(probe, false))
    };
    crate::cst::link_effects::judge_twice(run_once, Verdict::combine, || Verdict::Denied)
}

pub fn check_fd(tokens: &[Token]) -> Verdict {
    let Some(parsed) = parse_fd(tokens) else {
        return Verdict::Denied;
    };
    if parsed.groups.is_empty() {
        return registry::try_fallback_grammar("fd", tokens).unwrap_or(Verdict::Denied);
    }
    let Some(_level) = nesting::enter() else {
        return Verdict::Denied;
    };
    match registry::try_fallback_grammar("fd", &parsed.own) {
        Some(Verdict::Allowed(_)) => {}
        _ => return Verdict::Denied,
    }
    let mut bases = parsed.bases;
    bases.push(".");
    let words: Vec<&str> = parsed.own[1..].iter().map(Token::as_str).collect();
    let hidden = crate::engine::resolve::frozen_reach::fd_lists_hidden(&words);
    let follow = crate::engine::resolve::frozen_reach::fd_follows(&words);
    let strip_cwd_prefix = strips_cwd_prefix(&words);
    let walk = crate::engine::resolve::frozen_walk::Walk::items(hidden, follow);
    let judge_all = |bases: &[&str]| {
        parsed
            .groups
            .iter()
            .try_fold(SafetyLevel::Inert, |level, group| match judge_group(group, bases, walk, strip_cwd_prefix) {
                Verdict::Allowed(l) => Some(level.max(l)),
                Verdict::Denied => None,
            })
    };
    let Some(mut level) = judge_all(&bases) else {
        return Verdict::Denied;
    };
    for dir in &parsed.base_dirs {
        let joined = crate::pathctx::join_cwd_chdir(crate::pathctx::cwd().as_deref(), dir)
            .or_else(|| dir.split('/').any(|part| part == "..").then(|| crate::pathctx::UNRESOLVED_CWD.to_string()));
        let _there = crate::pathctx::enter_cwd(joined);
        let Some(dir_level) = judge_all(&["."]) else {
            return Verdict::Denied;
        };
        level = level.max(dir_level);
    }
    Verdict::Allowed(level)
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

#[cfg(test)]
mod tests {
    use super::expand_fd_word;
    use crate::is_safe_command;

    #[test]
    fn fd_parsing_grows_with_the_line_not_with_the_nesting() {
        for groups in [10, 20, 40, 80] {
            let line = format!("{}echo hi", "fd a -x ".repeat(groups));
            let before = crate::cst::budget::parsed_bytes();
            assert!(!is_safe_command(&line), "{groups} nested groups");
            let parsed = crate::cst::budget::parsed_bytes() - before;
            assert!(parsed <= 30 * line.len() as u64, "{groups} groups parsed {parsed} bytes of a {} byte line", line.len());
        }
        assert!(is_safe_command("fd a -x fd b -x fd c -x echo hi"), "three deep is still read");
        assert!(!is_safe_command("fd a -x fd b -x fd c -x fd d -x echo hi"), "four deep is not");
    }

    #[test]
    fn fd_template_matches_fd_left_to_right_braces() {
        for (input, rendered, has_ph) in [
            ("{}", "X", true),
            ("{.}", "X", true),
            ("{/}", "X", true),
            ("{//}", "X", true),
            ("{/.}", "X", true),
            ("{{", "{", false),
            ("}}", "}", false),
            ("{{}}", "{}", false),
            ("{}}", "{}", false),
            ("{}}}", "{}}", false),
            ("{{{}}", "{{}", false),
            ("{{{}}}", "{{}}", false),
            ("{{{}", "{X", true),
            ("{{{/}", "{X", true),
            ("{{}}a{}", "{}aX", true),
            ("{}a}}", "Xa}", true),
            ("{.}}", "{.}", false),
            ("{//}}", "{//}", false),
            ("{/.}}", "{/.}", false),
            ("{{{}}a{}", "{{}aX", true),
        ] {
            let expanded = expand_fd_word(input, "X");
            assert_eq!(expanded.text, rendered, "{input}");
            assert_eq!(expanded.placeholder, has_ph, "{input}");
        }
    }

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
        search_path_after_exec: "fd . -x cat {} ';' /etc",
    }

    use proptest::prelude::*;
    proptest! {
        /// Every word after the terminator is read and judged: unsafe trailing execs or paths ask.
        #[test]
        fn nothing_after_the_exec_terminator_is_approved_unread(
            first in prop::sample::select(vec!["-x", "--exec", "-X", "--exec-batch"]),
            second in prop::sample::select(vec![
                "-x rm /etc/hosts",
                "--exec rm /etc/hosts",
                "-X rm /etc/hosts",
                "--exec-batch rm /etc/hosts",
                "--search-path /etc",
                "/etc",
            ]),
        ) {
            let line = format!("fd src {first} cat {{}} ';' {second}");
            prop_assert!(!crate::is_safe_command(&line), "{}", line);
            let alone = format!("fd src {first} cat {{}} ';'");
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
