//! Engine bridge (v1.4 §4.5; annex `…-engine` §4). Projects a resolved capability profile
//! back to a legacy [`Verdict`] so the existing ceiling gate (`main::run_cli`) keeps working
//! unchanged. The engine is authoritative for every command it can resolve
//! (`resolve::resolve` → `Some`); the legacy classifier handles the rest. There is no
//! opt-out — `cst::check::leaf_verdict` calls `engine_verdict(tokens).unwrap_or(legacy)`.

use std::cell::Cell;

use super::authoring::default_levels;
use super::facet::Profile;
use super::level::{FacetMismatch, Level};
use super::resolve;
use crate::parse::Token;
use crate::verdict::{SafetyLevel, Verdict};

thread_local! {
    /// The level a `--level` threshold selected. When set, `project` decides via `Level::admits`
    /// against THIS level instead of walking the band for the lowest level that admits — which is
    /// the only way a profile that just one level admits (`git push`, `sudo`) can be approved, and
    /// the only way a level whose rule the 3-value projection cannot express (`editor`: no
    /// destroy, no sibling write) can be enforced.
    ///
    /// Every named level sets it now. It was upper-band-only while `project` stamped a pass as
    /// `SafeWrite`, which a lower ceiling then refused; see the note there.
    ///
    /// `None` (the default — no `--level` given) keeps the byte-for-byte default-band behavior, so
    /// `command_verdict` / `is_safe_command` and every existing test are unaffected.
    static EVAL_LEVEL: Cell<Option<&'static Level>> = const { Cell::new(None) };
}

/// Evaluate the enclosed classification against `level` (an upper-band level). Restores the
/// previous context on drop. Mirrors `pathctx::enter`.
pub fn enter_eval_level(level: &'static Level) -> EvalLevelGuard {
    EvalLevelGuard(EVAL_LEVEL.with(|c| c.replace(Some(level))))
}

