use super::flag_match::FlagWords;
use super::{
    HashMap, PatternStep, Role, RoleSpec, Shape, Token, Verdict, clause_holds, copy_reaches, gate, gate_at, judge, match_flag,
    pattern_flags, role,
};
use crate::engine::resolve::locus::WordPosition;

/// The positional role this invocation's `when` clauses select, and the flag map they overlay.
fn resolve_when_roles(spec: &RoleSpec, tokens: &[Token]) -> (Role, Option<HashMap<String, Role>>) {
    // `write_when`: a mode flag promotes this invocation's positionals from their declared role to
    // WRITE. Computed once over the whole token list, because the flag may appear after the paths
    // (`ansible-lint site.yml --fix`) as readily as before them.
    // Matches `--fix` AND `--fix=all`. An exact comparison would silently stop firing the moment a
    // tool's fix flag grew a value — `ansible-lint --fix=all` is a real spelling — and the gate
    // would vanish with nothing to show for it. Prefix-matching on `=` fails in the safe direction:
    // a longer flag that merely starts the same (`--fixture`) does not match, because the next
    // character must be `=` or the token must end.
    let positional_role = if !spec.write_when.is_empty()
        && tokens[1..].iter().any(|t| {
            let t = t.as_str();
            spec.write_when
                .iter()
                .any(|w| t == w.as_str() || t.strip_prefix(w.as_str()).is_some_and(|r| r.starts_with('=')))
        }) {
        Role::Write
    } else {
        spec.positional
    };
    // A value-aware clause REPLACES that role rather than promoting it — `dart format` defaults to
    // rewriting its operands and steps DOWN to `read` under `-o show`, which no promote-only
    // mechanism can express. Where several clauses match, the most restrictive wins, so an entry
    // that overlaps itself fails safe rather than depending on the order it was written in.
    let holding: Vec<&role::WhenClause> = spec.when.iter().filter(|clause| clause_holds(clause, tokens)).collect();
    let positional_role = holding
        .iter()
        .filter_map(|clause| clause.positional)
        .max_by_key(|role| role.restrictiveness())
        .unwrap_or(positional_role);
    // Only pay for the overlay when a clause actually re-roles something; every other gate walks
    // the spec's own map, which is the overwhelmingly common case.
    if !holding.iter().any(|c| !c.flags.is_empty()) {
        return (positional_role, None);
    }
    // A holding clause may also re-role FLAGS. Built as an overlay rather than mutating the spec,
    // and resolved most-restrictive-first for the same reason the positional role is: two clauses
    // that disagree about one flag must not depend on the order they were declared in.
    // The overlay is resolved among the CLAUSES first, then REPLACES the spec's entry — it does not
    // max against it. Maxing against the spec would make a clause unable to lower a flag's role,
    // which is the direction that matters: `gomodifytags -file` is declared `write` so the
    // undecidable case fails closed, and the clause's job is to say when it is only a read.
    let mut overlay: HashMap<String, Role> = HashMap::new();
    for clause in &holding {
        for (flag, &role) in &clause.flags {
            overlay
                .entry(flag.clone())
                .and_modify(|held| {
                    if role.restrictiveness() > held.restrictiveness() {
                        *held = role;
                    }
                })
                .or_insert(role);
        }
    }
    let mut flags = spec.flags.clone();
    flags.extend(overlay);
    (positional_role, Some(flags))
}

