# Custom Commands

safe-chains ships definitions for hundreds of tools. To add an in-house CLI or change how a command is judged, write `[[command]]` entries in either of two files:

- **`~/.config/safe-chains.toml`** applies everywhere.
- **`.safe-chains.toml`**, in a repository or a folder above it, applies to that project once you pin it.

A project's entries can add commands safe-chains does not ship, or set `deny = true` so that safe-chains never auto-approves a command there. A project file cannot replace or rename a built-in command; overrides of built-in commands belong in `~/.config/safe-chains.toml`. Where your own file and a project's name the same command, yours applies.

## Project files must be trusted

Anything that can edit your working tree, including a branch you check out, can edit `.safe-chains.toml`. safe-chains ignores the file until `~/.config/safe-chains.toml` pins its folder and its exact contents.

### How to pin it

`safe-chains config list` shows that the file is ignored. `safe-chains trust <folder>` prints the pin and writes nothing:

```console
$ safe-chains config list
~/.config/safe-chains.toml
  command generate-docs.sh: SafeRead

/Users/you/work/acme/.safe-chains.toml (unpinned, so safe-chains ignores it. Run `safe-chains trust /Users/you/work/acme` to get its [[trusted]] pin)

Built in: 1633 commands. `safe-chains --list-commands` lists them.
To remove a rule from ~/.config/safe-chains.toml: safe-chains config remove command NAME, or safe-chains config remove grant PATH.

$ safe-chains trust .
# Add these lines to ~/.config/safe-chains.toml
[[trusted]]
path = "/Users/you/work/acme"
sha256 = "8f229b5689455f4eee3ab72bc20aee22aa68d9f5b813afa1a9bc6be5bd66e7d6"
```

Add those lines to `~/.config/safe-chains.toml`:

```toml
# ~/.config/safe-chains.toml (before)

[[command]]
name = "generate-docs.sh"
bare = true
max_positional = 0
```

```toml
# ~/.config/safe-chains.toml (after)

[[command]]
name = "generate-docs.sh"
bare = true
max_positional = 0

[[trusted]]
path = "/Users/you/work/acme"
sha256 = "8f229b5689455f4eee3ab72bc20aee22aa68d9f5b813afa1a9bc6be5bd66e7d6"
```

The project's rules now apply.

```console
$ safe-chains config list
~/.config/safe-chains.toml
  command generate-docs.sh: SafeRead
  trusted /Users/you/work/acme (its .safe-chains.toml, at the pinned hash)

/Users/you/work/acme/.safe-chains.toml (pinned, so its rules apply here)
  command myco: subcommands deploy, status, logs

Built in: 1633 commands. `safe-chains --list-commands` lists them.
To remove a rule from ~/.config/safe-chains.toml: safe-chains config remove command NAME, or safe-chains config remove grant PATH.
```

safe-chains looks for `.safe-chains.toml` in the current folder (or `--root`) and the folders above it. As a hook, it starts at the project root your agent reports (or `--root`), and reads no project file if there is none. A second clone, a git worktree or a moved folder needs its own pin. The `path` in `[[trusted]]` is the folder's real path, as `safe-chains trust` prints it. A path that goes through a symbolic link does not match.

### What happens after someone edits it

Any edit breaks the pin. safe-chains ignores the file and warns until you review it, run `safe-chains trust <folder>` and replace the old pin:

```console
$ safe-chains "myco deploy --dry-run staging"
Warning: ignoring edited project config `/Users/you/work/acme/.safe-chains.toml` (pin mismatch). Run `safe-chains trust /Users/you/work/acme` and replace its old `[[trusted]]` lines in ~/.config/safe-chains.toml with the new ones.

$ safe-chains config list
~/.config/safe-chains.toml
  command generate-docs.sh: SafeRead
  trusted /Users/you/work/acme (its .safe-chains.toml, at the pinned hash)

/Users/you/work/acme/.safe-chains.toml (edited since pinned, so safe-chains ignores it. Run `safe-chains trust /Users/you/work/acme` to refresh its pin)

Built in: 1633 commands. `safe-chains --list-commands` lists them.
To remove a rule from ~/.config/safe-chains.toml: safe-chains config remove command NAME, or safe-chains config remove grant PATH.

$ safe-chains trust .
# Add these lines to ~/.config/safe-chains.toml
[[trusted]]
path = "/Users/you/work/acme"
sha256 = "a23d5b723f19e967a4cea705756107b2fc5262e6eb9b6ba5c5cb5a546ba9322d"
```

Replace the old `sha256` line in `~/.config/safe-chains.toml` with the new one:

```toml
# ~/.config/safe-chains.toml (before)

[[command]]
name = "generate-docs.sh"
bare = true
max_positional = 0

[[trusted]]
path = "/Users/you/work/acme"
sha256 = "8f229b5689455f4eee3ab72bc20aee22aa68d9f5b813afa1a9bc6be5bd66e7d6"
```

```toml
# ~/.config/safe-chains.toml (after)

[[command]]
name = "generate-docs.sh"
bare = true
max_positional = 0

[[trusted]]
path = "/Users/you/work/acme"
sha256 = "a23d5b723f19e967a4cea705756107b2fc5262e6eb9b6ba5c5cb5a546ba9322d"
```

The project's rules now apply.

