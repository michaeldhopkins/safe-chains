# AGENTS.md

## Scope / trust model

safe-chains identifies a command by its **executable name and path** — never by
inspecting the binary's content or signature. It trusts that `cat` is GNU `cat`, that
`git` is git, and so on. Verifying that a binary is genuinely the tool it is named is
**out of scope** by design: this is a static, string-only classifier, not a sandbox or
an integrity checker.

Consequences to keep in mind (do not try to "fix" these by reading the filesystem — a
static classifier must not, and it would be TOCTOU-racy anyway):

- A `$PATH` shadow or a planted binary named after a safe tool is classified as that
  tool. (Mitigation the capability engine applies: a resolvable name reached via a
  *non-standard path* outside the worktree — `/tmp/cat`, `~/bin/grep` — is worst-cased; a
  bare name resolved via `$PATH`, and standard bin paths, are trusted. A relative path
  that lands inside the worktree is the project's own file, judged as `bash` running that
  path, not as the tool its basename spells.)
- A hard link is not seen: two names for one file are two paths.

Six deliberate exceptions read the filesystem, all racing the shell (accepted in
`docs/design/hard-problems.md` HP-5); keep them the only ones:

- A glob starting with a pattern character (`ls *`) is listed against the known working directory at
  decision time, so its matches can be checked for a name that reads as a flag
  (`src/cst/opaque/glob.rs`).
- Every path operand is placed once, by `pathctx::place` (`src/pathctx/place.rs`), into a `Placed`
  value that every path judge takes. Symbolic links are followed first (`src/pathctx/place/physical.rs`):
  every component that exists is looked up with `lstat` (memoised for one evaluation), so a committed
  `rc -> ~/.zshrc` is judged as `~/.zshrc`, and `link/..` climbs from the link's target. The last
  component is kept as written for `rm`/`mv`/`ln`, which act on the link itself. A `Placed` keeps
  both readings, where the kernel takes the path and how it was spelled, and a name rule (`.git`,
  `id_rsa`) is asked of both and the worse answer stands: a link can add a refusal for its own name,
  never remove one for the place it leads. The reported folder is placed the same way (`Here`, a
  logical and a physical form): `cd` joins on the logical one, and `git -C`, `tmux -c` and `find
  -execdir`, which call `chdir(2)`, join on the physical one.
- A recursive write (`chmod -R`, `cp -r`, `rsync -a`, `find -exec`) lists the tree below its operand
  for a write-frozen name (`.git`, `.jj`, `.hg`, `.sl`, `.envrc`) and is judged as writing the first
  one it finds (`src/engine/resolve/frozen_reach.rs`). A walk that follows links also reports each
  link out of the tree (`src/engine/resolve/frozen_walk.rs`).
- A `cargo run` whose arguments could change safe-chains' own rules reads the nearest `Cargo.toml`
  unless `--bin safe-chains` or `-p safe-chains` says which binary runs (a `-p`, `--bin` or `--example` naming another
  package or target still reads it), so the check applies only to this
  project (`src/handlers/cargo_runs_this.rs`), after following links. An unknown or missing folder, or a
  manifest that does not parse or has no package of its own, counts as this project; so does a
  workspace with a member that is, or one whose members cannot all be read.
- A Bundler subcommand that loads the bundle (`list`, `check`, `exec`, …) looks for `gems.rb` or
  `Gemfile` in the folder it runs in and each folder above, as Bundler does, and judges the one it
  finds as code run from that file (`src/handlers/ruby/gemfile.rs`), so a project with no Gemfile
  does not load one from outside it.
- Cargo reads `.cargo/config.toml` and the older `.cargo/config` in the folder it runs in and each
  folder above, and Rails runs the nearest `bin/rails` or `script/rails`
  (`src/handlers/ancestor_code.rs`). The cargo home's own config is cargo's, and a binstub the
  project holds is the project's. A file above the project is code from outside it.

If a threat model requires defending against a hostile checkout or `$PATH`, that belongs
to the harness/sandbox, not to safe-chains. See `docs/design/behavioral-taxonomy-engine.md`
§0.2.

## Testing

```bash
cargo test
```

All tests must pass before committing.

Tests that need a directory outside every temporary root and the home read `SAFE_CHAINS_TEST_OUTSIDE_DIR` and fail when none qualifies; they never print and pass.

