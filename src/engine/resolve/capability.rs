//! The capability builders: small constructors that each stamp out one `Capability`
//! (or fail-closed `Profile`) with the facet pairing its operation warrants. Resolvers
//! name the intent (`creates`/`overwrites`/`relocates`/`destroys`/`reads_*`/`worst`); the
//! enum choices and `because` strings live here, in one place.

use super::locus::{WordPosition, read_is_unshieldable, read_is_unshieldable_at, read_locus, read_locus_at};
use crate::engine::facet::{
    Capability, DisclosureAudience, ExecutionTrust, LocalLocus, Operation, PersistenceLevel, Profile, Reversibility, Scale, SecretLevel,
};

/// A read capability for `path`: its read locus AND, when the path cannot be cleared by the
/// credential shield, the `secret · reads` claim.
///
/// **Use this rather than `reads_content(read_locus(p), …)` anywhere a PATH becomes a read.**
///
/// The shield has never actually reached the level algebra. `reads_secret` sits on the region nodes,
/// but it is consumed only by `apply_grant` (stopping a grant widening a store) and the case-folding
/// test — no capability ever carried it, so `cat ~/.ssh/id_rsa` denied purely because `.ssh`
/// classifies `machine` and the reader level caps local reads at `worktree-trusted`. That made the
/// reader level's own comment — `secret <= uses-ambient` "excludes credential EXTRACTION" — true
/// only of commands that DECLARE a secret read (`security find-generic-password`), never of `cat` on
/// a secret path.
///
/// So the verdict is unchanged today and the REASON is now correct, which is what makes the locus
/// cap safe to relax later. Both halves matter: a path that names a store, and a path that cannot be
/// checked at all.
pub(super) fn reads_path(path: &str, scale: Scale, because: &str) -> Capability {
    reads_path_at(WordPosition::Local, path, scale, because)
}

pub(super) fn reads_path_at(pos: WordPosition<'_>, path: &str, scale: Scale, because: &str) -> Capability {
    let mut c = reads_content(read_locus_at(pos, path), scale, because);
    if unshieldable_at(pos, path) || sweeps_unnameable_at(pos, path, scale) {
        claims_secret_read(&mut c);
    }
    c
}

pub(super) fn claims_secret_read(c: &mut Capability) {
    c.secret.level = SecretLevel::Reads;
    if c.operation == Operation::Observe {
        c.reversibility = c.reversibility.max(Reversibility::Exposed);
    }
}

/// The ONE test for "this read cannot be cleared by the shield" — either the path names a store,
/// or it does not name the files it reads at all.
///
/// One function because the previous two copies fell out of step the moment the second condition
/// was added: `reads_path` learned about sweeps and `transfer_profile` did not, so `tar -cf x.tar ~`
/// was refused while `cp -r ~ ./stolen` copied the same keys into the worktree, where reading them
/// is ordinary. Every read-shaped capability has to ask the same question.
pub(super) fn unclearable_read(path: &str, scale: Scale) -> bool {
    unshieldable(path) || sweeps_unnameable(path, scale)
}

/// An UNBOUNDED read rooted at `user` or above cannot be cleared, whatever its root is named.
///
/// The shield is a test on a name, so it can only answer about a path someone actually wrote.
/// `grep -r foo ~` writes one path, `~`, which is not a credential store — and then reads
/// `~/.ssh/id_rsa`, `~/.aws/credentials` and everything else underneath it. Same laundering as
/// `find ~ -exec cat {}`, arriving through scale instead of through a placeholder.
///
/// Bounded reads on those rungs are untouched: `cat /etc/hosts` names the one file it reads, and
/// the shield genuinely can clear it. Below `user` the sweep is bounded by the workspace, where
/// there is nothing for the shield to protect.
fn sweeps_unnameable(path: &str, scale: Scale) -> bool {
    sweeps_unnameable_at(WordPosition::Local, path, scale)
}

fn sweeps_unnameable_at(pos: WordPosition<'_>, path: &str, scale: Scale) -> bool {
    let sweeps = scale == Scale::Unbounded || names_many(path);
    sweeps && read_locus_at(pos, path) >= crate::engine::facet::LocalLocus::User
}

fn unshieldable_at(pos: WordPosition<'_>, path: &str) -> bool {
    read_is_unshieldable_at(pos, path)
}

/// A glob stands for every file it expands to, none of which is written down. `for f in /etc/*;
/// do cat $f; done` reads `/etc/shadow` while the only string the shield ever sees is `/etc/*`,
/// so the scale is unbounded no matter what the caller declared it to be.
fn names_many(path: &str) -> bool {
    path.contains(['*', '?', '[']) || crate::cst::opaque::glob::is_active_extended_glob(path)
}