A file that was never pinned gets its own warning:

```console
$ safe-chains "myco deploy --dry-run staging"
Warning: ignoring unpinned project config `/Users/you/work/acme/.safe-chains.toml`. Run `safe-chains trust /Users/you/work/acme` and add the lines it prints to ~/.config/safe-chains.toml.
```

If a pinned `.safe-chains.toml` sits higher up, safe-chains uses that one in the meantime.

### Where warnings appear

- **Claude Code**: on approved and unapproved commands.
- **Cursor CLI**: on approved and unapproved commands.
- **Factory Droid**: on approved and unapproved commands.
- **Qwen Code**: not on screen. safe-chains sends the warning, but Qwen Code 0.31.0 writes it only to its debug log. Run `safe-chains config list` in the project to see it.
- **Gemini CLI**: only on approved commands.
- **Codex**: only on commands safe-chains does not approve.
- **Grok CLI**: only on commands safe-chains does not approve.
- **Antigravity CLI**: only on commands safe-chains does not approve.
- **GitHub Copilot CLI**: never.
- **OpenCode**: never. Run `safe-chains config list` in the project to see it.

### What it can never allow

A project file may contain only `[[command]]` entries. Settings such as `level`, `[[grant]]` and `[[trusted]]`, and the `[command.output]`, `[command.sub.output]` and `eval_safe*` keys, belong in `~/.config/safe-chains.toml`. A project file that sets one is ignored even when pinned:

```console
$ safe-chains trust .
safe-chains trust: project config may not set `level`; only `[[command]]` entries are allowed
```

Neither file can lift these limits directly. An entry for `safe-chains`, a privilege-elevation command such as `sudo` or `doas`, or a coding agent such as `claude` or `codex` is ignored, and an entry for a writing command does not approve a write to safe-chains' config or to a coding agent's settings (a broad entry in `~/.config/safe-chains.toml` for a runner such as `env` or `xargs` still approves whatever you let it run). A project file also cannot replace or rename any built-in command, shell, interpreter, or command wrapper, even when pinned; `safe-chains trust` refuses files that try. `handler` and `handler_policy` are only for built-in definitions.

## An entry does what it says

An entry covers the name and aliases written in it, and no other word. For those it replaces the built-in rules: what it lists is approved, and what it leaves out asks.

An entry in `~/.config/safe-chains.toml` for a command that runs others, such as `env` or `xargs`, covers those too. If yours lets `env` take any words, `env rm -rf /` and `env cat /etc/shadow` are approved, because you wrote that they may be.

Three things still apply:

- **A `deny` wins.** With `deny = true` on `rm`, no entry approves a line that could reach `rm`. This applies to an entry for a command that can start another, such as `env`, `xargs` or a tool safe-chains does not know. safe-chains reads the whole command line as text and does not work out what each command would do with it, so `env git rm x` asks too, as does a line holding a glob, a substitution, a variable, a letter-spelling escape, or input from a pipe or a file. A separate simple command that only reads or prints (or `cd` with a target), with no pipe, assignment or redirect, does not make another entry ask over a variable or glob, though blocked names in it still count. `env ls` is still approved. A block looks for the command's name in the line, so it does not catch script files, a name another program's code puts together (such as perl, awk or python), a copy of the program under another name, a shell pattern beside a digit, git's own spelling correction, git's hyphenated programs, or GNU sed's `1erm`. An entry for such a program is your trust in it.
- **A secret file still asks.** An entry for a command does not let that command open a sensitive path: with an entry for `cat` in `~/.config/safe-chains.toml`, `cat ~/.ssh/id_rsa` still asks, and so does `head ~/.aws/credentials` with an entry for `head`. An entry's own `path_gate` applies as well.
- **The rest of the line is judged as before**: a second command, a redirect, a variable set in front, a `$(...)`.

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

If you edit `.safe-chains.toml` afterward, run `safe-chains trust .` to print the updated `[[trusted]]` block. For an entry that applies everywhere, use `safe-chains config add` (see [Your Rules](rules.md)). For a program named by a path inside the project, `safe-chains config add` writes the project entry and the pin after showing both and asking.

`--suggest` only drafts entries for unknown commands. For a recognized command refused by a flag, subcommand, or path, it prints the reason instead.

## A shell script

```toml
# ~/.config/safe-chains.toml

[[command]]
name = "generate-docs.sh"
bare = true
max_positional = 0
```

The entry matches the script run by name or from a system bin folder (`generate-docs.sh`, `/usr/local/bin/generate-docs.sh`). It does not match `./generate-docs.sh` or `bin/generate-docs.sh`: a relative path is its own program and needs an entry with that path as its `name`. An entry `config add` writes for a path inside the project matches that one file.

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

You can also set `deny = true` on a single `[[command.sub]]` (or nested `[[command.sub.sub]]`) to keep `mytool` or sibling subcommands approved while `mytool delete` always asks. It wins over approvals in either `~/.config/safe-chains.toml` or `.safe-chains.toml` and over built-in rules for that subcommand. A flag safe-chains does not list does not hide the subcommand: if the blocked word is anywhere after it, the command asks. So does a command whose subcommand cannot be read, such as one given by a variable, a substitution or a glob. With `git push` denied, `git --version` and `git --help` are approved as before, and `git --help push` asks.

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