/// `walk` for a command whose policy says which flags stand alone: such a flag takes a value only
/// glued or after `=`, as `policy::takes_next_word` reads it, so both walkers consume the same words.
pub(super) fn walk_for(spec: &RoleSpec, tokens: &[Token], flag_words: FlagWords<'_>) -> bool {
    let (positional_role, overlay) = resolve_when_roles(spec, tokens);
    let flags = overlay.as_ref().unwrap_or(&spec.flags);
    let raw_args: Vec<&str> = tokens.iter().map(Token::as_str).collect();
    let verb = raw_args[0];
    let mut positionals: Vec<&str> = Vec::new();
    let mut pos_toks: Vec<usize> = Vec::new();
    let mut i = 1;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        if t == "--" {
            for (k, tok) in tokens[i + 1..].iter().enumerate() {
                positionals.push(tok.as_str());
                pos_toks.push(i + 1 + k);
            }
            break;
        }
        if let Some((role, values, consumed)) = match_flag(flags, tokens, i, flag_words) {
            // A DECLARED flag's value skips the pre-filter and is always judged. The declaration
            // already says this token is a path operand of this role, so asking "does it look like
            // a path?" second-guesses it — and every miss in this gate has been a value the filter
            // failed to recognize: a command line with spaces, a `file:~`, a `$VAR`, a glob like
            // `evil*`. Each was patched by teaching the filter one more shape, and a fuzz target
            // over arbitrary values then found the next one in ninety seconds. Judging outright
            // ends the sequence instead of extending it.
            //
            // The pre-filter still guards POSITIONALS below, where it earns its place: there the
            // question really is whether a bare token is an operand at all.
            let fpos = WordPosition::Flag { verb, flag: t.split_once('=').map_or(t, |(f, _)| f) };
            if values.any(|value| role::flag_value_denied(fpos, t, role, value)) {
                return true;
            }
            i += consumed;
            continue;
        }
        if spec.shape == Shape::SkipFirst {
            match pattern_flags::step_over(tokens, i, |p| judge(Role::Read, p) == Verdict::Denied) {
                Some(PatternStep::Deny) => return true,
                Some(PatternStep::Next(next)) => {
                    i = next;
                    continue;
                }
                None => {}
            }
        }
        if t.starts_with('-') && t != "-" {
            // A whole-command file gate (the simple read/write lists — `openssl`, `aria2c`, `cpio` — map
            // no specific flags) reads/writes EVERY path argument, including one glued into the flag
            // token. The space form is already caught as a positional; catch the glued forms too, then
            // hand the extracted VALUE to `gate`, which decides its locus (`gate` worst-cases a `..`
            // escape and a `$VAR`, allows a worktree path, and ignores a non-path option value):
            //  - `-flag=value` / `--flag=value` (the `=` form): `openssl asn1parse -in=~/.ssh/id_rsa`.
            //  - short `-Xvalue` / `-clusterXvalue` (no `=`): skip the flag LETTERS after `-` and gate
            //    the rest. Skipping the letters is essential — the flag char would make an absolute
            //    path read RELATIVE (`-o/etc/x` → `o/etc/x`). A dot-relative value (`-o./sub/x`) gates
            //    as worktree (allow); a `..`/`$VAR` value gates as an escape (deny). A letter-started
            //    relative value (`-osub/x`) is string-ambiguous with a cluster `-o -s -u -b /x`, so
            //    after the letter-skip it reads absolute and fail-closes (a rare, safe over-deny).
            // Skip an all-slashes value — a DELIMITER (`sort --field-separator=/`, `-t/`), not a file,
            // that `looks_like_path` would misread as the root path. Long flags don't glue without `=`.
            // A specific flag spec gates its OWN mapped flags above and leaves other flags alone.
            if spec.flags.is_empty() {
                let value = if let Some((_, after)) = t.split_once('=') {
                    Some(after)
                } else if !t.starts_with("--") {
                    let tail = &t[1..];
                    let vstart = tail.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(tail.len());
                    let rest = &tail[vstart..];
                    // `-o/etc/x` skips ONE letter and the value is literally what follows.
                    // `-odata/file.txt` skips four, and what follows — `/file.txt` — is a path we
                    // invented: the real operand is `data/file.txt`, or `-o -d -a -t -a` and a
                    // cluster, and a static classifier cannot tell. Handing the invention to the
                    // shield asks about a name nobody wrote, so hand it the sentinel instead.
                    // Until local reads opened, the invented absolute denied on its rung and this
                    // was invisible.
                    if vstart > 1 && rest.starts_with('/') { Some(crate::engine::resolve::locus::UNKNOWABLE_ITEM) } else { Some(rest) }
                } else {
                    None
                };
                if let Some(v) = value
                    && !v.trim_matches('/').is_empty()
                    && gate(positional_role, v)
                {
                    return true;
                }
            }
            i += 1; // an unmapped flag — assume boolean and skip it
            continue;
        }
        positionals.push(t);
        pos_toks.push(i);
        i += 1;
    }
    let last_write = matches!(spec.shape, Shape::LastWrite | Shape::Remote);
    use crate::engine::resolve::link_mode::Reading;
    let links = crate::engine::resolve::link_mode::Links::of(tokens);
    let skip = role::skip_first_adding_its_folder(spec, positional_role, tokens, &mut positionals);
    positionals.iter().enumerate().any(|(idx, &p)| {
        if idx < skip || (spec.shape == Shape::FirstOnly && idx != 0) {
            return false;
        }
        let wpos = pos_toks
            .get(idx)
            .map_or(WordPosition::Local, |&index| WordPosition::CommandWord { verb, args: &raw_args, index });
        // A `host:path` endpoint is a network transfer. As the DESTINATION it's egress —
        // uploading local data to an arbitrary remote (exfil), which SafeWrite (local-only)
        // must never auto-approve → deny. As a SOURCE it's a fetch (remote → local, like a
        // `curl` GET) → not gated here.
        if spec.shape == Shape::Remote && is_remote(p) && last_write && idx + 1 == positionals.len() {
            return true;
        }
        if spec.shape == Shape::Remote && crate::engine::resolve::locus::classify_word(wpos, p).skip_for_operands(p) {
            return false;
        }
        let role = if last_write && idx + 1 == positionals.len() { Role::Write } else { positional_role };
        let judged =
            || gate_at(wpos, role, p) || copy_reaches(p, &positionals, links, (last_write && role == Role::ReadTree, role == Role::Write));
        match links.reading {
            _ if role == Role::Write => judged(),
            Reading::Follow => judged(),
            Reading::OnLink => crate::pathctx::on_the_link(judged),
            // The tree is listed once, as followed; only the operand itself differs on the link.
            Reading::Either => judged() || crate::pathctx::on_the_link(|| gate_at(wpos, role, p)),
        }
    })
}

