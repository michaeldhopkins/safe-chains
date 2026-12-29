# Filesystem

### `afscexpand`
<p class="cmd-url"><a href="https://ss64.com/mac/afscexpand.html">https://ss64.com/mac/afscexpand.html</a></p>

- Allowed standalone flags: -c

### `basename`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#basename-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#basename-invocation</a></p>

Aliases: `gbasename`

- Allowed standalone flags: --help, --multiple, --version, --zero, -V, -a, -h, -z
- Allowed valued flags: --suffix, -s
- Bare invocation allowed

### `bat`
<p class="cmd-url"><a href="https://github.com/sharkdp/bat#readme">https://github.com/sharkdp/bat#readme</a></p>

- Allowed standalone flags: --diff, --help, --list-languages, --list-themes, --no-config, --number, --plain, --show-all, --version, -A, -P, -V, -d, -h, -n, -p, -u
- Allowed valued flags: --color, --decorations, --diff-context, --file-name, --highlight-line, --italic-text, --language, --line-range, --map-syntax, --paging, --style, --tabs, --terminal-width, --theme, --wrap, -H, -l, -m, -r
- Bare invocation allowed

### `cap_mkdb`
<p class="cmd-url"><a href="https://man.freebsd.org/cgi/man.cgi?cap_mkdb">https://man.freebsd.org/cgi/man.cgi?cap_mkdb</a></p>

- Allowed standalone flags: -v
- Allowed valued flags: -f

### `cd`
<p class="cmd-url"><a href="https://man7.org/linux/man-pages/man1/cd.1p.html">https://man7.org/linux/man-pages/man1/cd.1p.html</a></p>

- Allowed standalone flags: --help, --version, -L, -P, -V, -e, -h
- Bare invocation allowed

**Examples:**

- `cd src`
- `cd ..`
- `cd -P ./build`

### `chflags`
<p class="cmd-url"><a href="https://man.freebsd.org/cgi/man.cgi?chflags">https://man.freebsd.org/cgi/man.cgi?chflags</a></p>

- Edits its file operands in place within your workspace.
- Allowed standalone flags: --help, --version, -P, -R, -f, -h, -v, -x
- Recurses into directory trees with: -R

**Examples:**

- `chflags hidden build/out.log`
- `chflags nouchg notes.txt`
- `chflags -R nodump target`
- `chflags -h hidden link-in-tree`

### `chmod`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#chmod-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#chmod-invocation</a></p>

Aliases: `gchmod`

- Edits its file operands in place within your workspace.
- Allowed standalone flags: --changes, --dereference, --help, --no-dereference, --preserve-root, --quiet, --recursive, --silent, --verbose, --version, -P, -R, -c, -f, -h, -v
- Recurses into directory trees with: --recursive, -R

**Examples:**

- `chmod +x scripts/build.sh`
- `chmod 644 README.md`
- `chmod -R u+rwX,go-w src`
- `gchmod -v 755 bin/tool`
- `chmod --version`

### `cmp`
<p class="cmd-url"><a href="https://man7.org/linux/man-pages/man1/cmp.1.html">https://man7.org/linux/man-pages/man1/cmp.1.html</a></p>

- Allowed standalone flags: --help, --print-bytes, --quiet, --silent, --verbose, --version, -V, -b, -h, -l, -s
- Allowed valued flags: --bytes, --ignore-initial, -i, -n

### `colordiff`
<p class="cmd-url"><a href="https://www.colordiff.org/">https://www.colordiff.org/</a></p>

- Allowed standalone flags: --brief, --ed, --expand-tabs, --help, --initial-tab, --left-column, --minimal, --normal, --paginate, --rcs, --report-identical-files, --side-by-side, --speed-large-files, --strip-trailing-cr, --suppress-blank-empty, --suppress-common-lines, --text, --version, -B, -E, -N, -P, -T, -V, -Z, -a, -b, -c, -d, -e, -f, -h, -i, -l, -n, -p, -q, -r, -s, -t, -u, -v, -w, -y
- Allowed valued flags: --changed-group-format, --color, --context, --from-file, --horizon-lines, --ifdef, --ignore-matching-lines, --label, --line-format, --new-group-format, --new-line-format, --old-group-format, --old-line-format, --show-function-line, --starting-file, --tabsize, --to-file, --unchanged-group-format, --unchanged-line-format, --unified, --width, -C, -D, -F, -I, -L, -S, -U, -W

