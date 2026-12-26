use crate::parse::Token;
use crate::policy::{FlagSet, FlagTolerance, UnknownTolerance, positional_bounds};
use crate::value_rules::{NextWords, ShortValue, ValueRules, value_words};
use crate::verdict::{SafetyLevel, Verdict};

use super::types::{DispatchKind, PassthroughSpec, SubSpec, TomlLevel, TomlPassthrough};

#[derive(Debug, Clone)]
pub struct OwnedPolicy {
    pub standalone: Vec<String>,
    pub valued: Vec<String>,
    pub optional_word: Vec<String>,
    pub bare: bool,
    pub max_positional: Option<usize>,
    pub min_positional: Option<usize>,
    pub tolerance: FlagTolerance,
    pub passthrough: Option<Box<PassthroughSpec>>,
    /// One leading rustup `+toolchain`, stripped before this flag policy. The name test is
    /// `pre_flags::is_toolchain_selector`, the same one a branching command's wrapper uses.
    pub toolchain_selector: bool,
}

impl OwnedPolicy {
    pub(super) fn allow_all() -> Self {
        OwnedPolicy {
            standalone: Vec::new(),
            valued: Vec::new(),
            optional_word: Vec::new(),
            bare: true,
            max_positional: None,
            min_positional: None,
            tolerance: FlagTolerance { unknown: UnknownTolerance::Both, ..FlagTolerance::strict() },
            passthrough: None,
            toolchain_selector: false,
        }
    }

    pub(super) fn deny_all() -> Self {
        OwnedPolicy {
            standalone: Vec::new(),
            valued: Vec::new(),
            optional_word: Vec::new(),
            bare: false,
            max_positional: Some(0),
            min_positional: None,
            tolerance: FlagTolerance::default(),
            passthrough: None,
            toolchain_selector: false,
        }
    }
}

fn policy_flag_words<S: FlagSet + ?Sized, V: FlagSet + ?Sized>(
    standalone: &S,
    valued: &V,
    rules: Option<&ValueRules>,
    flag: &str,
    next: Option<&Token>,
) -> Option<NextWords> {
    (standalone.contains_flag(flag) || valued.contains_flag(flag)).then(|| value_words(standalone, valued, rules, flag, next))
}

fn merge_next_words(acc: Option<NextWords>, item: Option<NextWords>) -> Option<NextWords> {
    match (acc, item) {
        (Some(a), Some(b)) => Some(a.merge(b)),
        (a, b) => a.or(b),
    }
}

fn policy_contains_flag(policy: &OwnedPolicy, token: &str) -> bool {
    policy.standalone.contains_flag(token) || policy.valued.contains_flag(token) || policy.optional_word.contains_flag(token)
}

fn sub_contains_flag(sub: &SubSpec, token: &str) -> bool {
    sub.allowed_standalone.contains_flag(token) || sub.allowed_valued.contains_flag(token) || kind_contains_flag(&sub.kind, token, true)
}

fn kind_contains_flag(kind: &DispatchKind, token: &str, include_subs: bool) -> bool {
    match kind {
        DispatchKind::Policy { policy, .. }
        | DispatchKind::RequireAny { policy, .. }
        | DispatchKind::WriteFlagged { policy, .. }
        | DispatchKind::Executor { policy, .. } => policy_contains_flag(policy, token),
        DispatchKind::FirstArg { standalone, valued, loopback_valued, .. } => {
            standalone.contains_flag(token) || valued.contains_flag(token) || loopback_valued.contains_flag(token)
        }
        DispatchKind::Wrapper { standalone, valued, bare_flags, .. } => {
            standalone.contains_flag(token) || valued.contains_flag(token) || bare_flags.contains_flag(token)
        }
        DispatchKind::Branching {
            bare_flags,
            pre_standalone,
            pre_valued,
            first_arg_standalone,
            first_arg_valued,
            first_arg_loopback_valued,
            subs,
            ..
        } => {
            bare_flags.contains_flag(token)
                || pre_standalone.contains_flag(token)
                || pre_valued.contains_flag(token)
                || first_arg_standalone.contains_flag(token)
                || first_arg_valued.contains_flag(token)
                || first_arg_loopback_valued.contains_flag(token)
                || (include_subs && subs.iter().any(|sub| sub_contains_flag(sub, token)))
        }
        DispatchKind::VerbChain(spec) => {
            spec.main_standalone.contains_flag(token) || spec.main_valued.contains_flag(token) || spec.main_variadic.contains_flag(token)
        }
        DispatchKind::Custom { subs, handler_policies, fallback, .. } => {
            handler_policies.values().any(|p| policy_contains_flag(p, token))
                || fallback.as_ref().is_some_and(|fb| policy_contains_flag(&fb.policy, token))
                || (include_subs && subs.iter().any(|sub| sub_contains_flag(sub, token)))
        }
        DispatchKind::DelegateAfterSeparator(_) | DispatchKind::DelegateSkip { .. } => false,
    }
}

pub(crate) fn is_declared_whole_option(cmd: &str, sub: Option<&str>, token: &str) -> bool {
    if token.len() <= 2 || !token.starts_with('-') || token.starts_with("--") {
        return false;
    }
    let Some(spec) = super::lookup_spec(cmd) else { return false };
    if let Some(sub_name) = sub {
        match &spec.kind {
            DispatchKind::Branching { bare_flags, pre_standalone, pre_valued, subs, .. } => {
                if bare_flags.contains_flag(token) || pre_standalone.contains_flag(token) || pre_valued.contains_flag(token) {
                    return true;
                }
                return subs.iter().find(|s| s.name == sub_name).is_some_and(|found| sub_contains_flag(found, token));
            }
            DispatchKind::Custom { subs, .. } => {
                return subs.iter().find(|s| s.name == sub_name).is_some_and(|found| sub_contains_flag(found, token));
            }
            _ => {}
        }
    }
    kind_contains_flag(&spec.kind, token, false)
}

