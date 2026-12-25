mod build;
pub(crate) mod custom;
mod cwd_writes;
mod deny;
mod entries;
pub mod folder_config;
mod insert;
pub(crate) mod user_schema;
pub(crate) use custom::{denied_as_spelled, has_deny_rules};
pub(crate) use entries::{builtin_name, builtin_name as canonical_name, name_of, spec_for};
use entries::{builtin_spec, entry_for};
#[cfg(test)]
pub(crate) use entries::{with_test_commands, with_test_custom, with_test_layers};

/// The person's entries and a pinned project's, and the deny rules of both.
static CUSTOM_STATE: LazyLock<([entries::Table; 2], Vec<deny::DenyRule>)> = LazyLock::new(custom::apply_custom);
static CUSTOM_REGISTRY: LazyLock<&'static [entries::Table; 2]> = LazyLock::new(|| &CUSTOM_STATE.0);
pub(crate) use custom::inspect_project_config;
pub use custom::{
    ProjectRoot, fuzz_load_config, install_project_search, project_warning_text, read_for_trust, read_project_file_to_extend,
};
pub(crate) use cwd_writes::cwd_writes;
#[cfg(test)]
pub(crate) use cwd_writes::declared_writers;
mod docs;
mod flag_sets;
pub(in crate::registry) mod route;
pub(crate) use flag_sets::*;
mod glob_flags;
mod lookup;
mod operands;
pub(crate) mod optional_word;
mod passthrough_gate;
pub(crate) mod policy;
pub(crate) mod types;

use std::collections::HashMap;
use std::sync::LazyLock;
pub use user_schema::compact_toml_error;

use crate::parse::Token;
use crate::verdict::Verdict;

pub use build::{build_registry, load_toml};
pub(crate) use custom::user_config_level;
pub use lookup::{toml_command_docs, toml_command_names};
pub use route::dispatch_spec;
pub use types::{CommandSpec, OwnedPolicy};

#[cfg(test)]
use lookup::TOML_REGISTRY;
pub(crate) use lookup::{lookup_spec, spec_by_name};
use types::DispatchKind;

type HandlerFn = fn(&[Token]) -> Verdict;

static CMD_HANDLERS: LazyLock<HashMap<&'static str, HandlerFn>> = LazyLock::new(crate::handlers::custom_cmd_handlers);

static SUB_HANDLERS: LazyLock<HashMap<&'static str, HandlerFn>> = LazyLock::new(crate::handlers::custom_sub_handlers);

pub fn toml_dispatch(tokens: &[Token]) -> Option<Verdict> {
    if denied_as_spelled(tokens) {
        return Some(Verdict::Denied);
    }
    let cmd = crate::engine::resolve::invocation_name(&tokens[0]);
    // Built-ins only: custom_dispatch already ran, and a second look would skip the Rust handlers.
    spec_by_name(cmd).map(|spec| dispatch_spec(tokens, spec))
}

/// The command's own declared path-argument gate (`[command.path_gate]`), if any: an entry's for
/// the line it names, else the built-in one.
pub(crate) fn command_path_gate(token: &Token) -> Option<&'static crate::pathgate::RoleSpec> {
    spec_for(token).and_then(|spec| spec.path_gate.as_ref())
}

/// Whether the built-in definition of `name` says the command only runs another one.
pub(crate) fn is_wrapper(name: &str) -> bool {
    spec_by_name(name).is_some_and(|spec| matches!(spec.kind, types::DispatchKind::Wrapper { .. }))
}

/// For every built-in definition that hands words on as a command, a line that has it run `inner`.
#[cfg(test)]
pub(crate) fn wrapped_samples(inner: &str) -> Vec<(String, String)> {
    use types::{DispatchKind, SubSpec};

    fn visit(name: &str, line: &str, kind: &DispatchKind, subs: &[SubSpec], inner: &str, out: &mut Vec<(String, String)>) {
        let words = match kind {
            DispatchKind::Wrapper { positional_skip, separator, .. } => {
                Some(format!("{} {}", separator.as_deref().unwrap_or(""), "1 ".repeat(*positional_skip)))
            }
            DispatchKind::DelegateAfterSeparator(delegate) => Some(delegate.separator.clone()),
            DispatchKind::DelegateSkip { skip: skip @ 1.., .. } => Some("stable ".repeat(skip - 1)),
            _ => None,
        };
        out.extend(words.map(|words| (name.to_string(), format!("{line} {words} {inner}"))));
        let nested = if let DispatchKind::Branching { subs, .. } | DispatchKind::Custom { subs, .. } = kind { subs } else { subs };
        for sub in nested {
            visit(name, &format!("{line} {}", sub.name), &sub.kind, &[], inner, out);
        }
    }

    let mut out = Vec::new();
    for (name, spec) in TOML_REGISTRY.iter() {
        visit(name, name, &spec.kind, &[], inner, &mut out);
    }
    out.sort();
    out
}