### `cp`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#cp-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#cp-invocation</a></p>

- Reads each source and writes the destination within your workspace.
- Allowed standalone flags: --archive, --backup, --force, --help, --interactive, --no-clobber, --no-dereference, --no-target-directory, --one-file-system, --parents, --preserve, --recursive, --reflink, --remove-destination, --sparse, --update, --verbose, --version, -H, -L, -N, -P, -R, -X, -a, -c, -d, -f, -h, -i, -n, -p, -r, -u, -v, -x
- Allowed valued flags: --suffix, --target-directory, -S, -t
- Recurses into directory trees with: --archive, --recursive, -R, -a, -r

**Examples:**

- `cp a.txt b.txt`
- `cp -r src backup`
- `cp -a assets dist/assets`
- `cp -n config.example.toml config.toml`
- `cp -t dist a.txt b.txt`

### `date`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#date-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#date-invocation</a></p>

Aliases: `gdate`

- Allowed standalone flags: --help, --rfc-2822, --rfc-email, --universal, --utc, --version, -R, -V, -h, -j, -n, -u
- Allowed valued flags: --date, --iso-8601, --reference, --rfc-3339, -I, -d, -f, -r, -v, -z
- Bare invocation allowed

### `dd`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#dd-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#dd-invocation</a></p>

- Creates or updates its file operands within your workspace.
- Flag handling follows the command's own grammar (see examples).

**Examples:**

- `dd if=./in of=./out bs=1M`

### `delta`
<p class="cmd-url"><a href="https://dandavison.github.io/delta/">https://dandavison.github.io/delta/</a></p>

- Allowed standalone flags: --blame-code-style, --blame-palette, --color-only, --dark, --diff-highlight, --diff-so-fancy, --help, --hyperlinks, --keep-plus-minus-markers, --light, --line-numbers, --list-languages, --list-syntax-themes, --navigate, --no-gitconfig, --raw, --relative-paths, --show-config, --show-syntax-themes, --side-by-side, --version, -V, -h, -n, -s
- Allowed valued flags: --commit-decoration-style, --commit-style, --config, --diff-stat-align-width, --features, --file-added-label, --file-decoration-style, --file-modified-label, --file-removed-label, --file-renamed-label, --file-style, --file-transformation, --hunk-header-decoration-style, --hunk-header-file-style, --hunk-header-line-number-style, --hunk-header-style, --hunk-label, --inline-hint-style, --inspect-raw-lines, --line-buffer-size, --line-fill-method, --line-numbers-left-format, --line-numbers-left-style, --line-numbers-minus-style, --line-numbers-plus-style, --line-numbers-right-format, --line-numbers-right-style, --line-numbers-zero-style, --map-styles, --max-line-distance, --max-line-length, --merge-conflict-begin-symbol, --merge-conflict-end-symbol, --merge-conflict-ours-diff-header-decoration-style, --merge-conflict-ours-diff-header-style, --merge-conflict-theirs-diff-header-decoration-style, --merge-conflict-theirs-diff-header-style, --minus-emph-style, --minus-empty-line-marker-style, --minus-non-emph-style, --minus-style, --paging, --plus-emph-style, --plus-empty-line-marker-style, --plus-non-emph-style, --plus-style, --syntax-theme, --tabs, --true-color, --whitespace-error-style, --width, -w
- Bare invocation allowed

### `df`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#df-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#df-invocation</a></p>

Aliases: `gdf`

