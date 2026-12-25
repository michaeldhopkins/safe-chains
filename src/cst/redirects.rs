//! What a command's redirects may open: the one location model for every `<`, `>`, `<>` and heredoc.

use super::check::{is_opaque_value, word_sub_verdict};
use super::{Redir, Word};
use crate::verdict::{SafetyLevel, Verdict};

/// Whether a command's redirects are acceptable on the USER-ALLOWLIST path — the one taken when the
/// user's own `Bash(...)` rule names a command safe-chains does not otherwise know.
///
/// Delegates to [`redirect_verdict`], the same location model every other redirect goes through.
/// It used to carry its own rule — a write was accepted only to `/dev/null`, a read always — and
/// that second copy was wrong in BOTH directions:
///
/// - Too strict on writes. A granted runner script could not redirect anywhere, not even into the
///   session scratchpad: `~/my-scripts/x.sh > $SCRATCH/out.txt` fell through to a prompt while
///   the byte-identical `cat f > $SCRATCH/out.txt` auto-approved through the engine path.
/// - Too lax on reads. `Redir::Read` was unconditionally true, so `~/my-scripts/x.sh <
///   /etc/shadow` fed a credential to a granted command without ever consulting the read locus.
///
/// One model, one answer. A grant covers the command; the redirect is still gated by where it
/// lands, so `> ~/.ssh/authorized_keys` stays denied whatever rule named the command.
pub(crate) fn check_redirects(redirs: &[Redir]) -> bool {
    redirect_verdict(redirs).is_allowed()
}

/// Whether a redirect *write* target is one we can auto-approve. Delegates to the SAME location
/// model + user grants the engine's file writers (`cp`/`mv`/`tee`/…) use, so a `> ~/file` honors
/// a home grant exactly like `cp ./a ~/file`; `/tmp` and `/dev/stdout` stay writable; and
/// `.git`/`.envrc`, home, absolute system paths, `..` escapes, and `$`-unpinnable targets stay
/// frozen (a redirect there can plant a git hook, an SSH key, or a direnv script that runs
/// later). Relative targets resolve against the harness cwd/root inside `write_target_verdict`.
fn is_safe_write_target(path: &str) -> bool {
    crate::engine::resolve::write_target_verdict(path).is_allowed()
}

/// The verdict for a redirect that OPENS `target` for writing. Brace sequences expand first.
fn write_face(target: &Word) -> Verdict {
    super::eval::judge_write(target, is_safe_write_target)
}

/// The verdict for a redirect that OPENS `target` for reading. Gates the SOURCE by its read locus,
/// like an operand read: `cat < /etc/shadow` must deny just as `cat /etc/shadow` does. A
/// substitution-derived source names an unknowable file → fail-closed to Denied. Brace sequences
/// expand first, and the locus is read off that expanded spelling.
fn read_face(target: &Word) -> Verdict {
    super::eval::judge_read(target, is_opaque_value)
}

pub(crate) fn redirect_verdict(redirs: &[Redir]) -> Verdict {
    if super::secret_vars::redirs_reveal(redirs) {
        return Verdict::Denied;
    }
    let mut level = Verdict::Allowed(SafetyLevel::Inert);
    for r in redirs {
        match r {
            Redir::Write { target, .. } => {
                level = level.combine(word_sub_verdict(target));
                level = level.combine(write_face(target));
            }
            Redir::Read { target, .. } => {
                level = level.combine(word_sub_verdict(target));
                level = level.combine(read_face(target));
            }
            // `<>` opens the target BOTH ways, so it takes both gates. Taking only one would let
            // the other face through: the write gate alone misses reading a secret, and the read
            // gate alone misses overwriting a file that is merely readable.
            Redir::ReadWrite { target, .. } => {
                level = level.combine(word_sub_verdict(target));
                level = level.combine(write_face(target));
                level = level.combine(read_face(target));
            }
            Redir::HereStr(word) => level = level.combine(word_sub_verdict(word)),
            // A heredoc body is inert ONLY behind a quoted delimiter. With a bare `<<EOF` the shell
            // expands the body, so a substitution in it runs and is classified exactly like one in
            // any other word. `body` is empty for the quoted spellings, so this is a no-op there.
            Redir::HereDoc { body, .. } => level = level.combine(word_sub_verdict(body)),
            Redir::DupFd { .. } => {}
        }
    }
    level
}