`tests/properties.toml` classifies every file under `src/` as pure, effectful or test-only and names the property tests of each pure one; a new module goes in it, and a pure file leaves `owed` when it gains a property.

`tests/verdict_snapshot.rs` pins the verdict of ~117k registry-generated invocations in `tests/fixtures/verdict_snapshot/`; after an intended verdict change, regenerate with `UPDATE_VERDICT_SNAPSHOT=1 cargo test --test verdict_snapshot -- --nocapture` and review the regressions it prints before committing.

### Default to property/invariant tests, not example tests

This is a security classifier: a missed case is a bypass or a false-deny, and the same shape recurs
across dozens of commands. So when you fix a bug or add a feature, **the default is to write a
property/generative guard, not just an example test.** Reach for one almost every time — even when it
looks like a single-case issue, it usually isn't, and new commands get added that fit the pattern.

The habit, on every fix or feature:

1. **Ask "what's the invariant?"** — not "what input broke?" State the rule the bug violated (e.g.
   "a write-enabling flag must never allow an out-of-workspace write", "the four spellings of a
   valued flag classify identically", "a handler never panics on any input").
2. **Generalize it.** Prefer a corpus/table or an **enumeration over the real registry/handlers**
   (walk `commands/**/*.toml`, iterate `handler_docs()`) so *new* entries are covered automatically
   — not a hand-picked example that only guards today's case.
3. **Prove it's not vacuous.** Red→green: break the fix, watch the guard fail, restore. A guard that
   can't fail is theater.
4. **Fail closed and say what's uncovered.** If a guard skips cases (needs a positional it can't
   synthesize, etc.), skip *safely* and note it.

Why this pays: every such guard in this repo has either found *more* bugs or generalized — the
interpreter-escape corpus flushed both mlr `put` and sed `1e`; the no-panic fuzz caught a bare-command
panic; flag-form equivalence caught a false-deny class; the eval_safe behavioral guard tripped three
commands at once in its red demo. An example test proves one case; a property guard kills the class
and keeps it dead.

The existing guards live in `tests/`, `src/handler_property_tests.rs`, `src/registry/tests.rs`
(the `every_*` guards), and `src/engine/testgen.rs` (the level-algebra proptests). Read them before
adding a new one — extend a corpus/table where one already fits rather than starting a fresh test.

### Topic files: read the one that fits before starting

- `docs/agents/fuzzing.md`: the fuzz targets and their properties, the CI replay gate and the
  pre-release burst, registry seeding, regression seeds, and coverage holes. Read before adding or
  changing a fuzz target, `fuzz/`, or the fuzz replay workflow.
- `docs/agents/mutation-testing.md`: the pre-release `--in-diff` mutants check, the `mutants`
  profile, exclusions and the run-failure history. Read before changing `.cargo/mutants.toml` or
  triaging a MISSED mutant.
- `docs/agents/mutation-findings.md`: index of past mutation findings. Read it to reach the topic
  file for a slice or a pre-release run.
- `docs/agents/mutation-slice-findings.md`: what earlier CI slices found and the tests that killed
  each miss. Read when a run reports a MISSED mutant in code a past slice already covered.
- `docs/agents/mutation-prerelease-findings.md`: what past pre-release runs found and the tests
  that killed each miss. Read when a run reports a MISSED mutant in code a past run already
  covered.
- `docs/agents/research-target.md`: what "researched" means for one command, the ratcheted
  `tests/research_target.rs` and its pin, and how to work a command up to the target. Read before
  researching or revising any command.

## Linting

```bash
cargo fmt --all --check
cargo fmt --manifest-path fuzz/Cargo.toml --all --check
cargo clippy --all-targets --all-features -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features
cargo deny check
```

Must pass with no warnings before committing.

**`--all-targets` is not optional.** Without it clippy checks only the library and binaries — every
`#[cfg(test)]` module and everything under `tests/` is invisible to the lint pass. That is most of
this repo: the property guards, the registry `every_*` sweeps and the corpus tests are where the
safety argument actually lives, and they went unlinted long enough to accumulate a backlog. The lint
config in `Cargo.toml` (`unwrap_used`, `collapsible-if`, `cognitive-complexity`, `too-many-lines`)
is written for that code too.

## After changes

```bash
./generate-docs.sh
cargo install --path .
```

Regenerates COMMANDS.md, builds and deploys the documentation site, and updates the installed binary.

## Commits

One logical change per commit. Do not batch unrelated changes into one commit — we publish detailed changelogs and each entry should describe a single thing.

