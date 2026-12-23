use super::{FrozenWrite, IFS_WHITESPACE, WordPosition, WordReading, canonicalize, classify_word, is_unpinnable, neutralize_atoms};
use crate::engine::resolve::regions::{self, classify_region};

/// Whether a READ of `path` lands somewhere the credential shield cannot be consulted about: the
/// final spelling is STILL unpinnable once variables, substitutions and the cwd are resolved.
///
/// The shield can only fire on a path safe-chains can see. `$VAR`, an undeclared `$(…)` value and an
/// xargs stdin item are precisely the targets it cannot check, so a read of one has to be treated as
/// possibly-a-credential rather than merely far away.
///
/// Today this changes no verdict — an unpinnable path already classifies `machine`, and every
/// auto-approving level caps local reads well below it, so these deny by locus. It is stated on the
/// secret axis anyway because that is the true objection, and because the locus cap is not load-
/// bearing forever: the moment local reads open up (TODO.md), locus stops denying and this is the
/// only thing standing between `find / | xargs -I{} cat {}` and every key on the machine.
///
/// Runs the SAME pipeline `classify_one` does rather than testing the raw argument, and the
/// difference is not academic: `for f in ./src/*; do cat $f; done` binds `$f` to a worktree
/// representative, so the raw text carries a `$` while the resolved path is perfectly pinnable.
/// Testing the raw form treats every bound loop variable as a credential.
pub(crate) fn read_is_unshieldable(path: &str) -> bool {
    read_is_unshieldable_at(WordPosition::Local, path)
}

pub(crate) fn read_is_unshieldable_at(pos: WordPosition<'_>, path: &str) -> bool {
    // WORD SPLITTING, for the same reason `classify_local` does it: an unquoted expansion whose
    // value holds whitespace becomes SEVERAL arguments at run time, and the classifier is looking at
    // one. The locus half of this has been split-aware for a while; the shield half was not, so
    // `VAR="x /etc/shadow"; cat $VAR` reached the shield as the single word `$VAR`, matched no store,
    // expanded to something with no `$` left in it, and came back clearable.
    //
    // Any piece being unshieldable makes the whole thing unshieldable — the command reads all of
    // them. Caught by `an_unquoted_expansion_is_split_into_words`.
    // Checked as a WHOLE first and then per piece, exactly as `classify_local` folds the unsplit
    // answer in alongside the split ones. Splitting alone is wrong in the other direction: a
    // credential store can have a space in its NAME, and
    // `~/Library/Application Support/Firefox/` split into `~/Library/Application` and
    // `Support/Firefox/` names nothing at all. Caught by
    // `a_read_the_shield_cannot_clear_claims_secret`, which enumerates the shield's own nodes.
    if unshieldable_word(pos, path) {
        return true;
    }
    let expanded = crate::pathctx::expand_vars(path, false);
    expanded.contains(IFS_WHITESPACE)
        && expanded
            .split(IFS_WHITESPACE)
            .filter(|piece| !piece.is_empty())
            .any(|piece| unshieldable_word(pos, piece))
}

/// One already-split word: it names a credential store, or it cannot be pinned down at all.
fn unshieldable_word(pos: WordPosition<'_>, word: &str) -> bool {
    let expanded = crate::pathctx::expand_vars(word, false);
    let hit = |pos, s| names_credential_store_at(pos, s) || unpinnable_after_resolution(pos, s);
    match classify_word(pos, &expanded) {
        WordReading::DualLocal(a, b) => hit(WordPosition::Local, a) || hit(WordPosition::Local, b),
        WordReading::AddressAllowed => false,
        WordReading::AddressDenied { .. } => true,
        WordReading::AddressOrLocal { address_allowed, local } => !address_allowed || hit(pos, local),
        WordReading::Local(local) => hit(pos, local),
    }
}

fn unpinnable_after_resolution(pos: WordPosition<'_>, path: &str) -> bool {
    // Expand first: a bound loop variable resolves to its representative, so `for f in ./src/*; do
    // cat $f; done` is pinnable even though the raw text carries a `$`.
    let expanded = crate::pathctx::expand_vars(path, false);
    let expanded = neutralize_atoms(&expanded).into_owned();

    // NOTE what is deliberately absent: `classify_one` runs `tagged_substitution` at this point and
    // this does not. That function replaces a substitution sentinel with a benign residue and hands
    // the LOCUS back separately — `classify_one` recovers the unpinnable-ness from the tag it was
    // given, and there is no tag here to recover it from. Calling it would report "pinnable" for the
    // very sentinel that means unknowable, which is how `xargs cat` — whose stdin items resolve to
    // exactly that sentinel — read an unknown path while claiming no secret.
    //
    // A DECLARED substitution is unaffected either way: its tag spells `__SAFE_CHAINS_<LOCUS>__`,
    // deliberately not a prefix-match of the unpinnable `__SAFE_CHAINS_CMDSUB__`, so
    // `$(git diff --name-only)` is not unpinnable here and keeps its bounded locus over in
    // `classify_one`.
    is_unpinnable(&canonicalize(crate::pathctx::place_at(pos, &expanded, None).judged()))
}