pub(crate) fn is_declared_valued_short(cmd: &str, sub: Option<&str>, flag: &str) -> bool {
    if flag.len() != 2 || !flag.starts_with('-') {
        return false;
    }
    let Some(spec) = super::lookup_spec(cmd) else { return false };
    let probe = Token::from_raw("x".to_string());
    let words = match sub {
        Some(sub_name) => spec.kind.sub_flag_next_words_scoped(sub_name, flag, Some(&probe), true),
        None => spec.kind.flag_next_words_scoped(flag, Some(&probe), true),
    };
    words == Some(NextWords::One)
}

pub(crate) fn has_named_sub(cmd: &str, sub: &str) -> bool {
    let Some(spec) = super::lookup_spec(cmd) else { return false };
    match &spec.kind {
        DispatchKind::Branching { subs, .. } | DispatchKind::Custom { subs, .. } => subs.iter().any(|s| s.name == sub),
        _ => false,
    }
}

/// How many following words `flag` (without `=value`) takes from `next` according to `cmd`'s own
/// flag table, or `None` when `cmd`'s table does not mention `flag`.
pub(crate) fn flag_next_words(cmd: &str, flag: &str, next: Option<&Token>) -> Option<NextWords> {
    super::lookup_spec(cmd).and_then(|spec| spec.kind.flag_next_words(flag, next))
}

/// [`flag_next_words`] scoped to subcommand `sub` when `cmd` defines one, falling back to `cmd`.
pub(crate) fn sub_flag_next_words(cmd: &str, sub: &str, flag: &str, next: Option<&Token>) -> Option<NextWords> {
    super::lookup_spec(cmd)
        .and_then(|spec| spec.kind.sub_flag_next_words(sub, flag, next).or_else(|| spec.kind.flag_next_words(flag, next)))
}

fn owned_flag_words(policy: &OwnedPolicy, flag: &str, next: Option<&Token>, strict_scope: bool) -> Option<NextWords> {
    if strict_scope && policy.tolerance.values.is_some_and(|v| v.short_value != ShortValue::RestOfWord) {
        return None;
    }
    policy_flag_words(&policy.standalone, &policy.valued, policy.tolerance.values, flag, next)
}

fn sub_spec_flag_words(sub: &SubSpec, flag: &str, next: Option<&Token>, strict_scope: bool) -> Option<NextWords> {
    let from_profile = policy_flag_words(&sub.allowed_standalone, &sub.allowed_valued, None, flag, next);
    merge_next_words(from_profile, sub.kind.flag_next_words_scoped(flag, next, strict_scope))
}

pub(crate) fn declares_valued(cmd: &str, flag: &str) -> bool {
    super::lookup_spec(cmd).is_some_and(|spec| spec.kind.declares_valued(flag))
}

impl DispatchKind {
    pub(super) fn flag_next_words(&self, flag: &str, next: Option<&Token>) -> Option<NextWords> {
        self.flag_next_words_scoped(flag, next, false)
    }

    fn flag_next_words_scoped(&self, flag: &str, next: Option<&Token>, strict_scope: bool) -> Option<NextWords> {
        match self {
            DispatchKind::Policy { policy, .. }
            | DispatchKind::RequireAny { policy, .. }
            | DispatchKind::WriteFlagged { policy, .. }
            | DispatchKind::Executor { policy, .. } => owned_flag_words(policy, flag, next, strict_scope),
            DispatchKind::FirstArg { standalone, valued, loopback_valued, .. } => merge_next_words(
                policy_flag_words(standalone, valued, None, flag, next),
                policy_flag_words(&[] as &[String], loopback_valued, None, flag, next),
            ),
            DispatchKind::Wrapper { standalone, valued, bare_flags, .. } => merge_next_words(
                policy_flag_words(standalone, valued, None, flag, next),
                bare_flags.contains_flag(flag).then_some(NextWords::None),
            ),
            DispatchKind::Branching {
                bare_flags,
                pre_standalone,
                pre_valued,
                first_arg_standalone,
                first_arg_valued,
                first_arg_loopback_valued,
                subs,
                ..
            } => {
                let pre = merge_next_words(
                    bare_flags.contains_flag(flag).then_some(NextWords::None),
                    policy_flag_words(pre_standalone, pre_valued, None, flag, next),
                );
                let fa = merge_next_words(
                    policy_flag_words(first_arg_standalone, first_arg_valued, None, flag, next),
                    policy_flag_words(&[] as &[String], first_arg_loopback_valued, None, flag, next),
                );
                let base = merge_next_words(pre, fa);
                if strict_scope {
                    base
                } else {
                    subs.iter()
                        .fold(base, |acc, sub| merge_next_words(acc, sub_spec_flag_words(sub, flag, next, false)))
                }
            }
            DispatchKind::VerbChain(spec) => policy_flag_words(&spec.main_standalone, &spec.main_valued, None, flag, next),
            DispatchKind::Custom { subs, handler_policies, fallback, .. } if strict_scope => {
                if !subs.is_empty() {
                    return None;
                }
                match (handler_policies.len(), fallback) {
                    (0, Some(fb)) => owned_flag_words(&fb.policy, flag, next, true),
                    (1, None) => handler_policies.values().next().and_then(|p| owned_flag_words(p, flag, next, true)),
                    _ => None,
                }
            }
            DispatchKind::Custom { subs, handler_policies, fallback, .. } => {
                let from_subs = subs
                    .iter()
                    .fold(None, |acc, sub| merge_next_words(acc, sub_spec_flag_words(sub, flag, next, false)));
                let from_handlers = handler_policies
                    .values()
                    .fold(from_subs, |acc, policy| merge_next_words(acc, owned_flag_words(policy, flag, next, false)));
                merge_next_words(from_handlers, fallback.as_ref().and_then(|fb| owned_flag_words(&fb.policy, flag, next, false)))
            }
            DispatchKind::DelegateAfterSeparator(_) | DispatchKind::DelegateSkip { .. } => None,
        }
    }

