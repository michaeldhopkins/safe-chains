# Node.js

### `acorn`
<p class="cmd-url"><a href="https://github.com/acornjs/acorn/blob/master/acorn/README.md">https://github.com/acornjs/acorn/blob/master/acorn/README.md</a></p>

- Allowed standalone flags: --allow-hash-bang, --compact, --ecma2015, --ecma2016, --ecma2017, --ecma2018, --ecma2019, --ecma2020, --ecma2021, --ecma2022, --ecma2023, --ecma2024, --ecma2025, --ecma2026, --ecma3, --ecma5, --help, --locations, --module, --silent, --tokenize
- Bare invocation allowed

**Examples:**

- `acorn --help`
- `acorn file.js`
- `acorn --module app.mjs`
- `acorn --ecma2022 --locations x.js`
- `acorn --silent x.js`
- `acorn --tokenize x.js`

### `bun`
<p class="cmd-url"><a href="https://bun.sh/docs/cli">https://bun.sh/docs/cli</a></p>

- **build**: Flags: --bytecode, --compile, --css-chunking, --emit-dce-annotations, --help, --minify, --minify-identifiers, --minify-syntax, --minify-whitespace, --no-bundle, --no-clear-screen, --production, --react-fast-refresh, --splitting, --watch, --windows-hide-console, -h. Valued: --asset-naming, --banner, --chunk-naming, --conditions, --entry-naming, --env, --external, --footer, --format, --outdir, --outfile, --packages, --public-path, --root, --sourcemap, --target, --windows-icon, -e
- **outdated**: Flags: --help, -h
- **pm bin**: Flags: --help, -h
- **pm cache**: Flags: --help, -h
- **pm hash**: Flags: --help, -h
- **pm ls**: Flags: --help, -h
- **test**: Flags: --bail, --help, --only, --rerun-each, --todo, -h. Valued: --preload, --timeout, -t
- **x**
- Allowed standalone flags: --help, --version, -V, -h

**Examples:**

- `bun build ./src/index.ts --outdir ./dist`
- `bun build ./src/index.ts --outfile ./dist/bundle.js`

### `bunx`
<p class="cmd-url"><a href="https://bun.sh/docs/cli/bunx">https://bun.sh/docs/cli/bunx</a></p>

- Delegates to the inner command's safety rules.
- Skips flags: --bun/--no-install. A --package/-p spec must name the same package as the command, and its version must not be a path.

### `deno`
<p class="cmd-url"><a href="https://docs.deno.com/runtime/reference/cli/">https://docs.deno.com/runtime/reference/cli/</a></p>

- **check**: Flags: --help, --json, --no-lock, --quiet, --unstable, -h, -q. Valued: --config, --import-map, -c
- **doc**: Flags: --help, --json, --no-lock, --quiet, --unstable, -h, -q. Valued: --config, --import-map, -c
- **fmt** (requires --check): Flags: --check, --help, --no-semicolons, --single-quote, --unstable, -h, -q. Valued: --config, --ext, --ignore, --indent-width, --line-width, --log-level, --prose-wrap, -c
- **info**: Flags: --help, --json, --no-lock, --quiet, --unstable, -h, -q. Valued: --config, --import-map, -c
- **lint**: Flags: --help, --json, --no-lock, --quiet, --unstable, -h, -q. Valued: --config, --import-map, -c
- **test**: Flags: --help, --json, --no-lock, --quiet, --unstable, -h, -q. Valued: --config, --import-map, -c
- Allowed standalone flags: --help, --version, -V, -h

**Examples:**

- `deno test`
- `deno test src/app_test.ts`
- `deno check src/main.ts`
- `deno fmt --check src/main.ts`
- `deno lint src/main.ts`
- `deno info`

### `fnm`
<p class="cmd-url"><a href="https://github.com/Schniz/fnm#readme">https://github.com/Schniz/fnm#readme</a></p>

