# Version Control

### `fossil`
<p class="cmd-url"><a href="https://fossil-scm.org/home/help">https://fossil-scm.org/home/help</a></p>

- **branch current**: Flags: --help, -h
- **branch info**: Flags: --help, --repository, -R, -h. Valued: --repository, -R
- **branch list**: Flags: --all, --closed, --help, --repository, --verbose, -a, -c, -h, -r, -v. Valued: --repository, -R
- **cat**: Flags: --help, --repository, -R, -h, -r. Valued: --repository, -R, -r. Positional args accepted
- **diff**: Flags: --brief, --checkin, --context, --diff-binary, --exclude, --from, --help, --ignore-all-space, --ignore-blank-lines, --ignore-case, --ignore-eol-ws, --ignore-space-at-eol, --ignore-trailing-cr, --internal, --invert, --no-dir-prefix, --numstat, --quiet, --repository, --show-summary, --side-by-side, --strip-trailing-cr, --strip-trailing-lf, --strip-trailing-spaces, --strip-trailing-whitespace, --tk, --to, --unified, --verbose, --versions, --web, -N, -R, -W, -Z, -b, -c, -h, -i, -q, -r, -u, -v, -w, -y, -z. Valued: --against, --diff-binary, --exec-abs-paths, --exec-rel-paths, --from, --internal, --repository, --strip-trailing-spaces, --strip-trailing-whitespace, --to, --unified, -N, -R, -W, -c, -r, -y. Positional args accepted
- **extras**: Flags: --abs-paths, --case-sensitive, --dotfiles, --header, --help, --ignore, --repository, --rel-paths, -R, -h. Valued: --ignore, --repository, -R
- **finfo**: Flags: --help, --limit, --no-graph, --offset, --print, --repository, --show-id, --showid, --status, --type, --width, -R, -h, -l, -p, -w. Valued: --branch, --limit, --repository, --type, --width, -R, -l, -w. Positional args accepted
- **help**: Positional args accepted
- **info**: Flags: --comment-format, --help, --repository, --verbose, -R, -h, -v. Valued: --repository, -R. Positional args accepted
- **ls**: Flags: --age, --help, --repository, --type, --verbose, -R, -h, -l, -r, -v. Valued: --repository, --type, -R, -r. Positional args accepted
- **search**: Flags: --help, -h, --all, --checkin, --documentation, --forum, --ticket, --unindexed, --wiki. Valued: --limit, -n. Positional args accepted
- **status**: Flags: --all, --changed, --differ, --dotfiles, --header, --help, --ifchanged, --limit, --repository, --verbose, -R, -a, -c, -d, -h, -v. Valued: --repository, -R
- **tag find**: Flags: --help, -h. Valued: --repository, --type, -R
- **tag list**: Flags: --all, --inverse, --help, --raw, --repository, -R, -a, -h, -i. Valued: --limit, --prefix, --repository, -R
- **timeline**: Flags: --brief, --full, --help, --limit, --no-graph, --repository, --showfiles, --verbose, -W, -R, -b, -h, -l, -n, -v, -w. Valued: --after, --before, --children, --limit, --repository, --type, --width, -R, -W, -c, -l, -n, -t, -w. Positional args accepted
- **version**: Flags: --help, --verbose, -h, -v
- **whatis**: Flags: --help, --repository, --type, --verbose, -R, -h, -v. Valued: --repository, --type, -R. Positional args accepted
- Allowed standalone flags: --help, --version, -h, -v

### `git`
<p class="cmd-url"><a href="https://git-scm.com/docs">https://git-scm.com/docs</a></p>