- Bare invocation allowed
- Allowed standalone flags: --all, --help, --human-readable, --inodes, --local, --no-sync, --portability, --print-type, --si, --sync, --total, --version, -,, -H, -I, -P, -T, -V, -Y, -a, -b, -c, -g, -h, -i, -k, -l, -m, -n, -v
- Allowed valued flags: --block-size, --exclude-type, --libxo, --output, --type, -B, -t, -x

**Examples:**

- `df`
- `df -h`
- `df -h /`
- `df -Pk .`
- `df -lhT`
- `df -b -c -g -I -m -n -Y -,`
- `df --libxo json .`
- `df --libxo=xml -h`
- `df --libxo json,pretty,warn .`
- `df --output=source,size,used,avail,pcent,target -h`
- `df -B 1M -t apfs -x devfs`
- `gdf -h --total --inodes`

### `diff`
<p class="cmd-url"><a href="https://www.gnu.org/software/diffutils/manual/diffutils.html">https://www.gnu.org/software/diffutils/manual/diffutils.html</a></p>

- Allowed standalone flags: --brief, --ed, --expand-tabs, --help, --ignore-all-space, --ignore-blank-lines, --ignore-case, --ignore-space-change, --ignore-tab-expansion, --left-column, --minimal, --new-file, --no-dereference, --no-ignore-file-name-case, --normal, --paginate, --rcs, --recursive, --report-identical-files, --show-c-function, --side-by-side, --speed-large-files, --strip-trailing-cr, --suppress-blank-empty, --suppress-common-lines, --text, --unidirectional-new-file, --version, -B, -E, -N, -P, -T, -V, -a, -b, -c, -d, -e, -f, -h, -i, -l, -n, -p, -q, -r, -s, -t, -u, -w, -y
- Allowed valued flags: --changed-group-format, --color, --context, --exclude, --exclude-from, --from-file, --ifdef, --ignore-matching-lines, --label, --line-format, --new-group-format, --new-line-format, --old-group-format, --old-line-format, --show-function-line, --starting-file, --tabsize, --to-file, --unchanged-group-format, --unchanged-line-format, --unified, --width, -C, -D, -F, -I, -L, -S, -U, -W, -X, -x

### `dirname`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#dirname-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#dirname-invocation</a></p>

Aliases: `gdirname`

- Allowed standalone flags: --help, --version, --zero, -V, -h, -z
- Bare invocation allowed

### `dot_clean`
<p class="cmd-url"><a href="https://ss64.com/mac/dot_clean.html">https://ss64.com/mac/dot_clean.html</a></p>

- Allowed standalone flags: --keep=mostrecent, --keep=dotbar, --keep=native, -f, -h, -m, -n, -s, -v

**Examples:**

- `dot_clean ./dir`

### `drutil`
<p class="cmd-url"><a href="https://ss64.com/mac/drutil.html">https://ss64.com/mac/drutil.html</a></p>

- **atip**
- **cdtext**
- **discinfo**: Flags: -xml
- **filename**
- **getconfig**
- **help**: Positional args accepted
- **info**: Flags: -xml
- **list**: Flags: -xml
- **size**
- **status**: Flags: -xml
- **subchannel**
- **toc**
- **trackinfo**: Flags: -xml
- **version**

### `du`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#du-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#du-invocation</a></p>

- Allowed standalone flags: --all, --apparent-size, --bytes, --count-links, --dereference, --dereference-args, --help, --human-readable, --inodes, --no-dereference, --null, --one-file-system, --separate-dirs, --si, --summarize, --total, --version, -0, -D, -H, -L, -P, -S, -V, -a, -b, -c, -h, -k, -l, -m, -s, -x
- Allowed valued flags: --block-size, --exclude, --files0-from, --max-depth, --threshold, --time, --time-style, -B, -d, -t
- Bare invocation allowed

### `eza`
<p class="cmd-url"><a href="https://eza.rocks/">https://eza.rocks/</a></p>

Aliases: `exa`