- **current**: Flags: --help, -h
- **default**: Flags: --help, -h
- **env**: Flags: --help, --multi, --use-on-cd, -h. Valued: --shell
- **list**: Flags: --help, -h
- **ls-remote**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -V, -h

**Examples:**

- `fnm list`
- `fnm current`
- `eval "$(fnm env)"`
- `eval "$(fnm env --use-on-cd)"`
- `eval "$(fnm env --shell bash --use-on-cd)"`

### `jest`
<p class="cmd-url"><a href="https://jestjs.io/docs/cli">https://jestjs.io/docs/cli</a></p>

- Allowed standalone flags: --all, --bail, --changedFilesWithAncestor, --ci, --clearCache, --clearMocks, --collectCoverage, --colors, --coverage, --debug, --detectOpenHandles, --errorOnDeprecated, --expand, --forceExit, --help, --json, --lastCommit, --listTests, --logHeapUsage, --noCache, --noStackTrace, --onlyChanged, --passWithNoTests, --runInBand, --showConfig, --silent, --verbose, --version, -b, -e, -h, -i, -o, -u, -w
- Allowed valued flags: --changedSince, --collectCoverageFrom, --config, --coverageDirectory, --coverageProvider, --filter, --maxConcurrency, --maxWorkers, --outputFile, --projects, --reporters, --roots, --shard, --testMatch, --testNamePattern, --testPathPattern, --testRunner, --testTimeout, -c, -t
- Bare invocation allowed

### `karma`
<p class="cmd-url"><a href="https://karma-runner.github.io/latest/index.html">https://karma-runner.github.io/latest/index.html</a></p>

- **completion**: Flags: --help, -h
- **run**: Flags: --fail-on-empty-test-suite, --help, --no-refresh, -h. Valued: --port
- **start**: Runs a workspace-local script/package (the first positional). Flags: --auto-watch, --colors, --detached, --fail-on-empty-test-suite, --fail-on-failing-test-suite, --help, --no-auto-watch, --no-colors, --no-fail-on-empty-test-suite, --no-fail-on-failing-test-suite, --no-single-run, --single-run, -h. Valued: --browsers, --format-error, --hostname, --log-level, --port, --protocol, --report-slower-than, --reporters
- **stop**: Flags: --help, -h. Valued: --port
- Allowed standalone flags: --help, --version, -h

**Examples:**

- `karma start --single-run`
- `karma start karma.conf.js --single-run --browsers ChromeHeadless`
- `karma run`

### `mocha`
<p class="cmd-url"><a href="https://mochajs.org/">https://mochajs.org/</a></p>

- Allowed standalone flags: --bail, --check-leaks, --color, --diff, --dry-run, --exit, --forbid-only, --forbid-pending, --full-trace, --help, --inline-diffs, --invert, --list-files, --list-reporters, --no-color, --no-diff, --no-timeouts, --parallel, --quiet, --recursive, --sort, --version, -A, -R, -V, -b, -c, -h
- Allowed valued flags: --config, --delay, --extension, --fgrep, --file, --grep, --ignore, --jobs, --package, --reporter, --reporter-option, --require, --retries, --slow, --spec, --timeout, --ui, -f, -g, -j, -r, -s, -t, -u
- Bare invocation allowed

### `next`
<p class="cmd-url"><a href="https://nextjs.org/docs/api-reference/cli">https://nextjs.org/docs/api-reference/cli</a></p>

- **build**: Flags: --debug, --help, --lint, --no-lint, --profile, -d, -h
- **info**: Flags: --help, -h
- **lint**: Flags: --dir, --help, --quiet, --strict, -d, -h. Valued: --cache-location, --ext, --max-warnings, --output-file, --resolve-plugins-relative-to, -c
- Allowed standalone flags: --help, --version, -h

### `nodenv`
<p class="cmd-url"><a href="https://github.com/nodenv/nodenv#readme">https://github.com/nodenv/nodenv#readme</a></p>