Examples of one commit:
- Adding a new command (TOML + tests)
- Adding missing flags to an existing command
- A bug fix to the parser
- A refactor of a handler

Examples of what should NOT be one commit:
- Adding a new command AND fixing an unrelated bug
- Refactoring a handler AND adding missing flags to a different command

## Versioning

One version bump per release (i.e. per push), not per commit. A "release" is the batch of commits being pushed together; intermediate commits in the stack must not bump `Cargo.toml`.

Every commit title starts with a type (`fix:`, `test:`, `docs:` …): `git cliff` writes the release notes from the titles and refuses one without. Before pushing a release run `git cliff v<last release>..main --tag v<new version> --strip all`, read the notes, and reword what it refuses while it is still unpushed.

The bump level reflects the highest-impact change in the batch:
- **patch** if every commit in the batch is a bug fix
- **minor** if any commit adds a new command, flag, or feature

We are not ready for major bumps yet.

Fold the bump into the final feat/fix/refactor commit of the stack — do not create a separate `chore: bump version` commit. Run `cargo check` after bumping so `Cargo.lock` matches before pushing — CI uses `--locked`.

Before pushing a release also run `scripts/test-linux.sh`, the suite on Linux in Docker. macOS alone does not show what differs there.

## Development

- Most commands are defined as TOML in `commands/*.toml`. See `commands/SAMPLE.toml` for the complete field reference — it documents every field type, when to use each one, and how they compose. Always check SAMPLE.toml before adding a new field type to ensure you aren't duplicating what existing fields already cover.
- When adding a new command: research the command first, then add it to the appropriate `commands/*.toml` file with a `description` field, run the test suite, clippy, and `./generate-docs.sh`. New `*.toml` files under `commands/` are auto-discovered by `build.rs`; no explicit registration needed.
- When adding a new TOML field type: design and thoroughly test the generic handler in `src/registry/build.rs` before using it in any data file. Add comprehensive tests covering every edge case. Update `commands/SAMPLE.toml` with documentation for the new field.
- Commands that need custom Rust validation (curl headers, perl AST, fzf --bind parsing) use `handler = "name"` in TOML and a Rust function in `src/handlers/`. This is a last resort — most commands can be expressed declaratively.
- Do not add comments to code
- All files must end with a newline

## Config commands and the MCP server

`safe-chains config list|add|remove|grant` (`src/userconfig/`) edits `~/.config/safe-chains.toml`
with `toml_edit`, so the rest of the file survives. `--explain` ends with a fix
(`src/explain_fix.rs`); a grant is offered only after asking the classifier with that grant in place
(`regions/hypothetical.rs`). `safe-chains mcp` (`src/mcp/`) serves the same operations, and every
tool runs the binary itself, so the two surfaces cannot drift and a long-lived server never answers
from rules it has just changed.

- **Nothing that changes the rules may ever auto-approve.** `src/handlers/safe_chains.rs` refuses
  `config add|remove|grant` and `mcp` wherever they sit on the line; its property test must stay.
- **The editing commands refuse what a built-in rule protects**: built-in command names, commands
  that run an agent, credential stores, trust files, system login files, devices, `/` and `~`.
  Do not add a way around these; a person can still write the file by hand.
- **MCP ratchet:** `tests/mcp_rules.rs` checks the spawned server's listing and answers, and
  `tests/mcp_tools.toml` records each tool's risk (rewrite with
  `SAFE_CHAINS_WRITE_MCP_MANIFEST=1 cargo test --test mcp_rules`). The server refuses edits when it
  can see the client approves them unasked (`src/mcp/client_approval.rs`).
- **Blind weak-model evaluation:** `eval/blind/` (its README says how to run a round). The drift
  test `tests/blind_eval_drift.rs` fails when the MCP surface has moved far enough from the last
  recorded round in `eval/blind/results.toml`. Claude Code cannot tag OpenRouter requests itself, so
  the weak-model runs go through a local proxy that adds the tags (`BLIND_OPENROUTER_BASE`). Weakest
  scores of the last round (2026-10-08): Qwen 3 30B 42% on `d-audit` (owed), Mistral Small 3.2 50%
  on `c-no-fix`, Haiku 4.5 68% on `b-notes-folder` (owed).

## Targets and hooks