    pub(super) fn sub_flag_next_words(&self, sub_name: &str, flag: &str, next: Option<&Token>) -> Option<NextWords> {
        self.sub_flag_next_words_scoped(sub_name, flag, next, false)
    }

    fn sub_flag_next_words_scoped(&self, sub_name: &str, flag: &str, next: Option<&Token>, strict_scope: bool) -> Option<NextWords> {
        match self {
            DispatchKind::Branching { bare_flags, pre_standalone, pre_valued, subs, .. } => {
                let sub = subs.iter().find(|sub| sub.name == sub_name)?;
                let bare = (strict_scope && bare_flags.contains_flag(flag)).then_some(NextWords::None);
                let pre = merge_next_words(bare, policy_flag_words(pre_standalone, pre_valued, None, flag, next));
                merge_next_words(pre, sub_spec_flag_words(sub, flag, next, strict_scope))
            }
            DispatchKind::Custom { subs, .. } => {
                sub_spec_flag_words(subs.iter().find(|sub| sub.name == sub_name)?, flag, next, strict_scope)
            }
            _ => strict_scope.then(|| self.flag_next_words_scoped(flag, next, true)).flatten(),
        }
    }

    pub(super) fn declares_valued(&self, flag: &str) -> bool {
        let lists = |flags: &[String]| flags.iter().any(|f| f == flag);
        match self {
            DispatchKind::Policy { policy, .. }
            | DispatchKind::RequireAny { policy, .. }
            | DispatchKind::WriteFlagged { policy, .. }
            | DispatchKind::Executor { policy, .. } => lists(&policy.valued),
            DispatchKind::FirstArg { valued, .. } | DispatchKind::Wrapper { valued, .. } => lists(valued),
            DispatchKind::Branching { pre_valued, subs, .. } => lists(pre_valued) || subs.iter().any(|sub| sub.kind.declares_valued(flag)),
            DispatchKind::VerbChain(spec) => lists(&spec.main_valued),
            DispatchKind::Custom { subs, handler_policies, .. } => {
                subs.iter().any(|sub| sub.kind.declares_valued(flag)) || handler_policies.values().any(|policy| lists(&policy.valued))
            }
            DispatchKind::DelegateAfterSeparator(_) | DispatchKind::DelegateSkip { .. } => false,
        }
    }
}

pub(super) fn build_passthrough(toml: TomlPassthrough) -> Box<PassthroughSpec> {
    let mut policy = super::build::build_policy(
        toml.standalone, toml.valued, toml.optional_valued, toml.bare, toml.max_positional, toml.tolerate_unknown_short,
        toml.tolerate_unknown_long, toml.numeric_dash,
    );
    super::optional_word::remember(&mut policy, toml.optional_word);
    let mut require_any = toml.require_any;
    if let Some(guard) = toml.guard {
        require_any.push(guard);
    }
    if let Some(short) = toml.guard_short {
        require_any.push(short);
    }
    let level: SafetyLevel = toml.level.unwrap_or(TomlLevel::Inert).into();
    Box::new(PassthroughSpec { policy, require_any, level })
}

fn has_unvalued_flag(tokens: &[Token], policy: &OwnedPolicy) -> bool {
    crate::policy::has_unvalued_flag(tokens, policy.standalone.as_slice(), policy.valued.as_slice(), policy.tolerance)
}

pub(super) fn check_with_passthrough(tokens: &[Token], policy: &OwnedPolicy, base_level: SafetyLevel) -> Verdict {
    if let Some(pass) = &policy.passthrough
        && let Some(rel) = tokens[1..].iter().position(|t| t == "--")
    {
        let sep = rel + 1;
        let prefix = &tokens[..sep];
        let tail = &tokens[sep..];
        if !check_owned(prefix, policy)
            || has_unvalued_flag(prefix, policy)
            || tail[1..].iter().any(|t| t == "--")
            || !check_owned(tail, &pass.policy)
            || has_unvalued_flag(tail, &pass.policy)
        {
            return Verdict::Denied;
        }
        let guarded = pass.require_any.is_empty()
            || flag_given(tail, &pass.policy, &pass.require_any)
            || flag_given(prefix, policy, &pass.require_any);
        return if guarded { Verdict::Allowed(pass.level) } else { Verdict::Denied };
    }
    if check_owned(tokens, policy) {
        if let Some(pass) = &policy.passthrough {
            if has_unvalued_flag(tokens, policy) {
                return Verdict::Denied;
            }
            if flag_given(tokens, policy, &pass.require_any) {
                return Verdict::Allowed(pass.level);
            }
        }
        Verdict::Allowed(base_level)
    } else {
        Verdict::Denied
    }
}