/// Every built-in subcommand that runs the command of its own name (`xcrun actool`).
#[cfg(test)]
pub(crate) fn subcommands_that_run_by_name() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (name, spec) in TOML_REGISTRY.iter().filter(|(name, spec)| **name == spec.name) {
        if let types::DispatchKind::Branching { subs, .. } | types::DispatchKind::Custom { subs, .. } = &spec.kind {
            let by_name = subs.iter().filter(|sub| matches!(sub.kind, types::DispatchKind::DelegateSkip { skip: 0, .. }));
            out.extend(by_name.map(|sub| (name.clone(), sub.name.clone())));
        }
    }
    out.sort();
    out
}

/// Every built-in subcommand whose name is also the name of a command: the command and the line.
#[cfg(test)]
pub(crate) fn subcommands_named_like_a_command() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (name, spec) in TOML_REGISTRY.iter().filter(|(name, spec)| **name == spec.name) {
        if let types::DispatchKind::Branching { subs, .. } | types::DispatchKind::Custom { subs, .. } = &spec.kind {
            let runs = |kind: &types::DispatchKind| matches!(kind, types::DispatchKind::DelegateSkip { .. });
            let named = subs.iter().filter(|sub| !runs(&sub.kind) && sub.name != *name && spec_by_name(&sub.name).is_some());
            out.extend(named.map(|sub| (name.clone(), sub.name.clone())));
        }
    }
    out.sort();
    out
}

/// Lets an entry that is itself a wrapper hand on the command it runs, for `cst::deny_reach`.
pub(crate) fn read_entry(tokens: &[Token]) {
    if let Some(spec) = tokens.first().and_then(entries::entry_for_token) {
        dispatch_spec(tokens, spec);
    }
}

/// The verdict of the entry that names this line, if one does.
pub fn custom_dispatch(tokens: &[Token]) -> Option<Verdict> {
    if denied_as_spelled(tokens) {
        return Some(Verdict::Denied);
    }
    let first = tokens.first()?;
    let cmd = crate::engine::resolve::invocation_name(first);
    entries::entry_for_token(first).and_then(|spec| custom::hard_limits::evaluate_custom(tokens, spec, cmd))
}

/// The command's declarative facet behavior (`[command.behavior]`), if any — the engine's
/// non-legacy classification path and the ONLY thing `engine::resolve::resolve` consults (the
/// hardcoded `RESOLVERS` table is gone; every facet-classified command declares behavior).
/// `cmd` is already canonicalized by the caller.
pub(crate) fn command_behavior(cmd: &str) -> Option<&'static crate::registry::types::BehaviorSpec> {
    spec_by_name(cmd).and_then(|spec| spec.behavior.as_ref())
}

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

/// The facet archetypes (`archetypes.toml`) the subcommand `tokens` resolve to — the Phase-1
/// `profile = …` classification plus a capability for every present escalating `[[command.sub.flag]]`
/// (`git push` → `[vcs-sync]`; `git push --force` → `[vcs-sync, remote-destroy-irreversible]`). The
/// engine emits a Capability per name and the level algebra takes the max. Descends `Branching`/
/// `Custom` subs to the DEEPEST profile-bearing sub (nested `<resource> <action>`). `None` when no
/// matched sub declares a profile.
pub(crate) fn sub_archetypes(tokens: &[Token]) -> Option<Vec<&'static str>> {
    let cmd = canonical_name(tokens.first()?.command_name());
    let spec = spec_by_name(cmd)?;
    let sub = walk_to_profiled_sub(&tokens[1..], &spec.kind)?;
    let mut out = vec![sub.profile.as_deref()?];
    for flag in &sub.flags {
        if flag_escalates(tokens, flag) {
            out.push(flag.classifies.as_str());
        }
    }
    // The profile fixes the TIER; it must not also decide what is ADMISSIBLE. Without this the
    // archetype path bypassed the flag allowlist entirely and any flag rode along on the base
    // profile — `git rebase --exec 'rm -rf /'` classified as an ordinary rebase. `unclassified` is
    // the sanctioned fail-closed marker: it resolves to no archetype, so the engine emits a worst
    // capability and the invocation denies.
    if presents_unlisted_flag(tokens, sub) {
        out.push("unclassified");
    }
    Some(out)
}

