# Shell Builtins

### `:`
<p class="cmd-url"><a href="https://www.gnu.org/software/bash/manual/bash.html#Bourne-Shell-Builtins">https://www.gnu.org/software/bash/manual/bash.html#Bourne-Shell-Builtins</a></p>

- Bare invocation allowed
- Hyphen-prefixed positional arguments accepted

### `alias`
<p class="cmd-url"><a href="https://man7.org/linux/man-pages/man1/alias.1p.html">https://man7.org/linux/man-pages/man1/alias.1p.html</a></p>

- Allowed standalone flags: -p
- Bare invocation allowed
- Hyphen-prefixed positional arguments accepted

### `bash`
<p class="cmd-url"><a href="https://www.gnu.org/software/bash/manual/bash.html">https://www.gnu.org/software/bash/manual/bash.html</a></p>

Aliases: `sh`

- Allowed: --version, --help; `bash -c` / `sh -c` with a safe inner command; a script inside the project; `bash -n FILE` as a read of FILE. Options: -c, -e, -u, -f, -n, -v, -C, -o errexit/nounset/noglob/noclobber/verbose/pipefail/posix, --norc, --noprofile, --noediting, --posix, --verbose.

- **Without a subcommand:**
- Allowed standalone flags: --help, --version

**Examples:**

- `bash -c 'grep foo file'`
- `sh -c 'ls -la'`
- `bash -euo pipefail -c 'ls'`
- `bash -ec 'ls'`
- `bash -c -e 'ls'`
- `bash scripts/build.sh`
- `bash -e ./run.sh arg`
- `bash -n scripts/build.sh`
- `bash --norc --noprofile -c 'ls'`
- `bash --version`
- `sh --help`

### `break / continue`
<p class="cmd-url"><a href="https://www.gnu.org/software/bash/manual/bash.html#index-break">https://www.gnu.org/software/bash/manual/bash.html#index-break</a></p>

- Bare invocation or a single non-negative integer level (e.g. `break`, `break 2`).

### `command`
<p class="cmd-url"><a href="https://man7.org/linux/man-pages/man1/command.1p.html">https://man7.org/linux/man-pages/man1/command.1p.html</a></p>

- Allowed standalone flags: --help, --version, -h, -p, -v, -V

**Examples:**

- `command -v git`
- `command -V git`
- `command -v git -v`
- `command -v x`
- `command -V x`
- `command -v --help`
- `command -v --version`
- `command -v -V x`
- `command -v -h`
- `command -v -v x`
- `command --help -V x`
- `command make -n`
- `command -p git status`
- `command curl https://example.com -v`

### `declare`
<p class="cmd-url"><a href="https://www.gnu.org/software/bash/manual/html_node/Bash-Builtins.html">https://www.gnu.org/software/bash/manual/html_node/Bash-Builtins.html</a></p>

Aliases: `typeset`

- Allowed standalone flags: -A, -F, -a, -f, -g, -i, -l, -n, -r, -t, -u, -x
- Bare invocation allowed
- Hyphen-prefixed positional arguments accepted

**Examples:**

- `declare -i count=5`
- `declare -x FOO=bar`
- `declare -f`

### `exit`
<p class="cmd-url"><a href="https://man7.org/linux/man-pages/man1/exit.1p.html">https://man7.org/linux/man-pages/man1/exit.1p.html</a></p>

- Bare invocation allowed
- Hyphen-prefixed positional arguments accepted

### `export`
<p class="cmd-url"><a href="https://man7.org/linux/man-pages/man1/export.1p.html">https://man7.org/linux/man-pages/man1/export.1p.html</a></p>

- Allowed standalone flags: -f, -n
- Bare invocation allowed
- Hyphen-prefixed positional arguments accepted

**Examples:**

- `export FOO=bar`
- `export PATH_EXTRA=./bin`
- `export FOO`
- `export -n FOO`

### `false`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#false-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#false-invocation</a></p>

Aliases: `gfalse`

- Allowed standalone flags: --help, --version, -V, -h
- Bare invocation allowed

### `hash`
<p class="cmd-url"><a href="https://man7.org/linux/man-pages/man1/hash.1p.html">https://man7.org/linux/man-pages/man1/hash.1p.html</a></p>

- Allowed standalone flags: -d, -l, -r, -t
- Bare invocation allowed

**Examples:**

- `hash`
- `hash -r`
- `hash -l`
- `hash -d`
- `hash ls`
- `hash -t ls`

### `hostname`
<p class="cmd-url"><a href="https://man7.org/linux/man-pages/man1/hostname.1.html">https://man7.org/linux/man-pages/man1/hostname.1.html</a></p>

- Allowed standalone flags: --help, --version, -A, -I, -V, -d, -f, -h, -i, -s
- Bare invocation allowed

### `printenv`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#printenv-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#printenv-invocation</a></p>

Aliases: `gprintenv`

- Requires --help, --version, -V, -h.
- Allowed standalone flags: --help, --version, -V, -h

**Examples:**