pub(super) fn check_owned(tokens: &[Token], policy: &OwnedPolicy) -> bool {
    let attached = super::optional_word::with_attached_count(tokens, &policy.optional_word);
    let tokens = attached.as_deref().unwrap_or(tokens);
    let (standalone, valued) = (policy.standalone.as_slice(), policy.valued.as_slice());
    if policy.tolerance.reads_commands.stdin && crate::cst::stdin_fed::fed() {
        return false;
    }
    if tokens.len() == 1 {
        return policy.bare && policy.min_positional.is_none_or(|min| min == 0);
    }
    positional_bounds(tokens, standalone, valued, policy.tolerance).is_some_and(|(min, max)| {
        policy.max_positional.is_none_or(|cap| max <= cap) && policy.min_positional.is_none_or(|floor| min >= floor)
    })
}

/// Reads `reads_commands_from`: `"plus"` limits a `+word` operand to a line number, and `"stdin"`
/// refuses the command when anything feeds its standard input.
pub(super) fn reads_commands_from(tolerance: &mut FlagTolerance, command: &str, sources: &[String]) -> Result<(), String> {
    for source in sources {
        match source.as_str() {
            "plus" => tolerance.reads_commands.plus = true,
            "stdin" => tolerance.reads_commands.stdin = true,
            other => return Err(format!("command '{command}': unknown reads_commands_from source `{other}` (known: plus, stdin)")),
        }
    }
    Ok(())
}

/// Whether one of `wanted` is given AS A FLAG: not as the value of the flag before it, not glued
/// into a short cluster after a flag that takes the rest as its value (`-rm` is `-r m`), and not
/// after `--`. A valued flag with nothing glued to it takes the next word whatever it looks like,
/// as getopt does: `make -f -n` reads a makefile named `-n`.
///
/// A required flag that only appears to be present is how a guarded sub runs its unguarded form:
/// `jj describe -rm` names revision `m` and opens the editor.
pub(super) fn flag_given(tokens: &[Token], policy: &OwnedPolicy, wanted: &[String]) -> bool {
    let attached = super::optional_word::with_attached_count(tokens, &policy.optional_word);
    let tokens = attached.as_deref().unwrap_or(tokens);
    crate::policy::flag_given(tokens, policy.standalone.as_slice(), policy.valued.as_slice(), policy.tolerance, wanted)
}

/// Returns the first non-flag token after `tokens[0]`, treating the
/// policy's `valued` flags as consuming the next argument and its
/// `standalone` flags as zero-arg. `--` ends flag scanning. `-` is a
/// positional (the conventional stdin marker). Used by fallback
/// grammars that want to apply a `PositionalShape` predicate to the
/// first positional without re-implementing flag walking.
pub(super) fn min_positional_fits(parent: &str, toml: &super::types::TomlSub, policy_free: bool) -> Result<(), String> {
    let Some(min) = toml.min_positional else { return Ok(()) };
    if policy_free || !toml.sub.is_empty() || !toml.first_arg.is_empty() || !toml.credential_first_arg.is_empty() {
        return Err(format!("command '{parent}' sub `{}`: min_positional needs a flag policy to count operands against", toml.name));
    }
    match toml.max_positional {
        Some(max) if min > max => Err(format!("command '{parent}' sub `{}`: min_positional {min} exceeds max_positional {max}", toml.name)),
        _ => Ok(()),
    }
}

pub(super) fn first_positionals<'a>(tokens: &'a [Token], policy: &OwnedPolicy) -> Vec<(usize, &'a str)> {
    crate::policy::first_positionals(tokens, policy.standalone.as_slice(), policy.valued.as_slice(), policy.tolerance)
}

#[cfg(test)]
pub(super) fn first_positional<'a>(tokens: &'a [Token], policy: &OwnedPolicy) -> Option<&'a str> {
    first_positional_at(tokens, policy).map(|(_, s)| s)
}

