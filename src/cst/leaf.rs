//! The verdict for one command and its words, and whether an entry already answers for it.

use crate::parse::Token;
use crate::verdict::Verdict;

use super::SimpleCmd;

/// The verdict of an entry, the person's or a pinned project's, that approves these words. An entry
/// does what it says, the commands it wraps included, so what it approves is not read again by the
/// built-in rules. An entry that could reach a blocked command answers nothing
/// ([`block_reach`](super::block_reach)).
pub(crate) fn approved_by_an_entry(tokens: &[Token]) -> Option<Verdict> {
    let verdict =
        crate::registry::optional_word::judge(tokens, |tokens| crate::registry::custom_dispatch(tokens).unwrap_or(Verdict::Denied));
    (verdict.is_allowed() && !asks_for_a_secret_path(tokens)).then_some(verdict)
}

/// Whether a command an entry names still asks for a path the built-in gate refuses, such as a
/// key under `~/.ssh`. Decided only here: answering `false` lets an entry decide for those paths
/// too. A wrapper has no gate of its own, so what it wraps is the entry's either way.
fn asks_for_a_secret_path(tokens: &[Token]) -> bool {
    tokens.first().is_some_and(|first| {
        let name = crate::registry::name_of(first);
        crate::pathgate::should_deny(name, tokens) || crate::pathgate::opened_path_denied(name, tokens)
    })
}

pub(super) fn verdict(tokens: &[Token]) -> Verdict {
    if crate::registry::denied_as_spelled(tokens) {
        return Verdict::Denied;
    }
    crate::handlers::direct_script::judged(tokens, |tokens| {
        if let Some(verdict) = approved_by_an_entry(tokens) {
            return verdict;
        }
        let legacy = crate::handlers::dispatch(tokens);
        super::netargs::with_egress(tokens, crate::engine::bridge::gated_engine_verdict(tokens).unwrap_or(legacy))
    })
}

/// Whether the words hand a secret to a command that would print it, with no entry answering.
pub(super) fn reveals_a_secret(cmd: &SimpleCmd) -> bool {
    super::secret_vars::simple_reveals(cmd) && {
        let tokens: Vec<Token> = cmd.words.iter().flat_map(|word| word.expand().into_iter().map(Token::from_raw)).collect();
        approved_by_an_entry(&tokens).is_none()
    }
}
