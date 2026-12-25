use crate::policy::{ClusterWalk, FlagSet};
use crate::value_rules::ValueRules;

use super::policy::OwnedPolicy;
use super::types::{DispatchKind, SubSpec};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ShortToken<'a> {
    WholeFlag,
    Cluster(ClusterWalk<'a>),
}

struct MultiSet<'a>(Vec<&'a [String]>);

impl FlagSet for MultiSet<'_> {
    fn contains_flag(&self, token: &str) -> bool {
        self.0.iter().any(|slice| slice.contains_flag(token))
    }

    fn contains_short(&self, byte: u8) -> bool {
        self.0.iter().any(|slice| slice.contains_short(byte))
    }
}

#[derive(Default)]
struct CollectedFlags<'a> {
    standalone: Vec<&'a [String]>,
    valued: Vec<&'a [String]>,
    whole: Vec<&'a [String]>,
    values: Option<&'static ValueRules>,
    single_dash_words: bool,
    numeric_dash: bool,
    any_policy: bool,
}

impl<'a> CollectedFlags<'a> {
    fn push_policy(&mut self, policy: &'a OwnedPolicy) {
        self.standalone.push(policy.standalone.as_slice());
        self.valued.push(policy.valued.as_slice());
        if self.values.is_none() {
            self.values = policy.tolerance.values;
        }
        if !self.any_policy {
            self.single_dash_words = policy.tolerance.single_dash_words;
            self.any_policy = true;
        } else {
            self.single_dash_words &= policy.tolerance.single_dash_words;
        }
        self.numeric_dash |= policy.tolerance.numeric_dash;
    }

    fn push_kind(&mut self, kind: &'a DispatchKind) {
        match kind {
            DispatchKind::Policy { policy, .. }
            | DispatchKind::RequireAny { policy, .. }
            | DispatchKind::WriteFlagged { policy, .. }
            | DispatchKind::Executor { policy, .. } => self.push_policy(policy),
            DispatchKind::FirstArg { standalone, valued, loopback_valued, .. } => {
                self.standalone.push(standalone.as_slice());
                self.valued.push(valued.as_slice());
                self.valued.push(loopback_valued.as_slice());
                self.any_policy = true;
                self.single_dash_words = false;
            }
            DispatchKind::Wrapper { standalone, valued, bare_flags, .. } => {
                self.standalone.push(standalone.as_slice());
                self.whole.push(bare_flags.as_slice());
                self.valued.push(valued.as_slice());
                self.any_policy = true;
                self.single_dash_words = false;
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
                self.whole.push(bare_flags.as_slice());
                self.standalone.push(pre_standalone.as_slice());
                self.valued.push(pre_valued.as_slice());
                self.standalone.push(first_arg_standalone.as_slice());
                self.valued.push(first_arg_valued.as_slice());
                self.valued.push(first_arg_loopback_valued.as_slice());
                for sub in subs {
                    self.push_sub(sub);
                }
            }
            DispatchKind::VerbChain(spec) => {
                self.standalone.push(spec.main_standalone.as_slice());
                self.valued.push(spec.main_valued.as_slice());
                self.whole.push(spec.main_variadic.as_slice());
                self.any_policy = true;
                self.single_dash_words = false;
            }
            DispatchKind::Custom { subs, handler_policies, fallback, .. } => {
                for sub in subs {
                    self.push_sub(sub);
                }
                for policy in handler_policies.values() {
                    self.push_policy(policy);
                }
                if let Some(fb) = fallback {
                    self.push_policy(&fb.policy);
                }
            }
            DispatchKind::DelegateAfterSeparator(_) | DispatchKind::DelegateSkip { .. } => {}
        }
    }

    fn push_sub(&mut self, sub: &'a SubSpec) {
        if !sub.allowed_standalone.is_empty() || !sub.allowed_valued.is_empty() {
            self.standalone.push(sub.allowed_standalone.as_slice());
            self.valued.push(sub.allowed_valued.as_slice());
            self.any_policy = true;
            self.single_dash_words = false;
        }
        self.push_kind(&sub.kind);
    }

    fn classify<'t>(self, token: &'t str) -> Option<ShortToken<'t>> {
        if !self.any_policy && self.standalone.is_empty() && self.valued.is_empty() {
            return None;
        }
        let standalone = MultiSet(self.standalone);
        let valued = MultiSet(self.valued);
        let whole = MultiSet(self.whole);
        if self.single_dash_words
            || standalone.contains_flag(token)
            || valued.contains_flag(token)
            || whole.contains_flag(token)
            || (self.numeric_dash && token.len() > 1 && token[1..].bytes().all(|b| b.is_ascii_digit()))
        {
            return Some(ShortToken::WholeFlag);
        }
        Some(ShortToken::Cluster(crate::policy::walk_cluster(&standalone, &valued, self.values, token)))
    }
}

pub(crate) fn classify_short_token<'a>(cmd: &str, sub: Option<&str>, token: &'a str) -> Option<ShortToken<'a>> {
    let spec = super::lookup_spec(cmd)?;
    if let Some(sub_name) = sub {
        let mut collected = CollectedFlags::default();
        match &spec.kind {
            DispatchKind::Branching { pre_standalone, pre_valued, subs, .. } => {
                if let Some(found) = subs.iter().find(|s| s.name == sub_name) {
                    collected.standalone.push(pre_standalone.as_slice());
                    collected.valued.push(pre_valued.as_slice());
                    collected.push_sub(found);
                    return collected.classify(token);
                }
            }
            DispatchKind::Custom { subs, .. } => {
                if let Some(found) = subs.iter().find(|s| s.name == sub_name) {
                    collected.push_sub(found);
                    return collected.classify(token);
                }
            }
            _ => {}
        }
    }
    let mut collected = CollectedFlags::default();
    collected.push_kind(&spec.kind);
    collected.classify(token)
}

pub(crate) fn has_named_sub(cmd: &str, sub: &str) -> bool {
    let Some(spec) = super::lookup_spec(cmd) else { return false };
    match &spec.kind {
        DispatchKind::Branching { subs, .. } | DispatchKind::Custom { subs, .. } => subs.iter().any(|s| s.name == sub),
        _ => false,
    }
}