#[cfg(test)]
pub(super) fn first_positional_at<'a>(tokens: &'a [Token], policy: &OwnedPolicy) -> Option<(usize, &'a str)> {
    first_positionals(tokens, policy).into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::Token;
    use crate::policy::FlagTolerance;

    fn toks(words: &[&str]) -> Vec<Token> {
        words.iter().map(|s| Token::from_test(s)).collect()
    }

    fn policy(standalone: &[&str], valued: &[&str], max_positional: Option<usize>) -> OwnedPolicy {
        OwnedPolicy {
            standalone: standalone.iter().map(|s| s.to_string()).collect(),
            valued: valued.iter().map(|s| s.to_string()).collect(),
            optional_word: Vec::new(),
            bare: true,
            max_positional,
            min_positional: None,
            tolerance: FlagTolerance::strict(),
            passthrough: None,
            toolchain_selector: false,
        }
    }

    #[test]
    fn first_positional_finds_bare_arg() {
        let p = policy(&[], &[], None);
        let tokens = toks(&["cmd", "arg"]);
        assert_eq!(first_positional(&tokens, &p), Some("arg"));
    }

    #[test]
    fn first_positional_skips_standalone_flags() {
        let p = policy(&["--verbose"], &[], None);
        let tokens = toks(&["cmd", "--verbose", "file"]);
        assert_eq!(first_positional(&tokens, &p), Some("file"));
    }

    #[test]
    fn first_positional_skips_valued_flag_value() {
        let p = policy(&[], &["--type"], None);
        let tokens = toks(&["cmd", "--type", "erb", "file.erb"]);
        assert_eq!(first_positional(&tokens, &p), Some("file.erb"));
    }

    #[test]
    fn first_positional_skips_valued_flag_eq_form() {
        let p = policy(&[], &["--type"], None);
        let tokens = toks(&["cmd", "--type=erb", "file.erb"]);
        assert_eq!(first_positional(&tokens, &p), Some("file.erb"));
    }

    #[test]
    fn first_positional_treats_double_dash_as_terminator() {
        let p = policy(&["--verbose"], &[], None);
        let tokens = toks(&["cmd", "--", "--verbose"]);
        // After --, the very next token (even if flag-shaped) is positional.
        assert_eq!(first_positional(&tokens, &p), Some("--verbose"));
    }

    #[test]
    fn first_positional_treats_lone_dash_as_positional() {
        let p = policy(&[], &[], None);
        let tokens = toks(&["cmd", "-"]);
        assert_eq!(first_positional(&tokens, &p), Some("-"));
    }

    #[test]
    fn first_positional_returns_none_for_no_args() {
        let p = policy(&[], &[], None);
        let tokens = toks(&["cmd"]);
        assert_eq!(first_positional(&tokens, &p), None);
    }

    #[test]
    fn first_positional_returns_none_for_only_flags() {
        let p = policy(&["--help"], &[], None);
        let tokens = toks(&["cmd", "--help"]);
        assert_eq!(first_positional(&tokens, &p), None);
    }

    #[test]
    fn first_positional_returns_none_on_unknown_flag() {
        // Bails out at the unknown flag rather than guessing — the policy
        // validator is responsible for rejecting or accepting it.
        let p = policy(&[], &[], None);
        let tokens = toks(&["cmd", "--unknown", "file"]);
        assert_eq!(first_positional(&tokens, &p), None);
    }

    /// Property tests for `first_positional` / `first_positional_at` / `check_owned`.
    ///
    /// Each property pins an invariant of the function pair rather than an example. They share
    /// the in-module `policy`/`toks` builders and run under `proptest` so the synthesized tokens
    /// stay inside the alphabet those builders already understand.
    mod prop {
        use super::*;
        use proptest::prelude::*;

        /// A flag-shaped tail token (regex covers `-`, `--`, and `--name=value` shapes).
        const FLAG_RE: &str = "--?[a-zA-Z][a-zA-Z0-9._-]{0,7}(=[a-zA-Z0-9._-]{1,8})?";
        /// A never-flag-shaped token (no leading `-`, otherwise printable).
        const NON_FLAG_RE: &str = "[a-zA-Z][a-zA-Z0-9._]{0,7}";

        fn toks_owned(words: &[String]) -> Vec<Token> {
            words.iter().cloned().map(Token::from_raw).collect()
        }

        /// Reference implementation of `first_positional_at` for the case where BOTH flag lists
        /// are empty. In that mode the documented behavior reduces to: walk forward, return
        /// `(i + 1, next)` after a bare `--`, return `(i, s)` for `-` or any non-`-`-starting
        /// token, and return `None` on any other flag-shaped token. Used as the oracle.
        fn oracle_first_positional_at(tokens: &[Token]) -> Option<(usize, &str)> {
            // Skips index 0 and returns the same answer the documented walk would on an empty
            // grammar: look at one token, then stop. Encoded as `if let` rather than a loop
            // because every branch decides the result on the first token and a loop would loop
            // at most once.
            let (offset, t) = tokens.iter().enumerate().nth(1)?;
            let s = t.as_str();
            if s == "--" {
                let i = offset + 1;
                return tokens.get(i).map(|t| (i, t.as_str()));
            }
            if s == "-" || !s.starts_with('-') {
                return Some((offset, s));
            }
            None
        }

        proptest! {
            /// Consistency / roundtrip: `first_positional` delegates to `first_positional_at`,
            /// so the string it returns must equal the string half of the indexed pair for
            /// EVERY (tokens, policy) pair. A regression that splits the two walks apart —
            /// the very thing the docstring warns against — fails here.
            #[test]
            fn first_positional_and_first_positional_at_agree_on_the_returned_string(
                tail in proptest::collection::vec("(-|--|--?[a-zA-Z][a-zA-Z0-9._-]{0,7}(=[a-zA-Z0-9._-]{1,8})?|[a-zA-Z][a-zA-Z0-9._]{0,7})", 0..8),
                standalone in proptest::collection::vec(FLAG_RE, 0..4),
                valued in proptest::collection::vec(FLAG_RE, 0..4),
            ) {
                let mut words = vec!["cmd".to_string()];
                words.extend(tail);
                let tokens = toks_owned(&words);
                let p = policy(
                    &standalone.iter().map(String::as_str).collect::<Vec<_>>(),
                    &valued.iter().map(String::as_str).collect::<Vec<_>>(),
                    None,
                );
                let expected = first_positional_at(&tokens, &p).map(|(_, s)| s.to_string());
                let actual = first_positional(&tokens, &p).map(|s| s.to_string());
                proptest::prop_assert_eq!(actual, expected);
            }

            /// Index honesty: the index returned by `first_positional_at` must really point
            /// at the token whose text it pairs with. The walk stores `(i, s)` as one
            /// expression so they cannot disagree by construction, and this property pins
            /// that coupling against any future change that recomputes one half from a
            /// different loop variable.
            #[test]
            fn first_positional_at_index_points_at_the_returned_token(
                standalone in proptest::collection::vec(FLAG_RE, 0..3),
                valued in proptest::collection::vec(FLAG_RE, 0..3),
                tail in proptest::collection::vec(
                    "(--|--?[a-zA-Z][a-zA-Z0-9._-]{0,7}(=[a-zA-Z0-9._-]{1,8})?|[a-zA-Z][a-zA-Z0-9._]{0,7})",
                    1..6,
                ),
            ) {
                let mut words = vec!["cmd".to_string()];
                words.extend(tail);
                let tokens = toks_owned(&words);
                let p = policy(
                    &standalone.iter().map(String::as_str).collect::<Vec<_>>(),
                    &valued.iter().map(String::as_str).collect::<Vec<_>>(),
                    None,
                );
                if let Some((i, s)) = first_positional_at(&tokens, &p) {
                    proptest::prop_assert!(i < tokens.len(), "index {} past tokens.len()={}", i, tokens.len());
                    proptest::prop_assert_eq!(tokens[i].as_str(), s);
                }
            }

            /// Oracle / differential: with both `standalone` and `valued` empty the walk
            /// collapses to a four-line scan. This property states that the contracted
            /// implementation equals the inlined reference for EVERY generated shape, so
            /// a refactor that introduced extra logic for the empty-grammar case would be
            /// caught — the empty case is the one that has to match the docstring.
            #[test]
            fn first_positional_with_empty_grammars_matches_a_simple_scan(
                tail in proptest::collection::vec(
                    "(-|--|--?[a-zA-Z][a-zA-Z0-9._-]{0,7}(=[a-zA-Z0-9._-]{1,8})?|[a-zA-Z][a-zA-Z0-9._]{0,7})",
                    0..6,
                ),
            ) {
                let mut words = vec!["cmd".to_string()];
                words.extend(tail);
                let tokens = toks_owned(&words);
                let p = policy(&[], &[], None);
                let oracle = oracle_first_positional_at(&tokens).map(|(i, s)| (i, s.to_string()));
                let actual = first_positional_at(&tokens, &p).map(|(i, s)| (i, s.to_string()));
                proptest::prop_assert_eq!(actual, oracle);
            }

            /// Monotonicity: prepending a token that the policy declares as a STANDALONE flag
            /// does not change the first positional found later. The walk consumes a standalone
            /// in exactly one step (`i += 1`), so the rest of the scan is identical; the
            /// property locks that "additive, not destructive" behavior in. The prepended flag
            /// is taken from the SAME generated standalone list so we are asserting on real
            /// acceptance, not on unknown-flag bailouts.
            #[test]
            fn prepending_a_known_standalone_flag_does_not_change_the_first_positional(
                standalone in proptest::collection::vec(FLAG_RE, 1..4),
                tail in proptest::collection::vec(NON_FLAG_RE, 0..5),
            ) {
                let prefix_token = standalone[0].clone();
                let mut base = vec!["cmd".to_string()];
                base.extend(tail.clone());
                let base_tokens = toks_owned(&base);
                let p = policy(
                    &standalone.iter().map(String::as_str).collect::<Vec<_>>(),
                    &[],
                    None,
                );
                let before = first_positional(&base_tokens, &p).map(|s| s.to_string());

                let mut prefixed = vec!["cmd".to_string(), prefix_token];
                prefixed.extend(tail);
                let prefixed_tokens = toks_owned(&prefixed);
                let after = first_positional(&prefixed_tokens, &p).map(|s| s.to_string());

                proptest::prop_assert_eq!(after, before);
            }
        }
    }
}