- **add**
- **blame**: Flags: --color-by-age, --color-lines, --help, --incremental, --line-porcelain, --minimal, --porcelain, --progress, --root, --show-email, --show-name, --show-number, --show-stats, -b, -c, -e, -f, -h, -k, -l, -n, -p, -s, -t, -w. Valued: --abbrev, --contents, --date, --ignore-rev, --ignore-revs-file, -C, -L, -M, -S
- **branch**: Flags: --all, --help, --ignore-case, --list, --no-abbrev, --no-color, --no-column, --omit-empty, --remotes, --show-current, --verbose, -a, -h, -i, -l, -r, -v, -vv. Valued: --abbrev, --color, --column, --contains, --format, --merged, --no-contains, --no-merged, --points-at, --sort
- **cat-file**: Flags: --batch-all-objects, --buffer, --filters, --follow-symlinks, --help, --mailmap, --textconv, --unordered, --use-mailmap, -Z, -e, -h, -p, -s, -t. Valued: --batch, --batch-check, --batch-command, --filter, --path
- **check-ignore**: Flags: --help, --no-index, --non-matching, --quiet, --stdin, --verbose, -h, -n, -q, -v, -z
- **cliff** (requires --no-exec): Flags: --bumped-version, --current, --help, --latest, --no-exec, --offline, --topo-order, --unreleased, --use-branch-tags, --verbose, --version, -V, -h, -l, -u, -v, --bump. Valued: --body, --config, --count-tags, --exclude-path, --from-context, --ignore-tags, --include-path, --repository, --skip-commit, --skip-tags, --sort, --strip, --tag, --tag-pattern, --with-commit, --with-tag-message, --workdir, -b, -c, -r, -s, -t, -w, --bump
- **commit**
- **config**: Allows reading non-credential configuration keys (`--get`, `--get-all`, `get`, never by pattern), or listing `.gitmodules` via `-f .gitmodules --list` / `--blob *:.gitmodules --list`, with scope and display flags (`--local`, `--global`, `--system`, `--worktree`, `--name-only`, `--show-origin`, `--show-scope`, `--show-names`, `-z`, `--null`, `--no-includes`, `--help`, `-h`) in any order.
- **count-objects**: Flags: --help, --human-readable, --verbose, -H, -h, -v
- **describe**: Flags: --all, --always, --contains, --debug, --exact-match, --first-parent, --help, --long, --tags, -h. Valued: --abbrev, --broken, --candidates, --dirty, --exclude, --match
- **diff**: Flags: --cached, --cc, --check, --color-words, --combined-all-paths, --compact-summary, --cumulative, --dirstat-by-file, --exit-code, --find-copies, --find-copies-harder, --find-renames, --first-parent, --follow, --full-index, --help, --histogram, --ignore-all-space, --ignore-blank-lines, --ignore-cr-at-eol, --ignore-space-at-eol, --ignore-space-change, --ignore-submodules, --merge-base, --minimal, --name-only, --name-status, --no-color, --no-ext-diff, --no-index, --no-patch, --no-prefix, --no-renames, --no-textconv, --numstat, --ours, --patch, --patch-with-raw, --patch-with-stat, --patience, --pickaxe-all, --quiet, --raw, --shortstat, --staged, --stat, --summary, --text, --textconv, --theirs, -B, -C, -M, -R, -a, -b, -h, -p, -q, -u, -w, -z, --abbrev, --color, --color-moved, --dirstat, --relative, --submodule, --unified, --word-diff, -U. Valued: --diff-algorithm, --diff-filter, --diff-merges, --dst-prefix, --inter-hunk-context, --line-prefix, --output-indicator-new, --output-indicator-old, --src-prefix, --stat-count, --stat-graph-width, --stat-name-width, --stat-width, --word-diff-regex, -G, -O, -S, --abbrev, --color, --color-moved, --dirstat, --relative, --submodule, --unified, --word-diff, -U
- **diff-tree**: Flags: --cc, --combined-all-paths, --find-copies-harder, --full-index, --help, --ignore-all-space, --ignore-space-at-eol, --ignore-space-change, --merge-base, --minimal, --name-only, --name-status, --no-commit-id, --no-ext-diff, --no-patch, --no-renames, --numstat, --patch, --patch-with-raw, --patch-with-stat, --pickaxe-all, --raw, --root, --shortstat, --stat, --stdin, --summary, --text, -B, -C, -M, -R, -a, -c, -h, -m, -p, -r, -s, -t, -u, -v, -z. Valued: --abbrev, --diff-algorithm, --diff-filter, --pretty, -O, -S
- **fetch**: Flags: --all, --append, --atomic, --dry-run, --force, --help, --ipv4, --ipv6, --keep, --multiple, --negotiate-only, --no-auto-gc, --no-auto-maintenance, --no-show-forced-updates, --no-tags, --no-write-fetch-head, --porcelain, --prefetch, --progress, --prune, --prune-tags, --quiet, --refetch, --set-upstream, --show-forced-updates, --stdin, --tags, --unshallow, --update-head-ok, --update-shallow, --verbose, --write-commit-graph, --write-fetch-head, -4, -6, -P, -a, -f, -h, -k, -m, -n, -p, -q, -t, -u, -v. Valued: --deepen, --depth, --filter, --jobs, --negotiation-tip, --recurse-submodules, --refmap, --server-option, --shallow-exclude, --shallow-since, -j, -o
- **for-each-ref**: Flags: --help, --ignore-case, --include-root-refs, --omit-empty, --perl, --python, --shell, --stdin, --tcl, -h, -p, -s. Valued: --color, --contains, --count, --exclude, --format, --merged, --no-contains, --no-merged, --points-at, --sort
- **fsck**: Flags: --cache, --connectivity-only, --dangling, --full, --help, --name-objects, --no-cache, --no-connectivity-only, --no-dangling, --no-full, --no-lost-found, --no-name-objects, --no-progress, --no-references, --no-reflogs, --no-root, --no-strict, --no-tags, --no-unreachable, --no-verbose, --progress, --references, --reflogs, --root, --strict, --tags, --unreachable, --verbose, -h, -v
- **grep**: Flags: --all-match, --and, --basic-regexp, --break, --cached, --column, --count, --exclude-standard, --extended-regexp, --files-with-matches, --files-without-match, --fixed-strings, --full-name, --function-context, --heading, --help, --ignore-case, --index, --invert-match, --line-number, --name-only, --no-color, --null, --only-matching, --perl-regexp, --quiet, --recurse-submodules, --recursive, --show-function, --text, --textconv, --untracked, --word-regexp, -E, -F, -G, -H, -I, -L, -P, -W, -a, -c, -h, -i, -l, -n, -o, -p, -q, -r, -v, -w, -z. Valued: --after-context, --before-context, --color, --context, --file, --max-count, --max-depth, --threads, -A, -B, -C, -e, -f, -m
- **help**: Flags: --aliases, --all, --config, --developer-interfaces, --external-commands, --guides, --help, --no-aliases, --no-external-commands, --no-verbose, --user-interfaces, --verbose, -a, -c, -g, -h, -v
- **init**: Flags: --bare, --help, --quiet, -h, -q. Valued: -b, --initial-branch, --object-format, --ref-format
- **log**: Flags: --abbrev-commit, --all, --ancestry-path, --author-date-order, --bisect, --boundary, --branches, --cherry, --cherry-mark, --cherry-pick, --children, --clear-decorations, --compact-summary, --cumulative, --date-order, --dense, --do-walk, --early-output, --first-parent, --follow, --full-diff, --full-history, --graph, --help, --ignore-missing, --invert-grep, --left-only, --left-right, --log-size, --mailmap, --merges, --minimal, --name-only, --name-status, --no-abbrev-commit, --no-color, --no-decorate, --no-expand-tabs, --no-ext-diff, --no-merges, --no-notes, --no-patch, --no-prefix, --no-renames, --no-walk, --numstat, --oneline, --parents, --patch, --patch-with-raw, --patch-with-stat, --patience, --pickaxe-all, --pickaxe-regex, --raw, --reflog, --regexp-ignore-case, --relative-date, --remotes, --reverse, --shortstat, --show-linear-break, --show-notes, --show-pulls, --show-signature, --simplify-by-decoration, --simplify-merges, --source, --sparse, --stat, --stdin, --summary, --tags, --text, --topo-order, --use-mailmap, -0, -1, -2, -3, -4, -5, -6, -7, -8, -9, -h, -i, -p, -q, -s, -u. Valued: --abbrev, --after, --author, --before, --color, --committer, --date, --decorate, --decorate-refs, --decorate-refs-exclude, --diff-algorithm, --diff-filter, --diff-merges, --encoding, --exclude, --format, --glob, --grep, --max-count, --max-parents, --min-parents, --pretty, --since, --skip, --until, -G, -L, -S, -n
- **ls-files**: Flags: --cached, --debug, --deduplicate, --deleted, --directory, --empty-directory, --eol, --error-unmatch, --exclude-standard, --full-name, --help, --ignored, --killed, --modified, --no-empty-directory, --others, --recurse-submodules, --resolve-undo, --sparse, --stage, --unmerged, -c, -d, -f, -h, -i, -k, -m, -o, -r, -s, -t, -u, -v, -z. Valued: --abbrev, --exclude, --exclude-from, --exclude-per-directory, --format, --with-tree, -X, -x
- **ls-remote**: Flags: --branches, --exit-code, --get-url, --help, --quiet, --refs, --symref, --tags, -b, -h, -q, -t. Valued: --server-option, --sort, -o
- **ls-tree**: Flags: --full-name, --full-tree, --help, --long, --name-only, --name-status, --object-only, -d, -h, -l, -r, -t, -z. Valued: --abbrev, --format
- **merge**
- **merge-base**: Flags: --all, --fork-point, --help, --independent, --is-ancestor, --octopus, -a, -h
- **merge-tree**: Flags: --allow-unrelated-histories, --help, --messages, --name-only, --quiet, --stdin, --trivial-merge, --write-tree, -h, -z. Valued: --merge-base, -X
- **mv**
- **name-rev**: Flags: --all, --always, --annotate-stdin, --help, --name-only, --tags, --undefined, -h. Valued: --exclude, --refs
- **notes --help**
- **notes -h**
- **notes list**
- **notes show**
- **pull**: Flags: --all, --allow-unrelated-histories, --append, --autostash, --commit, --compact-summary, --dry-run, --edit, --ff, --ff-only, --force, --help, --ipv4, --ipv6, --keep, --no-autostash, --no-commit, --no-edit, --no-ff, --no-gpg-sign, --no-log, --no-rebase, --no-recurse-submodules, --no-show-forced-updates, --no-signoff, --no-squash, --no-stat, --no-tags, --no-verify, --no-verify-signatures, --progress, --prune, --quiet, --set-upstream, --show-forced-updates, --signoff, --squash, --stat, --tags, --verbose, --verify, --verify-signatures, -4, -6, -a, -e, -f, -h, -k, -n, -p, -q, -t, -v. Valued: --cleanup, --depth, --deepen, --filter, --gpg-sign, --jobs, --log, --rebase, --recurse-submodules, --refmap, --server-option, --shallow-exclude, --shallow-since, --strategy, --strategy-option, -S, -X, -j, -o, -r, -s
- **push**
- **rebase**
- **reflog**: Flags: --abbrev-commit, --all, --ancestry-path, --author-date-order, --bisect, --boundary, --branches, --cherry, --cherry-mark, --cherry-pick, --children, --clear-decorations, --compact-summary, --cumulative, --date-order, --dense, --do-walk, --early-output, --first-parent, --follow, --full-diff, --full-history, --graph, --help, --ignore-missing, --invert-grep, --left-only, --left-right, --log-size, --mailmap, --merges, --minimal, --name-only, --name-status, --no-abbrev-commit, --no-color, --no-decorate, --no-expand-tabs, --no-ext-diff, --no-merges, --no-notes, --no-patch, --no-prefix, --no-renames, --no-walk, --numstat, --oneline, --parents, --patch, --patch-with-raw, --patch-with-stat, --patience, --pickaxe-all, --pickaxe-regex, --raw, --reflog, --regexp-ignore-case, --relative-date, --remotes, --reverse, --shortstat, --show-linear-break, --show-notes, --show-pulls, --show-signature, --simplify-by-decoration, --simplify-merges, --source, --sparse, --stat, --stdin, --summary, --tags, --text, --topo-order, --use-mailmap, -0, -1, -2, -3, -4, -5, -6, -7, -8, -9, -h, -i, -p, -q, -s, -u. Valued: --abbrev, --after, --author, --before, --color, --committer, --date, --decorate, --decorate-refs, --decorate-refs-exclude, --diff-algorithm, --diff-filter, --diff-merges, --encoding, --exclude, --format, --glob, --grep, --max-count, --max-parents, --min-parents, --pretty, --since, --skip, --until, -G, -L, -S, -n
- **remote get-url**: Flags: --push, --all, -h, --help
- **remote show**: Flags: -n, -h, --help
- **remote**: Flags: -v, --verbose, -h, --help
- **rev-parse**: Flags: --absolute-git-dir, --all, --branches, --end-of-options, --exclude-hidden=fetch, --exclude-hidden=receive, --exclude-hidden=uploadpack, --flags, --git-common-dir, --git-dir, --git-path, --help, --is-bare-repository, --is-inside-git-dir, --is-inside-work-tree, --is-shallow-repository, --local-env-vars, --no-flags, --no-revs, --not, --output-object-format=sha1, --output-object-format=sha256, --output-object-format=storage, --path-format=absolute, --path-format=relative, --quiet, --remotes, --revs-only, --shared-index-path, --show-cdup, --show-object-format, --show-object-format=compat, --show-object-format=input, --show-object-format=output, --show-object-format=storage, --show-prefix, --show-ref-format, --show-superproject-working-tree, --show-toplevel, --sq, --sq-quote, --symbolic, --symbolic-full-name, --tags, --verify, -h, -q. Valued: --abbrev-ref, --after, --before, --default, --disambiguate, --exclude, --glob, --prefix, --resolve-git-dir, --short, --since, --until. Positional args accepted
- **shortlog**: Flags: --committer, --email, --help, --numbered, --summary, -c, -e, -h, -n, -s. Valued: --format, --group
- **show**: Flags: --abbrev-commit, --cc, --color-words, --combined-all-paths, --compact-summary, --cumulative, --expand-tabs, --find-copies, --find-renames, --full-index, --help, --histogram, --ignore-all-space, --ignore-blank-lines, --ignore-space-at-eol, --ignore-space-change, --mailmap, --minimal, --name-only, --name-status, --no-color, --no-ext-diff, --no-notes, --no-patch, --no-prefix, --no-renames, --no-textconv, --numstat, --oneline, --patch, --patch-with-raw, --patch-with-stat, --patience, --pickaxe-all, --pickaxe-regex, --raw, --shortstat, --show-notes, --show-signature, --source, --stat, --summary, --text, --textconv, --use-mailmap, -h, -p, -q, -s, -u, -w. Valued: --abbrev, --color, --color-moved, --decorate, --decorate-refs, --decorate-refs-exclude, --diff-algorithm, --diff-filter, --diff-merges, --encoding, --format, --notes, --pretty, --stat-count, --stat-graph-width, --stat-name-width, --submodule, --word-diff, --word-diff-regex, -G, -O, -S
- **stash --help**: Positional args accepted
- **stash -h**: Positional args accepted
- **stash list**: Flags: --abbrev-commit, --compact-summary, --graph, --help, --name-only, --name-status, --no-color, --no-ext-diff, --no-patch, --no-textconv, --numstat, --oneline, --patch, --raw, --relative-date, --reverse, --shortstat, --stat, --summary, -0, -1, -2, -3, -4, -5, -6, -7, -8, -9, -h, -p, -q, -s, -u, -w. Valued: --abbrev, --color, --date, --format, --max-count, --pretty, -n
- **stash show**: Flags: --color-words, --compact-summary, --help, --ignore-all-space, --ignore-blank-lines, --ignore-space-at-eol, --ignore-space-change, --include-untracked, --minimal, --name-only, --name-status, --no-color, --no-ext-diff, --no-patch, --no-textconv, --numstat, --only-untracked, --patch, --raw, --shortstat, --stat, --summary, -h, -p, -q, -s, -u, -w. Valued: --abbrev, --color, --color-moved, --diff-algorithm, --diff-filter, --unified, --word-diff, --word-diff-regex, -U
- **status**: Flags: --ahead-behind, --branch, --help, --ignore-submodules, --long, --no-ahead-behind, --no-renames, --null, --renames, --short, --show-stash, --verbose, -b, -h, -s, -v, -z. Valued: --column, --find-renames, --ignored, --porcelain, --untracked-files, -M, -u
- **switch**
- **symbolic-ref**: Flags: --help, --no-recurse, --quiet, --recurse, --short, -h, -q
- **tag**: Flags: --help, --list, --no-color, --no-column, --verify, -h, -l, -v. Valued: --color, --column, --contains, --format, --merged, --no-contains, --no-merged, --points-at, --sort, -n
- **verify-commit**: Flags: --help, --raw, --verbose, -h, -v
- **verify-tag**: Flags: --help, --raw, --verbose, -h, -v. Valued: --format
- **worktree --help**
- **worktree -h**
- **worktree add**: Flags: --checkout, --detach, --help, --lock, --no-checkout, --no-guess-remote, --quiet, -d, -h, -q. Valued: --reason, -b
- **worktree list**: Flags: --porcelain, --verbose, -v, -z
- Allowed standalone flags: --help, --version, -V, -h