/// As [`reads_path`], for the metadata-only observers (`find`, a `-f` script file, a tar member)
/// that place a path without pulling its content into the model.
pub(super) fn observes_path(path: &str, scale: Scale, because: &str) -> Capability {
    let mut c = observes(read_locus(path), scale, because);
    if unclearable_read(path, scale) {
        claims_secret_read(&mut c);
    }
    c
}

/// A read of `path` must be treated as a credential read when it either NAMES a known store or
/// cannot be checked against the shield at all. See [`read_is_unshieldable`] for why the second half
/// is not redundant with the locus.
fn unshieldable(path: &str) -> bool {
    // Delegates entirely: `read_is_unshieldable` owns both halves (names-a-store, cannot-be-pinned)
    // AND the IFS word split they must each run under. Keeping a separate named-store test here ran
    // it on the whole operand, so `VAR="x /etc/shadow"; cat $VAR` reached it as one word that names
    // nothing. Kept as a named seam because the call sites read better for it.
    read_is_unshieldable(path)
}

/// One `observe · content-to-model` capability per path (empty list = reads stdin). A
/// `-` operand is stdin (process-scoped); every other path is placed by `classify_locus`.
pub(super) fn reads_to_model(paths: &[&str], scale: Scale) -> Vec<Capability> {
    if paths.is_empty() {
        return vec![reads_content(LocalLocus::Process, scale, "reads stdin")];
    }
    paths
        .iter()
        .map(|p| {
            if *p == "-" {
                reads_content(LocalLocus::Process, scale, "reads stdin (-)")
            } else {
                reads_path(p, scale, "reads file content to the model")
            }
        })
        .collect()
}

pub(super) fn reads_content(locus: LocalLocus, scale: Scale, because: &str) -> Capability {
    let mut c = Capability::new(Operation::Observe);
    c.locus.local = locus;
    c.scale = scale;
    c.disclosure.audience = DisclosureAudience::LocalProcess; // content → the model
    c.because = because.to_string();
    c
}

pub(super) fn destroys(locus: LocalLocus, scale: Scale) -> Capability {
    // Worktree/temp data is recoverable with effort (VCS, reinstall, regenerate). But an
    // UNBOUNDED destroy reaching home or the system (locus >= user) has no such recovery path
    // — `rm -rf /`, `rm -rf ~` wipe irreplaceable data — so it worst-cases to irreversible
    // (HP-8). That `destroy · irreversible · unbounded` signature is the one corner even yolo
    // refuses; a single or bounded system delete (rm /etc/hosts) stays effortful.
    let reversibility =
        if locus >= LocalLocus::User && scale == Scale::Unbounded { Reversibility::Irreversible } else { Reversibility::Effortful };
    writes(
        Operation::Destroy,
        locus,
        scale,
        reversibility,
        PersistenceLevel::Transient, // a delete leaves nothing behind
        "rm deletes files (recoverable only from out-of-band backups; irreversible when it mass-deletes home/system)",
    )
}

/// The private builder behind the write-family capability constructors (`creates`,
/// `overwrites`, `relocates`, `destroys`): a write at `locus` with the reversibility and
/// persistence the operation warrants. Resolvers call the named constructors, never this —
/// the intent (and the enum pairing) then lives in exactly one place.
fn writes(
    op: Operation,
    locus: LocalLocus,
    scale: Scale,
    reversibility: Reversibility,
    persistence: PersistenceLevel,
    because: &str,
) -> Capability {
    let mut c = Capability::new(op);
    c.locus.local = locus;
    c.scale = scale;
    c.reversibility = reversibility;
    c.persistence.level = persistence;
    c.because = because.to_string();
    c
}

/// A fresh file or directory (`mkdir`, `touch`): `create` at `locus`, `trivial` to undo
/// (`rmdir`/`rm` the new entry), leaving ordinary data.
pub(super) fn creates(locus: LocalLocus, scale: Scale) -> Capability {
    writes(Operation::Create, locus, scale, Reversibility::Trivial, PersistenceLevel::Data, "creates a file or directory")
}

/// A destination write that may clobber existing content (`cp`/`mv` dest): `create` at
/// `locus`, `recoverable` (the repo-recoverable assumption, HP-8) — or `trivial` when
/// `--no-clobber` guarantees no overwrite.
pub(super) fn overwrites(locus: LocalLocus, scale: Scale, no_clobber: bool) -> Capability {
    let reversibility = if no_clobber { Reversibility::Trivial } else { Reversibility::Recoverable };
    writes(
        Operation::Create,
        locus,
        scale,
        reversibility,
        PersistenceLevel::Data,
        "writes the destination; may overwrite existing content unless --no-clobber",
    )
}

