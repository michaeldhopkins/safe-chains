# Data Processing

### `base64`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#base64-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#base64-invocation</a></p>

Aliases: `gbase64`

- Allowed standalone flags: --decode, --help, --ignore-garbage, --version, -D, -V, -d, -h, -i
- Allowed valued flags: --wrap, -b, -w
- Bare invocation allowed

### `bc`
<p class="cmd-url"><a href="https://www.gnu.org/software/bc/manual/html_mono/bc.html">https://www.gnu.org/software/bc/manual/html_mono/bc.html</a></p>

- Allowed standalone flags: --digit-clamp, --global-stacks, --help, --interactive, --mathlib, --no-digit-clamp, --no-line-length, --no-prompt, --no-read-prompt, --quiet, --standard, --version, --warn, -C, -P, -R, -V, -c, -g, -h, -i, -l, -q, -s, -w
- Allowed valued flags: --expression, --file, --ibase, --obase, --redefine, --scale, --seed, -E, -I, -O, -S, -e, -f, -r
- Bare invocation allowed

### `csplit`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/csplit">https://www.gnu.org/software/coreutils/csplit</a></p>

Aliases: `gcsplit`

- Allowed standalone flags: --elide-empty-files, --help, --keep-files, --quiet, --silent, --suppress-matched, --version, -k, -s, -z
- Allowed valued flags: --digits, --prefix, --suffix-format, -b, -f, -n

### `echo`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#echo-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#echo-invocation</a></p>

Aliases: `gecho`

- Prints its arguments to stdout.
- Bare invocation reads stdin

**Examples:**

- `echo hello world`
- `echo -n done`
- `echo -e one\ntwo`

### `expr`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#expr-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#expr-invocation</a></p>

Aliases: `gexpr`

- Hyphen-prefixed positional arguments accepted

### `factor`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#factor-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#factor-invocation</a></p>

- Allowed standalone flags: --exponents, --help, --version, -V, -h
- Bare invocation allowed

### `fx`
<p class="cmd-url"><a href="https://github.com/antonmedv/fx">https://github.com/antonmedv/fx</a></p>

- Allowed standalone flags: --help, --raw, --slurp, --themes, --version, -h, -r, -s
- Bare invocation allowed
- Hyphen-prefixed positional arguments accepted

### `getconf`
<p class="cmd-url"><a href="https://man7.org/linux/man-pages/man1/getconf.1.html">https://man7.org/linux/man-pages/man1/getconf.1.html</a></p>

- Allowed standalone flags: --help, --version, -V, -a, -h
- Allowed valued flags: -v
- Bare invocation allowed

### `gojq`
<p class="cmd-url"><a href="https://github.com/itchyny/gojq">https://github.com/itchyny/gojq</a></p>

- Allowed standalone flags: --args, --color-output, --compact-output, --exit-status, --help, --jsonargs, --join-output, --monochrome-output, --null-input, --raw-input, --raw-output, --raw-output0, --slurp, --sort-keys, --tab, --version, --yaml-input, --yaml-output, -C, -M, -R, -S, -V, -c, -e, -h, -j, -n, -r, -s
- Allowed valued flags: --arg, --argjson, --indent, --rawfile, --slurpfile
- Bare invocation allowed

**Examples:**

- `gojq . ./data.json`
- `gojq --yaml-input .a ./a.yml`

### `htmlq`
<p class="cmd-url"><a href="https://github.com/mgdm/htmlq">https://github.com/mgdm/htmlq</a></p>

- Allowed standalone flags: --detect-base, --help, --ignore-whitespace, --pretty, --remove-nodes, --text, --version, -B, -V, -h, -p, -t, -w
- Allowed valued flags: --attribute, --base, --filename, --output, -a, -b, -f, -o

### `jaq`
<p class="cmd-url"><a href="https://github.com/01mf02/jaq">https://github.com/01mf02/jaq</a></p>

- Allowed standalone flags: --compact-output, --exit-status, --help, --join-output, --null-input, --raw-input, --raw-output, --slurp, --sort-keys, --tab, --version, -C, -M, -R, -S, -V, -c, -e, -h, -j, -n, -r, -s
- Allowed valued flags: --arg, --argjson, --indent, --rawfile, --slurpfile
- Bare invocation allowed

**Examples:**

- `jaq . ./data.json`
- `jaq -r .name ./package.json`

### `jless`
<p class="cmd-url"><a href="https://github.com/PaulJuliusMartinez/jless">https://github.com/PaulJuliusMartinez/jless</a></p>

