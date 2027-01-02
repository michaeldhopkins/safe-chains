# A second workspace of the same repository

Status: proposed (2027-01-01). Nothing here is built.

## 1. The problem

Git worktrees and jj workspaces give one repository several working folders. An agent that starts in
one and runs `jj -R ../other log` or `git -C ../other status` is asked about it, because the folder
is outside the project. The refusal exists for a good reason: git and jj run programs that a
repository's settings name (`core.fsmonitor`, `diff.external`, `ui.diff-formatter`, `ui.pager`), so
opening an unknown repository can run a stranger's code.

A second workspace of the project's own repository is different. It reads the settings the project
already has. Opening it runs nothing that `jj log` in the project would not run.

Today the only way to say so is a grant on the folder, which also allows writes there.

## 2. The rule

A folder counts as the project's own repository when **every setting the tool would read there comes
from the repository the project itself uses**, and **that repository's own records name the folder**.

The folder's word is never enough. Measured with git 2 and jj 0.48.0 in a throwaway lab:

| Folder | What ran |
|---|---|
| A worktree git made, with a stray config file beside `.git` | nothing planted |
| `.git` is a whole repository with its own `core.fsmonitor` | the planted program |
| `.git` points at a made-up admin folder whose `commondir` is the project, with a `config.worktree` | the planted program |
| A jj workspace of the project, with `workspace-config.toml` placed in its `.jj` | jj took the planted settings |
| The same, with `workspace-config-id` copied from another workspace | jj took that workspace's settings |

The third row is why "its shared repository is ours" is not a proof. The fourth and fifth are why a
genuine jj workspace still has to be checked for settings of its own.

## 3. Who can write what

| Input | Who can write it | Used as |
|---|---|---|
| The other folder's `.git`, `.jj/repo`, `.jj/workspace-config*` | anyone who made the folder | a claim to check |
| The project's `.git/worktrees/<id>/` and `.jj/repo/workspace_store/index` | git and jj; safe-chains freezes `.git` and `.jj` against an agent's writes | the proof |
| The command line | the agent | which folder to check |

## 4. The decision

One function: `same_repository(tool, folder) -> Proven | NotProven`. Every place that asks whether a
repository folder is the project's calls it, and nothing else reads these files. Today that is
`lands_outside_the_project` for git and its jj counterpart. A test drives every spelling that names a
folder (`-C`, `--git-dir`, `--work-tree`, `-R`, `--repository`, `cd`) through it.

**git.** All of these hold:

1. `<folder>/.git` is a regular file, not a link, holding one `gitdir:` line.
2. That path, resolved, is a direct child of `worktrees/` in the project's own common git folder.
3. The `gitdir` file there resolves to `<folder>/.git`.
4. The `commondir` file there resolves to the project's common git folder.

**jj.** All of these hold:

1. `<folder>/.jj/repo` is a regular file whose path resolves to the project's own `.jj/repo`.
2. `<folder>/.jj` holds nothing named `workspace-config*`.
3. The project's `workspace_store/index` lists the folder. The entry is parsed and its path
   resolved and compared whole. Searching the file's bytes for the name is not a proof.

The project's own repository is found the same way when the session starts in a second workspace, so
it works from the main folder to a workspace, back, and between two workspaces.

Each tool is proven from its own records. A git proof says nothing about jj's settings.

**When unsure, not proven.** A missing, unreadable, oversized or oddly shaped file, a store type other
than `simple_workspace_store`, an unknown folder or a remote target all give today's answer. Nothing
is refused that is approved today.

## 5. What a proof allows

Only commands that already count as reads of a repository: `log`, `diff`, `status`, `show`, `blame`
and the like, with the same flags that are approved in the project. Options that bring settings
(`-c`, `--config`, `--config-file`) and ones that name a program keep their own rules.

**jj needs one more condition.** Every plain jj command, `jj log` included, first saves a snapshot of the
working folder, which writes to that workspace's `.jj` and adds an operation to the shared repository.
In another workspace that records files someone else may be halfway through changing. So a proven jj
workspace is approved for reads only with `--ignore-working-copy`. Without it the command is not approved,
and the note names that flag as the fix.

It does not allow writes, commits, fetches, builds or deletes in the other workspace, does not make
it a root, and does not change how its files are judged. Another agent may be working there.

## 6. Cost

Measured on an M-series Mac against a repository with more than 1,000 listed workspaces (an 80 KB list):

| Step | Middle | Slowest 1% |
|---|---|---|
| git proof | 16 µs | 25 µs |
| jj proof, reading the whole list | 101 µs | 122 µs |
| The whole hook today | 14.5 ms | |

The timing searched the list for the name. Parsing it is still to be measured. Nothing is read unless a
git or jj command names a folder outside the project, so every other command costs the same as now.
The pointer checks run first and the list last. An answer is kept for the rest of the process, per
tool and folder. A test counts file reads: none for a command inside the project.

## 7. Questions for the security reviews

1. A time gap: the files could change between the check and the run. Anyone who can rewrite a listed
   workspace's `.jj` can already do that to a granted folder. Is that equal, or worse?
2. Can one line write the pointer and then use it? Writes to `.git` and `.jj` are frozen at any depth.
   Needs a test for each spelling, `cp`, `mv`, `ln` and `tar` included.
3. A workspace is deleted, and a different folder later appears at the same path while the list still
   names it. Steps 1 and 2 of each proof must be enough there.
4. A nested repository inside the other workspace (a submodule with its own `.git` folder). Does a read
   of the outer one open it, and is that any different from one inside the project?
5. Case and Unicode spellings of one folder. Compare resolved paths only.

## 8. Build order

1. Two wrong messages, which ship alone:
   - The advice for these folders says no grant can cover them. One can.
   - From a session folder that is not beside other projects, a plain
     `jj -R <workspace> log` is called a boundary that nothing can lift, and the reader is told to stop.
     A read and write grant on the folder approves it. The snapshot's write to `.jj` is judged as a write
     to a protected place, and the boundary check then misses the grant.
2. The git proof, with every row of the table in section 2 as a test that fails first.
3. The jj proof, with a small bounded reader for the list and a fuzz target for it.
4. Two independent security reviews of 2 and 3, then a release.