#[cfg(test)]
mod flag_given_tests {
    use super::*;
    use proptest::prelude::*;

    fn jj_like(min_positional: Option<usize>) -> OwnedPolicy {
        OwnedPolicy {
            standalone: vec!["--quiet".into(), "-a".into(), "-k".into()],
            valued: vec!["--message".into(), "--revision".into(), "-m".into(), "-r".into()],
            optional_word: Vec::new(),
            bare: true,
            max_positional: None,
            min_positional,
            tolerance: FlagTolerance::strict(),
            passthrough: None,
            toolchain_selector: false,
        }
    }

    fn toks(words: &[&str]) -> Vec<Token> {
        std::iter::once("cmd").chain(words.iter().copied()).map(Token::from_test).collect()
    }

    fn given(words: &[&str]) -> bool {
        flag_given(&toks(words), &jj_like(None), &["--message".to_string(), "-m".to_string()])
    }

    #[test]
    fn a_flag_is_given_in_each_of_its_spellings() {
        for words in [&["-m", "x"][..], &["-mx"], &["--message", "x"], &["--message=x"], &["-km", "x"], &["-r", "@", "-m", "x"]] {
            assert!(given(words), "{words:?}");
        }
    }

    #[test]
    fn a_flag_that_only_looks_given_is_not() {
        for words in [
            &[][..],
            &["-rm"],
            &["-r", "m"],
            &["--", "-m", "x"],
            &["--revision=-m"],
            &["--revision", "m"],
            &["m"],
            &["-r", "-m"],
            &["--revision", "-m"],
            &["--revision", "--message"],
            &["-ar", "-m"],
            &["-r", "--message=x"],
            &["-r", "--", "-m", "x"],
        ] {
            assert!(!given(words), "{words:?}");
        }
    }

    #[test]
    fn a_required_word_matches_whole() {
        let mut words = jj_like(None);
        words.tolerance.single_dash_words = true;
        let want = |w: &str| vec![w.to_string()];
        assert!(flag_given(&toks(&["-statistics"]), &words, &want("-statistics")));
        assert!(!flag_given(&toks(&["-statsonly"]), &words, &want("-s")));
        assert!(flag_given(&toks(&["-", "bash"]), &jj_like(None), &want("-")));
        assert!(!flag_given(&toks(&["--", "-"]), &jj_like(None), &want("-")));
    }