Before touching any `src/targets/*.rs` (per-tool hook integration) or the
context the hook surfaces to agents, read `HARNESS-BEHAVIORS.md`. It is the
consolidated reference for how each harness drives its PreToolUse hook: the
decision-contract per tool (field name and accepted values — getting this wrong
fails *silently*), the abstain/timing model, and which targets support
`additionalContext`.

When a harness's own docs disagree with `HARNESS-BEHAVIORS.md`, the harness
wins: update both the relevant `targets/*.rs` and `HARNESS-BEHAVIORS.md` to
match, in the same change.

## When to use a Rust handler

Handlers are for **logic**, not **data**. A handler exists to make a routing or validation decision the declarative TOML shape can't express — not to hold a pile of allowed flags. If you find yourself writing `static FOO_FLAGS: WordSet = WordSet::new(&[...])` inside `src/handlers/`, you have data in the wrong place.

Gold standard: `src/handlers/ruby/bundle.rs::check_bundle_exec` — a few lines of pure dispatch with zero hardcoded data. The recently-rewritten `src/handlers/tilt.rs` is the clean example for handlers that want both subs and a fallback grammar:

```rust
pub fn check_tilt(tokens: &[Token]) -> Verdict {
    if let Some(verdict) = registry::try_sub_dispatch("tilt", tokens) {
        return verdict;
    }
    registry::try_fallback_grammar("tilt", tokens).unwrap_or(Verdict::Denied)
}
```

All flags, sub names, and shape predicates live in `commands/tools/tilt.toml`. The handler is logic only.

How to apply:
- Allowed sub names → `[[command.sub]]` blocks in TOML, dispatched via `registry::try_sub_dispatch(cmd_name, tokens)`.
- Alternate grammar engaged when no sub matches → `[command.fallback]` block in TOML, dispatched via `registry::try_fallback_grammar(cmd_name, tokens)`.
- A predicate over the first positional (e.g. "must look like a path") → `positional_shape = "path"` on the fallback. Adding new shapes is a one-line `PositionalShape` enum addition plus a match arm in `policy::PositionalShape::matches()`.

If a handler still wants hardcoded data, that means the TOML schema is missing an expressive primitive. Extend the schema (`TomlFallback`, `PositionalShape`, etc.) before adding more `WordSet` constants. The TOML field name and the corresponding Rust logic should be analogous so the data/logic mapping is obvious — `[command.fallback]` ↔ `try_fallback_grammar()`, `positional_shape` ↔ `PositionalShape::matches()`.

## Researching a new command

Before adding a command, research it and write a `description` field that serves as a safety analysis. The description is NOT a summary of what we support — it's an independent assessment of the command's behavior and risk profile, as if written by a security researcher who doesn't know how we'll use the report.

### Classify BEHAVIOR along the facets — not "read-only vs the rest"

safe-chains does **not** sort a command into "read-only" and "everything else". It classifies what
the command DOES along the behavioral taxonomy's axes (canonical spec:
`docs/design/behavioral-taxonomy-v1.4.md`; the enum of axes: `src/engine/facet.rs`), and the safety
level a command/subcommand earns is simply *where that profile lands*. "Read-only" is not a facet —
it flattens the axes that actually decide safety. Never research or reason about "the read-only
subcommands"; research the WHOLE surface and characterize each subcommand (and each behavior-changing
flag) along:

- **operation** — observe / create / mutate / destroy / execute / communicate / configure / authorize / control.
- **locus** — WHERE the effect lands, and the axis "read-only" hides: `local` (process → temp →
  worktree → home → machine → …) vs **`remote`** (a cloud API, another host, remote infra). A command
  that only "reads" but reaches a REMOTE system, or that changes out-of-workspace state (cloud/infra,
  a remote branch), can NEVER sit in an auto-approve level — SafeWrite is LOCAL-only. `terraform
  apply` is not above the line because it "isn't read-only"; it is `execute`/`configure` on a
  `remote` locus, mutating infrastructure irreversibly over the network.
- **network** — none / loopback / outbound-fetch / inbound-listen; and does it SEND host data (an exfil surface)?
- **execution** — does it run code, and whose? (self / caller-inline / caller-file / ambient-config /
  network-sourced — the last is the install / supply-chain surface, e.g. `npm install` postinstall.)
- **reversibility & persistence** — trivially undone / recoverable (VCS/snapshot) / effortful (backups
  only) / exposed (a secret read: seen once, it cannot be taken back) / irreversible; and does it
  persist as data, RECONFIGURE future commands, or INSTALL executables/services/hooks?
