//! The verdict for one command and its words, and whether a person's entry already answers for it.

use crate::parse::Token;
use crate::verdict::Verdict;

use super::SimpleCmd;

/// The verdict of a person's entry that approves these words. An entry does what it says, the
/// commands it wraps included, so what it approves is not read again by the built-in rules. The
/// path gate on the named command still asks. A `deny` rule is asked first by the callers, and an
/// entry that does not approve changes nothing.
pub(crate) fn approved_by_an_entry(tokens: &[Token]) -> Option<Verdict> {
    let first = tokens.first()?;
    let verdict =
        crate::registry::optional_word::judge(tokens, |tokens| crate::registry::custom_dispatch(tokens).unwrap_or(Verdict::Denied));
    let name = crate::registry::canonical_name(crate::engine::resolve::invocation_name(first));
    (verdict.is_allowed() && !crate::pathgate::should_deny(name, tokens)).then_some(verdict)
}

pub(super) fn verdict(tokens: &[Token]) -> Verdict {
    if crate::registry::is_custom_denied(tokens) {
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