    #[test]
    fn min_positional_counts_operands_not_flag_values() {
        let p = jj_like(Some(1));
        assert!(!check_owned(&toks(&["-m", "x"]), &p));
        assert!(!check_owned(&toks(&["-m", "x", "-r", "src/a"]), &p));
        assert!(check_owned(&toks(&["-m", "x", "src/a"]), &p));
        assert!(check_owned(&toks(&["-m", "x", "--", "src/a"]), &p));
        assert!(check_owned(&toks(&["-m", "x"]), &jj_like(None)));
    }

    #[test]
    fn min_positional_is_named_in_the_reference() {
        assert!(jj_like(Some(1)).flag_summary().ends_with("At least 1 positional argument"));
        assert!(jj_like(Some(2)).flag_summary().ends_with("At least 2 positional arguments"));
        assert!(!jj_like(None).flag_summary().contains("positional argument"));
    }

    fn demo(sub_fields: &str) -> Result<Vec<crate::registry::CommandSpec>, String> {
        crate::registry::load_toml(&format!("[[command]]\nname = \"demo\"\n[[command.sub]]\nname = \"split\"\n{sub_fields}\n"), "test")
    }

    #[test]
    fn min_positional_dispatches_through_a_loaded_definition() {
        let specs = demo("level = \"SafeWrite\"\nrequire_any = [\"-m\"]\nmin_positional = 1\nvalued = [\"-m\", \"-r\"]").expect("loads");
        let verdict = |words: &[&str]| crate::registry::dispatch_spec(&toks(words), &specs[0]);
        assert_eq!(verdict(&["split", "-m", "x", "a"]), crate::verdict::Verdict::Allowed(crate::verdict::SafetyLevel::SafeWrite));
        assert_eq!(verdict(&["split", "-m", "x"]), crate::verdict::Verdict::Denied);
        assert_eq!(verdict(&["split", "-m", "x", "-r", "a"]), crate::verdict::Verdict::Denied);
        assert_eq!(verdict(&["split", "a"]), crate::verdict::Verdict::Denied);
    }

    #[test]
    fn min_positional_is_refused_where_nothing_would_count_operands() {
        for fields in [
            "min_positional = 1\nallow_all = true",
            "min_positional = 1\nfirst_arg = [\"x\"]",
            "min_positional = 1\nhandler = \"demo\"",
            "level = \"SafeWrite\"\nmin_positional = 2\nmax_positional = 1",
        ] {
            let err = demo(fields).err().unwrap_or_else(|| panic!("{fields:?} loaded"));
            assert!(err.contains("min_positional"), "{fields:?}: {err}");
        }
    }