/// A `host:path` remote endpoint: a `:` appears before any `/`.
pub(super) fn is_remote(operand: &str) -> bool {
    operand.find(':').is_some_and(|c| !operand[..c].contains('/'))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use proptest::prelude::*;

    use super::{Role, RoleSpec, Shape, Token, walk_for};
    use crate::value_rules::NextWords;

    fn toks(words: &[String]) -> Vec<Token> {
        words.iter().map(|word| Token::from_raw(word.clone())).collect()
    }

    #[test]
    fn clauses_that_disagree_about_a_flag_keep_the_stricter_role_in_either_order() {
        let clause = |role| super::role::WhenClause {
            flag: vec!["-w".to_string()],
            value: Vec::new(),
            positional: None,
            flags: HashMap::from([("-f".to_string(), role)]),
        };
        for order in [[Role::Read, Role::Write], [Role::Write, Role::Read]] {
            let mut spec = RoleSpec::simple(Role::Read, Shape::Plain);
            spec.when = order.map(clause).to_vec();
            let (_, flags) = super::resolve_when_roles(&spec, &toks(&["tool".to_string(), "-w".to_string()]));
            assert_eq!(flags.and_then(|flags| flags.get("-f").copied()), Some(Role::Write), "{order:?}");
        }
    }

    #[test]
    fn an_address_after_the_end_of_options_is_judged_at_its_own_position() {
        let spec = RoleSpec::simple(Role::Write, Shape::Plain);
        for words in [["curl", "--", "gopher2://host/x"].as_slice(), &["curl", "-o", "--", "gopher2://host/x"]] {
            let words: Vec<String> = words.iter().map(ToString::to_string).collect();
            assert!(walk_for(&spec, &toks(&words), &|_, _| None), "{words:?}");
        }
    }

    #[test]
    fn a_destination_whose_folder_links_are_kept_is_judged_through_them() {
        let dir = tempfile::tempdir().expect("scratch project");
        let root = dir.path().canonicalize().expect("canonical").to_str().expect("utf-8").to_string();
        for folder in ["src", "d"] {
            std::fs::create_dir(format!("{root}/{folder}")).expect("folder");
        }
        std::os::unix::fs::symlink("/etc", format!("{root}/d/el")).expect("link in the destination");
        let _context = crate::pathctx::enter(crate::pathctx::PathCtx::new(Some(root.clone()), crate::pathctx::Root::Known(root), None));
        let spec = RoleSpec::simple(Role::ReadTree, Shape::Remote);
        let copy = |flags: &str| toks(&["rsync", flags, "src/", "d/"].map(String::from));
        assert!(walk_for(&spec, &copy("-aK"), &|_, _| None));
        assert!(!walk_for(&spec, &copy("-a"), &|_, _| None));
    }

    proptest! {
        #[test]
        fn an_operand_is_judged_wherever_it_sits_among_unmapped_words(
            before in proptest::collection::vec(prop_oneof![Just("-v"), Just("--quiet"), Just("notes.txt")], 0..4),
            after in proptest::collection::vec(prop_oneof![Just("-v"), Just("--quiet"), Just("notes.txt")], 0..4),
            separator in any::<bool>(),
            leaf in "[a-z]{1,8}",
        ) {
            let spec = RoleSpec::simple(Role::Write, Shape::Plain);
            let line = |operand: String| {
                let mut words = vec!["tool".to_string()];
                words.extend(before.iter().map(|word| (*word).to_string()));
                if separator {
                    words.push("--".to_string());
                }
                words.push(operand);
                words.extend(after.iter().map(|word| (*word).to_string()));
                toks(&words)
            };
            let (outside, inside) = (format!("/etc/{}", leaf), format!("./{}", leaf));
            prop_assert!(walk_for(&spec, &line(outside), &|_, _| None));
            prop_assert!(!walk_for(&spec, &line(inside), &|_, _| None));
        }

        #[test]
        fn a_flag_that_stands_alone_never_takes_the_next_word_out_of_judgment(
            flag in "--[a-z]{1,8}",
            leaf in "[a-z]{1,8}",
        ) {
            let mut spec = RoleSpec::simple(Role::Write, Shape::Plain);
            spec.flags = HashMap::from([(flag.clone(), Role::Ignore)]);
            let tokens = toks(&["tool".to_string(), flag.clone(), format!("/etc/{leaf}")]);
            prop_assert!(walk_for(&spec, &tokens, &|word, _| (word == flag).then_some(NextWords::None)));
            prop_assert!(!walk_for(&spec, &tokens, &|_, _| None));
        }
    }

    #[test]
    fn ambiguous_flag_pairs_walk_both_readings_and_never_overflow_the_stack() {
        let mut spec = RoleSpec::simple(Role::Exec, Shape::Plain);
        spec.flags = HashMap::from([("-run".to_string(), Role::Ignore), ("-count".to_string(), Role::Ignore)]);
        let tokens = toks(&["go".into(), "-run".into(), "-count".into(), "/tmp/x".into()]);
        let either = |flag: &str, next: Option<&Token>| {
            if matches!(flag, "-run" | "-count") {
                Some(if next.is_some_and(|n| n.as_str().starts_with('-')) { NextWords::Either } else { NextWords::One })
            } else {
                None
            }
        };
        assert!(walk_for(&spec, &tokens, &either));
        let handle = std::thread::Builder::new()
            .stack_size(512 * 1024)
            .spawn(move || {
                let mut words = vec!["go".to_string()];
                words.extend(std::iter::repeat_n("-run".to_string(), 4000));
                words.push("/tmp/x".to_string());
                let many = toks(&words);
                let started = std::time::Instant::now();
                assert!(walk_for(&spec, &many, &either));
                assert!(started.elapsed() < std::time::Duration::from_secs(2), "took {:?}", started.elapsed());
            })
            .expect("spawn small-stack thread");
        handle.join().expect("walk_for must not overflow the stack");
    }
}