/// A dump/export command's OUTPUT FILE (`supabase db dump -f`, `pg_dump --file`): `create` at
/// `locus`, `recoverable` (it may clobber an existing file; worktree content is repo-recoverable,
/// HP-8), leaving data. `single` scale (one file), gated at the file's locus exactly like a
/// redirect — `-f ./out.sql` is a worktree write, `-f /etc/cron.d/job` a system write. The bulk
/// REMOTE read is a separate capability (the `data-export` archetype); this is only the local sink.
pub(super) fn writes_export_file(locus: LocalLocus) -> Capability {
    writes(
        Operation::Create,
        locus,
        Scale::Single,
        Reversibility::Recoverable,
        PersistenceLevel::Data,
        "writes the export/dump output file (may overwrite existing content)",
    )
}

/// An in-place edit of an existing file (`sed -i`): `mutate` at `locus`, `recoverable` (the
/// old content is gone unless a backup was kept, but worktree content is repo-recoverable,
/// HP-8), leaving data. Distinct from `overwrites` (a fresh dest) — the file is edited, not
/// replaced wholesale.
pub(super) fn mutates(locus: LocalLocus, scale: Scale, because: &str) -> Capability {
    writes(Operation::Mutate, locus, scale, Reversibility::Recoverable, PersistenceLevel::Data, because)
}

/// A moved-from source (`mv` src): `mutate` at `locus` — the entry leaves that directory —
/// `trivial` to undo (`mv` back), leaving nothing behind. NOT a destroy: the content
/// survives at the destination, which is why `mv` stays at write-local and `rm` does not.
pub(super) fn relocates(locus: LocalLocus, scale: Scale) -> Capability {
    writes(
        Operation::Mutate,
        locus,
        scale,
        Reversibility::Trivial,
        PersistenceLevel::Transient,
        "mv removes the source from its old location (trivially reversible: mv back)",
    )
}

/// Running code: `execute` at the EXECUTOR's `locus`, with the supplied `trust` (`SelfCode`
/// for the project's own build artifact, `CallerFile` for a named script file). The code's
/// downstream effects are deliberately NOT modeled here — bounding them is the sandbox's job
/// (`Isolation`), not a static string classifier's. This capability is the act of invoking an
/// executor, gated by WHERE that executor lives: a worktree-local one is the dev loop (the
/// `developer` level admits it), a foreign one (`/tmp`, `~`, `/usr/local/bin`) or an
/// unpinnable path (`$VAR`/glob → `machine`) denies on locus. Modest facets (no forced
/// worst-case) so a worktree executor projects to `developer`. See
/// docs/design/behavioral-taxonomy-execution-origin.md.
pub(super) fn executes(locus: LocalLocus, trust: ExecutionTrust, because: &str) -> Capability {
    let mut c = Capability::new(Operation::Execute);
    c.locus.local = locus;
    c.execution.trust = trust;
    c.because = because.to_string();
    c
}

/// An informational or stdout-only observation with process-scoped disclosure and no filesystem,
/// network, or execution effect.
pub(super) fn observe_process(because: &str) -> Profile {
    let mut c = Capability::new(Operation::Observe);
    c.disclosure.audience = DisclosureAudience::LocalProcess;
    c.because = because.to_string();
    Profile::of(vec![c])
}

/// The fail-closed profile (§0): a single worst-case capability citing `because` — the
/// standard return when a resolver cannot certify an invocation (unknown flag, missing
/// operand, spoofed path).
pub(super) fn worst(because: &str) -> Profile {
    Profile::of(vec![Capability::worst(because)])
}

/// Breadth of a filesystem effect: `unbounded` when recursing, `bounded` for a glob or
/// several operands, else `single`. Shared by rm/mkdir/touch/cp.
pub(super) fn breadth_scale(operands: &[&str], recursive: bool) -> Scale {
    if recursive {
        Scale::Unbounded
    } else if operands.len() > 1
        || operands
            .iter()
            .any(|p| p.contains(['*', '?', '[']) || crate::cst::opaque::glob::is_active_extended_glob(p))
    {
        Scale::Bounded
    } else {
        Scale::Single
    }
}