/// Whether `tokens` carry a flag the profiled `sub` does not declare. Mirrors the legacy flag walk:
/// `--long` matched whole or as `--long=value`, single-dash tokens split into clustered shorts, `--`
/// ends the flag region. A sub that declares NO flags at all is treated as "not yet enumerated"
/// rather than "nothing permitted", so this tightens only where a list exists — the global
/// enforcement of the empty case is staged separately (see the backfill guard).
fn presents_unlisted_flag(tokens: &[Token], sub: &types::SubSpec) -> bool {
    // A flag declared as an escalating `[[command.sub.flag]]` IS declared — it just carries a
    // capability rather than sitting on the plain allowlist. Omitting it here would deny the very
    // invocations the escalation exists to classify (`npm ci --ignore-scripts`, whose whole point is
    // that its PRESENCE is the safe form).
    let known = |f: &str| {
        sub.allowed_standalone.iter().any(|a| a == f)
            || sub.allowed_valued.iter().any(|a| a == f)
            || sub.flags.iter().any(|d| d.name == f)
            // An output-path flag is declared too — it names the write destination the engine
            // path-gates (`supabase db dump -f dump.sql`), so it is admissible by construction.
            || sub.output_path_flags.iter().any(|a| a == f)
            || sub.destination_flag.as_deref() == Some(f)
    };
    for (idx, t) in tokens.iter().enumerate().skip(1) {
        let s = t.as_str();
        if s == "--" {
            break;
        }
        if !s.starts_with('-') || s == "-" || crate::cst::opaque::probe_is_value(tokens, idx, &sub.allowed_valued) {
            continue;
        }
        let head = s.split_once('=').map_or(s, |(f, _)| f);
        // An endpoint flag is admitted only when it names THIS machine — see the identical rule on
        // the glob path in `glob_presents_unlisted_flag`.
        if sub.loopback_valued.iter().any(|a| a == head) {
            let value = match s.split_once('=') {
                Some((_, v)) => Some(v),
                None => tokens.get(idx + 1).map(Token::as_str),
            };
            if value.is_some_and(crate::netloc::is_loopback) {
                continue;
            }
            return true;
        }
        if known(head) {
            continue;
        }
        // An explicitly declared tolerance keeps the sub open for the shape it names — the
        // established way to say "this surface is genuinely unbounded" (a cloud API's per-service
        // options). Declared in the TOML, so it is reviewable, unlike the silent default it replaces.
        use crate::policy::UnknownTolerance as U;
        let tolerated = if s.starts_with("--") {
            matches!(sub.allowed_unknown, U::Long | U::Both)
        } else {
            matches!(sub.allowed_unknown, U::Short | U::Both)
        };
        if tolerated {
            continue;
        }
        // A single-dash multi-char token may be clustered shorts (`-abc` = `-a -b -c`).
        if !s.starts_with("--") && s.len() > 2 && s[1..].chars().all(|c| known(&format!("-{c}"))) {
            continue;
        }
        return true;
    }
    false
}

/// The facet archetypes a flat command's PRESENT top-level classifying flags (`[[command.flag]]`)
/// resolve to — the command-level analog of `sub_archetypes` for a flag-triggered mode (`age -d` →
/// `[decrypt-read]`, `sops --decrypt` → `[decrypt-read]`). `None` when the command declares none or
/// none are present, so `engine::resolve` falls through to the command's ordinary resolution (the
/// bare/encrypt form of a bimodal tool). Uses the same `flag_escalates` predicate as the sub flags.
pub(crate) fn command_flag_archetypes(tokens: &[Token]) -> Option<Vec<&'static str>> {
    let cmd = canonical_name(tokens.first()?.command_name());
    let spec = spec_by_name(cmd)?;
    let present: Vec<&'static str> = spec
        .archetype_flags
        .iter()
        .filter(|f| flag_escalates(tokens, f) || (!f.when_absent && spec.archetype_flags.may_hide_a_flag(tokens)))
        .map(|f| f.classifies.as_str())
        .collect();
    (!present.is_empty()).then_some(present)
}

