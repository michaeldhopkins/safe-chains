# Configuration

safe-chains integrates with multiple agentic CLI coding tools. List the supported targets with:

```bash
safe-chains --list-tools
```

Install for a specific tool:

```bash
safe-chains --setup                   # default: Claude Code
safe-chains --setup --tool=codex      # Codex (OpenAI)
safe-chains --setup --auto-detect     # install for every detected tool
```

## Claude Code

Run `safe-chains --setup` (or `--setup --tool=claude`) to automatically configure the hook in `~/.claude/settings.json`. The matcher covers both `Bash` and `Monitor` shell commands; running `--setup` again updates an existing `Bash` matcher in place. Or manually add:

```json
"hooks": {
  "PreToolUse": [
    {
      "matcher": "Bash|Monitor",
      "hooks": [
        {
          "type": "command",
          "command": "safe-chains"
        }
      ]
    }
  ]
}
```

Restart your Claude Code sessions to activate the hook. Updating the `safe-chains` binary takes effect immediately.

## Cleaning up approved commands

Once safe-chains is active, most of your existing `Bash(...)` approved commands in `~/.claude/settings.json` and `.claude/settings.local.json` are redundant. safe-chains already handles them with stricter, flag-level validation.

More importantly, broad patterns can weaken your security. A pattern like `Bash(bash *)` will approve `bash -c "rm -rf /"`, because Claude Code matches the pattern before safe-chains gets a chance to recursively validate the inner command.

For in-house CLIs and other commands safe-chains doesn't ship a definition for, [Custom Commands](custom-commands.md) are an alternative to broad `Bash(...)` approvals: same flag-level validation as built-ins.

Review your approved commands and remove any that safe-chains covers. A good prompt for this:

```
Find every .claude folder on my system: ~/.claude, any .claude
folders at the top of my projects directory, and .claude folders
inside individual repos. For each settings.json and
settings.local.json, check every Bash(...) pattern against
safe-chains (run `safe-chains "command"` to test). Flag overly
broad patterns like Bash(bash *) or Bash(sh *) that bypass
safe-chains' recursive validation. Present me with a suggested
list of changes for each file before making any edits.
```

Or, to clear out all approved Bash commands from every Claude settings file at once:

```bash
find ~/.claude ~/projects -maxdepth 4 -name 'settings*.json' -path '*/.claude/*' | while read f; do
  jq '
    if .approved_commands then .approved_commands |= map(select(startswith("Bash(") | not)) else . end |
    if .permissions.allow then .permissions.allow |= map(select(startswith("Bash(") | not)) else . end
  ' "$f" > "$f.tmp" && mv "$f.tmp" "$f" && echo "Cleaned $f"
done
```

This removes every `Bash(...)` entry but leaves non-Bash permissions (WebFetch, Edit, etc.) untouched.

## Codex (OpenAI)

Run `safe-chains --setup --tool=codex` to write `~/.codex/hooks.json` with safe-chains on two hook events. Running it again after an upgrade adds whichever entry is missing. Or manually add to `~/.codex/hooks.json`:

```json
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Bash",
        "hooks": [
          {
            "type": "command",
            "command": "safe-chains hook codex"
          }
        ]
      }
    ],
    "PermissionRequest": [
      {
        "matcher": "Bash",
        "hooks": [
          {
            "type": "command",
            "command": "safe-chains hook codex"
          }
        ]
      }
    ]
  }
}
```

The two events do different jobs:

- **`PreToolUse`** runs before every shell command. A command safe-chains recognizes as safe runs as usual; any other command is refused, because inside Codex's sandbox it would otherwise run without a prompt, and the sandbox still allows reading files anywhere on the machine.
- **`PermissionRequest`** runs only when Codex is about to ask you to approve a command: one that needs to run outside the sandbox or reach the network, or, under the `untrusted` approval policy, one Codex does not already trust. safe-chains approves a command it recognizes as safe, and leaves every other command to Codex's own approval prompt.

Codex 0.166 and later tell the hook which folder a command will run in, and the model chooses it. safe-chains always takes the project folder from where the hook itself runs, never from the folder the command names. A command in a folder inside the project is judged there like any other. A command in a folder outside it is judged with no project folder. From Codex 0.175, a shell `PreToolUse` can mark the command as running on another machine. The folder in that event is this machine's, so safe-chains leaves the command's folder unknown and does not approve against local files or paths on this machine; a deletion or other write that depends on the folder is refused before it runs. `PermissionRequest` does not carry that mark. When the command runs in the project folder itself, and with older Codex, `PermissionRequest` judges each write by how much it depends on that folder, at one of three levels:

- **`developer`** (the default) approves what you would approve in a project: a write to an ordinary relative path (`echo x > notes.md`, `mkdir -p build`), a tool's own build output and edits (`cargo build`, `cargo fmt`, `git commit -am x`) and running the project's code (`cargo run`). It leaves to Codex's prompt any deletion, move or link of a relative path (`rm -rf build`), any path that climbs out of the directory (`../x`), and any name that means something wherever it lands: a dotfile, a git hook, a key file or a startup folder (`.zshrc`, `.git/hooks/pre-commit`, `authorized_keys`, `Library/LaunchAgents`).
- **`reads`** approves only commands that read. Every write goes to Codex's prompt.
- **`workspace`** treats the directory as the project: it also approves relative deletions and writes into a neighbouring project (`../lib/x`). It never approves a sensitive name either.

See [Safety Levels](safety-levels.md#when-the-hook-cannot-see-the-folder) if you want a level besides developer.

A command approved through `PermissionRequest` runs outside the sandbox. That includes commands that run the project's own code, such as `cargo test`, and commands that read from the network, such as `curl -s https://example.com` or `git fetch`, which can carry anything the agent has already read to the address it names. If you want the sandbox to hold for those, leave the `PermissionRequest` entry out.

`PermissionRequest` needs Codex 0.122.0 or later. Older versions ignore that entry and keep using `PreToolUse`.

Codex runs a new or changed hook only after you have trusted it. After installing, open `/hooks` in Codex, review the safe-chains entries and trust them. Until then Codex skips them without saying so.

Hooks are on by default from Codex 0.124.0. On older versions add this to `~/.codex/config.toml`:

```toml
[features]
codex_hooks = true
```

If `~/.codex/config.toml` has `hooks = false` (or `codex_hooks = false`) under `[features]`, remove it.

Restart your Codex sessions after the first install. Updating the `safe-chains` binary takes effect immediately.

## Cursor CLI

Cursor exposes a dedicated `beforeShellExecution` event that fires only on shell calls, cleaner than a generic pre-tool hook. Run `safe-chains --setup --tool=cursor` to install. The config goes to `~/.cursor/hooks.json`:

```json
{
  "version": 1,
  "hooks": {
    "beforeShellExecution": [
      {
        "command": "safe-chains hook cursor",
        "timeout": 30,
        "failClosed": true
      }
    ]
  }
}
```

Cursor runs a command when its hook fails, unless the entry says `"failClosed": true`. Setup writes it. If your entry lacks it, setup says so and leaves your file as it is. safe-chains answers within about ten seconds, and a command it cannot check in that time is not approved.

Cursor tells the hook which folder a command runs in only when the model sets `working_directory` on its Shell tool, and its shell keeps the folder from one command to the next. With no folder named, relative reads, searches, and writes with `cat`, `head`, `base64`, `grep`, `rg`, `tar`, `cp`, redirects, `touch`, `mkdir`, `cargo build`, and `git` (`status`, `log`, `diff`, `commit`) are not approved, while listing names (`ls`, `find`) still is. When that is why a command is refused and no boundary applies, the refusal says to set `working_directory`.

What Cursor does with a hook's answer was last checked in its CLI (`cursor-agent` 2026.12.23) on 2026-12-25, non-interactively, with a project-level hooks file and a stand-in hook that gave each answer. A `deny` stopped the command. With `failClosed`, an empty answer or exit code 1 stopped it too; without it, both let the command run. An `ask` did not stop the command under `--force`. Not tested on this version: whether an `allow` skips Cursor's own prompt (it did not in 2026.07.16), what Cursor does when the hook times out, and the Cursor IDE.

## Grok CLI (xAI)

Run `safe-chains --setup --tool=grok` to write `~/.grok/hooks/safe-chains.json`. Grok's shell tool is `run_terminal_command`, matched by `Bash`. Manual config:

```json
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Bash",
        "hooks": [
          {
            "type": "command",
            "command": "safe-chains hook grok",
            "timeout": 10,
            "failClosed": true
          }
        ]
      }
    ]
  }
}
```

A Grok hook can only *block* a command — an allowing hook "declines to deny" rather than granting it, so safe-chains vetoes commands it doesn't recognize and leaves safe ones to Grok's own approval flow (same as Cursor and Codex).

**One extra setup step.** Grok auto-loads your `~/.claude/settings.json` hooks for Claude compatibility. If safe-chains is also installed for Claude Code, Grok will *additionally* run the Claude hook on every command — it can't read Grok's request format, so it does nothing (harmless, but noisy). Silence it by adding to `~/.grok/config.toml`:

```toml
[compat.claude]
hooks = false
```

## Antigravity CLI (`agy`)

Run `safe-chains --setup --tool=antigravity` to write `~/.gemini/config/hooks.json`. Antigravity matches its shell tool by the name `run_command`. Manual config:

```json
{
  "PreToolUse": [
    {
      "matcher": "run_command",
      "hooks": [
        {
          "type": "command",
          "command": "safe-chains hook antigravity"
        }
      ]
    }
  ]
}
```

> **Note:** Google sunset the Gemini CLI on June 18, 2026 and directs users to the Antigravity CLI (`agy`).

## Qwen Code

Run `safe-chains --setup --tool=qwen` to write `~/.qwen/settings.json`. Qwen mirrors Claude Code's hook envelope verbatim. Manual config:

```json
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "^run_shell_command$",
        "hooks": [
          {
            "type": "command",
            "command": "safe-chains hook qwen",
            "timeout": 60
          }
        ]
      }
    ]
  }
}
```

## Factory Droid

Run `safe-chains --setup --tool=droid` to write `~/.factory/settings.json`. Droid's bash tool is named `Execute` (not `Bash`), and Droid requires absolute paths for hook commands, so the installer resolves the safe-chains binary's absolute path at install time. Manual config (substitute the absolute path of your `safe-chains` binary):

```json
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Execute",
        "hooks": [
          {
            "type": "command",
            "command": "/usr/local/bin/safe-chains hook droid",
            "timeout": 60
          }
        ]
      }
    ]
  }
}
```

## GitHub Copilot CLI

Copilot's hook config lives in `~/.copilot/hooks/*.json` (user-global, files merge). Run `safe-chains --setup --tool=copilot` to write `~/.copilot/hooks/safe-chains.json`. Copilot's quirks: the response is a flat object (no `hookSpecificOutput` wrapper), the script-path field is `bash` (not `command`), and `toolArgs` arrives on stdin as a JSON object (older builds sent a JSON-encoded string, and safe-chains reads both). Manual config (substitute absolute path):

```json
{
  "version": 1,
  "hooks": {
    "preToolUse": [
      {
        "type": "command",
        "bash": "/usr/local/bin/safe-chains hook copilot",
        "comment": "safe-chains: validate every Bash tool call before it runs.",
        "timeoutSec": 60
      }
    ]
  }
}
```

As of v1.0.71, Copilot honors both `permissionDecision: "allow"` and `"deny"`. Copilot's hook names no project root, so a [pinned](custom-commands.md#project-files-must-be-trusted) `.safe-chains.toml` applies only when the hook command passes `--root`.

## OpenCode

Run `safe-chains --setup --tool=opencode`. It installs a plugin under `$OPENCODE_CONFIG_DIR/plugins/safe-chains.js` when `OPENCODE_CONFIG_DIR` is set, otherwise under `$XDG_CONFIG_HOME/opencode/plugins/` or `~/.config/opencode/plugins/safe-chains.js`. Setup skips installation if `OPENCODE_CONFIG_DIR` or `XDG_CONFIG_HOME` is relative, or if `$OPENCODE_CONFIG` or OpenCode's config disables `safe-chains`. Running it again updates the plugin unless you have edited it. This needs OpenCode 2.

Approved shell commands run without a prompt, and anything else asks. `opencode run` can't ask, so it refuses them. With `--auto`, OpenCode approves them itself. Scheduled runs skip the plugin's pre-tool hook, so they rely on OpenCode's own rules instead.

Shell and edit calls also ask if a session has moved to another folder, or if safe-chains can't confirm the folder it started in, for example after a service restart.

Edits through OpenCode's file and worktree tools ask wherever a shell command writing the same file would. They also ask for `opencode.json`, `opencode.jsonc`, `.opencode/`, OpenCode's config folder, `$OPENCODE_CONFIG`, `.safe-chains.toml`, `~/.config/safe-chains.toml` and the `safe-chains` program, including through links and other spellings of those names.

A repository can ship its own `opencode.json` or `.opencode/plugins/`. OpenCode loads those first, and they can disable safe-chains. Check them before you open a repository you don't trust.

To remove the plugin, delete its file.