**Examples:**

- `git diff src/x.rs`
- `git diff main`
- `git diff main..feature`
- `git diff HEAD~3 -- src/`
- `git diff --name-only`
- `git -c diff.mnemonicPrefix=false -c diff.noprefix=false diff main -- src/x.rs`
- `git diff -S /etc/passwd`
- `git diff -G /etc/passwd`
- `git diff -O orderfile`
- `git grep -f patterns.txt`
- `git commit -F msg.txt`
- `git blame --contents edited.rs edited.rs`
- `git config -f .gitmodules --list`
- `git config --get --local user.name`
- `git fsck --unreachable --no-reflogs`
- `git init -b main .scratch/vcs/git-main`
- `git -C .scratch/explore/plain init -q`
- `git worktree add -b topic .scratch/wt HEAD`
- `git worktree add --detach .scratch/wt origin/main`
- `git add --pathspec-from-file=paths.txt`
- `git grep --file=patterns.txt -n`
- `git -C sub diff src/x.rs`
- `git cliff --bump --no-exec`

### `git-cliff`
<p class="cmd-url"><a href="https://git-cliff.org/">https://git-cliff.org/</a></p>

- Requires --no-exec.
- Allowed standalone flags: --bumped-version, --current, --help, --latest, --no-exec, --offline, --topo-order, --unreleased, --use-branch-tags, --verbose, --version, -V, -h, -l, -u, -v, --bump
- Allowed valued flags: --body, --config, --count-tags, --exclude-path, --from-context, --ignore-tags, --include-path, --repository, --skip-commit, --skip-tags, --sort, --strip, --tag, --tag-pattern, --with-commit, --with-tag-message, --workdir, -b, -c, -r, -s, -t, -w, --bump
- Bare invocation allowed

