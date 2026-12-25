# Trusted customization

Status: accepted, not yet implemented (2026-06-29). Internal design note — not part of the rendered book.

## Problem

safe-chains' security rests on two things the agent can't change: the hook is wired into the harness config, and the binary's verdict is deterministic. But safe-chains also reads trust-widening config from the **project tree**, which the agent edits as ordinary work:

- `registry/custom.rs` loads `<repo>/.safe-chains.toml` (via `find_repo_custom`, walking up from cwd). This can *redefine a built-in command's safety level* — e.g. mark `curl` Inert — not just add patterns. The sharpest edge.
- `allowlist.rs` reads `permissions.allow` / `approved_commands` from `<repo>/.claude/settings.json` and `settings.local.json`.

So an agent can self-grant approval for any command by writing the file first, then running the command. Latent today only because models don't exploit it.

## Model

Trust is keyed to **home config vs. the project tree**, not to a filename.

- **Home config** (`~/.config/safe-chains.toml`, `~/.claude/settings.json`): trust root. The agent edits it only with the user's permission. Read and honored as-is, never hashed.
- **Project tree** (`<repo>/.safe-chains.toml`): the agent edits the repo freely. Honored only when the directory is pinned in home config *and* the file's hash matches the pin.

The hash is required because, without it, "trust this directory" means "honor whatever its `.safe-chains.toml` ever says" — an agent in an already-trusted repo could rewrite the file. The pin scopes trust to reviewed content.

Trust is granted by hand-editing home config, or by `safe-chains config add` of a program named by a path inside the project, which writes the pin only after a person confirms at a terminal. `safe-chains trust <folder>` prints the pin and writes nothing: an agent can run it, so it must not grant anything.

### Assumption (documented in security.md)

The boundary holds only while home config and the hook registration are outside the agent's no-permission write scope. An agent that can rewrite home config can remove the hook; no allowlist scheme survives that.

## Config schema (home `~/.config/safe-chains.toml`)

```toml
# Set the auto-approve ceiling. Default (no key) is `developer`. Honored ONLY from this
# write-protected user file — never a repo `.safe-chains.toml` (which the agent can write).
level = "network-admin"   # paranoid | reader | developer | local-admin | network-admin | yolo

[[trusted]]
path = "/abs/path/to/repo"
sha256 = "…"   # sha256 of <repo>/.safe-chains.toml; `shasum -a 256`
```

- `path` is an absolute directory path. A `<repo>/.safe-chains.toml` is honored only if `<repo>` (or an ancestor that owns the file) matches a `path`.
- `sha256` is required. Mismatch → the project file is ignored.
- `level` sets the hook's auto-approve ceiling (`configured_hook_ceiling` → `command_verdict_ceilinged`),
  the same seam the CLI `--level` uses. It works in BOTH directions and the tier structure always holds:
  - **RAISE** — `local-admin`/`network-admin`/`yolo` activate the above-the-line model (git push,
    `s3api get-object`, `sudo systemctl`), classified per-level via `admits`. A credential read stays
    yolo-only; the `rm -rf /` corner is refused even at yolo; an unlisted command stays gated (allowlist-only).
  - **LOWER** — `reader` (reads only) / `paranoid` (inert only) tighten below the default; the ceiling
    is applied to BOTH the built-in verdict AND the coverage fallback (so a gated write isn't re-admitted).
  - `editor` is a distinct plan (not a synonym for developer): create/mutate your worktree, but NO
    destroy and NO sibling-project write. Classified per-level via `admits` in both the primary verdict
    and the coverage fallback (which runs under the configured level).
  - An unknown name falls back to the default band (fail-safe — never opens, never over-tightens).
  - The file is write-denied and un-grantable, so an agent cannot change its own ceiling.

## Code changes

1. **`allowlist.rs` (`Matcher::load_with_project_dir`)** — stop reading `<project>/.claude/settings.json` and `settings.local.json`. Read `.claude/settings.json` only from `$HOME`. The harness applies its own project settings directly, so this costs the user nothing.
2. **`registry/custom.rs`** — `find_repo_custom()` still locates `<repo>/.safe-chains.toml`, but `apply_custom` honors it only if its directory is pinned in the user config and the file's sha256 matches. User-level `~/.config/safe-chains.toml` is unchanged (trust root).
3. **Trusted-dir loading** — parse `[[trusted]]` from `~/.config/safe-chains.toml`. Keep it separate from the command-definition parse so the trust list itself can never come from a project file. `TomlFile.command` is defaulted so a user config holding only `[[trusted]]` parses cleanly.

An untrusted or hash-mismatched project file is ignored, and the person is told: the hook attaches a warning where the harness has a field for one, and `config list` shows the file and why. A forgotten pin is the likely cause, and silence would be confusing. A pin names the real folder, so a link left at a pinned path does not carry the pin elsewhere.

## Scoped commits

1. `docs` — the model in `custom-commands.md` / `security.md` and this note.
2. `feat` — stop reading project `.claude/settings.json`; read home only. (behavior change)
3. `feat` — parse `[[trusted]]`; gate `<repo>/.safe-chains.toml` on pin + sha256. (the core fix)

## Tests

- Home `~/.claude/settings.json`: honored, no pin needed; a project `.claude/settings.json` is not read.
- Project `.safe-chains.toml`: ignored unless its dir is pinned **and** sha256 matches.
- Hash mismatch (agent rewrote the file after pinning) → ignored.
- `load_toml` tolerates a config that is only `[[trusted]]`.
- **Adversarial:** a project `.safe-chains.toml` that redefines `curl`/`bash` as Inert is not honored unless pinned + matched — the registry-redefinition vector.

## Deferred

- Signed project allowlists (key the agent lacks) for committed/shared repos. Separate epic; does not change the default.