/// Whether `flag` escalates given `tokens`. A bare flag (no `value_prefix`) escalates on presence; a
/// value-matched flag escalates only when its VALUE starts with the prefix — the space form
/// (`-c core.sshCommand=…`) or the glued form (`--flag=core.sshCommand=…`). Scans the whole line;
/// an escalator counts wherever it sits.
fn flag_escalates(tokens: &[Token], flag: &types::FlagProvenance) -> bool {
    if flag.when_absent {
        // A SAFETY flag whose ABSENCE is the escalation (`npm ci` without `--ignore-scripts`).
        // It must be AFFIRMATIVELY set — `--ignore-scripts=false` / `--no-ignore-scripts` re-ENABLE
        // scripts, so they escalate exactly like the flag being missing (a fail-open otherwise).
        return !flag_is_affirmatively_set(tokens, &flag.name);
    }
    let Some(prefix) = flag.value_prefix.as_deref() else {
        return flag_present(tokens, &flag.name);
    };
    // space form: `NAME VALUE`, VALUE starting with the prefix
    tokens.windows(2).any(|w| w[0].as_str() == flag.name && w[1].as_str().starts_with(prefix))
        // glued form: `NAME=VALUE`, VALUE starting with the prefix
        || tokens.iter().any(|t| {
            t.as_str()
                .strip_prefix(flag.name.as_str())
                .and_then(|r| r.strip_prefix('='))
                .is_some_and(|v| v.starts_with(prefix))
        })
}

/// Whether a boolean flag is AFFIRMATIVELY enabled: bare `--flag`, or `--flag=<truthy>`. A
/// `--flag=false/0/no/off` or a `--no-flag` DISABLES it (returns false), as does absence. Last
/// occurrence wins, the CLI convention. Used by the `when_absent` escalator so a re-enabling spelling
/// can't masquerade as the safety flag being set.
fn flag_is_affirmatively_set(tokens: &[Token], flag: &str) -> bool {
    let neg = format!("--no-{}", flag.trim_start_matches('-'));
    let mut set = false;
    for t in tokens {
        let s = t.as_str();
        if s == flag {
            set = true;
        } else if let Some(v) = s.strip_prefix(flag).and_then(|r| r.strip_prefix('=')) {
            set = !matches!(v.to_ascii_lowercase().as_str(), "false" | "0" | "no" | "off" | "");
        } else if s == neg {
            set = false;
        }
    }
    set
}

fn walk_to_profiled_sub(remaining: &[Token], kind: &'static DispatchKind) -> Option<&'static types::SubSpec> {
    let subs = match kind {
        DispatchKind::Branching { subs, .. } | DispatchKind::Custom { subs, .. } => subs,
        _ => return None,
    };
    let arg = remaining.first()?;
    let sub = subs.iter().find(|s| s.name == arg.as_str())?;
    // Deepest profiled match wins: a nested action's profile overrides its resource sub's.
    walk_to_profiled_sub(&remaining[1..], &sub.kind).or_else(|| sub.profile.is_some().then_some(sub))
}

/// Like `walk_to_profiled_sub`, but also returns the tokens AFTER the matched sub's name — the
/// operands the engine still needs to inspect (the destination positional, for `network_destination`).
fn walk_to_profiled_sub_rest<'a>(remaining: &'a [Token], kind: &'static DispatchKind) -> Option<(&'static types::SubSpec, &'a [Token])> {
    let subs = match kind {
        DispatchKind::Branching { subs, .. } | DispatchKind::Custom { subs, .. } => subs,
        _ => return None,
    };
    let arg = remaining.first()?;
    let sub = subs.iter().find(|s| s.name == arg.as_str())?;
    let rest = &remaining[1..];
    walk_to_profiled_sub_rest(rest, &sub.kind).or_else(|| sub.profile.is_some().then_some((sub, rest)))
}

