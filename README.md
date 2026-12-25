# `safe-chains`

safe-chains approves safe shell commands so an agent doesn't ask you each time. It runs as a hook for Claude Code, Codex, Cursor, Copilot, Grok, Antigravity, Qwen Code, Factory Droid and OpenCode, as an MCP server, or from the command line. In some of these, Cursor among them, its hook is useful for blocking a command rather than for approving one without a prompt.

It knows more than 1,600 commands and checks each subcommand, flag and file path: `git log` is approved and `git push` is not. Commands joined by `&&`, `|` or `;` are checked one by one, and so are the bodies of `for`, `while` and `if`. Add your own commands in `~/.config/safe-chains.toml`.

[Documentation and supported command reference](https://www.michaeldhopkins.com/docs/safe-chains/)

## Install

```bash
brew install michaeldhopkins/tap/safe-chains
```

Or `cargo install safe-chains`, or download a binary from [GitHub Releases](https://github.com/michaeldhopkins/safe-chains/releases/latest).

## Configure

```bash
safe-chains --setup
```

This adds the Claude Code pre-hook to `~/.claude/settings.json`. Restart Claude Code to activate. See the [documentation](https://www.michaeldhopkins.com/docs/safe-chains/configuration.html) for manual setup.

## Usage

With the hook configured, safe-chains runs automatically. No interaction needed. Safe commands are approved. What happens to the rest depends on the tool: Claude Code asks you as usual, while Cursor is told to block it.

As a CLI tool:

```bash
safe-chains "ls -la | head -5"    # exit 0 = safe
safe-chains "rm -rf /"            # exit 1 = unsafe
```

Use `--level` to set a threshold; only commands at or below it auto-approve. The levels, from
most locked down to most open, are `paranoid` (barely reads), `reader` (reads, but never a credential),
`editor` (edits it, no delete/run/network), `developer` (the everyday dev default, runs your
project, deletes your own files), the two admin flavors `local-admin` (runs this machine) and
`network-admin` (operates your remotes), and `yolo` (no limits except `rm -rf /`). Default:
`developer`.

```bash
safe-chains --level paranoid "cargo test"   # exit 1 (reads the tree, above paranoid)
safe-chains --level reader "cargo test"     # exit 0
```

The legacy names `inert` / `safe-read` / `safe-write` still work. They map to
`paranoid` / `reader` / `developer` and print a one-line notice.

## Custom commands

Drop a `.safe-chains.toml` in your repo (or `~/.config/safe-chains.toml` for all projects) to add tools safe-chains doesn't know about, or to lock down a built-in command. See the [Custom Commands docs](https://www.michaeldhopkins.com/docs/safe-chains/custom-commands.html).

## Changing your rules

`safe-chains --explain "<command>"` ends with what would get a refused command approved: an entry for the command, a grant on a folder, or nothing, because a built-in rule refused it. The `config` commands make those changes to `~/.config/safe-chains.toml` and list every rule with the file it came from:

```bash
safe-chains config list
safe-chains config add "deploytool status --env prod"
safe-chains config grant ~/notes --write
safe-chains config remove grant ~/notes
```

safe-chains never auto-approves its own config changes, so a person approves each one. See [Your Rules](https://www.michaeldhopkins.com/docs/safe-chains/rules.html).

## MCP server

`safe-chains mcp` offers the same checks and changes as MCP tools, for agents and models that call tools rather than run commands. Do not let a client approve its editing tools without asking you. See [MCP Server](https://www.michaeldhopkins.com/docs/safe-chains/mcp.html).

## Development

Add `--log` to the hook command to record what safe-chains didn't approve, and why, as JSON Lines in `~/.local/state/safe-chains/log.jsonl`. `--log-everything` records approvals too. Off by default; the file holds commands verbatim, credentials included. See the [Logging docs](https://www.michaeldhopkins.com/docs/safe-chains/logging.html).

## Contributing

Found a safe command safe-chains should support? [Submit an issue.](https://github.com/michaeldhopkins/safe-chains/issues/new?template=command-request.yml)

See the [documentation](https://www.michaeldhopkins.com/docs/safe-chains/contributing.html) for how to add commands.

---

Copyright 2026 Michael Hopkins