- Allowed standalone flags: --accessed, --all, --binary, --blocks, --blocksize, --bytes, --changed, --classify, --color-scale, --color-scale-mode, --context, --created, --dereference, --extended, --flags, --follow-symlinks, --git, --git-ignore, --git-repos, --git-repos-no-status, --group, --group-directories-first, --header, --help, --hyperlink, --icons, --inode, --links, --list-dirs, --long, --modified, --mounts, --no-filesize, --no-git, --no-icons, --no-permissions, --no-quotes, --no-time, --no-user, --numeric, --octal-permissions, --oneline, --only-dirs, --only-files, --recurse, --reverse, --tree, --version, -1, -@, -A, -B, -D, -F, -G, -H, -I, -M, -R, -S, -T, -U, -V, -Z, -a, -b, -d, -f, -g, -h, -i, -l, -m, -r, -s, -u, -x
- Allowed valued flags: --color, --colour, --git-ignore-glob, --grid-columns, --group-directories-first-dirs, --ignore-glob, --level, --smart-group, --sort, --time, --time-style, --total-size, --width, -L, -X, -t, -w
- Bare invocation allowed

### `file`
<p class="cmd-url"><a href="https://man7.org/linux/man-pages/man1/file.1.html">https://man7.org/linux/man-pages/man1/file.1.html</a></p>

- Allowed standalone flags: --brief, --debug, --dereference, --extension, --help, --keep-going, --list, --mime, --mime-encoding, --mime-type, --no-buffer, --no-dereference, --no-pad, --no-sandbox, --preserve-date, --print0, --raw, --special-files, --uncompress, --uncompress-noreport, --version, -0, -D, -I, -L, -N, -S, -V, -Z, -b, -d, -h, -i, -k, -l, -n, -p, -r, -s, -z
- Allowed valued flags: --exclude, --exclude-quiet, --files-from, --magic-file, --parameter, --separator, -F, -P, -e, -f, -m

**Examples:**

- `file ./a`
- `file -b ./a`
- `file -f ./list.txt`
- `file -m ./magic ./a`

### `find`
<p class="cmd-url"><a href="https://www.gnu.org/software/findutils/manual/html_mono/find.html">https://www.gnu.org/software/findutils/manual/html_mono/find.html</a></p>

- Read-only predicates and actions allowed (tests like -name/-type/-size, -print/-ls/-prune, operators, positional and global options). -exec/-execdir allowed when the executed command is itself safe (each `{}` binds to the traversal path).

### `fs_usage`
<p class="cmd-url"><a href="https://ss64.com/mac/fs_usage.html">https://ss64.com/mac/fs_usage.html</a></p>

- Allowed standalone flags: -F, -b, -e, -w
- Allowed valued flags: -E, -R, -S, -f, -t
- Bare invocation allowed

**Examples:**

- `fs_usage`

### `GetFileInfo`
<p class="cmd-url"><a href="https://ss64.com/mac/getfileinfo.html">https://ss64.com/mac/getfileinfo.html</a></p>

- Allowed standalone flags: -P, -c, -d, -m, -t
- Allowed valued flags: -a
- Hyphen-prefixed positional arguments accepted

**Examples:**

- `GetFileInfo ./a.txt`

### `gmknod`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#mknod-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#mknod-invocation</a></p>

- Allowed standalone flags: --help, --version, -Z
- Allowed valued flags: --context, --mode, -m

### `gtruncate`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#truncate-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#truncate-invocation</a></p>

- Allowed standalone flags: --help, --io-blocks, --no-create, --version, -c, -o
- Allowed valued flags: --reference, --size, -r, -s

### `gunlink`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#unlink-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#unlink-invocation</a></p>

- Allowed standalone flags: --help, --version

### `gzip`
<p class="cmd-url"><a href="https://man7.org/linux/man-pages/man1/gzip.1.html">https://man7.org/linux/man-pages/man1/gzip.1.html</a></p>

- Requires -l, --list, -t, --test.
- Allowed standalone flags: -l, --list, -t, --test, -v, --verbose, --help, -h, --version, -V

### `ln`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#ln-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#ln-invocation</a></p>

Aliases: `gln`, `link`, `glink`