/// For a profiled sub declaring `network_destination`, the first positional after it — the send
/// TARGET (`git push origin` → `origin`; bare `git push` → `None`, the configured default). `None`
/// (outer) when the resolved sub does not classify a destination. The engine maps the token's
/// PROVENANCE onto `locus.provenance` (`resolve::destination_provenance`).
///
/// "First non-`-` token" is a heuristic: a VALUED flag's value sitting before the target
/// (`git push -o $VAR origin`) is read as the destination. That only ever misreads CONSERVATIVELY —
/// a stray value classifies to `literal`/`opaque` (equal-or-stricter than the real `established`
/// target), never looser — so it can over-deny a rare form but never under-approve.
pub(crate) fn sub_destination_token(tokens: &[Token]) -> Option<Option<&str>> {
    let cmd = canonical_name(tokens.first()?.command_name());
    let spec = spec_by_name(cmd)?;
    let (sub, rest) = walk_to_profiled_sub_rest(&tokens[1..], &spec.kind)?;
    if !sub.network_destination {
        return None;
    }
    // A destination-carrying flag (`git push --repo=<dest>`) OVERRIDES the positional — else a
    // `--repo=ext::sh` RCE would slip past a benign positional (`origin`). Scanned across the whole
    // line since the flag may sit anywhere.
    if let Some(flag) = sub.destination_flag.as_deref()
        && let Some(v) = flag_value(tokens, flag)
    {
        return Some(Some(v));
    }
    Some(rest.iter().map(Token::as_str).find(|t| !t.starts_with('-')))
}

/// A flag's value, but only from the FLAG REGION — tokens after a `--` terminator are positionals,
/// not flags.
///
/// Used where finding a value makes the classification MORE PERMISSIVE, which is where a
/// disagreement with the tool costs something. `presents_unlisted_flag` already stops at `--`, so
/// without this the two layers disagreed: `put-item ... -- --endpoint-url http://localhost:8000`
/// passed admission (the walk never saw the flag) AND localized (the value lookup did), classifying
/// a call to the real service as a write to this machine.
///
/// The restrictive lookups deliberately do NOT use this. For `output_path_flags`, finding a path
/// ADDS a path-gated write capability, so scanning past `--` errs toward more gating; switching
/// them here would relax them. Each direction fails closed, which is why the asymmetry stands.
fn flag_value_in_flag_region<'a>(tokens: &'a [Token], flag: &str) -> Option<&'a str> {
    let end = tokens.iter().position(|t| t.as_str() == "--").unwrap_or(tokens.len());
    flag_value(&tokens[..end], flag)
}

/// A flag's value, glued (`--repo=VALUE`) or space-separated (`--repo VALUE`); `None` if absent.
/// Scans the WHOLE token list — see `flag_value_in_flag_region` for the `--`-aware variant and why
/// only the permissive callers use it.
fn flag_value<'a>(tokens: &'a [Token], flag: &str) -> Option<&'a str> {
    if let Some(v) = tokens.iter().find_map(|t| t.as_str().strip_prefix(flag).and_then(|r| r.strip_prefix('='))) {
        return Some(v);
    }
    tokens.windows(2).find(|w| w[0].as_str() == flag).map(|w| w[1].as_str())
}

/// For a profiled `data-export` sub declaring `output_path_flags`, the output-file PATH one of them
/// carries — or `None` when the export streams to stdout (no output flag present). The engine adds a
/// path-gated write capability at this path's locus, so a dump to `/etc/cron.d/job` gates on locus
/// exactly as a redirect there would. `None` (outer) when the resolved sub declares none.
///
/// Values are matched in every spelling the flag admits: `--file=X`, `--file X`, `-f X`, `-f=X`, and
/// the glued short form `-fX` — the last mustn't be a bypass (`-f/etc/cron.d/job` reaching a system
/// path would otherwise drop the write cap and auto-approve). A bare `-f` with no value is a
/// malformed invocation the tool itself rejects, so a `None` there is harmless.
/// Whether this invocation's declared endpoint flag names THIS machine, so `resolve` should clear
/// the facets the destination determines. `false` covers "no endpoint flag", "points elsewhere",
/// and "the sub never opted in".
///
/// Returning `false` for a non-loopback value is what keeps this independent of the admission
/// check: even if `presents_unlisted_flag` were bypassed, the remote facets would still be the ones
/// that classify.
pub(crate) fn sub_loopback_localizes(tokens: &[Token]) -> bool {
    let Some(cmd) = tokens.first().map(|t| canonical_name(t.command_name())) else {
        return false;
    };
    let Some(spec) = spec_by_name(cmd) else {
        return false;
    };
    let Some((sub, _rest)) = walk_to_profiled_sub_rest(&tokens[1..], &spec.kind) else {
        return false;
    };
    sub.loopback_effect == types::LoopbackEffect::Localizes
        && sub
            .loopback_valued
            .iter()
            .filter_map(|f| flag_value_in_flag_region(tokens, f))
            .any(crate::netloc::is_loopback)
}

