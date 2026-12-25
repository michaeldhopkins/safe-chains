use super::flag_match::{Consumed, FlagLookup};
use super::{
    HashMap, PatternStep, Role, RoleSpec, Shape, Token, Verdict, clause_holds, copy_reaches, gate, gate_at, judge, match_flag,
    pattern_flags, role,
};
use crate::engine::resolve::link_mode::{Links, Reading};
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum WalkStep {
    Deny,
    EndOfOptions,
    Next(usize),
    Either,
    Positional,
}

struct WalkCtx<'a> {
    spec: &'a RoleSpec,
    flags: &'a HashMap<String, Role>,
    positional_role: Role,
    tokens: &'a [Token],
    raw_args: Vec<&'a str>,
    verb: &'a str,
    flag_lookup: &'a dyn FlagLookup,
    links: Links,
}

impl<'a> WalkCtx<'a> {
    fn step_token(&self, i: usize) -> WalkStep {
        let t = self.tokens[i].as_str();
        if t == "--" {
            return WalkStep::EndOfOptions;
        }
        if let Some((role, values, consumed)) = match_flag(self.flags, self.tokens, i, self.flag_lookup) {
            let fpos = WordPosition::Flag { verb: self.verb, flag: t.split_once('=').map_or(t, |(f, _)| f) };
            if values.any(|value| role::flag_value_denied(fpos, t, role, value)) {
                return WalkStep::Deny;
            }
            return match consumed {
                Consumed::Fixed(words) => WalkStep::Next(words),
                Consumed::Either => WalkStep::Either,
            };
        }
        if self.spec.shape == Shape::SkipFirst {
            match pattern_flags::step_over(self.tokens, i, |p| judge(Role::Read, p) == Verdict::Denied) {
                Some(PatternStep::Deny) => return WalkStep::Deny,
                Some(PatternStep::Next(next)) => return WalkStep::Next(next - i),
                None => {}
            }
        }
        if t.starts_with('-') && t != "-" {
            if self.spec.flags.is_empty() && self.glued_unmapped_denied(t) {
                return WalkStep::Deny;
            }
            if let Some(next) = self.tokens.get(i + 1) {
                let words = self.unmapped_next_words(t, next);
                if crate::cst::opaque::is_flag_probe(next.as_str()) && words == Some(crate::value_rules::NextWords::One) {
                    return WalkStep::Next(2);
                }
                if next.as_str() == "--"
                    && matches!(
                        words,
                        Some(
                            crate::value_rules::NextWords::One
                                | crate::value_rules::NextWords::Either
                                | crate::value_rules::NextWords::Refused
                        )
                    )
                {
                    return WalkStep::Either;
                }
            }
            return WalkStep::Next(1);
        }
        WalkStep::Positional
    }

    fn unmapped_next_words(&self, t: &str, next: &Token) -> Option<crate::value_rules::NextWords> {
        if let Some(words) = self.flag_lookup.next_words(t, Some(next)) {
            return Some(words);
        }
        if t.starts_with("--") || t.len() < 2 {
            return None;
        }
        if let Some(crate::registry::policy::ShortToken::Cluster(walk)) = self.flag_lookup.short_token(t) {
            let trailing = match walk.end {
                crate::policy::ClusterEnd::TrailingGluedNumber { letter, .. } => Some(letter),
                crate::policy::ClusterEnd::Valued { letter, rest: "", .. } => Some(letter),
                _ => None,
            };
            if let Some(letter) = trailing {
                let flag = format!("-{}", char::from(letter));
                return self.flag_lookup.next_words(&flag, Some(next));
            }
        }
        None
    }

    fn glued_unmapped_denied(&self, t: &str) -> bool {
        let value = if let Some((_, after)) = t.split_once('=') {
            Some(after)
        } else if !t.starts_with("--") {
            let tail = &t[1..];
            let vstart = tail.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(tail.len());
            let rest = &tail[vstart..];
            let rest = super::flag_match::strip_value_delimiter(rest).unwrap_or(rest);
            if vstart > 1 && rest.starts_with('/') { Some(crate::engine::resolve::locus::UNKNOWABLE_ITEM) } else { Some(rest) }
        } else {
            None
        };
        value.is_some_and(|v| !v.trim_matches('/').is_empty() && gate(self.positional_role, v))
    }