- **completions**: Flags: --help, -h
- **help**: Flags: --help, -h
- **hooks**: Flags: --help, -h
- **init** (requires -): Flags: -, --help, --no-rehash, -h
- **prefix**: Flags: --help, -h
- **root**: Flags: --help, -h
- **shims**: Flags: --help, -h
- **version**: Flags: --help, -h
- **version-file**: Flags: --help, -h
- **version-name**: Flags: --help, -h
- **version-origin**: Flags: --help, -h
- **versions**: Flags: --bare, --help, -h
- **whence**: Flags: --help, -h
- **which**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -V, -h

**Examples:**

- `nodenv versions`
- `nodenv version`
- `nodenv which node`
- `eval "$(nodenv init -)"`
- `eval "$(nodenv init - bash)"`
- `eval "$(nodenv init - zsh --no-rehash)"`

### `npm`
<p class="cmd-url"><a href="https://docs.npmjs.com/cli">https://docs.npmjs.com/cli</a></p>

- **add**
- **audit**: Flags: --help, --json, --omit, --production, -h. Valued: --audit-level
- **ci**
- **config get**: Flags: --help, --json, --long, -h, -l
- **config list**: Flags: --help, --json, --long, -h, -l
- **doctor**: Flags: --help, --json, -h
- **explain**: Flags: --help, --json, -h
- **fund**: Flags: --help, --json, -h
- **i**
- **info**: Flags: --help, --json, -h
- **install**
- **isntall**
- **list**: Flags: --all, --help, --json, --link, --long, --omit, --parseable, --production, --unicode, -a, -h, -l. Valued: --depth, --prefix
- **ls**: Flags: --all, --help, --json, --link, --long, --omit, --parseable, --production, --unicode, -a, -h, -l. Valued: --depth, --prefix
- **outdated**: Flags: --help, --json, -h
- **prefix**: Flags: --help, --json, -h
- **root**: Flags: --help, --json, -h
- **run**: Allowed arguments: test, test:*
- **run-script**: Allowed arguments: test, test:*
- **test**: Flags: --help, -h. Valued: --script-shell
- **view**: Flags: --help, --json, -h
- **why**: Flags: --help, --json, -h
- Allowed standalone flags: --help, --version, -V, -h

**Examples:**

- `npm ci --ignore-scripts`
- `npm ls`
- `npm view react`
- `npm run test`
- `npm run test --script-shell=cat`
- `npm run test --script-shell cat`
- `npm test --script-shell=cat`
- `npm run-script test --script-shell=cat`

### `npx`
<p class="cmd-url"><a href="https://docs.npmjs.com/cli/commands/npx">https://docs.npmjs.com/cli/commands/npx</a></p>

- Delegates to the inner command's safety rules.
- Skips flags: --yes/-y/--no. A --package/-p spec must name the same package as the command, and its version must not be a path.

### `nvm`
<p class="cmd-url"><a href="https://github.com/nvm-sh/nvm#readme">https://github.com/nvm-sh/nvm#readme</a></p>

- **current**: Flags: --help, --lts, --no-colors, -h
- **list**: Flags: --help, --lts, --no-colors, -h
- **ls**: Flags: --help, --lts, --no-colors, -h
- **ls-remote**: Flags: --help, --lts, --no-colors, -h
- **version**: Flags: --help, --lts, --no-colors, -h
- **which**: Flags: --help, --lts, --no-colors, -h
- Allowed standalone flags: --help, --version, -V, -h

### `nx`
<p class="cmd-url"><a href="https://nx.dev/reference/commands">https://nx.dev/reference/commands</a></p>

- **format** (requires --check): Flags: --all, --base, --check, --head, --help, --uncommitted, --untracked, -h. Valued: --exclude, --files, --projects
- **graph**: Flags: --affected, --help, --open, --watch, -h. Valued: --file, --focus, --groupByFolder, --host, --port, --targets, --view
- **list**: Flags: --help, -h. Valued: --plugin
- **print-affected**: Flags: --all, --base, --head, --help, --select, --uncommitted, --untracked, -h. Valued: --exclude, --files, --type
- **report**: Flags: --help, -h
- **show**: Flags: --help, --json, -h. Valued: --projects, --type, --web
- Allowed standalone flags: --help, --version, -h