pub struct EvalLevelGuard(Option<&'static Level>);

impl Drop for EvalLevelGuard {
    fn drop(&mut self) {
        EVAL_LEVEL.with(|c| c.set(self.0));
    }
}

/// The engine's verdict for a command whose resolver exists, or `None` if it has none
/// (the caller keeps the legacy verdict).
pub fn engine_verdict(tokens: &[Token]) -> Option<Verdict> {
    resolve::resolve(tokens).map(|p| project(&p))
}

/// [`engine_verdict`], with the path gate the legacy dispatch applies also applied to an engine
/// approval: a profile describes what a subcommand does, not which file a flag names, so
/// `git commit -F ~/.ssh/id_rsa` resolves to a worktree commit while it reads the key.
pub fn gated_engine_verdict(tokens: &[Token]) -> Option<Verdict> {
    let verdict = engine_verdict(tokens)?;
    let cmd = crate::registry::canonical_name(tokens.first()?.command_name());
    Some(
        if verdict.is_allowed() && (crate::pathgate::should_deny(cmd, tokens) || crate::handlers::refuses_its_arguments(tokens, verdict)) {
            Verdict::Denied
        } else {
            verdict
        },
    )
}

/// Project a resolved profile to a legacy [`Verdict`]: the **lowest** authored level
/// that admits it, mapped back to its legacy [`SafetyLevel`]; `Denied` if no
/// legacy-mapped level admits it (above the auto-approve band → worst-case, §0).
/// `default_levels()` builds the ascending chain (paranoid ⊂ reader ⊂ editor ⊂
/// developer), so the first match among the mapped levels is the minimum.
pub fn project(profile: &Profile) -> Verdict {
    if profile.capabilities.is_empty() {
        // Fail-closed (§0): an empty profile means the resolver produced NO capability.
        // Every level vacuously admits it (`all` of zero capabilities is true), so without
        // this guard it would project to the lowest level (`paranoid`) — the *most*
        // permissive, inverting the principle. A genuinely-inert command emits an explicit
        // observe capability, never an empty profile.
        return Verdict::Denied;
    }
    if let Some(level) = EVAL_LEVEL.with(Cell::get) {
        // A selected `--level` is authoritative via `admits`: a profile it does not admit is
        // `Denied`, dominating the chain.
        if !level.admits(profile) {
            return Verdict::Denied;
        }
        // A pass projects to the band the PROFILE earns — not a fixed `SafeWrite`.
        //
        // It was fixed, and correctly so for every level this path originally served: the upper
        // band and `editor` all carry a `SafeWrite` ceiling, so `run_cli`'s `<= ceiling` gate
        // accepted the stamp. It silently breaks any level whose ceiling is LOWER. At `reader`
        // (SafeRead) or `paranoid` (Inert) the gate then refused the very profile the level had
        // just admitted — `cat ./notes.txt` denied at `--level reader`.
        //
        // That is why `level_ceiling` handed an engine level to `editor` and the upper band only:
        // giving one to reader/paranoid would have denied their whole band. The workaround became
        // the cause of the `level_monotonic` failure — `editor` classified by `admits` while its
        // neighbours classified by projection, so two mechanisms sat adjacent in one ordered
        // ladder with nothing making them agree.
        //
        // `unwrap_or(SafeWrite)` keeps the upper band byte-identical: those levels have no legacy
        // equivalent, so `to_legacy` yields `None` for them and they keep the shared ceiling.
        return Verdict::Allowed(to_legacy(&level.name).unwrap_or(SafetyLevel::SafeWrite));
    }
    for level in default_levels() {
        // Only the auto-approvable band (paranoid..developer) has a 3-value legacy
        // equivalent. The levels above it (local-admin, network-admin, yolo) have NO
        // legacy mapping, so a profile that only THEY admit projects to Denied — never
        // silently to SafeWrite (the old `_ => SafeWrite` catch-all would have
        // auto-approved sudo/terraform the moment those levels were added). Selecting
        // an upper level as a threshold is the separate harness-config change.
        if let Some(sl) = to_legacy(&level.name)
            && level.admits(profile)
        {
            return Verdict::Allowed(sl);
        }
    }
    Verdict::Denied
}

/// The most permissive level in the default auto-approve band.
fn default_band_top_level() -> Option<&'static Level> {
    default_levels().iter().rfind(|l| to_legacy(&l.name).is_some())
}

/// The NAME of that level — what a refusal is reported against when the user has set no ceiling of
/// their own (`developer`, today).
///
/// Exposed so `--explain`'s "refused by `X`" and the decision log's `level` field come from one
/// definition. They were briefly two: the log took `SafetyLevel::to_string()` and recorded the
/// LEGACY band name (`safe-write`) for the same run `--explain` called `developer`, which is the
/// kind of disagreement that makes a diagnostic worse than no diagnostic.
pub fn default_band_top_name() -> &'static str {
    default_band_top_level().map_or("developer", |l| l.name.as_str())
}

fn to_legacy(level_name: &str) -> Option<SafetyLevel> {
    match level_name {
        "paranoid" => Some(SafetyLevel::Inert),
        "reader" => Some(SafetyLevel::SafeRead),
        "editor" | "developer" => Some(SafetyLevel::SafeWrite),
        _ => None, // local-admin, network-admin, yolo — above the legacy 3-value ceiling
    }
}

/// A human-readable account of what a command resolved to and, when the band rejects it, which
/// facet said no.
///
/// The engine was write-only before this: `admits` answered yes/no and nothing reported the axis.
/// Both a user asking "why was this denied" and an author debugging a resolver were left bisecting
/// by editing facets and re-running — which is exactly how an incomplete loopback delta got
/// mistaken for a flawed approach rather than a missing line.
pub struct ProfileExplanation {
    /// One entry per capability: its `because` and the facets it sets.
    pub capabilities: Vec<(String, Vec<(&'static str, &'static str)>)>,
    /// `(level name, why it refuses)` — absent when the level being reported admits the profile.
    pub blocked_by: Option<(String, FacetMismatch)>,
    /// The selected level, when it is not the top of the auto-approve band. The sentences that
    /// call that top "the highest level" are true only while this is absent.
    pub selected_level: Option<String>,
}