    #[derive(Debug, Clone)]
    enum Unit {
        Standalone(&'static str),
        Valued(&'static str, &'static str),
        Glued(&'static str),
        Operand(&'static str),
        Wanted(Vec<&'static str>),
        End,
    }

    fn unit() -> impl Strategy<Value = Unit> {
        let value = prop::sample::select(vec!["m", "x", "mx", "@-"]);
        prop_oneof![
            prop::sample::select(vec!["-a", "-k", "-ak", "--quiet"]).prop_map(Unit::Standalone),
            (prop::sample::select(vec!["-r", "--revision", "-ar"]), prop::sample::select(vec!["m", "@-", "-m", "--message", "-k"]))
                .prop_map(|(f, v)| Unit::Valued(f, v)),
            prop::sample::select(vec!["-rm", "-rx", "-arm", "--revision=m", "--revision=-m"]).prop_map(Unit::Glued),
            value.prop_map(Unit::Operand),
            prop::sample::select(vec![vec!["-m", "x"], vec!["-mx"], vec!["-am", "x"], vec!["--message", "m"], vec!["--message=m"]])
                .prop_map(Unit::Wanted),
            Just(Unit::End),
        ]
    }

    proptest! {
        #[test]
        fn flag_given_matches_a_reading_unit_by_unit(units in prop::collection::vec(unit(), 0..8)) {
            let mut words = Vec::new();
            let mut expected = false;
            let mut ended = false;
            for u in &units {
                match u {
                    Unit::Standalone(f) | Unit::Glued(f) | Unit::Operand(f) => words.push(*f),
                    Unit::Valued(f, v) => words.extend([*f, *v]),
                    Unit::Wanted(w) => {
                        expected |= !ended;
                        words.extend(w.iter().copied());
                    }
                    Unit::End => {
                        ended = true;
                        words.push("--");
                    }
                }
            }
            prop_assert_eq!(given(&words), expected, "{:?}", words);
        }
    }
}

#[cfg(test)]
mod passthrough_tests {
    use super::*;
    use crate::policy::FlagTolerance;
    use proptest::prelude::*;

    fn spec() -> OwnedPolicy {
        let inner = |standalone: &[&str], valued: &[&str]| OwnedPolicy {
            standalone: standalone.iter().map(|s| s.to_string()).collect(),
            valued: valued.iter().map(|s| s.to_string()).collect(),
            optional_word: Vec::new(),
            bare: false,
            max_positional: Some(0),
            min_positional: None,
            tolerance: FlagTolerance::strict(),
            passthrough: None,
            toolchain_selector: false,
        };
        let mut outer = inner(&["--all", "--check", "-q"], &["-p"]);
        outer.bare = true;
        outer.passthrough = Some(Box::new(PassthroughSpec {
            policy: inner(&["--check", "--quiet", "-l"], &["--edition", "--color"]),
            require_any: vec!["--check".to_string()],
            level: SafetyLevel::SafeRead,
        }));
        outer
    }

    fn verdict(words: &[String]) -> Verdict {
        let tokens: Vec<Token> = words.iter().cloned().map(Token::from_raw).collect();
        check_with_passthrough(&tokens, &spec(), SafetyLevel::SafeWrite)
    }

    fn verdict_strs(words: &[&str]) -> Verdict {
        let owned: Vec<String> = words.iter().map(|s| (*s).to_string()).collect();
        verdict(&owned)
    }

    /// One whole unit of the passthrough grammar: a standalone flag or a valued flag with its value.
    fn allowed_unit() -> impl Strategy<Value = Vec<&'static str>> {
        prop_oneof![
            prop::sample::select(vec!["--quiet", "-l", "--check"]).prop_map(|f| vec![f]),
            prop::sample::select(vec!["--edition", "--color"])
                .prop_flat_map(|f| { prop::sample::select(vec!["2024", "never", "always"]).prop_map(move |v| vec![f, v]) }),
        ]
    }

    /// A token the passthrough lists do not hold: an unknown flag, a path or a bare word.
    fn outsider() -> impl Strategy<Value = String> {
        prop_oneof![
            "--[a-z]{3,8}".prop_filter("not a listed flag", |f| !["--check", "--quiet", "--edition", "--color"].contains(&f.as_str())),
            "-[a-km-z]{1,3}",
            "[a-z]{1,6}(\\.rs)?",
            "(/|~/)[a-z]{1,6}",
            prop::sample::select(vec![
                "--emit".to_string(),
                "--backup".to_string(),
                "--config=emit_mode=files".to_string(),
                "--print-config".to_string(),
            ]),
        ]
    }

    fn assemble(units: &[Vec<&str>], outsider_at: Option<(usize, String)>) -> Vec<String> {
        let mut words: Vec<String> = ["cmd", "--all", "--"].iter().map(|s| s.to_string()).collect();
        words.push("--check".to_string());
        for (i, unit) in units.iter().enumerate() {
            if let Some((at, word)) = &outsider_at
                && *at == i
            {
                words.push(word.clone());
            }
            words.extend(unit.iter().map(|s| s.to_string()));
        }
        if let Some((at, word)) = outsider_at
            && at >= units.len()
        {
            words.push(word);
        }
        words
    }

    proptest! {
        /// Never Allowed when the tail holds a token outside the passthrough lists, wherever it sits.
        #[test]
        fn a_tail_token_outside_the_passthrough_lists_is_never_allowed(
            units in prop::collection::vec(allowed_unit(), 0..5),
            at in 0usize..6,
            word in outsider(),
        ) {
            let words = assemble(&units, Some((at, word)));
            prop_assert_eq!(verdict(&words), Verdict::Denied, "{:?}", words);
        }

        /// The same tails without the outsider are approved at the passthrough's level, so the
        /// property above cannot pass by denying everything.
        #[test]
        fn a_tail_of_listed_flags_with_the_guard_is_allowed_at_the_passthrough_level(
            units in prop::collection::vec(allowed_unit(), 0..5),
        ) {
            let words = assemble(&units, None);
            prop_assert_eq!(verdict(&words), Verdict::Allowed(SafetyLevel::SafeRead), "{:?}", words);
        }

        /// A valued flag at the end of the tail with no value is never Allowed.
        #[test]
        fn a_valued_flag_with_no_value_in_the_tail_is_never_allowed(
            units in prop::collection::vec(allowed_unit(), 0..4),
            flag in prop::sample::select(vec!["--edition", "--color"]),
        ) {
            let mut words = assemble(&units, None);
            words.push(flag.to_string());
            prop_assert_eq!(verdict(&words), Verdict::Denied, "{:?}", words);
        }

        /// A second `--` anywhere in the tail is never Allowed.
        #[test]
        fn a_second_separator_is_never_allowed(units in prop::collection::vec(allowed_unit(), 0..4)) {
            let mut words = assemble(&units, None);
            words.push("--".to_string());
            prop_assert_eq!(verdict(&words), Verdict::Denied, "{:?}", words);
        }
    }

    #[test]
    fn an_unvalued_valued_flag_before_the_separator_is_denied() {
        assert_eq!(verdict_strs(&["cmd", "-p", "--", "--check"]), Verdict::Denied);
        assert_eq!(verdict_strs(&["cmd", "-qp", "--", "--check"]), Verdict::Denied);
        assert_eq!(verdict_strs(&["cmd", "-p"]), Verdict::Denied);
        assert_eq!(verdict_strs(&["cmd", "-p", "xp", "--", "--check"]), Verdict::Allowed(SafetyLevel::SafeRead));
        assert_eq!(verdict_strs(&["cmd", "-qp", "xp", "--", "--check"]), Verdict::Allowed(SafetyLevel::SafeRead));
        assert_eq!(verdict_strs(&["cmd", "-qpx", "--", "--check"]), Verdict::Allowed(SafetyLevel::SafeRead));
        assert_eq!(verdict_strs(&["cmd", "--check", "--", "-l"]), Verdict::Allowed(SafetyLevel::SafeRead));
        assert_eq!(verdict_strs(&["cmd", "--check"]), Verdict::Allowed(SafetyLevel::SafeRead));
        assert_eq!(verdict_strs(&["cmd", "--all"]), Verdict::Allowed(SafetyLevel::SafeWrite));
    }
}