    fn judge_operand(&self, tok_idx: Option<usize>, p: &str, role: Role, is_dest: bool, dest_slice: &[&str]) -> bool {
        let last_write = matches!(self.spec.shape, Shape::LastWrite | Shape::Remote);
        let wpos = tok_idx.map_or(WordPosition::Local, |index| WordPosition::CommandWord { verb: self.verb, args: &self.raw_args, index });
        if self.spec.shape == Shape::Remote && is_remote(p) && is_dest {
            return true;
        }
        if self.spec.shape == Shape::Remote && crate::engine::resolve::locus::classify_word(wpos, p).skip_for_operands(p) {
            return false;
        }
        let judged = || gate_at(wpos, role, p) || copy_reaches(p, dest_slice, self.links, (last_write && role == Role::ReadTree, is_dest));
        match self.links.reading {
            _ if role == Role::Write => judged(),
            Reading::Follow => judged(),
            Reading::OnLink => crate::pathctx::on_the_link(judged),
            // The tree is listed once, as followed; only the operand itself differs on the link.
            Reading::Either => judged() || crate::pathctx::on_the_link(|| gate_at(wpos, role, p)),
        }
    }

    fn judges_counted(&self, idx: usize, skip: usize) -> bool {
        idx >= skip && (self.spec.shape != Shape::FirstOnly || idx == 0)
    }

    fn judge_linear(&self, positionals: &mut Vec<&'a str>, pos_toks: &[usize]) -> bool {
        let last_write = matches!(self.spec.shape, Shape::LastWrite | Shape::Remote);
        let skip = role::skip_first_adding_its_folder(self.spec, self.positional_role, self.tokens, positionals);
        positionals.iter().enumerate().any(|(idx, &p)| {
            if !self.judges_counted(idx, skip) {
                return false;
            }
            let is_dest = last_write && idx + 1 == positionals.len();
            let role = if is_dest { Role::Write } else { self.positional_role };
            self.judge_operand(pos_toks.get(idx).copied(), p, role, is_dest, positionals)
        })
    }