pub(crate) fn sub_output_path_token(tokens: &[Token]) -> Option<&str> {
    let cmd = canonical_name(tokens.first()?.command_name());
    let spec = spec_by_name(cmd)?;
    let (sub, _rest) = walk_to_profiled_sub_rest(&tokens[1..], &spec.kind)?;
    sub.output_path_flags.iter().find_map(|f| output_flag_value(tokens, f))
}

/// `flag_value`, plus the glued short form `-fVALUE` (a two-char `-x` flag with the value fused on).
/// Kept separate from `flag_value` because a glued short is only unambiguous for the single-letter
/// output flags this classifies (`-f`, `-r`); the destination-flag path (`--repo`) never needs it.
fn output_flag_value<'a>(tokens: &'a [Token], flag: &'a str) -> Option<&'a str> {
    if let Some(v) = flag_value(tokens, flag) {
        return Some(v);
    }
    if flag.len() == 2 && flag.starts_with('-') && !flag.starts_with("--") {
        return tokens.iter().find_map(|t| t.as_str().strip_prefix(flag).filter(|r| !r.is_empty()));
    }
    None
}

/// Whether `flag` appears anywhere in `tokens` — bare (`--force`), glued (`--flag=v`), or, for a SHORT
/// single-char flag (`-d`), hidden inside a short CLUSTER (`-da`, `-vd`) for tools that combine short
/// options. A flag is an escalator wherever it sits, so this scans the whole line. The flag ALLOWLIST
/// cluster-expands, so this must too — otherwise a cluster admits the command while the classifier
/// misses the dangerous flag inside it (a classifier/allowlist disagreement; a live bypass for any
/// clustering tool with a classifying short flag).
fn flag_present(tokens: &[Token], flag: &str) -> bool {
    // A single-dash flag can appear in a cluster, `-X` or a longest-match `-XY` (zip's `-qTTcmd`); `--long` cannot.
    let letters = flag.strip_prefix('-').filter(|l| !l.is_empty() && !l.starts_with('-'));
    tokens.iter().any(|t| {
        let s = t.as_str();
        if s == flag || s.strip_prefix(flag).is_some_and(|rest| rest.starts_with('=')) {
            return true;
        }
        // Short cluster `-<letters>` (single dash, not `--`): scan only the boolean-letter run BEFORE
        // any `=value`, so a glued value (`-o=decrypted`) can't spuriously match the flag letters.
        matches!(letters, Some(l)
            if s.len() > 1 && s.as_bytes()[0] == b'-' && s.as_bytes()[1] != b'-'
            && s[1..].split('=').next().is_some_and(|run| run.contains(l)))
    })
}

/// EVERY declared stdout claim in the registry, command-level and sub-level alike, each paired with
/// the invocation scope that carries it (`"fd"`, `"git diff"`).
///
/// The structural guards over `[command.output]` enumerate this rather than `toml_command_names`,
/// so a sub-scoped claim is held to the same bar as a command-scoped one. Enumerating only commands
/// would have let every `[command.sub.output]` ship unprobed — the claim is transitive (it widens
/// whatever consumes the substitution), so an unguarded one is the worst kind to add.
#[cfg(test)]
pub(crate) fn output_claims() -> Vec<(String, &'static crate::registry::types::OutputSpec)> {
    fn walk(prefix: &str, kind: &'static DispatchKind, out: &mut Vec<(String, &'static crate::registry::types::OutputSpec)>) {
        let subs = match kind {
            DispatchKind::Branching { subs, .. } | DispatchKind::Custom { subs, .. } => subs,
            _ => return,
        };
        for sub in subs {
            let scope = format!("{prefix} {}", sub.name);
            if let Some(o) = sub.output.as_ref() {
                out.push((scope.clone(), o));
            }
            walk(&scope, &sub.kind, out);
        }
    }

    let mut out = Vec::new();
    for (name, spec) in TOML_REGISTRY.iter() {
        if let Some(o) = spec.output.as_ref() {
            out.push((name.clone(), o));
        }
        walk(name, &spec.kind, &mut out);
    }
    out
}

/// Every command's canonical name with its declared `examples_safe` / `examples_denied`
/// — the corpus the engine's never-looser corpus gate runs against.
#[cfg(test)]
pub(crate) fn corpus_examples() -> Vec<(&'static str, &'static [String], &'static [String])> {
    TOML_REGISTRY
        .iter()
        .map(|(name, spec)| (name.as_str(), spec.examples_safe.as_slice(), spec.examples_denied.as_slice()))
        .collect()
}

