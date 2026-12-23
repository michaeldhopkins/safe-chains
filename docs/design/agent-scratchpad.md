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

So the harness will not hand us the directory in `-p` or env vars, and `session_id` is the only anchor.

## 3. The mechanism: two rules anchored on the session id

A path is this session's scratchpad, and earns `sandbox-scope`, under either rule:

1. **The session id itself.** A path under a temp root with the session id as a whole path component.
2. **The 12-digit tag, for Claude Code only.** Exactly
   `<temp root>/claude-<uid>/s/<tag>/scratchpad`, that folder or anything below it, where `<uid>` is
   the uid of the safe-chains process and `<tag>` is `%012` of the first 8 big-endian bytes of the
   SHA-256 of the session id, mod 10^12. With no known uid (not Unix) the tag is not recognized. No
   other harness's hook applies this rule. The CLI applies it, as it stands in for Claude Code.

`session_id` arrives in the harness's own envelope, never from the agent's shell. Matching whole
components closes the prefix, suffix and truncation dodges (`<tag>-evil`, `evil-<tag>`, 11 digits).
The temp-root requirement keeps the id or tag from blessing a path outside the scratch area.

**What this does and does not protect against.** Neither the id nor the tag is known before the
session starts, so nothing can be planted ahead of it. Neither is a secret afterwards: both appear in
scratchpad paths, and so can show up in process arguments and logs.

- Rule 1 matches anywhere under a temp root. Another local user who learns the id can create a folder
  of that name under `/tmp` and put a file in it.
- Rule 2 fixes the whole layout and this user's uid. Claude Code creates `claude-<uid>`, `s` and
  `<tag>` mode 0700, owned by the user, so another user cannot write inside the folders that exist.
  safe-chains does not check owner or mode (it is a static classifier), so under a temp root where
  Claude Code has not created `claude-<uid>`, such as `/var/tmp`, another local user who learns the
  tag could create the same layout.

Either way the agent must still be led to run that exact path.

### Threat model and default when unsure

- **Inputs and writers:** `HookInput.session_id` (and CLI `--session-id`) come from the harness JSON envelope (trusted; absent yields `None`). Command path operands come from the evaluated command (untrusted/model-written). Symlinks under `/tmp` or worktrees may be writable or pre-existing and are resolved by `pathctx::place` / `regions::classify_region`, taking the worse role of physical and spelled paths.
- **Rejection of weak inputs:** When `session_id` is absent, shorter than 8 characters, or contains characters outside ASCII `[A-Za-z0-9_-]`, `in_session_scratchpad` returns `false` under both rules.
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
- `PathCtx.session_id` + `pathctx::in_session_scratchpad()` — the two rules of §3. Carried through
  `enter_cwd` so an intra-line `cd` cannot drop recognition mid-chain.
- `pathctx::consumer::enter_claude_harness()` — entered by the Claude hook and the CLI; supplies the
  uid that rule 2 needs.
- `regions::scratchpad_role()` — runs before the region table so the scratchpad is not first
  captured by the generic `/tmp` node; returns `sandbox-scope` for both faces.
- `--session-id` CLI flag — lets the whole path be exercised without a live harness.

Guards (`src/pathctx.rs`): `only_this_sessions_scratchpad_is_recognized` enumerates the spoofing
class (another session's id, substring/prefix/suffix dodges, right-id-wrong-root, anonymous temp) and
the legitimate spellings; `a_missing_or_unusable_session_id_recognizes_nothing` covers the
fail-closed cases; `claude_v21355_hashed_scratchpad_is_recognized_only_in_its_own_layout`
covers random UUIDv4 pairs, both scratchpad layouts, a wrong or unknown uid, paths outside the
layout, the `.git` freeze inside the scratchpad, and the `bash` verdict.
`tests/redirect_overreach_and_scratchpad.rs` checks the same through the compiled binary with
`hook claude`, and that `hook antigravity` never applies the tag.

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
`HARNESS-BEHAVIORS.md` treats it as the session key. The remaining work per harness
is **not** rule 1 of §3 (it is harness-agnostic) but the research question:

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