**Examples:**

- `git-cliff --bump --no-exec`
- `git-cliff --bump major --no-exec`
- `git-cliff --no-exec --config ./cliff.toml`
- `git-cliff --no-exec -r . -w .`

### `git-lfs`
<p class="cmd-url"><a href="https://git-lfs.com/">https://git-lfs.com/</a></p>

- **env**: Flags: --help, -h
- **locks**: Flags: --help, --json, --local, --verify, -h, -l, -v. Valued: --id, --limit, --path
- **ls-files**: Flags: --all, --deleted, --help, --long, --name-only, --size, -a, -d, -h, -l, -n, -s. Valued: --include, --exclude, -I, -X
- **status**: Flags: --help, --json, --porcelain, -h
- **version**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h

### `hg`
<p class="cmd-url"><a href="https://www.mercurial-scm.org/doc/hg.1.html">https://www.mercurial-scm.org/doc/hg.1.html</a></p>

- **annotate**: Flags: --changeset, --date, --file, --follow, --help, --ignore-all-space, --ignore-blank-lines, --ignore-space-change, --ignore-space-at-eol, --line-number, --no-binary, --no-follow, --number, --quiet, --text, --user, --verbose, -B, -Z, -a, -b, -c, -d, -f, -h, -l, -n, -q, -u, -v, -w, --debug, --hidden, --noninteractive, --time, --traceback, -y. Valued: --exclude, --include, --rev, --skip, -I, -X, -r, --color, --encoding, --encodingmode, --pager, --template, -T
- **blame**: Flags: --changeset, --date, --file, --follow, --help, --ignore-all-space, --ignore-blank-lines, --ignore-space-change, --ignore-space-at-eol, --line-number, --no-binary, --no-follow, --number, --quiet, --text, --user, --verbose, -B, -Z, -a, -b, -c, -d, -f, -h, -l, -n, -q, -u, -v, -w, --debug, --hidden, --noninteractive, --time, --traceback, -y. Valued: --exclude, --include, --rev, --skip, -I, -X, -r, --color, --encoding, --encodingmode, --pager, --template, -T
- **bm**: Flags: --active, --all, --delete, --force, --help, --inactive, --rename, -B, -d, -f, -h, -i, -l, -m, --debug, --hidden, --noninteractive, --quiet, --time, --traceback, --verbose, -q, -v, -y. Valued: --rev, -r, --color, --encoding, --encodingmode, --pager, --template, -T
- **bookmark**: Flags: --active, --all, --delete, --force, --help, --inactive, --rename, -B, -d, -f, -h, -i, -l, -m, --debug, --hidden, --noninteractive, --quiet, --time, --traceback, --verbose, -q, -v, -y. Valued: --rev, -r, --color, --encoding, --encodingmode, --pager, --template, -T
- **bookmarks**: Flags: --active, --all, --delete, --force, --help, --inactive, --rename, -B, -d, -f, -h, -i, -l, -m, --debug, --hidden, --noninteractive, --quiet, --time, --traceback, --verbose, -q, -v, -y. Valued: --rev, -r, --color, --encoding, --encodingmode, --pager, --template, -T
- **branch**: Flags: --clean, --force, --help, -C, -f, -h, --debug, --hidden, --noninteractive, --quiet, --time, --traceback, --verbose, -q, -v, -y. Valued: --color, --encoding, --encodingmode, --pager
- **branches**: Flags: --active, --closed, --help, -a, -c, -h, --debug, --hidden, --noninteractive, --quiet, --time, --traceback, --verbose, -q, -v, -y. Valued: --rev, --style, --template, -T, -r, --color, --encoding, --encodingmode, --pager
- **cat**: Flags: --decode, --help, -h, --debug, --hidden, --noninteractive, --quiet, --time, --traceback, --verbose, -q, -v, -y. Valued: --exclude, --include, --output, --rev, --template, -I, -T, -X, -o, -r, --color, --encoding, --encodingmode, --pager
- **config**: Flags: --debug, --global, --help, --local, --non-shared, --quiet, --user, -h, -q, --hidden, --noninteractive, --time, --traceback, --verbose, -v, -y, --untrusted, -u. Valued: --source, -T, --template, --color, --encoding, --encodingmode, --pager
- **diff**: Flags: --change, --git, --ignore-all-space, --ignore-blank-lines, --ignore-space-change, --ignore-space-at-eol, --ignore-changes, --mar, --no-binary, --no-dates, --noprefix, --nodates, --patch, --reverse, --show-function, --stat, --text, --unified, --word-diff, -B, -Z, -a, -b, -c, -g, -h, -p, -r, -w, --debug, --hidden, --noninteractive, --quiet, --time, --traceback, --verbose, -q, -v, -y, --binary, --subrepos, -S. Valued: --change, --exclude, --include, --rev, --root, --unified, -I, -U, -X, -c, -r, --color, --encoding, --encodingmode, --pager
- **files**: Flags: --help, --print0, --quiet, --verbose, -0, -h, -q, -v, --debug, --hidden, --noninteractive, --time, --traceback, -y, --subrepos, -S. Valued: --exclude, --include, --rev, -I, -T, -X, -r, --color, --encoding, --encodingmode, --pager
- **grep**: Flags: --all, --all-files, --diff, --files-with-matches, --ignore-case, --help, --line-number, --print0, --rev, -0, -a, -d, -h, -i, -l, -n, -r, --debug, --hidden, --noninteractive, --quiet, --time, --traceback, --verbose, -q, -v, -y, --follow, -f, --user, -u. Valued: --exclude, --include, --rev, -I, -X, -r, --color, --encoding, --encodingmode, --pager, --template, -T
- **heads**: Flags: --active, --closed, --help, -a, -c, -h, --debug, --hidden, --noninteractive, --quiet, --time, --traceback, --verbose, -q, -v, -y. Valued: --rev, --style, --template, -T, -r, --color, --encoding, --encodingmode, --pager
- **help**: Flags: --command, --extension, --help, --keyword, -c, -e, -h, -k, --debug, --hidden, --noninteractive, --quiet, --time, --traceback, --verbose, -q, -v, -y. Valued: --system, -s, --color, --encoding, --encodingmode, --pager
- **id**: Flags: --branch, --bookmarks, --debug, --help, --id, --num, --tags, -B, -b, -h, -i, -n, -r, -t, --hidden, --noninteractive, --quiet, --time, --traceback, --verbose, -q, -v, -y. Valued: --rev, -r, --color, --encoding, --encodingmode, --pager, --template, -T
- **identify**: Flags: --branch, --bookmarks, --debug, --help, --id, --num, --tags, -B, -b, -h, -i, -n, -r, -t, --hidden, --noninteractive, --quiet, --time, --traceback, --verbose, -q, -v, -y. Valued: --rev, -r, --color, --encoding, --encodingmode, --pager, --template, -T
- **log**: Flags: --copies, --debug, --follow, --follow-first, --git, --graph, --hidden, --help, --no-merges, --patch, --quiet, --removed, --reverse, --stat, --verbose, -G, -M, -c, -f, -g, -h, -p, -q, -v, -y, --noninteractive, --time, --traceback, --only-merges, -m, -C. Valued: --branch, --date, --exclude, --include, --keyword, --limit, --prune, --rev, --style, --template, --user, -T, -X, -d, -k, -l, -r, -u, --color, --encoding, --encodingmode, --pager, --line-range, -I, -L, -P, -b
- **manifest**: Flags: --all, --debug, --help, -h, --hidden, --noninteractive, --quiet, --time, --traceback, --verbose, -q, -v, -y. Valued: --rev, -r, --color, --encoding, --encodingmode, --pager, --template, -T
- **parents**: Flags: --help, -h, --debug, --hidden, --noninteractive, --quiet, --time, --traceback, --verbose, -q, -v, -y. Valued: --rev, --style, --template, -T, -r, --color, --encoding, --encodingmode, --pager
- **paths**: Flags: --help, --quiet, --verbose, -q, -v, --debug, --hidden, --noninteractive, --time, --traceback, -y. Valued: --color, --encoding, --encodingmode, --pager, --template, -T
- **showconfig**: Flags: --debug, --global, --help, --local, --non-shared, --quiet, --user, -h, -q, --hidden, --noninteractive, --time, --traceback, --verbose, -v, -y, --untrusted, -u. Valued: --source, -T, --template, --color, --encoding, --encodingmode, --pager
- **st**: Flags: --all, --added, --clean, --copies, --deleted, --ignored, --modified, --no-status, --print0, --quiet, --removed, --unknown, -0, -A, -C, -a, -c, -d, -h, -i, -m, -n, -q, -u, --debug, --hidden, --noninteractive, --time, --traceback, --verbose, -v, -y, --subrepos, -S, -r. Valued: --change, --exclude, --include, --rev, --template, --terse, -I, -T, -X, -t, --color, --encoding, --encodingmode, --pager
- **status**: Flags: --all, --added, --clean, --copies, --deleted, --ignored, --modified, --no-status, --print0, --quiet, --removed, --unknown, -0, -A, -C, -a, -c, -d, -h, -i, -m, -n, -q, -u, --debug, --hidden, --noninteractive, --time, --traceback, --verbose, -v, -y, --subrepos, -S, -r. Valued: --change, --exclude, --include, --rev, --template, --terse, -I, -T, -X, -t, --color, --encoding, --encodingmode, --pager
- **sum**: Flags: --help, -h, --debug, --hidden, --noninteractive, --quiet, --time, --traceback, --verbose, -q, -v, -y. Valued: --color, --encoding, --encodingmode, --pager
- **summary**: Flags: --help, -h, --debug, --hidden, --noninteractive, --quiet, --time, --traceback, --verbose, -q, -v, -y. Valued: --color, --encoding, --encodingmode, --pager
- **tags**: Flags: --debug, --help, --quiet, --verbose, -h, -q, -v, --hidden, --noninteractive, --time, --traceback, -y. Valued: --color, --encoding, --encodingmode, --pager, --template, -T
- **tip**: Flags: --help, --patch, -h, -p, --debug, --hidden, --noninteractive, --quiet, --time, --traceback, --verbose, -q, -v, -y. Valued: --style, --template, -T, --color, --encoding, --encodingmode, --pager
- **verify**: Flags: --help, -h, --debug, --hidden, --noninteractive, --quiet, --time, --traceback, --verbose, -q, -v, -y. Valued: --color, --encoding, --encodingmode, --pager
- **version**: Flags: --help, -h, --debug, --hidden, --noninteractive, --quiet, --time, --traceback, --verbose, -q, -v, -y. Valued: -T, --template, --color, --encoding, --encodingmode, --pager
- Allowed standalone flags: --help, --version, -h, -v

