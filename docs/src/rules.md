# Your Rules

safe-chains reads rules from three files: `~/.config/safe-chains.toml`, a [pinned `.safe-chains.toml`](custom-commands.md#project-files-must-be-trusted) in the project, and the read approvals in `~/.claude/settings.json` (only when Claude Code runs it). `config` manages `~/.config/safe-chains.toml`.

## What would change a refusal

`--explain` ends with what would change its answer. There are three possibilities:

```console
$ safe-chains --explain "deploytool status --env prod"
safe-chains: did not auto-approve this command. safe-chains approves commands it has researched and has no opinion about the rest.
  ✗  deploytool status --env prod

Fix: add an entry for `deploytool`:
  safe-chains config add 'deploytool status --env prod'
The entry approves the command used the way it is here, with the same subcommand and flags. safe-chains never approves a change to its own config, so a person approves that step.

$ safe-chains --explain "tee ~/notes/today.md"
safe-chains: did not auto-approve this command. safe-chains approves commands it has researched and has no opinion about the rest.
  ✗  tee ~/notes/today.md

Why: it reaches `~/notes/today.md`, outside the working directory `/Users/you/work/acme`. If the agent is running from the wrong directory, relaunch it where you meant to be. To allow it from here, grant that path in ~/.config/safe-chains.toml. https://www.michaeldhopkins.com/docs/safe-chains/how-it-works.html

Fix: grant write access to `~/notes`:
  safe-chains config grant ~/notes --write
safe-chains never approves a change to its own config, so a person approves that step.

$ safe-chains --explain "git push --force"
safe-chains: did not auto-approve this command. safe-chains approves commands it has researched and has no opinion about the rest.
  ✗  git push --force

  resolved profile:
    · transfers repository history to or from a remote (push / pull / sync / clone)
        does                         talks to another system without touching your files
        locus.remote                 one other computer or service, named in the command
        locus.provenance             a remote you set up before
        reversibility                hard to undo; it may take a backup, a rebuild or a reverse operation
        network.direction            connects out to the internet
        network.payload              sends data from this computer
    · deletes remote data with no recovery path (no snapshot / versioning available)
        does                         removes only what it made while running
        locus.remote                 one other computer or service, named in the command
        scale                        a set of things it names
        reversibility                cannot be undone
        network.direction            connects out to the internet

  refused at `developer`, the highest level safe-chains approves:
    talks to another system (allowed: one of: reads or looks / creates / changes)

Fix: none from safe-chains config. `git` is built in, and its rules don't approve this option or subcommand so it goes to the user for approval.
```

1. **Add an entry**, when safe-chains has no entry for the command.
2. **Grant a path**, when a command safe-chains knows reached a folder outside the places it approves by default. The grant is offered only if it would get the command approved.
3. **Nothing**, when a built-in rule refused an option, a subcommand or a protected path. A person approves the command each time it runs.

When a hook refuses a command, its message says that `--explain` will tell you which of these applies.

## Listing the rules

`safe-chains config list` prints each rule under the file it came from, marks built-in overrides with `(replaces built-in)`, and says whether each project `.safe-chains.toml` it finds is pinned, unpinned or edited:

```console
$ safe-chains config list
~/.config/safe-chains.toml
  command cat (replaces built-in): SafeRead
  command deploytool: subcommands status
  grant ~/notes: write
  trusted /Users/you/work/acme (its .safe-chains.toml, at the pinned hash)

/Users/you/work/acme/.safe-chains.toml (pinned, so its rules apply here)
  command myco: subcommands deploy, status, logs

Built in: 1633 commands. `safe-chains --list-commands` lists them.
To remove a rule from ~/.config/safe-chains.toml: safe-chains config remove command NAME, or safe-chains config remove grant PATH.
```

## Changing them

```console
$ safe-chains config add "deploytool status --env prod"
Added to ~/.config/safe-chains.toml:

[[command]]
name = "deploytool"

[[command.sub]]
name = "status"
standalone = ["--env"]
max_positional = 1
level = "SafeWrite"

It approves `deploytool status` with the flag --env and one other argument of any value.
safe-chains approves it from the next command on.
To undo it: safe-chains config remove command deploytool

$ safe-chains config grant ~/notes --write
Granted write access to `~/notes` in ~/.config/safe-chains.toml. It applies from the next command on. Anywhere it does not cover still asks.
To undo it: safe-chains config remove grant ~/notes

$ safe-chains config remove command deploytool
Removed the entry for `deploytool` from ~/.config/safe-chains.toml. safe-chains stops approving it from the next command on.

$ safe-chains config remove grant ~/notes
Removed the grant on `~/notes` from ~/.config/safe-chains.toml. It stops applying from the next command on.
```

`config add` writes an entry for a command safe-chains has no entry for. The entry covers the command used the way you wrote it: the same subcommand and flags, and up to as many other arguments. `deploytool status --env prod` approves `deploytool status --env staging`, but not `deploytool destroy`. `--level paranoid`, `reader`, `editor` or `developer` sets how much the command may do. The older names `inert`, `safe-read` and `safe-write` still work, and the default is `developer`.

A program written as a path inside this project, such as `bin/dev`, is written into the project's `.safe-chains.toml`, together with the pin in `~/.config/safe-chains.toml` that trusts that file. safe-chains shows both and asks before writing. With no terminal it writes neither and prints the command to run. The entry matches that file alone. If the project already has a `.safe-chains.toml` that is not pinned in `~/.config/safe-chains.toml`, `config add` writes nothing: read the file, then run `safe-chains trust` with the project folder.

`config grant` adds a `[[grant]]` with `--read`, `--write`, or both. Granting a path that already has a grant adds to it.

Each change keeps the rest of the file as it was, comments included, and takes effect from the next command.

## What they refuse

These commands will not:

- replace a built-in command's rules, or add an entry for a privilege-elevation command, a shell, an interpreter, a command wrapper, or a command that runs an AI coding agent (including path, case, and versioned spellings such as `python3.12` or `bash5`);
- grant a credential store such as `~/.ssh`, safe-chains' own config, the files that decide who may log in, or a device;
- grant a place whose contents run later without anyone asking: a coding agent's settings, a shell or login startup file, `~/.gitconfig`, a launch agent folder, or a folder on PATH, or a folder above one of those;
- grant `/`, your home folder, or a path with a wildcard;
- add an entry for a program named by a path outside this project, or for a command whose subcommand comes after a flag, since either would approve more than you wrote;
- write a file safe-chains could not load.

A grant on a credential store can still be written into `~/.config/safe-chains.toml` by hand.

## Nobody approves themselves

safe-chains does not auto-approve `config add`, `config remove`, `config grant` or `mcp` (unless you wrote a broad entry in `~/.config/safe-chains.toml` for a runner such as `env` or `xargs` that lets it run anything). An agent that runs one gets your harness's normal approval prompt, or a refusal on a harness that blocks. `config list` and `trust` write nothing, so both are approved like other reads.
