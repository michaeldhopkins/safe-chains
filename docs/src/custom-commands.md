# Custom Commands

safe-chains ships definitions for hundreds of tools. To add an in-house CLI or change how a command is judged, write `[[command]]` entries in either of two files:

- **`~/.config/safe-chains.toml`** applies everywhere.
- **`.safe-chains.toml`**, in a repository or a folder above it, applies to that project once you pin it.

A project's entries can add commands, replace a built-in command's rules (path checks included), or set `deny = true` so that safe-chains never auto-approves a command there. Where your own file and a project's name the same command, yours applies.

## An entry does what it says

An entry that approves a command is the answer for that command, the commands it wraps included. If your entry lets `sudo` take any words, `sudo rm -rf /` and `sudo cat /etc/shadow` are approved, because you wrote that they may be. The built-in rules do not read inside it.

What the shell does around the command is still checked: redirects, variables set in front of it, command substitutions, and the other commands on the line. A `deny` rule still wins, and words an entry does not cover are judged as if the entry were not there.

## Project files must be trusted

A repo's `.safe-chains.toml` sits inside the code safe-chains checks, and whatever edits the repo can edit that file. safe-chains ignores it until you pin the directory in your user config:

```toml
# ~/.config/safe-chains.toml
[[trusted]]
path = "/Users/you/work/acme"
sha256 = "9f2b…"   # shasum -a 256 acme/.safe-chains.toml
```

safe-chains honors the project file only while its contents match `sha256`. A change to the file un-trusts it until you review the change and trust it again.

Home directory level config (`~/.config/safe-chains.toml` and `~/.claude/settings.json`) is trusted without pinning. Be careful granting access to these directories.

Granting trust for a file you edited by hand still means editing `~/.config/safe-chains.toml` yourself. `safe-chains config add`, for a program named by a path inside the project, writes the entry and the pin together, and only after you confirm at a terminal.

## Add a tool safe-chains doesn't know

```toml
# .safe-chains.toml

[[command]]
name = "myco"
description = "MyCo internal CLI"
url = "https://wiki.myco/cli"
bare_flags = ["--help", "--version", "-h", "-v"]

[[command.sub]]
name = "deploy"
level = "SafeWrite"
standalone = ["--help", "--dry-run", "-h"]
valued = ["--env", "--region"]
max_positional = 1

[[command.sub]]
name = "status"
standalone = ["--help", "--watch", "-h", "-w"]
valued = ["--env"]

[[command.sub]]
name = "logs"
standalone = ["--help", "--follow", "-f"]
valued = ["--service", "--since", "--lines"]
```

Once pinned, this approves commands such as `myco --help`, `myco deploy --dry-run staging` and `myco status --env prod`, and nothing outside the listed subcommands and flags:

```console
$ safe-chains --explain "myco deploy --dry-run staging"
safe-chains: auto-approves.
  ✓  myco deploy --dry-run staging
```

The command schema mirrors the built-in definitions in [`commands/SAMPLE.toml`](https://github.com/michaeldhopkins/safe-chains/blob/main/commands/SAMPLE.toml).

## Let safe-chains draft it: `--suggest`

For a command safe-chains doesn't recognize, `--suggest` prints an entry and its pin, and writes neither:

```console
$ safe-chains --suggest "acmedeploy --env prod ./service"
Add this to /Users/you/work/acme/.safe-chains.toml:

[[command]]
name = "acmedeploy"
standalone = ["--env"]
max_positional = 2
level = "SafeWrite"

That file does nothing until you approve it. Add this to ~/.config/safe-chains.toml:

[[trusted]]
path = "/Users/you/work/acme"
sha256 = "51b7f87bf2bcc327adc10baaffac99cdd0ecacedaa7ef686c923e70f34f0f029"

The level defaults to "SafeWrite". Edit it to "SafeRead" (runs code, no artifacts) or "Inert" (read-only) if that fits the tool. The hash above is of /Users/you/work/acme/.safe-chains.toml with exactly the block above added; if you change either, recompute it with `shasum -a 256 /Users/you/work/acme/.safe-chains.toml` and update the pin.
```

It prints three things: a scoped `[[command]]` block — allowing exactly the flags and positional count you ran, nothing more — the path the `.safe-chains.toml` belongs at, and the `[[trusted]]` pin to paste into `~/.config/safe-chains.toml`.

**It writes nothing.** Copy the block into the file yourself, then add the pin. `--suggest` edits neither file, so nothing takes effect until you have done both by hand. For an entry that applies everywhere, `safe-chains config add` writes it into `~/.config/safe-chains.toml` for you (see [Your Rules](rules.md)). For a program named by a path inside the project, `safe-chains config add` writes the project entry and the pin after showing both and asking.

The hash in the pin is for that file with exactly the printed block added. If you change either, recompute it with `shasum -a 256 .safe-chains.toml`.

The generated `level` defaults to `"SafeWrite"`; change it to `"SafeRead"` or `"Inert"` if the tool is lighter. `--suggest` only helps with commands safe-chains doesn't know — for a recognized command that's denied by a flag, subcommand, or path, it says so rather than drafting a bypass.

## A shell script

```toml
# ~/.config/safe-chains.toml

[[command]]
name = "generate-docs.sh"
bare = true
max_positional = 0
```

The entry matches the script run by name or from a system bin folder (`generate-docs.sh`, `/usr/local/bin/generate-docs.sh`). It does not match `./generate-docs.sh` or `bin/generate-docs.sh`.

## Disallow a built-in command for this project

```toml
[[command]]
name = "gh"
deny = true
```

Once pinned, no `gh` command is auto-approved in this project:

```console
$ safe-chains --explain "gh pr list"
safe-chains: did not auto-approve this command. safe-chains approves commands it has researched and has no opinion about the rest.
  ✗  gh pr list

Fix: none from safe-chains config. `gh` is built in, and its rules don't approve this option or subcommand so it goes to the user for approval.
```

You can also set `deny = true` on a single `[[command.sub]]` (or nested `[[command.sub.sub]]`) to keep `mytool` or sibling subcommands approved while `mytool delete` always asks. It wins over approvals in either `~/.config/safe-chains.toml` or `.safe-chains.toml` and over built-in rules for that subcommand:

```toml
[[command]]
name = "mytool"
bare = true

[[command.sub]]
name = "delete"
deny = true
```

## Generate one with an AI

Paste your tool's `--help` output and this prompt into Claude or another LLM:

> Generate a safe-chains custom command definition. Use the schema in <https://github.com/michaeldhopkins/safe-chains/blob/main/commands/SAMPLE.toml>. Output a single TOML block I can paste into `.safe-chains.toml`. Cover read-only and idempotent subcommands; omit destructive ones.

If you paste it into a repo's `.safe-chains.toml`, pin the directory afterward (see [Project files must be trusted](#project-files-must-be-trusted)).

## Skipping custom files: `SAFE_CHAINS_NO_LOCAL`

Set `SAFE_CHAINS_NO_LOCAL=1` to use only the built-in rules, for example to check whether one of yours is changing a result:

```console
$ SAFE_CHAINS_NO_LOCAL=1 safe-chains --explain "ls"
safe-chains: auto-approves.
  ✓  ls
```

Looking for your files can add tens of milliseconds to each command on network mounts (NFS, corporate file shares), on WSL1 with files on the Windows side, or under aggressive antivirus. If you don't use custom rules there, export the variable in your shell init:

```sh
export SAFE_CHAINS_NO_LOCAL=1
```