- **secret & disclosure** — does it read a credential store, and where does the output flow (the
  model / a local file / a remote / the public)?

The `description` field IS that profile, written per subcommand as an independent risk assessment (as
if by a researcher who doesn't know how we'll use it): which subs observe vs mutate, which reach the
network or REMOTE infra, which execute provider/plugin code, which are irreversible, which touch
credentials. Call out subtleties — subs that delegate to an inner command, a flag that flips a sub
from one profile to another (a `-w`/`-i` write flag, an `--exec`), read vs write modes on one sub.
Record project velocity (release cadence, flag-surface stability) — look it up, don't guess. Do NOT
reference safe-chains internals (SafeWrite/SafeRead/Inert, handlers, allowlists) in the description —
describe the command.

### Then the classification picks the level

The `level` on a command/sub is the coarse projection of that behavioral profile onto the legacy
band (the engine's facet levels — `inert ⊂ read-local ⊂ write-local ⊂ developer` — are the finer
model this maps to):
- `Inert` — no real state observed or changed (`--version`, `--help`, arithmetic).
- `SafeRead` — observes LOCAL worktree state only.
- `SafeWrite` — creates/mutates LOCAL worktree data; no remote reach, no code install, no
  mass/irreversible destruction.
- Above the band — remote/infra effects, code execution or installation, irreversible or
  out-of-workspace destruction, credential extraction — is NOT auto-approved. Mark those subcommands
  `candidate = true` with the behavioral reason, so future contributors don't re-evaluate them (and
  users on older versions still get a "not found" no-op rather than a silent gap).

### Research the latest upstream version, not the local install

Whenever you research or revise a command, target the **latest released** version of the upstream tool, not whatever happens to be installed on the current machine. Check the project's GitHub releases, npm registry, crates.io, or official docs to confirm the current version, and read the latest reference for that version. If the local install and the online docs disagree, follow the online docs — local installs drift behind quickly and the goal is for safe-chains to match what an up-to-date user actually runs.

Record the version you researched in the `researched_version` field on `[[command]]` (free-form string — see SAMPLE.toml for forms). This field is internal-only (not rendered in docs) but it's the tripwire for the next person re-researching: they can see whether the current upstream is meaningfully ahead and what to diff against.

Backfill is not feasible for older TOMLs that pre-date the field. The right time to fill it in is the next time the command is researched — leave it absent until then rather than guess.

When safe-chains' classification differs from upstream behavior because the upstream changed, the upstream wins: treat the divergence as a follow-up to update our TOML, not a reason to keep our older shape.

### An alias must not be a common shell alias

safe-chains judges the word it is given and never reads the user's shell aliases (that would mean
starting their interactive shell on every check). So a name in `aliases = […]` must not be one a
widely installed alias set redefines: the oh-my-zsh git plugin maps `gcp` to `git cherry-pick`, so
`gcp` as Homebrew's GNU `cp` approved a cherry-pick as a copy. `tests/shell_alias_names.rs` fails on
a registry name in `tests/fixtures/shell_alias_names.txt`; such a GNU spelling is simply left out.

### Obsolete entries are fine if they stayed safe

If a subcommand, flag, or task name was removed or renamed in a newer upstream version, you do NOT have to remove it from the allowlist — keep it as long as it cannot become **unsafe** in the latest researched version. A removed task that is now a no-op (or "task not found" error) carries no risk and helps users on older codebases. The bar for removing an obsolete entry is: "the same name now does something unsafe upstream." A short note in the description acknowledging the historical entries (e.g. "db:structure:load/dump date to pre-Rails-6 and are no-ops on current Rails") is preferable to silently dropping them.

## Documentation style

Doc strings in `command_docs()` must only describe what is **allowed**. This is an allowlist-only program.

- Never use: "denied", "blocked", "rejected", "forbidden", "dangerous", "unsafe", "not allowed", "Guarded"
- Never say "no flags", "no arguments", "no extra flags"
- Instead of "X denied" → just omit it (unlisted = not allowed)
- Instead of "No flags allowed" → "Bare invocation allowed." or just list the subcommands
- Instead of "Guarded: fmt (--check only)" → "fmt (requires --check)"
- Don't say "explicit flag allowlist" — the whole program is an allowlist, this is redundant

Dependencies move through the owner's `safe-chains-deps` upkeep job, never Dependabot.