- Reads each source and writes the destination within your workspace.
- Allowed standalone flags: --backup, --directory, --force, --help, --interactive, --logical, --no-dereference, --no-target-directory, --physical, --relative, --symbolic, --verbose, --version, -F, -L, -P, -T, -d, -f, -h, -i, -n, -r, -s, -v, -w
- Allowed valued flags: --suffix, --target-directory, -S, -t

**Examples:**

- `ln -s ./target ./link`
- `ln ./a ./b`

### `lockf`
<p class="cmd-url"><a href="https://man.freebsd.org/cgi/man.cgi?lockf">https://man.freebsd.org/cgi/man.cgi?lockf</a></p>

- Recursively validates the inner command.

### `ls`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#ls-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#ls-invocation</a></p>

Aliases: `gdir`, `gvdir`, `dir`, `vdir`

- Allowed standalone flags: --all, --almost-all, --author, --classify, --context, --dereference, --dereference-command-line, --dereference-command-line-symlink-to-dir, --directory, --escape, --file-type, --full-time, --group-directories-first, --help, --hide-control-chars, --human-readable, --indicator-style, --inode, --kibibytes, --literal, --no-group, --numeric-uid-gid, --quote-name, --recursive, --reverse, --show-control-chars, --si, --size, --version, -1, -A, -B, -C, -F, -G, -H, -L, -N, -Q, -R, -S, -U, -V, -X, -Z, -a, -c, -d, -f, -g, -h, -i, -k, -l, -m, -n, -o, -p, -q, -r, -s, -t, -u, -v, -x
- Allowed valued flags: --block-size, --color, --format, --hide, --hyperlink, --ignore, --quoting-style, --sort, --tabsize, --time, --time-style, --width, -I, -T, -w
- Bare invocation allowed

**Examples:**

- `ls`
- `ls -la ./src`
- `ls -R ./src`
- `ls -lah --time-style=long-iso ./src`
- `ls --color=always --group-directories-first`

### `lsbom`
<p class="cmd-url"><a href="https://ss64.com/mac/lsbom.html">https://ss64.com/mac/lsbom.html</a></p>

- Allowed standalone flags: --help, -b, -c, -d, -f, -h, -l, -m, -s, -x
- Allowed valued flags: --arch, -p

**Examples:**

- `lsbom ./a.bom`

### `mkbom`
<p class="cmd-url"><a href="https://ss64.com/mac/mkbom.html">https://ss64.com/mac/mkbom.html</a></p>

- Allowed standalone flags: --help, -h, -s
- Allowed valued flags: -i

**Examples:**

- `mkbom ./dir ./a.bom`

### `mkdir`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#mkdir-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#mkdir-invocation</a></p>

Aliases: `gmkdir`

- Creates or updates its file operands within your workspace.
- Allowed standalone flags: --context, --help, --parents, --verbose, --version, -Z, -p, -v
- Allowed valued flags: --mode, -m

**Examples:**

- `mkdir ./build`
- `mkdir build/out`
- `mkdir -p ./a/b/c`
- `mkdir -p build/a/b`
- `mkdir -m 755 ./out`
- `mkdir --context=ctx ./labeled`
- `mkdir --help`

### `mkfifo`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#mkfifo-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#mkfifo-invocation</a></p>

Aliases: `gmkfifo`

- Allowed standalone flags: --help, --version, -Z
- Allowed valued flags: --context, --mode, -m

### `mkfile`
<p class="cmd-url"><a href="https://ss64.com/mac/mkfile.html">https://ss64.com/mac/mkfile.html</a></p>

- Allowed standalone flags: -n, -v

**Examples:**

- `mkfile 1m ./big.bin`

### `mktemp`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#mktemp-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#mktemp-invocation</a></p>

Aliases: `gmktemp`

- Allowed standalone flags: --directory, --dry-run, --help, --quiet, --tmpdir, --version, -d, -q, -t, -u
- Allowed valued flags: --suffix, --tmpdir, -p, -t
- Bare invocation allowed

**Examples:**

- `mktemp`
- `mktemp -p ./tmp`