    fn walk_branched(&self, split: usize, prefix_pos: &[&'a str], prefix_toks: &[usize]) -> bool {
        if matches!(self.spec.shape, Shape::LastWrite | Shape::Remote) {
            self.walk_branched_last_write(split, prefix_pos, prefix_toks)
        } else {
            self.walk_branched_counted(split, prefix_pos, prefix_toks)
        }
    }

    fn walk_branched_counted(&self, split: usize, prefix_pos: &[&'a str], prefix_toks: &[usize]) -> bool {
        let n = self.tokens.len();
        let skip = if self.spec.shape == Shape::SkipFirst { crate::handlers::pattern_flags::leading_pattern_words(self.tokens) } else { 0 };
        let cap = match self.spec.shape {
            Shape::Plain => 0,
            Shape::FirstOnly => 1,
            Shape::SkipFirst => skip + 1,
            Shape::LastWrite | Shape::Remote => 0,
        };
        for (idx, (&p, &tok_idx)) in prefix_pos.iter().zip(prefix_toks).enumerate() {
            if self.judges_counted(idx, skip) && self.judge_operand(Some(tok_idx), p, self.positional_role, false, &[]) {
                return true;
            }
        }
        let init_seen = prefix_pos.len().min(cap);
        let stride = cap + 1;
        let mut visited = vec![false; (n + 1) * stride];
        let mut stack = vec![((split + 2).min(n), init_seen), (split + 1, init_seen)];
        while let Some((mut i, mut seen)) = stack.pop() {
            while i < n {
                let key = i * stride + seen;
                if visited[key] {
                    break;
                }
                visited[key] = true;
                match self.step_token(i) {
                    WalkStep::Deny => return true,
                    WalkStep::Next(words) => i += words,
                    WalkStep::Either => {
                        stack.push(((i + 2).min(n), seen));
                        stack.push((i + 1, seen));
                        break;
                    }
                    WalkStep::Positional => {
                        if self.judges_counted(seen, skip)
                            && self.judge_operand(Some(i), self.tokens[i].as_str(), self.positional_role, false, &[])
                        {
                            return true;
                        }
                        seen = (seen + 1).min(cap);
                        i += 1;
                    }
                    WalkStep::EndOfOptions => {
                        for k in i + 1..n {
                            if self.judges_counted(seen, skip)
                                && self.judge_operand(Some(k), self.tokens[k].as_str(), self.positional_role, false, &[])
                            {
                                return true;
                            }
                            seen = (seen + 1).min(cap);
                        }
                        i = n;
                        break;
                    }
                }
            }
            if i == n
                && self.spec.shape == Shape::SkipFirst
                && self.positional_role == Role::ReadTree
                && seen <= skip
                && self.judge_operand(None, ".", self.positional_role, false, &[])
            {
                return true;
            }
        }
        false
    }

    fn collect_reachable_steps(&self, split: usize) -> Option<Vec<Option<WalkStep>>> {
        let n = self.tokens.len();
        let mut steps: Vec<Option<WalkStep>> = vec![None; n];
        let mut stack = vec![(split + 2).min(n), split + 1];
        while let Some(mut i) = stack.pop() {
            while i < n && steps[i].is_none() {
                let step = self.step_token(i);
                if step == WalkStep::Deny {
                    return None;
                }
                steps[i] = Some(step);
                match step {
                    WalkStep::Deny | WalkStep::EndOfOptions => break,
                    WalkStep::Next(words) => i += words,
                    WalkStep::Positional => i += 1,
                    WalkStep::Either => {
                        stack.push((i + 2).min(n));
                        stack.push(i + 1);
                        break;
                    }
                }
            }
        }
        Some(steps)
    }

    fn suffix_presence(steps: &[Option<WalkStep>], split: usize) -> (Vec<bool>, Vec<bool>) {
        let n = steps.len();
        let mut can_empty = vec![false; n + 1];
        let mut can_pos = vec![false; n + 1];
        can_empty[n] = true;
        for k in (split + 1..n).rev() {
            let (empty, has_pos) = match steps[k] {
                None | Some(WalkStep::Deny) => (false, false),
                Some(WalkStep::EndOfOptions) => (k + 1 == n, k + 1 < n),
                Some(WalkStep::Positional) => (false, true),
                Some(WalkStep::Next(words)) => (can_empty[(k + words).min(n)], can_pos[(k + words).min(n)]),
                Some(WalkStep::Either) => (can_empty[k + 1] || can_empty[(k + 2).min(n)], can_pos[k + 1] || can_pos[(k + 2).min(n)]),
            };
            can_empty[k] = empty;
            can_pos[k] = has_pos;
        }
        (can_empty, can_pos)
    }

    fn walk_branched_last_write(&self, split: usize, prefix_pos: &[&'a str], prefix_toks: &[usize]) -> bool {
        let n = self.tokens.len();
        let Some(steps) = self.collect_reachable_steps(split) else {
            return true;
        };
        let (can_empty, can_pos) = Self::suffix_presence(&steps, split);
        let mut dests: Vec<usize> = Vec::new();
        let mut sources: Vec<usize> = Vec::new();
        for (k, step) in steps.iter().enumerate().skip(split + 1) {
            match step {
                Some(WalkStep::Positional) => {
                    if can_empty[k + 1] {
                        dests.push(k);
                    }
                    if can_pos[k + 1] {
                        sources.push(k);
                    }
                }
                Some(WalkStep::EndOfOptions) if k + 1 < n => {
                    sources.extend(k + 1..n - 1);
                    dests.push(n - 1);
                }
                _ => {}
            }
        }
        dests.sort_unstable();
        dests.dedup();
        sources.sort_unstable();
        sources.dedup();
        if dests.iter().any(|&d| self.judge_operand(Some(d), self.tokens[d].as_str(), Role::Write, true, &[])) {
            return true;
        }
        let source_denied = |tok_idx: usize, p: &str, after: usize| -> bool {
            let mut checked_any = false;
            for &d in dests.iter().filter(|&&d| d > after) {
                checked_any = true;
                if self.judge_operand(Some(tok_idx), p, self.positional_role, false, &[self.tokens[d].as_str()]) {
                    return true;
                }
            }
            !checked_any && self.judge_operand(Some(tok_idx), p, self.positional_role, false, &[])
        };
        if sources.iter().any(|&s| source_denied(s, self.tokens[s].as_str(), s)) {
            return true;
        }
        let suffix_empty = can_empty[split + 1] || can_empty[(split + 2).min(n)];
        let suffix_pos = can_pos[split + 1] || can_pos[(split + 2).min(n)];
        if suffix_empty && let Some((&last_p, earlier)) = prefix_pos.split_last() {
            if self.judge_operand(prefix_toks.last().copied(), last_p, Role::Write, true, &[]) {
                return true;
            }
            if earlier
                .iter()
                .zip(prefix_toks)
                .any(|(&p, &t)| self.judge_operand(Some(t), p, self.positional_role, false, &[last_p]))
            {
                return true;
            }
        }
        suffix_pos && prefix_pos.iter().zip(prefix_toks).any(|(&p, &t)| source_denied(t, p, split))
    }
}

/// `walk` for a command whose policy says which flags stand alone: such a flag takes a value only
/// glued or after `=`, as `policy::takes_next_word` reads it, so both walkers consume the same words.
pub(super) fn walk_for(spec: &RoleSpec, tokens: &[Token], flag_lookup: &dyn FlagLookup) -> bool {
    let (positional_role, overlay) = resolve_when_roles(spec, tokens);
    let flags = overlay.as_ref().unwrap_or(&spec.flags);
    let raw_args: Vec<&str> = tokens.iter().map(Token::as_str).collect();
    let verb = raw_args[0];
    let ctx = WalkCtx { spec, flags, positional_role, tokens, raw_args, verb, flag_lookup, links: Links::of(tokens) };
    let mut positionals: Vec<&str> = Vec::new();
    let mut pos_toks: Vec<usize> = Vec::new();
    let mut i = 1;
    while i < tokens.len() {
        match ctx.step_token(i) {
            WalkStep::Deny => return true,
            WalkStep::EndOfOptions => {
                for (k, tok) in tokens[i + 1..].iter().enumerate() {
                    positionals.push(tok.as_str());
                    pos_toks.push(i + 1 + k);
                }
                break;
            }
            WalkStep::Next(words) => i += words,
            WalkStep::Either => return ctx.walk_branched(i, &positionals, &pos_toks),
            WalkStep::Positional => {
                positionals.push(tokens[i].as_str());
                pos_toks.push(i);
                i += 1;
            }
        }
    }
    ctx.judge_linear(&mut positionals, &pos_toks)
}

/// A `host:path` remote endpoint: a `:` appears before any `/`.
pub(super) fn is_remote(operand: &str) -> bool {
    operand.find(':').is_some_and(|c| !operand[..c].contains('/'))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use proptest::prelude::*;

    use super::super::flag_match::FlagLookup;
    use super::{Role, RoleSpec, Shape, Token, walk_for};
    use crate::registry::policy::ShortToken;
    use crate::value_rules::NextWords;

    struct FnLookup<F>(F);

    impl<F: Fn(&str, Option<&Token>) -> Option<NextWords>> FlagLookup for FnLookup<F> {
        fn next_words(&self, flag: &str, next: Option<&Token>) -> Option<NextWords> {
            (self.0)(flag, next)
        }

        fn short_token<'a>(&self, _: &'a str) -> Option<ShortToken<'a>> {
            None
        }
    }

    fn no_lookup() -> FnLookup<impl Fn(&str, Option<&Token>) -> Option<NextWords>> {
        FnLookup(|_: &str, _: Option<&Token>| None)
    }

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
            assert!(walk_for(&spec, &toks(&words), &no_lookup()), "{words:?}");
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
        assert!(walk_for(&spec, &copy("-aK"), &no_lookup()));
        assert!(!walk_for(&spec, &copy("-a"), &no_lookup()));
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
            prop_assert!(walk_for(&spec, &line(outside), &no_lookup()));
            prop_assert!(!walk_for(&spec, &line(inside), &no_lookup()));
        }

