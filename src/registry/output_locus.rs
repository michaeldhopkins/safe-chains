use super::lookup_spec;
use super::types::DispatchKind;

/// What `word`'s stdout can name, when that has been researched and declared (`[command.output]`).
/// `None` — the default for every command — keeps a `$(cmd …)` unpinnable.
pub(crate) fn command_output_locus(word: &str) -> Option<&'static crate::registry::types::OutputSpec> {
    lookup_spec(word).and_then(|spec| spec.output.as_ref())
}

/// What the SUBCOMMAND in `words` prints, when that sub has declared it
/// (`[command.sub.output]`), plus the arguments left after the sub path.
///
/// Separate from `command_output_locus` because for a multi-command tool the claim belongs to the
/// sub, not the program: `git diff --name-only` prints worktree paths while `git log` prints prose.
/// Expressing that command-level would mean an `invalidated_by` naming every OTHER subcommand — a
/// denylist, which fails open the next time git grows one.
///
/// Descends nested subs to the deepest declaring node, the same walk `is_eval_safe_invocation`
/// does, so a claim can sit on `<resource> <action>`. `None` when no sub on the path declares one,
/// which leaves the caller to fall back to the command-level claim (and then to unpinnable).
/// `word` is the token's command name, the same key `command_output_locus` is given: a path
/// spelling (`/usr/bin/git`) and an alias both reach their definition through it.
pub(crate) fn sub_output_locus<'a>(word: &str, args: &'a [String]) -> Option<(&'static crate::registry::types::OutputSpec, &'a [String])> {
    let mut rest = args;
    let spec = lookup_spec(word)?;
    let mut kind = &spec.kind;
    let mut found: Option<(&'static crate::registry::types::OutputSpec, &'a [String])> = None;
    loop {
        let subs = match kind {
            DispatchKind::Branching { subs, .. } | DispatchKind::Custom { subs, .. } => subs,
            _ => return found,
        };
        let Some((arg, tail)) = rest.split_first() else { return found };
        let Some(sub) = subs.iter().find(|s| s.name == *arg) else {
            return found;
        };
        rest = tail;
        // Deepest declaration wins. A shallower one is NOT inherited by a child that declares
        // nothing: the claim is researched per node, and letting `<parent>`'s answer stand in for
        // an unresearched `<parent> <child>` would be asserting something nobody checked. Reset so
        // descending past a declaring node into a silent one falls back to unpinnable.
        found = sub.output.as_ref().map(|o| (o, rest));
        kind = &sub.kind;
    }
}