### `mtree`
<p class="cmd-url"><a href="https://man.freebsd.org/cgi/man.cgi?mtree">https://man.freebsd.org/cgi/man.cgi?mtree</a></p>

- Allowed standalone flags: -D, -L, -P, -S, -U, -c, -d, -e, -i, -n, -q, -r, -u, -w, -x
- Allowed valued flags: -K, -X, -f, -k, -p, -s
- Bare invocation allowed

### `mv`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#mv-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#mv-invocation</a></p>

Aliases: `gmv`

- Moves each source to the destination within your workspace.
- Allowed standalone flags: --backup, --force, --help, --interactive, --no-clobber, --no-target-directory, --strip-trailing-slashes, --update, --verbose, --version, -T, -f, -h, -i, -n, -u, -v
- Allowed valued flags: --suffix, --target-directory, -S, -t

### `pathchk`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#pathchk-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#pathchk-invocation</a></p>

Aliases: `gpathchk`

- Allowed standalone flags: --help, --portability, --version, -P, -p

### `pl`
<p class="cmd-url"><a href="https://ss64.com/mac/pl.html">https://ss64.com/mac/pl.html</a></p>

- Allowed valued flags: --input, --output
- Bare invocation allowed

### `pwd`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#pwd-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#pwd-invocation</a></p>

Aliases: `gpwd`

- Allowed standalone flags: --help, --version, -L, -P, -V, -h
- Bare invocation allowed

### `quota`
<p class="cmd-url"><a href="https://man.freebsd.org/cgi/man.cgi?quota">https://man.freebsd.org/cgi/man.cgi?quota</a></p>

- Allowed standalone flags: -g, -q, -u, -v
- Bare invocation allowed

### `rdfind`
<p class="cmd-url"><a href="https://rdfind.pauldreik.se/">https://rdfind.pauldreik.se/</a></p>

- Allowed standalone flags: --help, --version, -h, -n, -v
- Allowed valued flags: -checksum, -deleteduplicates, -deterministic, -dryrun, -followsymlinks, -ignoreempty, -makehardlinks, -makeresultsfile, -makesymlinks, -maxsize, -minsize, -outputname, -removeidentinode, -sleep

### `readlink`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#readlink-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#readlink-invocation</a></p>

Aliases: `greadlink`

- Allowed standalone flags: --canonicalize, --canonicalize-existing, --canonicalize-missing, --help, --no-newline, --verbose, --version, --zero, -V, -e, -f, -h, -m, -n, -v, -z

### `realpath`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#realpath-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#realpath-invocation</a></p>

Aliases: `grealpath`

- Allowed standalone flags: --canonicalize-existing, --canonicalize-missing, --help, --logical, --no-symlinks, --physical, --quiet, --strip, --version, --zero, -L, -P, -V, -e, -h, -m, -q, -s, -z
- Allowed valued flags: --relative-base, --relative-to

### `rm`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#rm-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#rm-invocation</a></p>

- Deletes its file operands within your workspace.
- Allowed standalone flags: --dir, --force, --help, --interactive, --one-file-system, --preserve-root, --recursive, --verbose, --version, -I, -R, -d, -f, -i, -r, -v
- Recurses into directory trees with: --recursive, -R, -r

**Examples:**

- `rm --help`
- `rm --version`

### `rmdir`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#rmdir-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#rmdir-invocation</a></p>

Aliases: `grmdir`

- Deletes its file operands within your workspace.
- Allowed standalone flags: --help, --ignore-fail-on-non-empty, --verbose, --version, -v

**Examples:**

- `rmdir build/empty`
- `rmdir ./tmp`
- `rmdir --help`

### `rs`
<p class="cmd-url"><a href="https://man.freebsd.org/cgi/man.cgi?rs">https://man.freebsd.org/cgi/man.cgi?rs</a></p>

- Bare invocation allowed
- Hyphen-prefixed positional arguments accepted

### `stat`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#stat-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#stat-invocation</a></p>

Aliases: `gstat`