        #[test]
        fn a_flag_that_stands_alone_never_takes_the_next_word_out_of_judgment(
            flag in "--[a-z]{1,8}",
            leaf in "[a-z]{1,8}",
        ) {
            let mut spec = RoleSpec::simple(Role::Write, Shape::Plain);
            spec.flags = HashMap::from([(flag.clone(), Role::Ignore)]);
            let tokens = toks(&["tool".to_string(), flag.clone(), format!("/etc/{leaf}")]);
            prop_assert!(walk_for(&spec, &tokens, &FnLookup(|word: &str, _: Option<&Token>| (word == flag).then_some(NextWords::None))));
            prop_assert!(!walk_for(&spec, &tokens, &no_lookup()));
        }
    }

    #[test]
    fn ambiguous_flag_pairs_walk_both_readings_and_never_overflow_the_stack() {
        let mut spec = RoleSpec::simple(Role::Exec, Shape::Plain);
        spec.flags = HashMap::from([("-run".to_string(), Role::Ignore), ("-count".to_string(), Role::Ignore)]);
        let tokens = toks(&["go".into(), "-run".into(), "-count".into(), "/tmp/x".into()]);
        let either = FnLookup(|flag: &str, next: Option<&Token>| {
            if matches!(flag, "-run" | "-count") {
                Some(if next.is_some_and(|n| n.as_str().starts_with('-')) { NextWords::Either } else { NextWords::One })
            } else {
                None
            }
        });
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
