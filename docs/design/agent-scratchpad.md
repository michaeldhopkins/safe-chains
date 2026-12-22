# The agent scratchpad as a trusted working area

*Status: implemented (Claude Code), updated 2026-12-22 for Claude Code 2.1.355. Extends the executor-origin band of
`docs/design/behavioral-taxonomy-execution-origin.md`.*

## 1. The problem

Agent harnesses give each session a **scratchpad** — a per-session temp directory where the agent
stages its own work: a generated script, an extracted archive, intermediate data. It is a first-class
part of how agents operate.

safe-chains classified it as plain `temp`, which made it read- and write-able but **not
executable**:

```
echo x > <scratchpad>/gen.py     ✓ allowed
cat      <scratchpad>/gen.py     ✓ allowed
python3  <scratchpad>/gen.py     ✗ DENIED
bash     ./build.sh              ✓ allowed  (worktree)
```

The denial is not a bug in the execute rule. `temp` sits **below** the execute clause's
`>= sandbox-scope` floor, and that floor is correct: `/tmp/x.sh` is exactly where a *downloaded*
script lands, and running foreign code is the thing the band exists to prevent. The problem is that
the agent's **own** working directory was indistinguishable from anonymous `/tmp`.

## 2. What the harness can tell us

Researched against Claude Code (2026-07):

- The PreToolUse envelope carries `session_id`, `prompt_id`, `transcript_path`, `cwd`,
  `permission_mode`, `effort`, `hook_event_name`, `tool_name`, `tool_input`, and (in subagents)
  `agent_id`/`agent_type`.
- Env vars: `CLAUDE_PROJECT_DIR`, `CLAUDE_PLUGIN_ROOT`, `CLAUDE_PLUGIN_DATA`, `CLAUDE_EFFORT`,
  `CLAUDE_CODE_REMOTE`, `CLAUDE_CODE_BRIDGE_SESSION_ID`.