- Allowed standalone flags: --help, --json, --version, --yaml, -N, -V, -h, -n
- Allowed valued flags: --mode, --scrolloff

### `jq`
<p class="cmd-url"><a href="https://jqlang.org/manual/">https://jqlang.org/manual/</a></p>

- Allowed standalone flags: --args, --ascii-output, --binary, --build-configuration, --color-output, --compact-output, --exit-status, --help, --join-output, --jsonargs, --monochrome-output, --null-input, --raw-input, --raw-output, --raw-output0, --seq, --slurp, --sort-keys, --stream, --stream-errors, --tab, --unbuffered, --version, -C, -M, -R, -S, -V, -a, -b, -c, -e, -g, -h, -j, -n, -r, -s
- Allowed valued flags: --arg, --argjson, --indent, --rawfile, --slurpfile
- Bare invocation allowed

**Examples:**

- `jq . ./data.json`
- `jq -r .name ./package.json`
- `jq -c '.items[] | select(.ok)' ./data.json`
- `jq -n '[1,2,3] | add'`
- `jq --arg k v . ./data.json`
- `jq --stream -c . ./data.json`
- `jq --args -n null a b`

### `mlr`
<p class="cmd-url"><a href="https://miller.readthedocs.io/">https://miller.readthedocs.io/</a></p>

- Read-only verb chain (`verb [args] then verb …`). Allowed verbs: altkv, bar, bootstrap, case, cat, check, clean-whitespace, count, count-distinct, count-similar, cut, decimate, describe, fill-down, fill-empty, flatten, format-values, fraction, gap, grep, group-by, group-like, gsub, having-fields, head, histogram, join, json-parse, json-stringify, label, latin1-to-utf8, least-frequent, merge-fields, most-frequent, nest, nothing, regularize, remove-empty-columns, rename, reorder, repeat, reshape, sample, sec2gmt, sec2gmtdate, seqgen, shuffle, skip-trivial-records, sort, sort-within-records, sparsify, ssub, stats1, stats2, step, sub, summary, surv, tac, tail, template, top, unflatten, uniq, unspace, unsparsify, utf8-to-latin1

**Examples:**

- `mlr --csv head -n 10 data.csv`
- `mlr --tsv cut -f name,age data.tsv`
- `mlr --version`
- `mlr --help`
- `mlr --ifs , cat data.dkvp`
- `mlr --ifs=, cat data.dkvp`
- `mlr --from data.csv cat`
- `mlr --icsv --ojson cat data.csv`
- `mlr --csv sort -nr value data.csv`
- `mlr --csv cat then sort -f x then head -n 5 data.csv`
- `mlr --csv step -a delta,shift -f x data.csv`
- `mlr --mfrom a.csv b.csv -- cat`

### `numfmt`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/numfmt">https://www.gnu.org/software/coreutils/numfmt</a></p>

Aliases: `gnumfmt`

- Allowed standalone flags: --debug, --grouping, --header, --help, --version, --zero-terminated, -z
- Allowed valued flags: --delimiter, --field, --format, --from, --from-unit, --invalid, --padding, --round, --suffix, --to, --to-unit, -d
- Bare invocation allowed

### `printf`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#printf-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#printf-invocation</a></p>

Aliases: `gprintf`

- Allowed standalone flags: --help, --version, -V, -h

**Examples:**

- `printf '%s\n' hello`
- `printf -- '- %s\n' item`
- `printf --version`

### `seq`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#seq-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#seq-invocation</a></p>

Aliases: `gseq`

- Allowed standalone flags: --equal-width, --help, --version, -V, -h, -w
- Allowed valued flags: --format, --separator, -f, -s, -t

### `shuf`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#shuf-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#shuf-invocation</a></p>

Aliases: `gshuf`

- Allowed standalone flags: --echo, --help, --repeat, --version, --zero-terminated, -V, -e, -h, -r, -z
- Allowed valued flags: --head-count, --input-range, --random-source, -i, -n
- Bare invocation allowed

### `sort`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#sort-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#sort-invocation</a></p>

Aliases: `gsort`

- Allowed standalone flags: --check, --debug, --dictionary-order, --general-numeric-sort, --help, --human-numeric-sort, --ignore-case, --ignore-leading-blanks, --ignore-nonprinting, --merge, --month-sort, --numeric-sort, --random-sort, --reverse, --stable, --unique, --version, --version-sort, --zero-terminated, -C, -M, -R, -V, -b, -c, -d, -f, -g, -h, -i, -m, -n, -r, -s, -u, -z
- Allowed valued flags: --batch-size, --buffer-size, --field-separator, --key, --parallel, --random-source, --sort, --temporary-directory, -S, -T, -k, -t
- Bare invocation allowed