/// Look up `cmd_name`'s TOML-declared subs (set via `[[command.sub]]`
/// blocks alongside `handler = "..."`) and dispatch the one whose name
/// matches `tokens[1]`. Returns `None` if no sub matched, so the
/// handler can fall through to its fallback grammar (or deny).
pub fn try_sub_dispatch(cmd_name: &str, tokens: &[Token]) -> Option<Verdict> {
    let spec = spec_by_name(cmd_name)?;
    let DispatchKind::Custom { subs, .. } = &spec.kind else {
        return None;
    };
    let arg = tokens.get(1)?.as_str();
    let sub = subs.iter().find(|s| s.name == arg)?;
    Some(route::dispatch_sub(&tokens[1..], sub))
}

/// Apply `cmd_name`'s TOML-declared `[command.fallback]` grammar.
/// Returns `None` if no fallback is declared.
pub fn try_fallback_grammar(cmd_name: &str, tokens: &[Token]) -> Option<Verdict> {
    let spec = spec_by_name(cmd_name)?;
    let DispatchKind::Custom { fallback, .. } = &spec.kind else {
        return None;
    };
    let f = fallback.as_ref()?;
    Some(route::dispatch_fallback(tokens, f))
}

/// Dispatch `tokens` against `cmd_name`'s `[[command.matrix]]`
/// blocks. Looks at `tokens[1]` (parent) and `tokens[2]` (action),
/// finds the first matrix whose `parents` contains the parent and
/// whose `actions` map contains the action, then validates
/// `tokens[2..]` against the named policy (and a guard flag if the
/// matrix entry declared one). Returns `None` if no matrix matched —
/// the handler can then fall through to its remaining special cases
/// or deny.
pub fn try_matrix_dispatch(cmd_name: &str, tokens: &[Token]) -> Option<Verdict> {
    let spec = spec_by_name(cmd_name)?;
    let DispatchKind::Custom { matrices, handler_policies, .. } = &spec.kind else {
        return None;
    };
    let parent = tokens.get(1)?.as_str();
    let action = tokens.get(2)?.as_str();
    for matrix in matrices {
        if !matrix.parents.iter().any(|p| p == parent) {
            continue;
        }
        let Some(action_spec) = matrix.actions.get(action) else {
            continue;
        };
        if let Some(long) = action_spec.guard.as_deref()
            && !crate::parse::has_flag(&tokens[2..], action_spec.guard_short.as_deref(), Some(long))
        {
            return Some(Verdict::Denied);
        }
        let Some(policy) = handler_policies.get(&action_spec.policy_key) else {
            return Some(Verdict::Denied);
        };
        return Some(route::dispatch_matrix_action(&tokens[2..], policy, matrix.level));
    }
    None
}

/// Validate `tokens` against `cmd_name`'s named flag policy declared
/// in a `[command.handler_policy.KEY]` block. Returns `false` if no
/// such policy is declared or the tokens fail it. Used by handlers
/// whose dispatch logic genuinely can't move to TOML (e.g. gh's
/// sub × action matrix) but whose per-policy WordSets should live
/// in TOML rather than as Rust `WordSet` constants.
pub fn check_handler_policy(cmd_name: &str, key: &str, tokens: &[Token]) -> bool {
    let Some(spec) = spec_by_name(cmd_name) else {
        return false;
    };
    let DispatchKind::Custom { handler_policies, .. } = &spec.kind else {
        return false;
    };
    let Some(policy) = handler_policies.get(key) else {
        return false;
    };
    route::check_handler_policy_owned(tokens, policy)
}