**Examples:**

- `hg log`
- `hg status`
- `hg st`
- `hg summary`
- `hg sum`
- `hg id`
- `hg identify`
- `hg blame foo.py`
- `hg annotate foo.py`
- `hg bookmarks`
- `hg bm`
- `hg config`
- `hg showconfig`
- `hg cat -o ./extracted-%s foo.py`

### `jj`
<p class="cmd-url"><a href="https://docs.jj-vcs.dev/latest/cli-reference/">https://docs.jj-vcs.dev/latest/cli-reference/</a></p>

- **abandon**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, --restore-descendants, --retain-bookmarks, -h. Valued: --at-op, --at-operation, --color, --repository, -r, -R
- **absorb**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --from, --into, --repository, --to, -f, -R, -t
- **backout**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --destination, --insert-after, --insert-before, --repository, --revisions, -A, -B, -d, -r, -R
- **bookmark create**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --repository, --revision, --to, -r, -R
- **bookmark delete**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --repository, -R
- **bookmark forget**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --include-remotes, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --repository, -R
- **bookmark list**: Flags: --all, --all-remotes, --conflicted, --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, --tracked, -a, -c, -h, -t. Valued: --at-op, --at-operation, --color, --remote, --repository, --revision, --revisions, --sort, --template, -r, -R, -T
- **bookmark move**: Flags: --allow-backwards, --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -B, -h. Valued: --at-op, --at-operation, --color, --from, --repository, --to, -f, -R, -t
- **bookmark rename**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --overwrite-existing, --quiet, -h. Valued: --at-op, --at-operation, --color, --repository, -R
- **bookmark set**: Flags: --allow-backwards, --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -B, -h. Valued: --at-op, --at-operation, --color, --repository, --revision, --to, -r, -R
- **bookmark track**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --remote, --repository, -R
- **bookmark untrack**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --remote, --repository, -R
- **bookmark**: Flags: --debug, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, --verbose. Valued: --at-op, --at-operation, --color, --repository, -R
- **cat**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --repository, --revision, -r, -R
- **commit** (requires --message, -m): Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --message, --repository, -m, -R
- **config get**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --repository, -R
- **config list**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --include-defaults, --include-overridden, --no-pager, --quiet, --repo, --user, --workspace, -h. Valued: --at-op, --at-operation, --color, --repository, --template, -R, -T
- **config path**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, --repo, --user, --workspace, -h. Valued: --at-op, --at-operation, --color, --repository, -R
- **config**: Flags: --debug, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, --verbose. Valued: --at-op, --at-operation, --color, --repository, -R
- **describe** (requires --message, --stdin, -m): Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, --stdin, -h. Valued: --at-op, --at-operation, --color, --message, --repository, -m, -r, -R
- **diff**: Flags: --color-words, --debug, --git, --help, --ignore-all-space, --ignore-immutable, --ignore-space-change, --ignore-working-copy, --name-only, --no-pager, --quiet, --stat, --summary, --types, -b, -h, -s, -w. Valued: --at-op, --at-operation, --color, --context, --from, --repository, --revision, --revisions, --template, --to, -f, -r, -R, -t, -T
- **duplicate**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --after, --at-op, --at-operation, --before, --color, --destination, --insert-after, --insert-before, --onto, --repository, -A, -B, -d, -o, -r, -R
- **edit**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --repository, -r, -R
- **file list**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --repository, --revision, --template, -r, -R, -T
- **file show**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --repository, --revision, --template, -r, -R, -T
- **file**: Flags: --debug, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, --verbose. Valued: --at-op, --at-operation, --color, --repository, -R
- **git fetch**: Flags: --all-remotes, --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, --tracked, -h. Valued: --at-op, --at-operation, --branch, --color, --remote, --repository, --tag, -b, -R, -t
- **git import**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --repository, -R
- **git init**: Flags: --colocate, --debug, --help, --ignore-immutable, --ignore-working-copy, --no-colocate, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --object-hash, --repository, -R
- **git remote list**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --repository, -R
- **git remote**: Flags: --debug, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, --verbose. Valued: --at-op, --at-operation, --color, --repository, -R
- **git**: Flags: --debug, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, --verbose. Valued: --at-op, --at-operation, --color, --repository, -R
- **help**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --keyword, --repository, -k, -R
- **log**: Flags: --color-words, --count, --debug, --git, --help, --ignore-all-space, --ignore-immutable, --ignore-space-change, --ignore-working-copy, --name-only, --no-graph, --no-pager, --patch, --quiet, --reversed, --stat, --summary, --types, -G, -h, -p, -s. Valued: --at-op, --at-operation, --color, --context, --limit, --repository, --revision, --revisions, --template, -n, -r, -R, -T
- **new**: Flags: --debug, --edit, --help, --ignore-immutable, --ignore-working-copy, --no-edit, --no-pager, --quiet, -h. Valued: --after, --at-op, --at-operation, --before, --color, --insert-after, --insert-before, --message, --repository, -A, -B, -d, -m, -o, -r, -R
- **op log**: Flags: --color-words, --debug, --git, --help, --ignore-all-space, --ignore-immutable, --ignore-space-change, --ignore-working-copy, --name-only, --no-graph, --no-pager, --op-diff, --patch, --quiet, --reversed, --stat, --summary, --types, -d, -G, -h, -p, -s. Valued: --at-op, --at-operation, --color, --context, --limit, --repository, --show-changes-in, --template, -n, -R, -T
- **op show**: Flags: --color-words, --debug, --git, --help, --ignore-all-space, --ignore-immutable, --ignore-space-change, --ignore-working-copy, --name-only, --no-graph, --no-op-diff, --no-pager, --patch, --quiet, --stat, --summary, --types, -G, -h, -p, -s. Valued: --at-op, --at-operation, --color, --context, --repository, --show-changes-in, --template, -R, -T
- **op**: Flags: --debug, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, --verbose. Valued: --at-op, --at-operation, --color, --repository, -R
- **parallelize**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --repository, -r, -R
- **rebase**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --keep-divergent, --no-pager, --quiet, --simplify-parents, --skip-emptied, -h. Valued: --after, --at-op, --at-operation, --before, --branch, --color, --destination, --insert-after, --insert-before, --onto, --repository, --revision, --revisions, --source, -A, -b, -B, -d, -o, -r, -R, -s
- **resolve** (requires --list, -l): Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --list, --no-pager, --quiet, -h, -l. Valued: --at-op, --at-operation, --color, --repository, --revision, -r, -R
- **restore**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, --restore-descendants, -h. Valued: --at-op, --at-operation, --changes-in, --color, --from, --into, --repository, --to, -c, -f, -R, -t
- **root**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --repository, -R
- **show**: Flags: --color-words, --debug, --git, --help, --ignore-all-space, --ignore-immutable, --ignore-space-change, --ignore-working-copy, --name-only, --no-pager, --no-patch, --quiet, --reversed, --stat, --summary, --types, -b, -h, -s, -w. Valued: --at-op, --at-operation, --color, --context, --repository, --template, -r, -R, -T
- **simplify-parents**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --repository, --revision, --revisions, --source, -r, -R, -s
- **split** (requires --message, -m): Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --parallel, --quiet, -h, -p. Valued: --after, --at-op, --at-operation, --before, --color, --destination, --insert-after, --insert-before, --message, --onto, --repository, --revision, -A, -B, -d, -m, -o, -r, -R. At least 1 positional argument
- **squash** (requires --message, --use-destination-message, -m, -u): Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --keep-emptied, --no-pager, --quiet, --use-destination-message, -h, -k, -u. Valued: --after, --at-op, --at-operation, --before, --color, --destination, --from, --insert-after, --insert-before, --into, --message, --onto, --repository, --revision, --to, -A, -B, -d, -f, -m, -o, -r, -R, -t
- **st**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --repository, -R
- **status**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --repository, -R
- **tag list**: Flags: --all-remotes, --conflicted, --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, --tracked, -a, -c, -h, -t. Valued: --at-op, --at-operation, --color, --remote, --repository, --revision, --sort, --template, -r, -R, -T
- **tag**: Flags: --debug, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, --verbose. Valued: --at-op, --at-operation, --color, --repository, -R
- **undo**: Flags: --allow-cross-workspace, --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --repository, -R
- **version**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --repository, -R
- **workspace add**: Flags: --colocate, --debug, --help, --ignore-immutable, --ignore-working-copy, --no-colocate, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --message, --name, --repository, --revision, --revisions, --sparse-patterns, -m, -r, -R
- **workspace forget**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --repository, -R
- **workspace list**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --repository, --template, -R, -T
- **workspace rename**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --repository, -R
- **workspace root**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --name, --repository, -R
- **workspace update-stale**: Flags: --debug, --help, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, -h. Valued: --at-op, --at-operation, --color, --repository, -R
- **workspace**: Flags: --debug, --ignore-immutable, --ignore-working-copy, --no-pager, --quiet, --verbose. Valued: --at-op, --at-operation, --color, --repository, -R
- Allowed standalone flags: --help, --version, -h