/// A non-disclosing read: `observe` at `locus` with NO `local-process` disclosure — the
/// content flows to a file or link, not to the model. Used by `cp` (its source) and `ln`
/// (its target, whose content becomes reachable *through* the link — cp-by-reference), so
/// a home/system operand denies on the read locus just as it would for `cat`.
pub(super) fn observes(locus: LocalLocus, scale: Scale, because: &str) -> Capability {
    let mut c = Capability::new(Operation::Observe);
    c.locus.local = locus;
    c.scale = scale;
    c.because = because.to_string();
    c
}

/// How a transfer places its operands: the face its sources are judged at, whether the command acts
/// on a link named as a source rather than on what it leads to (`cp -R link x`), and whether the
/// destination is the entry made.
pub(super) struct Placing {
    pub face: super::locus::Face,
    pub on_link: bool,
    /// The destination is the entry made, never a folder a source lands in: `ln -sf a link` over an
    /// existing link to a file replaces it.
    pub dest_is_entry: bool,
}

/// The profile of a content-transfer command (`cp`/`mv`/`ln`): one capability per SOURCE
/// operand plus one for the DEST, each gated at its own locus. Assembling it here — rather
/// than by hand in each resolver — makes a *dropped operand role* unrepresentable: every
/// source flows through `per_source` and the dest through `per_dest`, by construction, so
/// the omission that made `ln` a `cp`-bypass (HP-18) cannot recur. Callers close over any
/// extra parameters (the `because` string, the `--no-clobber` flag) to fit the uniform
/// `Fn(locus, scale) -> Capability` shape.
///
/// `source_writes` selects the source locus FACE: `mv` REMOVES its source (a write — the entry
/// leaves that directory), so its source must gate at `write_locus`, not `read_locus`. `cp`/`ln`
/// only READ their source. The two faces diverge for roles where read and write policy differ
/// (a copy-OK-but-don't-delete location), so gating a relocate at the read face would be a
/// fail-open there; this closes it by construction rather than relying on the locus ladder.
pub(super) fn transfer_profile(
    sources: &[&str],
    dest: &str,
    scale: Scale,
    source: Placing,
    dest_face: super::locus::Face,
    per_source: impl Fn(LocalLocus, Scale) -> Capability,
    per_dest: impl Fn(LocalLocus, Scale) -> Capability,
) -> Profile {
    // Faces rather than a `source_writes` bool: `mv` REBINDS its source (the name stops referring
    // to anything) and `ln` rebinds its destination, and neither is expressible as read-or-write.
    let at = super::locus::face;
    // A SOURCE the shield cannot clear carries the same `secret · reads` claim a plain reader gets.
    // `per_source` takes only a locus, so it could never make this claim itself, and every transfer
    // command routes through here — `cp`, `mv`, `ln`, `scp`, `rsync`. Without it `cp ~/.ssh/id_rsa
    // ./stolen` rested entirely on the locus cap, and `xargs -I{} cp {} /tmp/dest` (whose source is
    // an unknowable stdin item) claimed nothing at all.
    //
    // Sources only. An unshieldable DESTINATION is a write-placement question, answered by the write
    // face — `secret` is about what is READ, and stamping it on a dest would deny `cp ./a $OUT` for
    // the wrong reason.
    let mut caps: Vec<Capability> = sources
        .iter()
        .map(|s| {
            let judge = || {
                let mut c = per_source(at(s, source.face), scale);
                if unclearable_read(s, scale) {
                    claims_secret_read(&mut c);
                }
                c
            };
            if source.on_link { crate::pathctx::on_the_link(judge) } else { judge() }
        })
        .collect();
    // The destination is judged at its worst landing: itself, or the name a source arrives under.
    let landing = sources
        .iter()
        .filter(|_| !source.dest_is_entry)
        .filter_map(|s| received_name(s))
        .map(|name| at(&format!("{}/{name}", dest.trim_end_matches('/')), dest_face))
        .fold(at(dest, dest_face), LocalLocus::max);
    caps.push(per_dest(landing, scale));
    Profile::of(caps)
}

/// The name a source arrives under when the destination is a directory: `cp /tmp/.envrc .` writes
/// `./.envrc`, which the destination `.` alone never shows. A source copied by its CONTENTS
/// (`rsync -a src/ dest`, `cp -r src/. dest`) brings names nobody wrote down; they stand in as a
/// hidden name, which only an unknown folder treats as sensitive. Unpinnable sources name nothing.
fn received_name(source: &str) -> Option<String> {
    const UNNAMED: &str = ".names-the-copy-brings";
    let trimmed = source.trim_end_matches('/');
    if source.ends_with('/') || trimmed.is_empty() || trimmed == "." || trimmed.ends_with("/.") {
        return Some(UNNAMED.to_string());
    }
    let name = trimmed.rsplit('/').next()?;
    (name != ".." && !super::locus::is_unpinnable(name)).then(|| name.to_string())
}