/// Resolve `tokens` and explain the result. `None` when no resolver claims the command, which is
/// itself the answer: the engine never saw it and the legacy classifier decided.
pub fn explain_profile(tokens: &[Token]) -> Option<ProfileExplanation> {
    if crate::registry::is_custom_denied(tokens) {
        return None;
    }
    let profile = resolve::resolve(tokens)?;
    let capabilities = profile.capabilities.iter().map(|c| (c.because.clone(), c.set_facets())).collect();

    // A selected `--level` is the wall that matters. With none selected, report the top of the
    // auto-approve band: if it refuses a capability, every level below it does too.
    let selected = EVAL_LEVEL.with(Cell::get);
    let judge = selected.or_else(default_band_top_level);
    let blocked_by =
        judge.and_then(|level| profile.capabilities.iter().find_map(|c| level.nearest_miss(c).map(|m| (level.name.clone(), m))));
    let selected_level = selected.filter(|level| level.name != default_band_top_name()).map(|level| level.name.clone());

    Some(ProfileExplanation { capabilities, blocked_by, selected_level })
}

/// Whether a selected level refuses `command` while the default band approves it.
pub(crate) fn selected_level_refuses_what_the_default_allows(command: &str) -> bool {
    if EVAL_LEVEL.with(Cell::get).is_none() {
        return false;
    }
    let refused_here = !crate::is_safe_command(command);
    let previous = EVAL_LEVEL.with(|c| c.replace(None));
    let allowed_by_default = crate::is_safe_command(command);
    EVAL_LEVEL.with(|c| c.set(previous));
    refused_here && allowed_by_default
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::facet::{
        Authority, Capability, DisclosureAudience, LocalLocus, NetDirection, Operation, PersistenceLevel, Profile, RemoteReach,
        Reversibility, Scale, SecretLevel,
    };

    fn toks(parts: &[&str]) -> Vec<Token> {
        parts.iter().map(|p| Token::from_test(p)).collect()
    }

    #[test]
    fn project_maps_profiles_to_the_lowest_admitting_level() {
        // echo — inert
        let echo = Profile::of(vec![{
            let mut c = Capability::new(Operation::Observe);
            c.disclosure.audience = DisclosureAudience::LocalProcess;
            c
        }]);
        assert_eq!(project(&echo), Verdict::Allowed(SafetyLevel::Inert));

        // cat ./notes — read-local
        let read = Profile::of(vec![{
            let mut c = Capability::new(Operation::Observe);
            c.locus.local = LocalLocus::Worktree;
            c.disclosure.audience = DisclosureAudience::LocalProcess;
            c
        }]);
        assert_eq!(project(&read), Verdict::Allowed(SafetyLevel::SafeRead));

        // cat ~/notes.txt — observe·user·no-secret is inside the reader band now
        let home = Profile::of(vec![{
            let mut c = Capability::new(Operation::Observe);
            c.locus.local = LocalLocus::User;
            c.disclosure.audience = DisclosureAudience::LocalProcess;
            c
        }]);
        assert_eq!(project(&home), Verdict::Allowed(SafetyLevel::SafeRead));

        // cat ~/.ssh/id_rsa — the SAME rung, refused on the secret claim rather than the locus.
        // The pair is the point: one facet apart, and it is the facet that names the harm.
        let secret = Profile::of(vec![{
            let mut c = Capability::new(Operation::Observe);
            c.locus.local = LocalLocus::User;
            c.disclosure.audience = DisclosureAudience::LocalProcess;
            c.secret.level = SecretLevel::Reads;
            c
        }]);
        assert_eq!(project(&secret), Verdict::Denied);

        // touch build/out — create·worktree·data → write-local → SafeWrite (the
        // to_legacy `_ => SafeWrite` arm; no resolver emits this yet)
        let write = Profile::of(vec![{
            let mut c = Capability::new(Operation::Create);
            c.locus.local = LocalLocus::Worktree;
            c.scale = Scale::Bounded;
            c.reversibility = Reversibility::Recoverable;
            c.persistence.level = PersistenceLevel::Data;
            c
        }]);
        assert_eq!(project(&write), Verdict::Allowed(SafetyLevel::SafeWrite));

        // an EMPTY profile must fail closed (Denied), NOT project to inert — every level
        // vacuously admits it, so the guard is what stops "resolved to nothing" = "safe".
        assert_eq!(project(&Profile::of(vec![])), Verdict::Denied);
    }

    /// The fail-open this refactor had to avoid: the levels above developer (local-admin,
    /// network-admin, yolo) have NO legacy `SafetyLevel`, so a profile only they admit must
    /// project to `Denied` — never to `SafeWrite`. The old `_ => SafeWrite` catch-all in
    /// `to_legacy` would have auto-approved every one of these.
    #[test]
    fn profiles_needing_an_upper_level_project_to_denied_not_safewrite() {
        // sudo systemctl restart — elevated authority on machine locus (local-admin)
        let sudo = Profile::of(vec![{
            let mut c = Capability::new(Operation::Control);
            c.locus.local = LocalLocus::Machine;
            c.authority = Authority::Root;
            c
        }]);
        assert_eq!(project(&sudo), Verdict::Denied, "sudo must not auto-approve");

        // terraform apply — remote reach over outbound network (network-admin)
        let remote = Profile::of(vec![{
            let mut c = Capability::new(Operation::Mutate);
            c.locus.remote = RemoteReach::Fixed;
            c.network.direction = NetDirection::Outbound;
            c
        }]);
        assert_eq!(project(&remote), Verdict::Denied, "remote infra must not auto-approve");

        // terraform destroy — irreversible remote destroy (yolo only)
        let catastrophe = Profile::of(vec![{
            let mut c = Capability::new(Operation::Destroy);
            c.locus.remote = RemoteReach::Fixed;
            c.reversibility = Reversibility::Irreversible;
            c
        }]);
        assert_eq!(project(&catastrophe), Verdict::Denied, "irreversible destroy must not auto-approve");
    }

    /// The legacy classifier's leaf verdict for `cmd` — what the engine falls back to for a
    /// command it can't resolve, and the baseline the never-looser gates compare against.
    fn legacy(cmd: &str) -> Verdict {
        crate::handlers::dispatch(&toks(&cmd.split_whitespace().collect::<Vec<_>>()))
    }

    #[test]
    fn the_engine_is_authoritative_with_legacy_fallback() {
        // a resolved command → the engine's (finer) verdict, end to end
        assert_eq!(
            crate::command_verdict("cat ./notes.md"),
            Verdict::Allowed(SafetyLevel::SafeRead),
            "cat resolves → engine tightens inert to read-local",
        );
        // an unresolvable command → the legacy classifier still decides
        let unresolved = resolve::UNRESOLVED_CMD.join(" ");
        assert_eq!(crate::command_verdict(&unresolved), legacy(&unresolved), "no resolver → legacy verdict",);
    }

    #[test]
    fn engine_verdict_is_none_for_unresearched_commands() {
        assert!(engine_verdict(&toks(resolve::UNRESOLVED_CMD)).is_none());
        assert_eq!(engine_verdict(&toks(&["echo", "hi"])), Some(Verdict::Allowed(SafetyLevel::Inert)));
        assert_eq!(engine_verdict(&toks(&["cat", "./notes.md"])), Some(Verdict::Allowed(SafetyLevel::SafeRead)),);
        assert_eq!(engine_verdict(&toks(&["cat", "~/.ssh/id_rsa"])), Some(Verdict::Denied));
    }

    /// The engine may deny what legacy allowed (intended tightening) or classify higher,
    /// but must **never allow what legacy denied**, nor classify lower.
    fn not_looser(legacy: Verdict, engine: Verdict) -> bool {
        match (legacy, engine) {
            (_, Verdict::Denied) => true,
            (Verdict::Denied, Verdict::Allowed(_)) => false,
            (Verdict::Allowed(l), Verdict::Allowed(e)) => e >= l,
        }
    }

    /// The rollout safety gate on hand-picked forms — including the ones the wiring and
    /// the review flushed (unrecognized/dangerous flags, and pattern-less grep, which
    /// legacy denies as a usage error).
    #[test]
    fn the_engine_is_never_looser_than_legacy() {
        let cases = [
            "echo hi", "echo", "cat ./notes.md", "cat -n ./notes.md", "cat ~/.ssh/id_rsa", "cat /etc/hosts", "cat a.txt b.txt",
            "grep foo src/main.rs", "grep -r foo src/", "grep -r foo ~", "grep foo bar.txt",
            // PCRE (-P/--perl-regexp) is benign — PCRE2 execs no code, just a regex engine
            "grep -P foo file", "grep -oP foo file", "grep --perl-regexp foo file",
            // unrecognized / dangerous flags must worst-case
            "cat --unknownflag ./x", "cat -Z ./x", "grep --wat foo file",
            // pattern-less grep (C1): legacy denies as a usage error, engine must too
            "grep", "grep -r", "grep -i", "grep -e foo", "grep -f patterns.txt",
        ];
        for cmd in cases {
            let base = legacy(cmd);
            let t = toks(&cmd.split_whitespace().collect::<Vec<_>>());
            let Some(engine) = engine_verdict(&t) else { continue };
            assert!(not_looser(base, engine), "engine LOOSER than legacy for `{cmd}`: legacy {base}, engine {engine}",);
        }
    }

    /// The never-looser invariant above holds over the commands legacy *allowlisted*. The
    /// `developer` level is the deliberate exception: it admits well-modeled operations the
    /// hand-built allowlist could only DENY — e.g. deleting your own project files. This
    /// test pins that divergence as intended, not a regression: it is exactly the kind of
    /// finer classification the engine exists to make, now that it is authoritative.
    #[test]
    fn developer_intentionally_admits_worktree_destroy_that_legacy_denies() {
        let rm = "rm -rf ./node_modules";
        assert_eq!(legacy(rm), Verdict::Denied, "legacy allowlist denies rm deletion");
        assert_eq!(crate::command_verdict(rm), Verdict::Allowed(SafetyLevel::SafeWrite), "engine (developer) admits it — intended");
        assert!(!not_looser(Verdict::Denied, Verdict::Allowed(SafetyLevel::SafeWrite)), "and it IS looser than legacy, by design");
    }

    /// sed/tar keep coarse legacy HANDLERS (`coreutils::sed`/`tar`) that `handlers::dispatch`
    /// consults before the TOML — so `legacy()` for them is that handler, which denies an in-place
    /// edit. The behavioral engine models `sed -i` on a worktree file correctly (a SafeWrite) and is
    /// authoritative. Pin the divergence as intended (not a regression) — the same shape as `rm`
    /// above — because the corpus gate's sed examples deliberately avoid this looser case.
    #[test]
    fn engine_intentionally_admits_worktree_in_place_edit_that_legacy_sed_handler_denies() {
        let sed = "sed -i s/a/b/ ./file.txt";
        assert_eq!(legacy(sed), Verdict::Denied, "legacy sed handler denies in-place edit");
        assert_eq!(crate::command_verdict(sed), Verdict::Allowed(SafetyLevel::SafeWrite), "engine admits worktree -i — intended");
        assert!(
            !not_looser(Verdict::Denied, Verdict::Allowed(SafetyLevel::SafeWrite)),
            "and it IS looser than the legacy sed handler, by design"
        );
    }

    /// The data-driven corpus gate (the systematic test C1 slipped past): run **every**
    /// command's real `examples_safe`/`examples_denied` through the engine and assert,
    /// per resolvable example, the dimensions that hold today —
    ///   1. **never looser** than legacy (engine ≤ legacy; also subsumes "an
    ///      examples_denied that resolves stays denied", since legacy denies it),
    ///   2. **justified** — every resolved capability cites a `because` (§5),
    ///   3. **total** — resolution and projection never panic.
    ///
    /// It grows automatically as commands convert; today it exercises the resolvable
    /// commands and skips the rest. Only bare single commands are comparable at the leaf
    /// (chains/redirects/substitutions are the CST's job). The full per-facet completeness
    /// dimension is the golden-profile check (`resolve::golden_profiles_cover_every_facet`)
    /// and becomes TOML-derived when commands carry profile data (§7).
    #[test]
    fn the_engine_corpus_gate() {
        let mut exercised = 0usize;
        for (name, safe, denied) in crate::registry::corpus_examples() {
            for ex in safe.iter().chain(denied.iter()) {
                if ex.contains(['|', '>', '<', '&', ';', '$', '`', '(', '\n']) {
                    continue; // not a bare single command
                }
                let t = toks(&ex.split_whitespace().collect::<Vec<_>>());
                let Some(profile) = crate::engine::resolve::resolve(&t) else { continue };
                exercised += 1;

                for c in &profile.capabilities {
                    assert!(!c.because.is_empty(), "unjustified capability for `{ex}` ({name})");
                }

                // A PROFILED sub's legacy kind is deny-all — a fail-closed placeholder for when the
                // engine ABSTAINS (a global flag before the sub), NOT a real hand-built verdict. So the
                // never-looser comparison is meaningless for it: the engine is authoritative and
                // legitimately admits below the line (`npm ci --ignore-scripts` at developer). Its
                // landing is pinned by the archetype tests, not here.
                if crate::registry::sub_archetypes(&t).is_some() {
                    continue;
                }
                // The one deliberate refinement. An informational invocation (`rm --help`) prints
                // usage and exits, so it is genuinely Inert, while the legacy path classified it at
                // the command's declared WRITE level. That reads as "looser" to this ratchet
                // because Inert is admitted by stricter user levels (a `paranoid` plan accepts it),
                // but it is the engine being more accurate, not more permissive about effects.
                //
                // Deliberately narrow: long-form help/version ONLY, and no other token. The risk it
                // would carry — an informational flag laundering a real operand — is what
                // `an_informational_flag_is_not_a_write_but_never_launders_an_operand` exists to
                // rule out, and it is asserted over the whole registry rather than here.
                let info_start = if t.len() >= 3
                    && crate::registry::tests::has_toolchain_selector(t[0].command_name())
                    && t[1].as_str().strip_prefix('+').is_some_and(crate::envvars::is_toolchain_name)
                {
                    2
                } else {
                    1
                };
                if t.len() > info_start && t[info_start..].iter().all(|x| matches!(x.as_str(), "--help" | "--version")) {
                    continue;
                }
                let engine = project(&profile);
                let base = legacy(ex);
                assert!(not_looser(base, engine), "engine LOOSER than legacy for `{ex}` ({name}): legacy {base}, engine {engine}",);
            }
        }
        // non-vacuity: the gate must actually resolve engine examples, or it is a green
        // test proving nothing (the trap that hid its own emptiness). Every resolvable
        // command must contribute at least one example.
        assert!(exercised >= 5, "corpus gate exercised only {exercised} engine resolutions — vacuous?");
    }

    /// Per-level threshold wiring end to end: an UPPER-band `--level` classifies via `admits`,
    /// unlocking profiles that only an upper level admits, while the lower band and the
    /// allowlist-only fail-closed reflex are untouched.
    #[test]
    fn upper_band_levels_admit_via_the_engine_end_to_end() {
        let net = crate::upper_level_by_name("network-admin").expect("network-admin exists");
        let yolo = crate::upper_level_by_name("yolo").expect("yolo exists");

        // git push origin — a network-admin op. THE payoff: denied at the default (developer)
        // band, admitted once the threshold IS an upper level.
        assert_eq!(crate::command_verdict("git push origin main"), Verdict::Denied, "developer denies push");
        assert!(crate::command_verdict_at_level("git push origin main", net).is_allowed(), "network-admin admits push");
        assert!(crate::command_verdict_at_level("git push origin main", yolo).is_allowed(), "yolo admits push");

        // rm -rf / — the one thing even yolo denies (destroy·irreversible·unbounded).
        assert_eq!(crate::command_verdict_at_level("rm -rf /", yolo), Verdict::Denied, "yolo denies rm -rf /");

        // a plain read passes at every upper level (they extend reader).
        assert!(crate::command_verdict_at_level("cat ./README.md", net).is_allowed(), "reads pass at network-admin");

        // a legacy-DENIED / unmodeled command stays denied even at yolo — allowlist-only: what
        // the engine cannot certify, no threshold can approve.
        assert_eq!(crate::command_verdict_at_level("frobnicate --wombat", yolo), Verdict::Denied, "unmodeled denied at yolo");

        // a chain is admitted only if EVERY segment is (a Denied dominates the combine).
        assert_eq!(crate::command_verdict_at_level("git push && rm -rf /", yolo), Verdict::Denied, "one bad segment sinks the chain");

        // the upper-band lookup rejects lower-band and unknown names (they keep the 3-value ceiling).
        assert!(crate::upper_level_by_name("developer").is_none());
        assert!(crate::upper_level_by_name("reader").is_none());
        assert!(crate::upper_level_by_name("nonsense").is_none());

        // the lower band is UNCHANGED — no eval-level context, projection still tightens cat to read.
        assert_eq!(crate::command_verdict("cat ./README.md"), Verdict::Allowed(SafetyLevel::SafeRead), "lower band untouched");
    }

    // ── properties ────────────────────────────────────────────────────────────
    //
    // Generators live in `crate::engine::testgen` (shared with the level/authoring
    // property tests). No eval-level is set in these tests, so `project` exercises
    // the default-band walk on every case.
    use crate::engine::testgen::{arb_capability, arb_profile};
    use proptest::prelude::*;

    /// How permissive a projected verdict is: `Denied` the least, then down the legacy ladder,
    /// since an `Allowed(Inert)` is approved under every threshold and a `SafeWrite` only under
    /// the highest.
    fn permissiveness(verdict: Verdict) -> u8 {
        match verdict {
            Verdict::Denied => 0,
            Verdict::Allowed(sl) => 3 - sl as u8,
        }
    }

    fn observing(local: LocalLocus) -> Capability {
        let mut c = Capability::new(Operation::Observe);
        c.locus.local = local;
        c.disclosure.audience = DisclosureAudience::LocalProcess;
        c
    }

    /// Capabilities the band admits, mixed into the generated ones: two generated capabilities
    /// are almost never admitted together, which left the monotonicity property nearly vacuous.
    fn mostly_admitted_capability() -> impl Strategy<Value = Capability> {
        prop_oneof![
            arb_capability(),
            Just(observing(LocalLocus::Process)),
            Just(observing(LocalLocus::Worktree)),
            Just(observing(LocalLocus::User)),
        ]
    }

    #[test]
    fn reading_the_worktree_after_echoing_is_less_permissive_than_echoing() {
        let echo = Profile::of(vec![observing(LocalLocus::Process)]);
        let both = Profile::of(vec![observing(LocalLocus::Process), observing(LocalLocus::Worktree)]);
        assert_eq!((project(&echo), project(&both)), (Verdict::Allowed(SafetyLevel::Inert), Verdict::Allowed(SafetyLevel::SafeRead)));
        assert!(permissiveness(project(&both)) < permissiveness(project(&echo)));
    }

    /// The straightforward reading of `project`'s contract, written independently: the
    /// empty profile fails closed; otherwise the first level in the ascending chain
    /// with a legacy mapping that admits the profile decides; nothing → `Denied`.
    fn reference_project(profile: &Profile) -> Verdict {
        if profile.capabilities.is_empty() {
            return Verdict::Denied;
        }
        for level in default_levels() {
            if let Some(sl) = to_legacy(&level.name)
                && level.admits(profile)
            {
                return Verdict::Allowed(sl);
            }
        }
        Verdict::Denied
    }

    fn level_named(name: &str) -> &'static Level {
        default_levels().iter().find(|l| l.name == name).unwrap_or_else(|| panic!("no level {name}"))
    }

    fn line(parts: &[&str]) -> Vec<Token> {
        parts.iter().map(|p| Token::from_raw((*p).to_string())).collect()
    }

    /// `explain_profile` reports the level in force. With none selected it stays the top of the
    /// auto-approve band. A selected level is the one named, including one that admits a profile
    /// that band refuses.
    #[test]
    fn explain_profile_reports_the_level_in_force() {
        let push = line(&["git", "push"]);
        let unset = explain_profile(&push).expect("git push resolves");
        assert_eq!(unset.blocked_by.as_ref().map(|(name, _)| name.as_str()), Some("developer"));

        let _selected = enter_eval_level(level_named("network-admin"));
        let admitted = explain_profile(&push).expect("git push resolves");
        assert!(admitted.blocked_by.is_none(), "network-admin admits git push, got {:?}", admitted.blocked_by);
        let text = crate::engine::plain::render(&admitted, false);
        assert!(text.contains("admitted at `network-admin`"), "{text}");
        assert!(!text.contains("auto-approve band"), "{text}");
        assert!(!text.contains("the highest level"), "{text}");
    }

    /// A level stricter than the default names itself when it refuses a profile the default admits.
    #[test]
    fn explain_profile_names_a_stricter_selected_level() {
        let _ctx = crate::pathctx::enter(crate::pathctx::PathCtx::new(
            Some("/work".into()),
            crate::pathctx::Root::Known("/work".into()),
            None,
        ));
        let write = line(&["touch", "notes.txt"]);
        let unset = explain_profile(&write).expect("touch resolves");
        assert!(unset.blocked_by.is_none(), "the default band admits touch notes.txt, got {:?}", unset.blocked_by);

        let _selected = enter_eval_level(level_named("reader"));
        let refused = explain_profile(&write).expect("touch resolves");
        assert_eq!(refused.blocked_by.as_ref().map(|(name, _)| name.as_str()), Some("reader"), "{:?}", refused.blocked_by);
        let text = crate::engine::plain::render(&refused, false);
        assert!(text.contains("refused at `reader`"), "{text}");
        assert!(!text.contains("the highest level"), "{text}");
    }

    proptest! {
        /// Differential: `project` agrees with the direct band walk on every profile.
        #[test]
        fn projection_matches_a_direct_walk_of_the_band(profile in arb_profile()) {
            prop_assert_eq!(project(&profile), reference_project(&profile));
        }

        /// Minimality: an `Allowed(sl)` verdict is EARNED by the first band level
        /// mapping to `sl` (it admits the profile) and by nothing lower — every
        /// legacy-mapped level strictly before it refuses the profile. That is what
        /// "lowest admitting level" (the doc on `project`) means.
        #[test]
        fn an_allowed_projection_is_earned_by_that_level_and_refused_by_every_lower_one(profile in arb_profile()) {
            let Verdict::Allowed(sl) = project(&profile) else {
                return Ok(()); // a Denied admits no minimality claim
            };
            let mapped: Vec<&Level> = default_levels().iter().filter(|l| to_legacy(&l.name).is_some()).collect();
            let pos = mapped.iter().position(|l| to_legacy(&l.name) == Some(sl) && l.admits(&profile));
            let pos = pos.expect("the level the verdict names must admit the profile");
            for lower in &mapped[..pos] {
                prop_assert!(!lower.admits(&profile), "`{}` projects at a lower level than the verdict claims", lower.name);
            }
        }

        /// Monotonicity: a profile passes a level iff EVERY capability is admissible,
        /// so adding a capability can only shrink the admitting levels — the
        /// projection can never become MORE permissive by doing more. The empty profile is
        /// denied by `project` on purpose, so profiles are drawn with at least one capability.
        #[test]
        fn adding_a_capability_never_makes_the_projection_more_permissive(
            capabilities in prop::collection::vec(mostly_admitted_capability(), 1..4),
            extra in mostly_admitted_capability(),
        ) {
            let profile = Profile::of(capabilities);
            let mut more = profile.clone();
            more.capabilities.push(extra.clone());
            prop_assert!(
                permissiveness(project(&more)) <= permissiveness(project(&profile)),
                "doing more became more permissive: {profile:?} -> {extra:?}",
            );
        }
    }
}