**Examples:**

- `jj new`
- `jj describe -m x`
- `jj split -m x src/a.rs`
- `jj resolve --list`
- `jj -R ./sub new`
- `jj log -r @ --no-graph -T description`
- `jj diff --name-only -r @-`
- `jj status --no-pager`
- `jj op show`
- `jj op show @`
- `jj squash -m x`
- `jj --config ui.color=never log`
- `jj --config ui.paginate=never status`

### `lore`
<p class="cmd-url"><a href="https://epicgames.github.io/lore/">https://epicgames.github.io/lore/</a></p>

- **completions**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -V, -h

**Examples:**

- `lore --version`
- `lore --help`
- `lore completions bash`
- `lore completions zsh`
- `lore completions fish`

### `pijul`
<p class="cmd-url"><a href="https://pijul.org/manual/">https://pijul.org/manual/</a></p>

- **change**: Flags: --full-hashes, --help, --inverse, --json, -h. Valued: --channel, --repository. Positional args accepted
- **channel list**: Flags: --help, -h. Valued: --repository
- **completion**: Flags: --help, -h. Positional args accepted
- **credit**: Flags: --help, --unrecorded, -h. Valued: --channel, --repository. Positional args accepted
- **diff**: Flags: --full-hashes, --help, --inodes, --json, --no-color, --short, --untracked, -h, -s. Valued: --channel, --repository. Positional args accepted
- **help**: Positional args accepted
- **key list**: Flags: --help, -h
- **log**: Flags: --description, --filter, --full-hashes, --hash-only, --help, --limit, --no-cache, --state, -h. Valued: --channel, --description, --filter, --limit, --repository
- **ls**: Flags: --help, -h. Valued: --repo-path, --repository. Positional args accepted
- **status**: Flags: --full-hashes, --help, --no-mtime, --short, -h. Valued: --channel, --repository. Positional args accepted
- **version**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h, -V