/// A mutating command is refused when one of its own operands is still a shell glob. Paths the
/// walk derives (`operand/.git/f`, the name a copy lands under) are not operands: only a path
/// that is a current command word is recorded.
pub(super) fn with_operands(
    tokens: &[crate::parse::Token],
    resolve: impl FnOnce(&[crate::parse::Token]) -> Option<Profile>,
) -> Option<Profile> {
    let _tokens = crate::cst::opaque::glob::enter_tokens(tokens.iter().map(|token| token.as_str().to_string()).collect());
    let _unresolved = crate::cst::opaque::glob::enter_unresolved();
    resolve(tokens).map(|mut profile| {
        if crate::cst::opaque::glob::take_unresolved() {
            profile
                .capabilities
                .push(mutates(LocalLocus::Machine, Scale::Unbounded, "behavior: an operand still names a glob"));
        }
        profile
    })
}

#[cfg(test)]
mod secret_read_tests {
    use super::*;
    use crate::engine::authoring::default_levels;
    use crate::engine::facet::FacetTerm;
    use crate::engine::testgen::arb_capability;
    use proptest::prelude::*;

    fn admitted_by(cap: &Capability) -> Vec<bool> {
        default_levels().iter().map(|l| l.admits(&Profile::of(vec![cap.clone()]))).collect()
    }

    proptest! {
        #[test]
        fn a_secret_read_is_exposed_and_nothing_else_moves(cap in arb_capability()) {
            let mut marked = cap.clone();
            claims_secret_read(&mut marked);
            prop_assert_eq!(marked.secret.level, SecretLevel::Reads);
            prop_assert_eq!(marked.reversibility >= Reversibility::Exposed, cap.operation == Operation::Observe || cap.reversibility >= Reversibility::Exposed);
            prop_assert!(marked.reversibility >= cap.reversibility);
            let mut rest = cap.clone();
            rest.secret.level = marked.secret.level;
            rest.reversibility = marked.reversibility;
            prop_assert_eq!(rest, marked);
        }

        #[test]
        fn marking_a_secret_read_exposed_changes_no_default_level(cap in arb_capability()) {
            let mut before = cap.clone();
            before.secret.level = SecretLevel::Reads;
            let mut after = cap;
            claims_secret_read(&mut after);
            prop_assert_eq!(admitted_by(&before), admitted_by(&after));
        }

        #[test]
        fn a_read_is_exposed_exactly_when_it_claims_a_secret(
            root in proptest::sample::select(vec!["", "./", "../", "~/", "~/.ssh/", "~/.aws/", "/etc/", "/tmp/", "$X/", "/usr/lib/"]),
            name in "[a-z_.*]{1,10}",
            scale in proptest::sample::select(Scale::all().to_vec()),
        ) {
            // A glob under `~/` or `~/.ssh/` would otherwise list the process home.
            let home = tempfile::tempdir().expect("home");
            let _home = crate::pathctx::enter_home(home.path().to_str().expect("utf-8").to_string());
            let path = format!("{root}{name}");
            for c in [reads_path(&path, scale, "probe"), observes_path(&path, scale, "probe")] {
                prop_assert_eq!(c.secret.level == SecretLevel::Reads, c.reversibility == Reversibility::Exposed, "{}", path);
            }
        }
    }

    #[test]
    fn a_credential_store_read_is_exposed() {
        let c = reads_path("~/.ssh/id_rsa", Scale::Single, "probe");
        assert_eq!(c.secret.level, SecretLevel::Reads);
        assert_eq!(c.reversibility, Reversibility::Exposed);
        let plain = reads_path("./src/main.rs", Scale::Single, "probe");
        assert_eq!(plain.reversibility, Reversibility::None);
    }

    #[test]
    fn a_threshold_at_effortful_refuses_a_secret_read_on_reversibility_alone() {
        let levels = crate::engine::authoring::build_level_set(
            "[level.old]\n[[level.old.allow]]\noperation = [\"observe\"]\nreversibility = \"<= effortful\"\n",
        )
        .expect("compiles");
        let old = &levels[0];
        let read = reads_path("~/.ssh/id_rsa", Scale::Single, "probe");
        assert!(!old.admits(&Profile::of(vec![read])), "a ceiling at effortful must refuse a secret read");
        let plain = reads_path("./notes", Scale::Single, "probe");
        assert!(old.admits(&Profile::of(vec![plain])));
    }
}