/// Returns true iff this invocation is tagged eval-safe — meaning its
/// stdout is documented shell-init code that can safely be substituted
/// inside `eval "$(...)"`.
///
/// The walker descends through `DispatchKind::Branching` AND
/// `DispatchKind::Custom` matching subs token-by-token (handler-based
/// commands such as `gh` can have tagged TOML-declared subs even though
/// the handler does the actual dispatch). The leaf is the deepest matched
/// node (where no further sub matches). `eval_safe` is checked only at
/// the leaf — ancestor tags do NOT propagate. After confirming the leaf
/// is tagged, every `-`-prefixed token in the remaining tail must appear
/// in `eval_safe_flags`; positionals are unrestricted.
///
/// Tagged nodes are vetted manually per-command (see SAMPLE.toml). This
/// function does not validate that `tokens` is syntactically allowed —
/// callers must have already passed it through the regular dispatcher.
pub fn is_eval_safe_invocation(tokens: &[Token]) -> bool {
    if tokens.is_empty() || crate::cst::deny_reach::is_denied(tokens) {
        return false;
    }
    let cmd = crate::engine::resolve::invocation_name(&tokens[0]);
    let Some(spec) = lookup_spec(cmd) else {
        return false;
    };
    is_eval_safe_for_spec(spec, tokens)
}

/// Spec-local variant used by tests so they can build a `CommandSpec`
/// via `load_toml` and exercise the walker without touching the global
/// `TOML_REGISTRY`.
pub(crate) fn is_eval_safe_for_spec(spec: &CommandSpec, tokens: &[Token]) -> bool {
    if tokens.is_empty() {
        return false;
    }
    walk_to_eval_safe_leaf(
        &tokens[1..],
        &spec.kind,
        spec.eval_safe,
        &spec.eval_safe_flags,
        &spec.eval_safe_flag_values,
        &spec.eval_safe_required_flags,
    )
}

fn walk_to_eval_safe_leaf(
    remaining: &[Token],
    kind: &DispatchKind,
    eval_safe: bool,
    eval_safe_flags: &[String],
    eval_safe_flag_values: &std::collections::HashMap<String, Vec<String>>,
    eval_safe_required_flags: &[String],
) -> bool {
    let subs_opt = match kind {
        DispatchKind::Branching { subs, .. } | DispatchKind::Custom { subs, .. } => Some(subs),
        _ => None,
    };
    if let Some(subs) = subs_opt
        && let Some(arg) = remaining.first()
        && let Some(sub) = subs.iter().find(|s| s.name == arg.as_str())
    {
        return walk_to_eval_safe_leaf(
            &remaining[1..],
            &sub.kind,
            sub.eval_safe,
            &sub.eval_safe_flags,
            &sub.eval_safe_flag_values,
            &sub.eval_safe_required_flags,
        );
    }
    if !eval_safe {
        return false;
    }
    let mut i = 0;
    let mut seen_required = false;
    while i < remaining.len() {
        let s = remaining[i].as_str();
        if !s.starts_with('-') {
            i += 1;
            continue;
        }
        let (bare, eq_value) = match s.split_once('=') {
            Some((k, v)) => (k, Some(v)),
            None => (s, None),
        };
        if !eval_safe_flags.iter().any(|f| f == bare) {
            return false;
        }
        if eval_safe_required_flags.iter().any(|f| f == bare) {
            seen_required = true;
        }
        if let Some(allowed) = eval_safe_flag_values.get(bare) {
            // Valued flag declared in eval_safe_flag_values. The value
            // arrives either as `--flag=VALUE` (eq_value is Some) or as
            // the next token (`--flag VALUE`); either way the walker
            // consumes it because a flag in eval_safe_flag_values is
            // structurally valued.
            //
            // `allowed` empty = explicit-unrestricted: contributor
            // vetted that any bare-literal value preserves shell-init
            // output. Non-empty = value must appear in the allowlist.
            let value: &str = if let Some(v) = eq_value {
                v
            } else if let Some(next) = remaining.get(i + 1) {
                let v = next.as_str();
                i += 1;
                v
            } else {
                return false;
            };
            // Empty value is denied even under the explicit-
            // unrestricted (`= []`) posture: `--flag=` and an empty
            // following token never represent a meaningful tool
            // argument. The bare-literal alphabet check is per-char
            // and vacuously passes empty strings, so the walker
            // has to reject explicitly.
            if value.is_empty() {
                return false;
            }
            if !allowed.is_empty() && !allowed.iter().any(|av| av == value) {
                return false;
            }
        }
        i += 1;
    }
    eval_safe_required_flags.is_empty() || seen_required
}

#[cfg(test)]
mod arity_tests;
#[cfg(test)]
mod entry_ruling_tests;
#[cfg(test)]
mod entry_scope_tests;
#[cfg(test)]
mod gate_consistency;
#[cfg(test)]
mod glob_scope_tests;
#[cfg(test)]
mod guard_values;
#[cfg(test)]
mod overlap_tests;
#[cfg(test)]
pub(crate) mod tests;