- **The scratchpad path is NOT exposed** — no field, no env var. A feature request for a
  `CLAUDE_SCRATCHPAD_DIR` (anthropics/claude-code#45745) is marked *not planned*. The observed path
  (`/private/tmp/claude-<uid>/<project-slug>/<session-id>/scratchpad`) is internal and undocumented.

### Claude Code 2.1.355 update (2026-12-22)

Claude Code 2.1.355 shortened the scratchpad directory to:

`/private/tmp/claude-<uid>/s/<12 digits>/scratchpad`

The legacy `<project-slug>/<session-id>/scratchpad` layout also still exists in older sessions.
Checks on 2.1.355:

- Live hook envelopes captured from `SessionStart` and `PreToolUse` under `claude -p --model claude-haiku-5-5` (both default and with `enableArtifact: true`) omit `scratchpad_dir` and do not create a scratchpad directory; Claude Code's docs note `scratchpad_dir` is included only when the session has an active scratchpad.
- No hook environment variable exposes `<12 digits>` or the scratchpad path (`CLAUDE_CODE_CHILD_NOTES_DIR` still uses the `<project-slug>/<session-id>/started` layout).
- Binary and multi-session inspection across 3 distinct interactive sessions shows `<12 digits>` is a deterministic function of `session_id`:
  `u64::from_be_bytes(Sha256::digest(session_id.as_bytes())[..8]) % 1_000_000_000_000`, zero-padded to 12 decimal digits.

So the harness will not hand us the directory in `-p` or env vars, and `session_id` remains the single unforgeable anchor.

## 3. The mechanism: anchor on the session id (literal or derived tag), not the layout

> A path **under a temp root** that contains either the **session id** or its **12-digit session tag** (`%012` of SHA-256 first 8 big-endian bytes mod 10^12) as a whole path component is this session's scratchpad, and earns `sandbox-scope`.

Both halves are load-bearing:

- **The session id or its 12-digit SHA-256 tag, as a component.** `session_id` arrives in the harness's own envelope, never from the agent's shell, and the 12-digit decimal tag preserves a 1-in-10^12 unpredictability window before a session starts. Nobody can pre-plant `/tmp/claude-<uid>/s/<12 digits>/evil.sh` because the session UUID is unknown until the session begins. Matching a whole *component* (not a substring) closes the prefix/suffix and truncation dodges (`/tmp/<tag>-evil/`, `/tmp/evil-<tag>/`, 11-digit substrings). Contrast a layout pattern like "anything under `/tmp/claude-*`" or checking directory mode `0700` owned by the current uid, both of which any process or agent on the Mac can create.
- **The temp-root requirement.** Keeps the id or tag from blessing a path outside the scratch area.

Anchoring on the token rather than the layout keeps both the legacy `<slug>/<session-id>/scratchpad` layout and 2.1.355's `s/<12 digits>/scratchpad` layout working across changes to the surrounding segments (`/tmp` vs `/private/tmp`, `<uid>`, trailing folder names).

### Threat model and default when unsure

- **Inputs and writers:** `HookInput.session_id` (and CLI `--session-id`) come from the harness JSON envelope (trusted; absent yields `None`). Command path operands come from the evaluated command (untrusted/model-written). Symlinks under `/tmp` or worktrees may be writable or pre-existing and are resolved by `pathctx::place` / `regions::classify_region`, taking the worse role of physical and spelled paths.
- **Rejection of weak inputs:** When `session_id` is absent, shorter than 8 characters, or contains characters outside ASCII `[A-Za-z0-9_-]`, `in_session_scratchpad` returns `false` *before* computing the SHA-256 tag so weak inputs can never anchor recognition.
- **In-scratchpad metadata protection:** `regions::metadata::frozen_metadata_wins` runs after `scratchpad_role`, so `.git`, `.jj`, `.hg`, `.sl`, and `.envrc` inside a recognized scratchpad remain write-frozen and non-executable.
- **Default when unsure:** `false` — any unrecognized or degenerate case keeps ordinary `temp` classification (read/write allowed, execute denied).

## 4. Why `sandbox-scope` specifically

The level model already reserved the rung. `developer`'s execute clause is an interior band —
`locus.local = ">= sandbox-scope, <= worktree-trusted"` — meaning "code that lives in your workspace,
not foreign code below it (`temp`, `process`) and not system code above it (`user`, `machine`)".
Until now **no path mapped to `sandbox-scope`**; it was a reserved rung awaiting exactly this case:
*a trusted working area that is not the worktree.*

So the scratchpad becomes runnable while every other temp path stays foreign. No level was
loosened, no rung invented — an existing rung got its first occupant.

## 5. Implementation

- `HookInput.session_id` (`src/targets/mod.rs`) — parsed from Claude's `session_id`. Antigravity
  parses `conversationId` only when it is a canonical UUID (8-4-4-4-12 hex). Any other string is
  well typed and grants nothing. Antigravity's temp-folder layout is not confirmed. Every other
  target passes `None` until its scratchpad layout is researched (§7).
- `PathCtx.session_id` + `pathctx::in_session_scratchpad()` (with `claude_session_tag()`) —
  the recognition rule, matching either the raw `session_id` component or its 12-digit SHA-256
  session tag. Carried through `enter_cwd` so an intra-line `cd` cannot drop recognition mid-chain.
- `regions::scratchpad_role()` — runs before the region table so the scratchpad is not first
  captured by the generic `/tmp` node; returns `sandbox-scope` for both faces.
- `--session-id` CLI flag — lets the whole path be exercised without a live harness.

Guards (`src/pathctx.rs`): `only_this_sessions_scratchpad_is_recognized` enumerates the spoofing
class (another session's id, substring/prefix/suffix dodges, right-id-wrong-root, anonymous temp) and
the legitimate spellings; `a_missing_or_unusable_session_id_recognizes_nothing` covers the
fail-closed cases (both raw id and derived hashed tag); `claude_v21355_hashed_scratchpad_is_recognized_and_unforgeable`
covers random UUIDv4 pairs, both scratchpad layouts, `.git` metadata freeze inside the scratchpad,
and `bash` execution verdict under the 2.1.355 layout. `tests/redirect_overreach_and_scratchpad.rs`
verifies both layouts through the compiled binary and `hook claude`.

## 6. The nudge

A denial here is the one case whose remedy is usually "that IS my working directory", so
`ReachReason::ForeignTemp` explains it rather than silently prompting:

> it runs code from `/tmp/downloaded.sh`, a temporary directory that is not this session's
> scratchpad. Temp files can be read and written freely, but code there is treated as FOREIGN (a
> downloaded script lands in the same place), so running it is not auto-approved. If this is a
> working directory you trust, grant it in ~/.config/safe-chains.toml; a scratchpad the harness
> reports for this session is recognized automatically and needs no grant.

Detection is separate from the ordinary overreach check: a temp path is read/write **admitted**, so
the outside-workspace test never fires on it — the denial is specifically about *execution*.

## 7. Other harnesses — open work

`session_id`/`conversation_id` is present in every harness envelope except opencode, and
`HARNESS-BEHAVIORS.md` already treats it as "unforgeable session key". The remaining work per harness
is **not** the mechanism (it is harness-agnostic) but the research question:

> Does this harness stage per-session work in a temp directory, and does that path embed the session
> key?

| harness | session field | scratchpad layout |
|---|---|---|
| Claude | `session_id` | ✅ researched — id is a path component |
| Antigravity | `conversationId` (canonical UUID only; any other string grants nothing) | temp-folder layout is not confirmed |
| Codex, Cursor, Gemini, Qwen, Droid, Grok | present in envelope | ⬜ not yet researched |
| opencode | none | n/a — config grant only |

Wiring one up is: parse its session field into `HookInput.session_id`, confirm the layout embeds it,
add a guard. Where a harness's scratchpad does *not* embed the session key, the fallback is the
config grant plus the §6 nudge — which is why the nudge matters beyond Claude.
