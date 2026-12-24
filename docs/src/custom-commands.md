# Custom Commands

safe-chains ships definitions for hundreds of tools. To add an in-house CLI or disallow a built-in command, write a TOML file in one of two places:

- **`~/.config/safe-chains.toml`**: applies everywhere, trusted automatically.
- **`.safe-chains.toml`** in a repo (or any parent directory): applies to that project, once you trust the directory. The `safe-chains` command finds it by walking up from the current directory. The Antigravity hook walks up from the first `workspacePaths` entry in the hook envelope, not from the directory the hook process was started in, and not from the envelope's `cwd` or `args.Cwd`. When several workspace folders are named, only the first one's file counts. When none is named, no project file is read. A named root that is relative, missing, not a folder, or not listable is not used: the hook asks instead of approving the command. A file that is found still applies only when your user config pins that directory and the file's sha256.

When a command is defined in both, a trusted project definition overrides the user-level one.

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

This allows `myco --help`, `myco deploy --dry-run staging`, `myco status --env prod`, and so on. Anything outside the listed flags or subcommands is denied.

The schema mirrors the built-in TOMLs. Every field documented in [`commands/SAMPLE.toml`](https://github.com/michaeldhopkins/safe-chains/blob/main/commands/SAMPLE.toml) works in custom files.

## Let safe-chains draft it: `--suggest`

For a command safe-chains doesn't recognize, `--suggest` shows you the entry it would take. Pass the command you want to support as the argument:

```sh
safe-chains --suggest "acmedeploy --env prod ./service"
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

A relative path is its own program. `./generate-docs.sh` matches an entry named `./generate-docs.sh`, and `bin/generate-docs.sh` matches an entry named `bin/generate-docs.sh`. A bare name matches the program the shell finds.

An entry `config add` writes for a path inside the project matches that file by its canonical path, not every program of the same name.

## Disallow a built-in command for this project

```toml
[[command]]
name = "gh"
deny = true
```

Three lines and `gh` is denied in this project: bare invocation, subcommands, and every flag.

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

Set `SAFE_CHAINS_NO_LOCAL=1` to skip the project-local walk and the user-level lookup. Two reasons:

**Debugging.** If a custom definition might be interfering with a command, run with the bypass to compare against built-in behavior:

```sh
SAFE_CHAINS_NO_LOCAL=1 safe-chains "your command"
```

**Slow filesystems.** Each invocation makes a few `stat()` calls walking up from the current directory. The Antigravity hook starts that walk at the first workspace folder instead of the hook process's directory, and skips it when no folder is named. On a local SSD this is microseconds. On network mounts (NFS, corporate file shares), WSL1 with files on the Windows side, or under aggressive antivirus, each `stat()` can cost tens of milliseconds. If you don't use custom commands and you're on one of those filesystems, export the variable in your shell init:

```sh
export SAFE_CHAINS_NO_LOCAL=1
```

Now safe-chains skips the lookup entirely.