### `scalar`
<p class="cmd-url"><a href="https://git-scm.com/docs/scalar">https://git-scm.com/docs/scalar</a></p>

- **diagnose**: Flags: --help, -h
- **list**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h

### `svn`
<p class="cmd-url"><a href="https://subversion.apache.org/docs/release-notes/1.14.html">https://subversion.apache.org/docs/release-notes/1.14.html</a></p>

- **ann**: Flags: --force, --help, --use-merge-history, --xml, -g, -h, -r, -v, -x. Valued: --config-dir, --extensions, --password, --revision, --username, -r, -x. Positional args accepted
- **annotate**: Flags: --force, --help, --use-merge-history, --xml, -g, -h, -r, -v, -x. Valued: --config-dir, --extensions, --password, --revision, --username, -r, -x. Positional args accepted
- **blame**: Flags: --force, --help, --use-merge-history, --xml, -g, -h, -r, -v, -x. Valued: --config-dir, --extensions, --password, --revision, --username, -r, -x. Positional args accepted
- **cat**: Flags: --help, --ignore-keywords, -h, -r. Valued: --config-dir, --password, --revision, --username, -r. Positional args accepted
- **diff**: Flags: --force, --git, --help, --no-diff-deleted, --no-diff-added, --no-diff-statistics, --notice-ancestry, --patch-compatible, --summarize, --xml, -c, -h, -r, -x. Valued: --changelist, --config-dir, --depth, --extensions, --internal-diff, --new, --old, --password, --revision, --username, -c, -r, -x. Positional args accepted
- **help**: Positional args accepted
- **info**: Flags: --help, --include-externals, --incremental, --recursive, --targets, --xml, -R, -h, -r. Valued: --changelist, --config-dir, --depth, --password, --revision, --targets, --username, -r. Positional args accepted
- **list**: Flags: --depth, --help, --incremental, --recursive, --verbose, --xml, -R, -h, -r, -v. Valued: --config-dir, --depth, --password, --revision, --username, -r. Positional args accepted
- **log**: Flags: --all-revprops, --diff, --help, --incremental, --quiet, --revprop, --search, --stop-on-copy, --use-merge-history, --verbose, --with-all-revprops, --with-no-revprops, --xml, -c, -g, -h, -l, -q, -r, -v. Valued: --changelist, --config-dir, --depth, --limit, --password, --revision, --search-and, --targets, --username, --with-revprop, --xml-file, -c, -g, -l, -r. Positional args accepted
- **ls**: Flags: --depth, --help, --incremental, --recursive, --verbose, --xml, -R, -h, -r, -v. Valued: --config-dir, --depth, --password, --revision, --username, -r. Positional args accepted
- **mergeinfo**: Flags: --from-source, --help, --show-revs, -h. Valued: --config-dir, --password, --revision, --username, -R, -r. Positional args accepted
- **pg**: Flags: --depth, --help, --no-newline, --recursive, --revprop, --show-inherited-props, --strict, --verbose, --xml, -R, -h, -r, -v. Valued: --changelist, --config-dir, --depth, --password, --revision, --username, -r. Positional args accepted
- **pget**: Flags: --depth, --help, --no-newline, --recursive, --revprop, --show-inherited-props, --strict, --verbose, --xml, -R, -h, -r, -v. Valued: --changelist, --config-dir, --depth, --password, --revision, --username, -r. Positional args accepted
- **pl**: Flags: --depth, --help, --incremental, --quiet, --recursive, --revprop, --show-inherited-props, --verbose, --xml, -R, -h, -q, -r, -v. Valued: --changelist, --config-dir, --depth, --password, --revision, --username, -r. Positional args accepted
- **plist**: Flags: --depth, --help, --incremental, --quiet, --recursive, --revprop, --show-inherited-props, --verbose, --xml, -R, -h, -q, -r, -v. Valued: --changelist, --config-dir, --depth, --password, --revision, --username, -r. Positional args accepted
- **praise**: Flags: --force, --help, --use-merge-history, --xml, -g, -h, -r, -v, -x. Valued: --config-dir, --extensions, --password, --revision, --username, -r, -x. Positional args accepted
- **propget**: Flags: --depth, --help, --no-newline, --recursive, --revprop, --show-inherited-props, --strict, --verbose, --xml, -R, -h, -r, -v. Valued: --changelist, --config-dir, --depth, --password, --revision, --username, -r. Positional args accepted
- **proplist**: Flags: --depth, --help, --incremental, --quiet, --recursive, --revprop, --show-inherited-props, --verbose, --xml, -R, -h, -q, -r, -v. Valued: --changelist, --config-dir, --depth, --password, --revision, --username, -r. Positional args accepted
- **st**: Flags: --changelist, --config-dir, --depth, --help, --ignore-externals, --incremental, --no-ignore, --quiet, --show-updates, --verbose, --xml, -N, -h, -q, -u, -v. Valued: --changelist, --config-dir, --depth. Positional args accepted
- **stat**: Flags: --changelist, --config-dir, --depth, --help, --ignore-externals, --incremental, --no-ignore, --quiet, --show-updates, --verbose, --xml, -N, -h, -q, -u, -v. Valued: --changelist, --config-dir, --depth. Positional args accepted
- **status**: Flags: --changelist, --config-dir, --depth, --help, --ignore-externals, --incremental, --no-ignore, --quiet, --show-updates, --verbose, --xml, -N, -h, -q, -u, -v. Valued: --changelist, --config-dir, --depth. Positional args accepted
- Allowed standalone flags: --help, --version, -h, -v

**Examples:**

- `svn log`
- `svn status`
- `svn stat`
- `svn st`
- `svn list`
- `svn ls`
- `svn info`
- `svn diff`
- `svn blame foo.c`
- `svn praise foo.c`
- `svn annotate foo.c`
- `svn ann foo.c`
- `svn proplist`
- `svn plist`
- `svn pl`
- `svn propget svn:keywords foo.c`
- `svn pget svn:keywords foo.c`

### `tig`
<p class="cmd-url"><a href="https://jonas.github.io/tig/">https://jonas.github.io/tig/</a></p>

- Allowed standalone flags: --all, --date-order, --help, --reverse, --version, -C, -h, -v
- Allowed valued flags: -n
- Bare invocation allowed
- Hyphen-prefixed positional arguments accepted