**Examples:**

- `sort ./a.txt`
- `sort -u -k2,2 ./a.txt`
- `sort -t: -k3 -n ./a.txt`
- `sort -rh ./sizes.txt`
- `sort --check ./a.txt`
- `sort --version`

### `test`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#test-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#test-invocation</a></p>

Aliases: `[`

- Bare invocation allowed
- Hyphen-prefixed positional arguments accepted

### `tomlq`
<p class="cmd-url"><a href="https://github.com/kislyuk/yq">https://github.com/kislyuk/yq</a></p>

- Allowed standalone flags: --compact-output, --exit-status, --help, --null-input, --raw-input, --raw-output, --slurp, --sort-keys, --tab, --toml-output, --version, -C, -M, -R, -S, -V, -c, -e, -h, -n, -r, -s, -t
- Allowed valued flags: --arg, --argjson, --indent

**Examples:**

- `tomlq . ./a.toml`
- `tomlq -r .package.name ./Cargo.toml`

### `uuidgen`
<p class="cmd-url"><a href="https://man7.org/linux/man-pages/man1/uuidgen.1.html">https://man7.org/linux/man-pages/man1/uuidgen.1.html</a></p>

- Allowed standalone flags: --help, --random, --time, --version, -V, -h, -r, -t
- Allowed valued flags: --md5, --name, --namespace, --sha1, -N, -m, -n, -s
- Bare invocation allowed

### `xmllint`
<p class="cmd-url"><a href="https://gnome.pages.gitlab.gnome.org/libxml2/xmllint.html">https://gnome.pages.gitlab.gnome.org/libxml2/xmllint.html</a></p>

- Allowed standalone flags: --auto, --catalogs, --compress, --copy, --debug, --debugent, --dropdtd, --format, --help, --html, --htmlout, --huge, --load-trace, --loaddtd, --memory, --noblanks, --nocatalogs, --nocdata, --nocompact, --nodefdtd, --noenc, --noent, --nonet, --noout, --nowarning, --nowrap, --nsclean, --oldxml10, --postvalid, --push, --pushsmall, --quiet, --recover, --repeat, --sax, --sax1, --stream, --testIO, --timing, --valid, --version, --walker, --xinclude, --xmlout, -V, -h
- Allowed valued flags: --dtdvalid, --dtdvalidfpi, --encode, --maxmem, --path, --pattern, --pretty, --relaxng, --schema, --schematron, --xpath

### `xq`
<p class="cmd-url"><a href="https://github.com/kislyuk/yq">https://github.com/kislyuk/yq</a></p>

- Allowed standalone flags: --compact-output, --exit-status, --help, --null-input, --raw-input, --raw-output, --slurp, --sort-keys, --tab, --version, --xml-dtd, --xml-output, -C, -M, -R, -S, -V, -c, -e, -h, -n, -r, -s, -x
- Allowed valued flags: --arg, --argjson, --indent, --xml-item-depth, --xml-root

**Examples:**

- `xq . ./a.xml`
- `xq -r .root.name ./a.xml`

### `xxd`
<p class="cmd-url"><a href="https://man7.org/linux/man-pages/man1/xxd.1.html">https://man7.org/linux/man-pages/man1/xxd.1.html</a></p>

- Allowed standalone flags: --autoskip, --bits, --capitalize, --decimal, --ebcdic, --help, --include, --little-endian, --plain, --postscript, --revert, --uppercase, --version, -C, -E, -V, -a, -b, -d, -e, -h, -i, -p, -r, -u, -decimal, -include, -plain, -postscript, -ps, -uppercase
- Allowed valued flags: --color, --cols, --groupsize, --len, --name, --offset, --seek, -R, -c, -g, -l, -n, -o, -s, -cols, -groupsize, -len, -name, -offset, -seek, -skip
- Bare invocation allowed

**Examples:**

- `xxd -ps ./file.bin`
- `xxd -r -p ./dump.hex`

### `yq`
<p class="cmd-url"><a href="https://mikefarah.gitbook.io/yq">https://mikefarah.gitbook.io/yq</a></p>

- Allowed standalone flags: --colors, --exit-status, --help, --no-colors, --no-doc, --null-input, --prettyPrint, --version, -C, -M, -N, -P, -V, -e, -h, -r
- Allowed valued flags: --arg, --argjson, --expression, --front-matter, --indent, --input-format, --output-format, -I, -p

**Examples:**

- `yq .a ./a.yml`
- `yq eval .metadata.name ./a.yml`