- `printenv --help`
- `printenv --version`
- `gprintenv -h`

### `read`
<p class="cmd-url"><a href="https://pubs.opengroup.org/onlinepubs/9799919799/utilities/read.html">https://pubs.opengroup.org/onlinepubs/9799919799/utilities/read.html</a></p>

- Allowed standalone flags: -r, -s
- Allowed valued flags: -a, -d, -n, -p, -t, -u
- Bare invocation allowed
- Hyphen-prefixed positional arguments accepted

### `set`
<p class="cmd-url"><a href="https://www.gnu.org/software/bash/manual/html_node/The-Set-Builtin.html">https://www.gnu.org/software/bash/manual/html_node/The-Set-Builtin.html</a></p>



**Examples:**

- `set -euo pipefail`
- `set -e`
- `set +e`
- `set -eu`
- `set +euo pipefail`
- `set -E -T`
- `set -o errexit -o nounset -o pipefail`
- `set -o err_exit -o no_unset -o pipe_fail`
- `set -o unset`
- `set -o errtrace`
- `set -o functrace`

### `shopt`
<p class="cmd-url"><a href="https://www.gnu.org/software/bash/manual/bash.html#The-Shopt-Builtin">https://www.gnu.org/software/bash/manual/bash.html#The-Shopt-Builtin</a></p>

- Allowed standalone flags: --help, -h, -o, -p, -q, -s, -u
- Bare invocation allowed
- Hyphen-prefixed positional arguments accepted

### `true`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#true-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#true-invocation</a></p>

Aliases: `gtrue`

- Allowed standalone flags: --help, --version, -V, -h
- Bare invocation allowed

### `type`
<p class="cmd-url"><a href="https://man7.org/linux/man-pages/man1/type.1p.html">https://man7.org/linux/man-pages/man1/type.1p.html</a></p>

- Allowed standalone flags: --help, --version, -P, -V, -a, -f, -h, -p, -t

### `ulimit`
<p class="cmd-url"><a href="https://www.gnu.org/software/bash/manual/html_node/Bash-Builtins.html">https://www.gnu.org/software/bash/manual/html_node/Bash-Builtins.html</a></p>

- Bare `ulimit`, `-a`, `-H`, `-S`, and a resource letter with no value prints that limit.
- A plain finite number sets a ceiling on -b, -d, -i, -k, -l, -m, -n, -o, -p, -q, -s, -t, -u, -v, -w, -x, -y, -L, -M, -P, or -T.
- `-c 0` sets the core-file limit to zero.

**Examples:**

- `ulimit`
- `ulimit -a`
- `ulimit -H`
- `ulimit -S`
- `ulimit -Ha`
- `ulimit -H -a`
- `ulimit -n`
- `ulimit -f`
- `ulimit -c`
- `ulimit -fn`
- `ulimit -v 1000000`
- `ulimit -n 4096`
- `ulimit -c 0`
- `ulimit -Sn 4096`
- `ulimit -S -n 4096`
- `ulimit -n 4096 -u 100`
- `ulimit -c 0 -n 4096`

### `unset`
<p class="cmd-url"><a href="https://man7.org/linux/man-pages/man1/unset.1p.html">https://man7.org/linux/man-pages/man1/unset.1p.html</a></p>

- Allowed standalone flags: --help, --version, -V, -f, -h, -n, -v
- Bare invocation allowed

### `wait`
<p class="cmd-url"><a href="https://pubs.opengroup.org/onlinepubs/9799919799/utilities/wait.html">https://pubs.opengroup.org/onlinepubs/9799919799/utilities/wait.html</a></p>

- Allowed standalone flags: --help, --version, -V, -h
- Bare invocation allowed

### `whereis`
<p class="cmd-url"><a href="https://man7.org/linux/man-pages/man1/whereis.1.html">https://man7.org/linux/man-pages/man1/whereis.1.html</a></p>

- Allowed standalone flags: --help, --version, -V, -b, -h, -l, -m, -s, -u
- Allowed valued flags: -B, -M, -S, -f

### `which`
<p class="cmd-url"><a href="https://man7.org/linux/man-pages/man1/which.1.html">https://man7.org/linux/man-pages/man1/which.1.html</a></p>

- Allowed standalone flags: --all, --help, --version, -V, -a, -h, -s

### `whoami`
<p class="cmd-url"><a href="https://www.gnu.org/software/coreutils/manual/coreutils.html#whoami-invocation">https://www.gnu.org/software/coreutils/manual/coreutils.html#whoami-invocation</a></p>

Aliases: `gwhoami`

- Allowed standalone flags: --help, --version, -V, -h
- Bare invocation allowed

### `xargs`
<p class="cmd-url"><a href="https://www.gnu.org/software/findutils/manual/html_mono/find.html#Invoking-xargs">https://www.gnu.org/software/findutils/manual/html_mono/find.html#Invoking-xargs</a></p>

- Recursively validates the inner command. Skips xargs-specific flags (-I, -L, -n, -P, -s, -E, -d, -0, -r, -t, -p, -x).