- Allowed standalone flags: --dereference, --file-system, --help, --terse, --version, -F, -L, -V, -h, -l, -n, -q, -r, -s, -x
- Allowed valued flags: --format, --printf, -c, -f, -t

### `sync`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#sync-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#sync-invocation</a></p>

Aliases: `gsync`

- Allowed standalone flags: --data, --file-system, --help, --version, -d, -f
- Bare invocation allowed

### `touch`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#touch-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#touch-invocation</a></p>

Aliases: `gtouch`

- Creates or updates its file operands within your workspace.
- Allowed standalone flags: --help, --no-create, --no-dereference, --version, -A, -a, -c, -h, -m
- Allowed valued flags: --date, --reference, --time, -d, -r, -t

### `tree`
<p class="cmd-url"><a href="https://man7.org/linux/man-pages/man1/tree.1.html">https://man7.org/linux/man-pages/man1/tree.1.html</a></p>

- Allowed standalone flags: --dirsfirst, --du, --fromfile, --gitignore, --help, --inodes, --matchdirs, --noreport, --prune, --si, --version, -A, -C, -D, -F, -J, -N, -Q, -S, -V, -X, -a, -d, -f, -g, -h, -i, -l, -n, -p, -q, -r, -s, -t, -u, -v, -x
- Allowed valued flags: --charset, --filelimit, --filesfrom, --sort, --timefmt, -H, -I, -L, -P, -T
- Bare invocation allowed

### `unlink`
<p class="cmd-url"><a href="https://pubs.opengroup.org/onlinepubs/9799919799/utilities/unlink.html">https://pubs.opengroup.org/onlinepubs/9799919799/utilities/unlink.html</a></p>

- Deletes its file operands within your workspace.
- Allowed standalone flags: --help, --version

**Examples:**

- `unlink --help`
- `unlink --version`

### `unvis`
<p class="cmd-url"><a href="https://man.freebsd.org/cgi/man.cgi?unvis">https://man.freebsd.org/cgi/man.cgi?unvis</a></p>

- Allowed standalone flags: -H, -e, -h, -m
- Bare invocation allowed

**Examples:**

- `unvis ./notes.txt`

### `unzip`
<p class="cmd-url"><a href="https://linux.die.net/man/1/unzip">https://linux.die.net/man/1/unzip</a></p>

- Requires -c, -l, -p, -t, -Z.
- Allowed standalone flags: -1, -2, -C, -M, -T, -Z, -c, -h, -l, -m, -p, -q, -s, -t, -v, -z, --help, --version, -V

**Examples:**

- `unzip -l ./archive.zip`
- `unzip -Z1 ./archive.zip`
- `unzip -t ./archive.zip`
- `unzip -p ./archive.zip notes.txt`

### `vis`
<p class="cmd-url"><a href="https://man.freebsd.org/cgi/man.cgi?vis">https://man.freebsd.org/cgi/man.cgi?vis</a></p>

- Allowed standalone flags: -N, -M, -S, -b, -c, -f, -h, -l, -m, -n, -o, -s, -t, -w
- Allowed valued flags: -F, -e
- Bare invocation allowed

**Examples:**

- `vis ./notes.txt`

### `wait4path`
<p class="cmd-url"><a href="https://ss64.com/mac/wait4path.html">https://ss64.com/mac/wait4path.html</a></p>

- Positional arguments only

**Examples:**

- `wait4path ./a.txt`

### `xattr`
<p class="cmd-url"><a href="https://ss64.com/mac/xattr.html">https://ss64.com/mac/xattr.html</a></p>

- Allowed standalone flags: --help, -c, -d, -h, -l, -p, -r, -s, -v, -w, -x

### `zipinfo`
<p class="cmd-url"><a href="https://linux.die.net/man/1/zipinfo">https://linux.die.net/man/1/zipinfo</a></p>

- Allowed standalone flags: --help, --version, -1, -2, -C, -M, -T, -V, -Z, -h, -l, -m, -s, -t, -v, -z

**Examples:**

- `zipinfo ./archive.zip`
- `zipinfo -1 ./archive.zip`