**Examples:**

- `nx graph --file ./graph.json`

### `pnpm`
<p class="cmd-url"><a href="https://pnpm.io/pnpm-cli">https://pnpm.io/pnpm-cli</a></p>

- **audit**: Flags: --help, --json, --recursive, -h, -r. Valued: --filter
- **list**: Flags: --dev, --help, --json, --long, --no-optional, --parseable, --production, --recursive, -P, -h, -r. Valued: --depth, --filter
- **ls**: Flags: --dev, --help, --json, --long, --no-optional, --parseable, --production, --recursive, -P, -h, -r. Valued: --depth, --filter
- **outdated**: Flags: --help, --json, --recursive, -h, -r. Valued: --filter
- **why**: Flags: --help, --json, --recursive, -h, -r. Valued: --filter
- Allowed standalone flags: --help, --version, -V, -h

### `turbo`
<p class="cmd-url"><a href="https://turbo.build/repo/docs/reference/command-line-reference">https://turbo.build/repo/docs/reference/command-line-reference</a></p>

- **daemon status**: Flags: --help, -h
- **ls**: Flags: --affected, --help, -h. Valued: --filter, -F
- **prune**: Flags: --docker, --help, -h. Valued: --out-dir, --scope
- **query**: Flags: --help, -h
- **run**: Flags: --affected, --cache-dir, --continue, --dry-run, --env-mode, --force, --framework-inference, --graph, --help, --no-cache, --no-daemon, --output-logs, --parallel, --summarize, --verbose, -h. Valued: --cache-workers, --color, --concurrency, --env-mode, --filter, --global-deps, --graph, --log-order, --log-prefix, --output-logs, --profile, --remote-only, --scope, --team, --token, -F. Positional args accepted
- Allowed standalone flags: --help, --version, -h

**Examples:**

- `turbo --version`
- `turbo ls`
- `turbo run build --dry-run`
- `turbo prune web`
- `turbo prune web --out-dir ./out`
- `turbo prune web --docker --out-dir ./out`

### `vitest`
<p class="cmd-url"><a href="https://vitest.dev/guide/cli.html">https://vitest.dev/guide/cli.html</a></p>

- Allowed standalone flags: --bail, --changed, --coverage, --dom, --globals, --help, --hideSkippedTests, --no-color, --no-isolate, --passWithNoTests, --reporter, --run, --silent, --ui, --update, --version, --watch, -h, -v
- Allowed valued flags: --color, --config, --dir, --environment, --exclude, --include, --maxConcurrency, --mode, --project, --root, --testTimeout, -c, -r, -t
- Bare invocation allowed

### `volta`
<p class="cmd-url"><a href="https://docs.volta.sh/reference">https://docs.volta.sh/reference</a></p>

- **list**: Flags: --current, --default, --help, -c, -d, -h. Valued: --format
- **which**: Flags: --current, --default, --help, -c, -d, -h. Valued: --format
- Allowed standalone flags: --help, --version, -V, -h

### `yarn`
<p class="cmd-url"><a href="https://yarnpkg.com/cli">https://yarnpkg.com/cli</a></p>

- **info**: Flags: --help, --json, -h
- **jest**: delegates to inner command
- **karma**: delegates to inner command
- **list**: Flags: --help, --json, --long, --production, -h. Valued: --depth, --pattern
- **ls**: Flags: --help, --json, --long, --production, -h. Valued: --depth, --pattern
- **mocha**: delegates to inner command
- **vitest**: delegates to inner command
- **why**: Flags: --help, --json, -h
- Allowed arguments: test, test:*
- Allowed standalone flags: --help, --version, -V, -h

**Examples:**

- `yarn test`
- `yarn jest spec/date_range_filter_controller.test.js`
- `yarn karma start --single-run`
- `yarn vitest run`
- `yarn list`