/// Whether the path's LITERAL structure names a credential store, whatever else in it is unknown.
///
/// The shield is a segment match on literal names, and in `cat ~/.ssh/$(id)` the `.ssh` is right
/// there in the command the user typed — interpolating a sibling component does not make it less of
/// a credential store. So this deliberately does NOT consult `is_unpinnable`.
///
/// That distinction matters if a secret FACET is ever built on top of the same region bit: a facet
/// makes a positive claim about what a command does, and claiming "reads a credential" for a value
/// nobody knows would be an invention, so a facet consumer wants the pinned question and should not
/// reuse this one. A pin-guarded variant existed for exactly that reason and was deleted here
/// rather than carried: its only caller was this nudge, and speculative dead code is how a
/// half-built rule rots.
pub(crate) fn names_credential_store(path: &str) -> bool {
    names_credential_store_at(WordPosition::Local, path)
}

pub(crate) fn names_credential_store_at(pos: WordPosition<'_>, path: &str) -> bool {
    let expanded = crate::pathctx::expand_vars(path, false);
    let check = |local: &str| {
        let neutralized = neutralize_atoms(local);
        classify_region(&crate::pathctx::place_at(pos, &neutralized, None)).reads_secret
    };
    match classify_word(pos, &expanded) {
        WordReading::Local(local) | WordReading::AddressOrLocal { local, .. } => check(local),
        WordReading::DualLocal(a, b) => check(a) || check(b),
        WordReading::AddressAllowed | WordReading::AddressDenied { .. } => false,
    }
}

/// Whether a WRITE to `path` is frozen — never auto-approved, and not openable by a grant — and if
/// so which kind. Asked on the literal structure, like `names_credential_store`.
///
/// This exists for the NUDGE, not for a verdict: `apply_grant` already enforces the freeze. Without
/// it the nudge falls through to "outside the working directory", whose remedy is "grant that
/// path", which for these paths is not merely unhelpful but false.
pub(crate) fn frozen_write_kind(path: &str) -> Option<FrozenWrite> {
    frozen_write_kind_at(WordPosition::Local, path)
}

pub(crate) fn frozen_write_kind_at(pos: WordPosition<'_>, path: &str) -> Option<FrozenWrite> {
    let expanded = crate::pathctx::expand_vars(path, false);
    let check = |local: &str| {
        let neutralized = neutralize_atoms(local);
        let role = classify_region(&crate::pathctx::place_at(pos, &neutralized, None));
        match role.frozen {
            regions::Frozen::Write => Some(FrozenWrite::TrustFile),
            regions::Frozen::Rebind => Some(FrozenWrite::TrustRootDir),
            // Device BEFORE SystemIntegrity: `device` outranks it on the ladder, so the broader
            // test would swallow every raw device and mislabel it.
            regions::Frozen::Nothing if role.write_locus >= crate::engine::facet::LocalLocus::Device => Some(FrozenWrite::RawDevice),
            regions::Frozen::Nothing if role.write_locus >= crate::engine::facet::LocalLocus::SystemIntegrity => {
                Some(FrozenWrite::SystemIntegrity)
            }
            regions::Frozen::Nothing => None,
        }
    };
    match classify_word(pos, &expanded) {
        WordReading::Local(local) | WordReading::AddressOrLocal { local, .. } => check(local),
        WordReading::DualLocal(a, b) => check(a).or_else(|| check(b)),
        WordReading::AddressAllowed | WordReading::AddressDenied { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{names_credential_store, read_is_unshieldable};

    proptest! {
        #[test]
        fn a_path_in_a_credential_store_is_named_whatever_else_in_it_is_unknown(
            store in prop::sample::select(vec!["~/.ssh", "~/.aws", "~/.gnupg"]),
            leaf in "[a-z]{1,8}",
            unknown in prop::sample::select(vec!["", "/$X", "/$(id)"]),
        ) {
            let path = format!("{store}/{leaf}{unknown}");
            prop_assert!(names_credential_store(&path), "{}", path);
            prop_assert!(read_is_unshieldable(&path), "{}", path);
        }

        #[test]
        fn a_read_is_unshieldable_when_the_path_cannot_be_pinned(leaf in "[a-z]{1,8}") {
            let unknown = format!("${}/{leaf}", leaf.to_ascii_uppercase());
            prop_assert!(read_is_unshieldable(&unknown), "{}", unknown);
            let pinned = format!("./src/{leaf}.rs");
            prop_assert!(!read_is_unshieldable(&pinned), "{}", pinned);
            prop_assert!(!names_credential_store(&pinned), "{}", pinned);
        }
    }
}
