# Developer Tools

### `@apidevtools/swagger-cli`
<p class="cmd-url"><a href="https://github.com/APIDevTools/swagger-cli">https://github.com/APIDevTools/swagger-cli</a></p>

- **validate**: Flags: --help, --no-schema, --no-spec, -h
- Allowed standalone flags: --help, --version, -V, -h

### `@arethetypeswrong/cli`
<p class="cmd-url"><a href="https://github.com/arethetypeswrong/arethetypeswrong.github.io">https://github.com/arethetypeswrong/arethetypeswrong.github.io</a></p>

- Allowed standalone flags: --entrypoints-legacy, --help, --no-emoji, --quiet, --version, -h, -q
- Allowed valued flags: --config-path, --entrypoints, --exclude-entrypoints, --format, --from-npm, --include-entrypoints, --pack, -f, -p

### `@astrojs/check`
<p class="cmd-url"><a href="https://docs.astro.build/en/reference/cli-reference/">https://docs.astro.build/en/reference/cli-reference/</a></p>

- Allowed standalone flags: --help, --version, --watch, -h
- Allowed valued flags: --minimumFailingSeverity, --minimumSeverity, --tsconfig
- Bare invocation allowed

### `@asyncapi/cli`
<p class="cmd-url"><a href="https://www.asyncapi.com/docs/tools/cli">https://www.asyncapi.com/docs/tools/cli</a></p>

- **diff**: Flags: --help, --log-diagnostics, --no-log-diagnostics, -h. Valued: --diagnostics-format, --fail-severity, --format, --type, -f, -t
- **validate**: Flags: --help, --log-diagnostics, --no-log-diagnostics, --score, --suppressAllWarnings, --suppressWarnings, -h. Valued: --diagnostics-format, --fail-severity, --proxyHost, --proxyPort
- Allowed standalone flags: --help, --version, -h

### `@axe-core/cli`
<p class="cmd-url"><a href="https://github.com/dequelabs/axe-core-npm/tree/develop/packages/cli">https://github.com/dequelabs/axe-core-npm/tree/develop/packages/cli</a></p>

- Allowed standalone flags: --help, --no-color, --verbose, --version, -h, -v
- Allowed valued flags: --browser, --browser-arg, --chromedriver-path, --dir, --disable, --exclude, --exit, --include, --load-delay, --rules, --tags, --timeout

**Examples:**

- `@axe-core/cli --dir ./out https://example.com`

### `@changesets/cli`
<p class="cmd-url"><a href="https://github.com/changesets/changesets/blob/main/docs/command-line-options.md">https://github.com/changesets/changesets/blob/main/docs/command-line-options.md</a></p>

- **status**: Flags: --help, --verbose, -h. Valued: --since
- Allowed standalone flags: --help, --version, -h

### `@commitlint/cli`
<p class="cmd-url"><a href="https://commitlint.js.org/reference/cli.html">https://commitlint.js.org/reference/cli.html</a></p>

- Allowed standalone flags: --color, --help, --help-url, --no-color, --print-config, --quiet, --strict, --verbose, --version, -V, -h, -q, -s
- Allowed valued flags: --config, --cwd, --edit, --env, --extends, --from, --options, --to, -E, -H, -d, -e, -f, -g, -t, -x
- Bare invocation allowed

### `@graphql-inspector/cli`
<p class="cmd-url"><a href="https://the-guild.dev/graphql/inspector/docs">https://the-guild.dev/graphql/inspector/docs</a></p>

- **coverage**: Flags: --help, -h. Valued: --header, --require, --silent, --token, -r, -t
- **diff**: Flags: --help, -h. Valued: --header, --left-header, --require, --right-header, --rule, --token, -r, -t
- **introspect**: Flags: --help, -h. Valued: --header, --require, --token, -r, -t
- **similar**: Flags: --help, -h. Valued: --header, --require, --threshold, --token, -n, -r, -t
- **validate**: Flags: --apollo, --deprecated, --help, --noStrictFragments, -h. Valued: --header, --require, --token, -r, -t
- Allowed standalone flags: --help, --version, -h

### `@herb-tools/linter`
<p class="cmd-url"><a href="https://github.com/nicholaides/herb">https://github.com/nicholaides/herb</a></p>

- Allowed standalone flags: --disable-failing, --force, --github, --help, --ignore-disable-comments, --json, --no-color, --no-custom-rules, --no-github, --no-timing, --no-wrap-lines, --simple, --truncate-lines, --version, -h, -v
- Allowed valued flags: --config-file, --fail-level, --format, --jobs, --theme, -c, -j

### `@htmlhint/htmlhint`
<p class="cmd-url"><a href="https://htmlhint.com/usage/cli/">https://htmlhint.com/usage/cli/</a></p>

- Allowed standalone flags: --help, --list, --nocolor, --version, --warn, -V, -h, -l
- Allowed valued flags: --config, --format, --ignore, --rules, --rulesdir, -R, -c, -f, -i, -r

### `@ibm/openapi-validator`
<p class="cmd-url"><a href="https://github.com/IBM/openapi-validator">https://github.com/IBM/openapi-validator</a></p>

- Allowed standalone flags: --help, --impact-score, --json, --no-colors, --summary-only, --version, -V, -h, -j, -n, -q, -s
- Allowed valued flags: --config, --log-level, --ruleset, --warnings-limit, -c, -l, -r, -w

### `@johnnymorganz/stylua-bin`
<p class="cmd-url"><a href="https://github.com/JohnnyMorganz/StyLua">https://github.com/JohnnyMorganz/StyLua</a></p>

- Requires --check, --verify.
- Allowed standalone flags: --allow-hidden, --check, --color, --help, --no-editorconfig, --respect-ignores, --search-parent-directories, --verbose, --verify, --version, -V, -h
- Allowed valued flags: --config-path, --glob, --num-threads, --output-format, -f, -g

**Examples:**

- `@johnnymorganz/stylua-bin --search-parent-directories --check src`
- `npx @johnnymorganz/stylua-bin --search-parent-directories --check src`

### `@ls-lint/ls-lint`
<p class="cmd-url"><a href="https://ls-lint.org/">https://ls-lint.org/</a></p>

- Allowed standalone flags: --debug, --version, --warn
- Allowed valued flags: --config, --error-output-format, --workdir
- Bare invocation allowed

### `@manypkg/cli`
<p class="cmd-url"><a href="https://github.com/Thinkmill/manypkg">https://github.com/Thinkmill/manypkg</a></p>

- **check**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h

### `@microsoft/api-extractor`
<p class="cmd-url"><a href="https://api-extractor.com/pages/commands/api-extractor_run/">https://api-extractor.com/pages/commands/api-extractor_run/</a></p>

- **run**: Flags: --diagnostics, --help, --local, --verbose, -h, -l, -v. Valued: --config, --typescript-compiler-folder, -c
- Allowed standalone flags: --help, --version, -h

### `@openapitools/openapi-generator-cli`
<p class="cmd-url"><a href="https://openapi-generator.tech/docs/usage/">https://openapi-generator.tech/docs/usage/</a></p>

- **validate**: Flags: --help, --recommend, -h. Valued: --auth, --input-spec, -a, -i
- Allowed standalone flags: --help, --version, -h

### `@redocly/cli`
<p class="cmd-url"><a href="https://redocly.com/docs/cli/commands">https://redocly.com/docs/cli/commands</a></p>

- **check-config**: Flags: --help, -h. Valued: --config
- **lint**: Flags: --help, --version, -h. Valued: --config, --extends, --format, --max-problems, --skip-rule
- **stats**: Flags: --help, -h. Valued: --config
- Allowed standalone flags: --help, --version, -h

### `@shopify/theme-check`
<p class="cmd-url"><a href="https://shopify.dev/docs/storefronts/themes/tools/theme-check/commands">https://shopify.dev/docs/storefronts/themes/tools/theme-check/commands</a></p>

- Allowed standalone flags: --help, --list, --no-color, --verbose, --version, -h
- Allowed valued flags: --config, --fail-level, --output, --path, -C, -o
- Bare invocation allowed

### `@stoplight/spectral-cli`
<p class="cmd-url"><a href="https://docs.stoplight.io/docs/spectral/9ffa04e052cc1-spectral-cli">https://docs.stoplight.io/docs/spectral/9ffa04e052cc1-spectral-cli</a></p>

- **lint**: Flags: --display-only-failures, --help, --quiet, --verbose, -D, -h, -v. Valued: --encoding, --fail-severity, --format, --resolver, --ruleset, --stdin-filepath, -F, -e, -f, -r
- Allowed standalone flags: --help, --version, -V, -h

### `@taplo/cli`
<p class="cmd-url"><a href="https://taplo.tamasfe.dev/">https://taplo.tamasfe.dev/</a></p>

- **check**: Flags: --help, --no-auto-config, -h. Valued: --config, --config-table
- **lint**: Flags: --help, --no-auto-config, -h. Valued: --config, --config-table, --schema
- Allowed standalone flags: --help, --version, -V, -h

### `act`
<p class="cmd-url"><a href="https://nektosact.com/">https://nektosact.com/</a></p>

- Requires --dryrun, --graph, --list, -l, -n.
- Allowed standalone flags: --dryrun, --graph, --help, --list, --version, -h, -l, -n
- Allowed valued flags: --action-offline-mode, --artifact-server-path, --container-architecture, --env, --env-file, --eventpath, --input, --job, --matrix, --platform, --pull, --remote-name, --secret, --secret-file, --var, --var-file, --workflows, -E, -P, -W, -e, -j, -s

### `age`
<p class="cmd-url"><a href="https://age-encryption.org/">https://age-encryption.org/</a></p>

- Allowed standalone flags: --armor, --decrypt, --encrypt, --help, --passphrase, --version, -a, -d, -e, -h, -p
- Allowed valued flags: --identity, --output, --recipient, --recipients-file, -R, -i, -o, -r

**Examples:**

- `age -e -r RECIP -o out.age plain.txt`
- `age --encrypt -o out.age plain.txt`
- `age -ea -r RECIP -o out.age plain.txt`

### `allume`
<p class="cmd-url"><a href="https://museapp.com/cli-setup/">https://museapp.com/cli-setup/</a></p>

Aliases: `muse`

- **board-content**: Flags: --help, -h
- **board-create**: Flags: --help, -h. Valued: --workspace
- **card-content**: Flags: --help, -h
- **card-move**: Flags: --help, -h
- **delete**: Flags: --help, -h
- **list-workspaces**: Flags: --help, -h
- **note-create**: Flags: --help, -h. Valued: --board, --workspace
- **open**: Flags: --help, -h
- **search**: Flags: --help, -h. Valued: --workspace, --type
- **url-create**: Flags: --help, -h. Valued: --board, --workspace
- Allowed standalone flags: --help, --version, -V, -h

**Examples:**

- `allume --version`
- `allume list-workspaces`
- `allume search 'kanban'`
- `allume board-content abc123`
- `allume card-content xyz789`
- `allume open card xyz789`
- `allume note-create 'Quick note'`
- `allume url-create https://example.com`
- `allume board-create 'New Project'`
- `allume card-move xyz789 def456`
- `allume delete card xyz789`
- `muse list-workspaces`

### `ansible-lint`
<p class="cmd-url"><a href="https://ansible.readthedocs.io/projects/lint/">https://ansible.readthedocs.io/projects/lint/</a></p>

- Allowed standalone flags: --fix, --force-color, --format, --generate-ignore, --help, --list-rules, --list-tags, --nocolor, --offline, --parseable, --parseable-severity, --profile, --quiet, --strict, --verbose, --version, -L, -T, -h, -q, -v
- Allowed valued flags: --config-file, --exclude, --ignore-file, --profile, --project-dir, --rulesdir, --show-relpath, --skip-list, --tags, --warn-list, --write, -c, -r, -t, -w, -x
- Bare invocation allowed

### `app-sso`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/app-sso.1.html">https://keith.github.io/xcode-man-pages/app-sso.1.html</a></p>

- Allowed standalone flags: --listrealms, --messages, --state, --help, -h, -l, -m, -s, -v
- Allowed valued flags: --realminfo, --sitecode, -i

### `argocd`
<p class="cmd-url"><a href="https://argo-cd.readthedocs.io/en/stable/user-guide/commands/argocd/">https://argo-cd.readthedocs.io/en/stable/user-guide/commands/argocd/</a></p>

- **completion**: Flags: --help, -h. Positional args accepted
- **context**: Flags: --current, --delete, --help, -h
- **help**: Positional args accepted
- **version**: Flags: --client, --grpc-web, --help, --insecure, --loglevel, --output, --server, --short, -h. Valued: --auth-token, --client-crt, --client-crt-key, --config, --core, --grpc-web-root-path, --http-retry-max, --kube-context, --loglevel, --output, --plaintext, --port-forward-namespace, --server, --server-crt
- Allowed standalone flags: --help, --version, -h, -v

### `asciidoctor`
<p class="cmd-url"><a href="https://docs.asciidoctor.org/asciidoctor/latest/cli/">https://docs.asciidoctor.org/asciidoctor/latest/cli/</a></p>

- Allowed standalone flags: --embedded, --help, --no-header-footer, --quiet, --safe, --section-numbers, --sourcemap, --timings, --trace, --verbose, --version, --warnings, -V, -e, -h, -n, -q, -s, -t, -v, -w
- Allowed valued flags: --attribute, --backend, --base-dir, --destination-dir, --doctype, --eruby, --failure-level, --log-level, --out-file, --safe-mode, --source-dir, -B, -D, -R, -S, -a, -b, -d, -o

### `assetutil`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/assetutil.1.html">https://keith.github.io/xcode-man-pages/assetutil.1.html</a></p>

- Allowed standalone flags: -V, -I, -Z, -T
- Allowed valued flags: -i, -s, -p, -M, -g, -h, -t, -c, -o, -n

### `astro`
<p class="cmd-url"><a href="https://docs.astro.build/en/reference/cli-reference/">https://docs.astro.build/en/reference/cli-reference/</a></p>

- **build**: Flags: --devOutput, --force, --help, --no-deploy, -h. Valued: --config, --mode, --root, --site
- **check**: Flags: --help, --minimumFailingSeverity, --minimumSeverity, --noSync, --watch, -h, -w. Valued: --root, --tsconfig
- **help**: Positional args accepted
- **info**: Flags: --help, -h. Valued: --root
- **sync**: Flags: --help, -h. Valued: --config, --mode, --root
- **telemetry disable**: Flags: --help, -h
- **telemetry enable**: Flags: --help, -h
- **telemetry reset**: Flags: --help, -h
- **version**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h, -v

**Examples:**

- `astro build --root ./site`
- `astro build --config ./astro.config.mjs`

### `automator`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/automator.1.html">https://keith.github.io/xcode-man-pages/automator.1.html</a></p>

- Allowed standalone flags: -v
- Allowed valued flags: -i, -D

### `ava`
<p class="cmd-url"><a href="https://github.com/avajs/ava">https://github.com/avajs/ava</a></p>

- Allowed standalone flags: --color, --config, --fail-fast, --help, --match, --no-color, --reset-cache, --serial, --tap, --update-snapshots, --verbose, --version, --watch, -c, -h, -m, -s, -t, -u, -v, -w
- Allowed valued flags: --concurrency, --config, --timeout, --watch, --watcher-debug, -T
- Bare invocation allowed

**Examples:**

- `ava test/a.js`
- `ava --config ./ava.config.js`

### `biome`
<p class="cmd-url"><a href="https://biomejs.dev/reference/cli/">https://biomejs.dev/reference/cli/</a></p>

Aliases: `@biomejs/biome`

- **check**: Flags: --colors, --help, --json-formatter, --no-errors-on-unmatched, --quiet, --verbose, -h. Valued: --config-path, --max-diagnostics, --stdin-file-path, --vcs-root
- **ci**: Flags: --colors, --help, --json-formatter, --no-errors-on-unmatched, --quiet, --verbose, -h. Valued: --config-path, --max-diagnostics
- **format**: Flags: --colors, --help, --json-formatter, --no-errors-on-unmatched, --quiet, --verbose, -h. Valued: --config-path, --indent-style, --indent-width, --line-width, --stdin-file-path
- **lint**: Flags: --colors, --help, --json-formatter, --no-errors-on-unmatched, --quiet, --verbose, -h. Valued: --config-path, --max-diagnostics, --stdin-file-path, --vcs-root
- Allowed standalone flags: --help, --version, -V, -h

### `black`
<p class="cmd-url"><a href="https://black.readthedocs.io/en/stable/usage_and_configuration/the_basics.html">https://black.readthedocs.io/en/stable/usage_and_configuration/the_basics.html</a></p>

- Requires --check, --diff.
- Allowed standalone flags: --check, --diff, --color, --no-color, --fast, --quiet, --verbose, --help, --version
- Allowed valued flags: --config, --exclude, --extend-exclude, --include, --line-length, --target-version, -l, -t

### `borg`
<p class="cmd-url"><a href="https://borgbackup.readthedocs.io/en/stable/usage/general.html">https://borgbackup.readthedocs.io/en/stable/usage/general.html</a></p>

- **check**: Flags: --archives-only, --help, --repository-only, --save-space, --verify-data, -h. Valued: --first, --last, --match-archives, --max-duration, --prefix, --sort-by, -a. Positional args accepted
- **config**: Flags: --cache, --help, --list, -c, -h
- **diff**: Flags: --exclude-caches, --help, --json-lines, --numeric-ids, --sort, -h. Valued: --exclude, --exclude-from, --exclude-if-present, --patterns-from. Positional args accepted
- **help**: Positional args accepted
- **info**: Flags: --help, --json, -h. Valued: --exclude, --exclude-from, --first, --last, --match-archives, --patterns-from, --sort-by, -a, -e. Positional args accepted
- **list**: Flags: --help, --json, --json-lines, --short, -h. Valued: --exclude, --exclude-from, --first, --format, --last, --match-archives, --patterns-from, --sort-by, -a, -e. Positional args accepted
- **version**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h, -V

**Examples:**

- `borg check repo`
- `borg config repo`
- `borg list repo`
- `borg info repo`
- `borg version`

### `brakeman`
<p class="cmd-url"><a href="https://brakemanscanner.org/docs/options/">https://brakemanscanner.org/docs/options/</a></p>

- Allowed standalone flags: --checks, --faster, --ignore-protected, --no-branching, --rails3, --rails4, --rails5, --rails6, --rails7, --rails8, --routes, --color, --compare, --confidence-level, --debug, --ensure-ignore-notes, --ensure-latest, --exit-on-error, --exit-on-warn, --force-scan, --help, --ignore-config-empty, --interactive-ignore, --list-checks, --list-optional-checks, --no-assume-routes, --no-color, --no-exit-on-error, --no-exit-on-warn, --no-highlights, --no-pager, --no-progress, --no-summary, --no-threads, --pager, --progress, --quiet, --rake, --report-direct, --run-all-checks, --separate-models, --show-ignored, --summary, --table-width, --threads, --version, -A, -d, -h, -q
- Allowed valued flags: --add-checks-path, --allow-check, --app-path, --branch-limit, --check-arguments, --config-file, --except, --format, --ignore-config, --message-limit, --min-confidence, --only-files, --output, --parser-timeout, --path, --safe-methods, --skip-checks, --skip-files, --skip-libs, -c, -f, -o, -p, -w
- Bare invocation allowed

### `branchdiff`
<p class="cmd-url"><a href="https://github.com/michaeldhopkins/branchdiff">https://github.com/michaeldhopkins/branchdiff</a></p>

- Allowed standalone flags: --diff, --help, --no-auto-fetch, --print, --version, -V, -d, -h, -p
- Bare invocation allowed

### `bundler-audit`
<p class="cmd-url"><a href="https://github.com/rubysec/bundler-audit">https://github.com/rubysec/bundler-audit</a></p>

Aliases: `bundle-audit`

- **check**: Flags: --help, --no-update, --quiet, --update, --verbose, -h, -q, -v. Valued: --config, --format, --gemfile-lock, --ignore, --output
- **stats**: Flags: --help, -h
- **update**: Flags: --help, --quiet, -h, -q
- **version**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h, -V

**Examples:**

- `bundler-audit check --format json --output ./audit.json`

### `bw`
<p class="cmd-url"><a href="https://bitwarden.com/help/cli/">https://bitwarden.com/help/cli/</a></p>

- **completion**: Flags: --help, -h. Valued: --shell
- **encode**: Flags: --help, -h
- **fingerprint**: Flags: --help, -h. Positional args accepted
- **get**: Positional args accepted
- **help**: Positional args accepted
- **list**: Positional args accepted
- **pending**: Flags: --help, -h. Positional args accepted
- **status**: Flags: --help, -h
- **template**: Flags: --help, --pretty, -h. Positional args accepted
- **version**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h, -v

### `c8`
<p class="cmd-url"><a href="https://github.com/bcoe/c8">https://github.com/bcoe/c8</a></p>

- **check-coverage**: Flags: --help, -h. Valued: --branches, --functions, --lines, --per-file, --statements
- **help**: Positional args accepted
- **report**: Flags: --all, --allowExternal, --clean, --help, -h. Valued: --reporter, --reports-dir, --temp-directory, -r
- Allowed standalone flags: --help, --version, -h, -v

**Examples:**

- `c8 report --reports-dir ./coverage`

### `chronic`
<p class="cmd-url"><a href="https://joeyh.name/code/moreutils/">https://joeyh.name/code/moreutils/</a></p>

- Allowed standalone flags: --help, -e, -v

### `clang`
<p class="cmd-url"><a href="https://clang.llvm.org/docs/CommandGuide/clang.html">https://clang.llvm.org/docs/CommandGuide/clang.html</a></p>

Aliases: `clang++`

- Allowed standalone flags: --help, --version, -v

### `cloc`
<p class="cmd-url"><a href="https://github.com/AlDanial/cloc#readme">https://github.com/AlDanial/cloc#readme</a></p>

- Allowed standalone flags: --3, --autoconf, --by-file, --by-file-by-lang, --by-percent, --categorized, --counted, --diff, --diff-list-file, --docstring-as-code, --follow-links, --force-lang-def, --found-langs, --git, --help, --hide-rate, --ignored, --include-content, --json, --md, --no-autogen, --no3, --opt-match-d, --opt-match-f, --opt-not-match-d, --opt-not-match-f, --original-dir, --progress-rate, --quiet, --sdir, --show-ext, --show-lang, --show-os, --show-stored-lang, --skip-uniqueness, --sql-append, --strip-comments, --sum-one, --sum-reports, --unicode, --use-sloccount, --v, --vcs, --version, --xml, --yaml, -V, -h, -v
- Allowed valued flags: --config, --csv-delimiter, --diff-alignment, --diff-timeout, --exclude-content, --exclude-dir, --exclude-ext, --exclude-lang, --exclude-list-file, --force-lang, --fullpath, --include-ext, --include-lang, --lang-no-ext, --list-file, --match-d, --match-f, --not-match-d, --not-match-f, --out, --read-binary-files, --read-lang-def, --report-file, --script-lang, --skip-archive, --sql, --sql-project, --sql-style, --timeout, --write-lang-def

### `compression_tool`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/compression_tool.1.html">https://keith.github.io/xcode-man-pages/compression_tool.1.html</a></p>

- Allowed standalone flags: -encode, -decode, -v, -h
- Allowed valued flags: -a, -A, -b, -t, -i, -o

### `concurrently`
<p class="cmd-url"><a href="https://github.com/open-cli-tools/concurrently">https://github.com/open-cli-tools/concurrently</a></p>

- Allowed standalone flags: --help, --version, -h, -v

### `consul`
<p class="cmd-url"><a href="https://developer.hashicorp.com/consul/commands">https://developer.hashicorp.com/consul/commands</a></p>

- **help**: Positional args accepted
- **info**: Flags: --help, -h. Valued: -http-addr, -token, -token-file
- **members**: Flags: --detailed, --help, --wan, -detailed, -h, -wan. Valued: -filter, -format, -http-addr, -status, -token, -token-file
- **validate**: Flags: --help, --quiet, -h, -quiet. Valued: -config-format. Positional args accepted
- **version**: Flags: --help, -format, -h. Valued: -format
- Allowed standalone flags: --help, --version, -h, -v

**Examples:**

- `consul members -token-file ./token`

### `convert`
<p class="cmd-url"><a href="https://imagemagick.org/script/convert.php">https://imagemagick.org/script/convert.php</a></p>

- Hyphen-prefixed positional arguments accepted

### `cucumber`
<p class="cmd-url"><a href="https://cucumber.io/docs/cucumber/api/#running-cucumber">https://cucumber.io/docs/cucumber/api/#running-cucumber</a></p>

- Allowed standalone flags: --backtrace, --color, --dry-run, --expand, --guess, --help, --i18n-keywords, --i18n-languages, --init, --no-color, --no-diff, --no-multiline, --no-snippets, --no-source, --no-strict, --publish, --publish-quiet, --quiet, --retry, --snippets, --strict, --verbose, --version, --wip, -V, -b, -d, -e, -h, -q
- Allowed valued flags: --ci-environment, --format, --format-options, --language, --lines, --name, --order, --out, --profile, --require, --require-module, --retry, --tags, -f, -i, -l, -n, -o, -p, -r, -t
- Bare invocation allowed

### `cucumber-js`
<p class="cmd-url"><a href="https://github.com/cucumber/cucumber-js">https://github.com/cucumber/cucumber-js</a></p>

Aliases: `@cucumber/cucumber`

- Allowed standalone flags: --dry-run, --exit, --fail-fast, --force-exit, --help, --profile, --publish, --publish-quiet, --strict, --no-strict, --version, -V, -h, -x
- Allowed valued flags: --backtrace, --config, --format, --format-options, --i18n-keywords, --language, --name, --order, --paths, --require, --require-module, --retry, --retry-tag-filter, --tags, --world-parameters, -b, -c, -f, -i, -n, -p, -r, -t, -w
- Bare invocation allowed

**Examples:**

- `cucumber-js`

### `dasel`
<p class="cmd-url"><a href="https://daseldocs.tomwright.me/">https://daseldocs.tomwright.me/</a></p>

- Allowed standalone flags: --colour, --compact, --help, --length, --multiple, --no-colour, --null, --plain, --root, --unstable, --version, -h, -m, -n
- Allowed valued flags: --config, --file, --in, --out, --parser, --read, --read-flag, --rw-flag, --selector, --var, --write, --write-flag, -c, -f, -i, -o, -p, -r, -s, -w
- Bare invocation allowed

**Examples:**

- `dasel`
- `dasel --version`
- `dasel -f data.json '.foo'`
- `dasel --file data.json --selector '.foo.bar'`
- `dasel -f data.json --in json --out yaml '.foo'`

### `dawn`
<p class="cmd-url"><a href="https://github.com/thesp0nge/dawnscanner">https://github.com/thesp0nge/dawnscanner</a></p>

- **help**: Positional args accepted
- **kb find**: Flags: --debug, --help, --verbose, -h
- **kb lint**: Flags: --debug, --help, --verbose, -h
- **kb list**: Flags: --debug, --help, --verbose, -h
- **kb status**: Flags: --debug, --help, --verbose, -h
- **scan**: Flags: --count, --debug, --dependencies, --exit-on-warn, --gemfile, --help, --verbose, -C, -G, -d, -h, -z. Valued: --config-file, --output, --report-format, --skip, -F, -O, -S, -c. Positional args accepted
- Allowed standalone flags: --help, --version, -h, -v

**Examples:**

- `dawn scan --output ./dawn-report.json .`

### `depcheck`
<p class="cmd-url"><a href="https://github.com/depcheck/depcheck">https://github.com/depcheck/depcheck</a></p>

- Allowed standalone flags: --help, --ignore-bin-package, --json, --oneline, --skip-missing, --version
- Allowed valued flags: --config, --detectors, --ignore-dirs, --ignore-path, --ignore-patterns, --ignores, --parsers, --specials
- Bare invocation allowed

### `depcruise`
<p class="cmd-url"><a href="https://github.com/sverweij/dependency-cruiser">https://github.com/sverweij/dependency-cruiser</a></p>

Aliases: `dependency-cruise`

- Allowed standalone flags: --cache, --config, --detect-jsc-paths, --help, --ignore-known, --init, --metrics, --no-cache, --no-config, --no-progress, --preserve-symlinks, --validate, --verbose, --version, -V, -h, -v
- Allowed valued flags: --baseline, --exclude, --focus, --focus-depth, --ignore-known, --include-only, --max-depth, --module-systems, --output-to, --output-type, --prefix, --reaches, --ts-config, --ts-pre-compilation-deps, --validate, --webpack-config, -T, -X, -d, -f, -x

**Examples:**

- `depcruise --output-to ./deps.json src`
- `depcruise -f ./deps.dot -T dot src`

### `DeRez`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/DeRez.1.html">https://keith.github.io/xcode-man-pages/DeRez.1.html</a></p>

- Allowed standalone flags: -c, -compatible, -e, -escape, -noResolve, -p, -rd, -useDF
- Allowed valued flags: -d, -define, -i, -is, -isysroot, -m, -maxstringsize, -only, -s, -script, -skip, -u, -undef
- Hyphen-prefixed positional arguments accepted

### `desdp`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/desdp.1.html">https://keith.github.io/xcode-man-pages/desdp.1.html</a></p>

- Positional arguments only

### `devbox`
<p class="cmd-url"><a href="https://www.jetify.com/devbox/docs/">https://www.jetify.com/devbox/docs/</a></p>

- **info**: Flags: --help, --json, --markdown, -h
- **list**: Flags: --help, -h
- **search**: Flags: --help, -h
- **version**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h

### `difft`
<p class="cmd-url"><a href="https://difftastic.wilfred.me.uk/">https://difftastic.wilfred.me.uk/</a></p>

Aliases: `difftastic`

- Allowed standalone flags: --check-only, --help, --list-languages, --missing-as-empty, --skip-unchanged, --strip-cr, --version
- Allowed valued flags: --background, --byte-limit, --color, --context, --display, --graph-limit, --language, --override, --parse-error-limit, --sort-paths, --syntax-highlight, --tab-width, --width

### `dot`
<p class="cmd-url"><a href="https://graphviz.org/doc/info/command.html">https://graphviz.org/doc/info/command.html</a></p>

Aliases: `neato`, `twopi`, `circo`, `fdp`, `sfdp`, `patchwork`, `osage`, `nop`

- Allowed standalone flags: --help, -?, -O, -P, -V, -q, -v, -x, -y
- Allowed valued flags: -A, -E, -G, -K, -N, -T, -n, -o, -s

**Examples:**

- `dot -Tpng graph.dot -o out.png`
- `dot -Tsvg graph.dot`
- `neato -Tpdf graph.dot -o out.pdf`
- `dot -V`
- `dot -Kfdp -Tpng graph.dot -O`

### `drizzle-kit`
<p class="cmd-url"><a href="https://orm.drizzle.team/docs/kit-overview">https://orm.drizzle.team/docs/kit-overview</a></p>

- **check**: Flags: --help, -h. Valued: --config, --out
- **export**: Flags: --help, --sql, -h. Valued: --config
- **generate**: Flags: --breakpoints, --help, -h, --verbose. Valued: --config, --custom, --name, --out, --schema
- **help**: Positional args accepted
- **up**: Flags: --help, -h. Valued: --config, --out
- Allowed standalone flags: --help, --version, -h, -v

### `duf`
<p class="cmd-url"><a href="https://github.com/muesli/duf">https://github.com/muesli/duf</a></p>

- Allowed standalone flags: --all, --help, --hide-fs, --hide-mp, --inodes, --json, --version, --warnings
- Allowed valued flags: --only, --output, --sort, --style, --theme, --width
- Bare invocation allowed

### `editorconfig-checker`
<p class="cmd-url"><a href="https://github.com/editorconfig-checker/editorconfig-checker">https://github.com/editorconfig-checker/editorconfig-checker</a></p>

Aliases: `ec`

- Allowed standalone flags: --debug, --disable-end-of-line, --disable-indent-size, --disable-indentation, --disable-insert-final-newline, --disable-max-line-length, --disable-trim-trailing-whitespace, --dry-run, --exclude, --format, --help, --ignore-defaults, --init, --list, --no-color, --quiet, --show-version, --verbose, --version, -config, -debug, -disable-end-of-line, -disable-indent-size, -disable-indentation, -disable-insert-final-newline, -disable-max-line-length, -disable-trim-trailing-whitespace, -dry-run, -exclude, -format, -h, -help, -ignore-defaults, -init, -list, -no-color, -quiet, -v, -verbose, -version
- Allowed valued flags: --config, --exclude, --format, -config, -exclude, -format
- Bare invocation allowed
- Hyphen-prefixed positional arguments accepted

### `eleventy`
<p class="cmd-url"><a href="https://www.11ty.dev/docs/usage/">https://www.11ty.dev/docs/usage/</a></p>

Aliases: `@11ty/eleventy`

- Allowed standalone flags: --dryrun, --formats, --help, --ignore-initial, --incremental, --input, --output, --quiet, --running-as-server, --to, --version, -h, -q
- Allowed valued flags: --config, --input, --output, --port, --pathprefix, --to, --what
- Bare invocation allowed

### `elixir`
<p class="cmd-url"><a href="https://hexdocs.pm/elixir/main/elixir-cmd.html">https://hexdocs.pm/elixir/main/elixir-cmd.html</a></p>

- Allowed standalone flags: --help, --version, -h, -v

### `entr`
<p class="cmd-url"><a href="https://eradman.com/entrproject/">https://eradman.com/entrproject/</a></p>

- Allowed standalone flags: --help, --version, -h

### `erb_lint`
<p class="cmd-url"><a href="https://github.com/Shopify/erb_lint">https://github.com/Shopify/erb_lint</a></p>

Aliases: `erblint`

- Allowed standalone flags: --allow-no-files, --autocorrect, --clear-cache, --color, --enable-all-linters, --fail-level, --help, --no-color, --quiet, --stats, --verbose, --version, -a, -h, -q
- Allowed valued flags: --config, --custom-rule-files, --disable-linters, --enable-linters, --exclude, --format, --lint-all, --stdin, -c, -f
- Bare invocation allowed

### `erl`
<p class="cmd-url"><a href="https://www.erlang.org/docs/26/man/erl">https://www.erlang.org/docs/26/man/erl</a></p>

- Allowed standalone flags: --help, --version, -h

### `errno`
<p class="cmd-url"><a href="https://joeyh.name/code/moreutils/">https://joeyh.name/code/moreutils/</a></p>

- Allowed standalone flags: --help, --list, --search, -l, -s
- Hyphen-prefixed positional arguments accepted

### `esbuild`
<p class="cmd-url"><a href="https://esbuild.github.io/">https://esbuild.github.io/</a></p>

- Allowed standalone flags: --allow-overwrite, --bundle, --color, --help, --keep-names, --metafile, --minify, --minify-identifiers, --minify-syntax, --minify-whitespace, --no-color, --preserve-symlinks, --public-path, --source-root, --sourcefile, --sourcemap, --sources-content, --splitting, --tree-shaking, --version, --write, -h
- Allowed valued flags: --abi-target, --alias, --analyze, --asset-names, --banner, --chunk-names, --charset, --conditions, --define, --drop, --drop-labels, --entry-names, --external, --footer, --format, --global-name, --ignore-annotations, --inject, --jsx, --jsx-dev, --jsx-factory, --jsx-fragment, --jsx-import-source, --jsx-side-effects, --legal-comments, --line-limit, --loader, --log-level, --log-limit, --log-override, --main-fields, --mangle-cache, --mangle-props, --mangle-quoted, --out-extension, --outbase, --outdir, --outfile, --packages, --platform, --pure, --reserve-props, --resolve-extensions, --supported, --target, --tsconfig, --tsconfig-raw
- Bare invocation allowed

### `eslint`
<p class="cmd-url"><a href="https://eslint.org/docs/latest/use/command-line-interface">https://eslint.org/docs/latest/use/command-line-interface</a></p>

- Allowed standalone flags: --cache, --color, --debug, --env-info, --help, --init, --no-color, --no-eslintrc, --no-inline-config, --print-config, --quiet, --version, -h, -v
- Allowed valued flags: --cache-location, --config, --env, --ext, --format, --global, --ignore-path, --ignore-pattern, --max-warnings, --no-error-on-unmatched-pattern, --output-file, --parser, --parser-options, --plugin, --resolve-plugins-relative-to, --rule, --rulesdir, -c, -f, -o

### `fasterer`
<p class="cmd-url"><a href="https://github.com/DamirSvrtan/fasterer">https://github.com/DamirSvrtan/fasterer</a></p>

- Allowed standalone flags: --help, --version, -h, -v
- Bare invocation allowed
- Hyphen-prefixed positional arguments accepted

### `fileproviderctl`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/fileproviderctl.1.html">https://keith.github.io/xcode-man-pages/fileproviderctl.1.html</a></p>

- **dump**: Flags: --help, -h
- **enumerate**: Flags: --help, -h
- **ls**: Flags: --help, -h
- **validate**: Flags: --help, -h
- Allowed standalone flags: --help, -h

### `fileurltool`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/fileurltool.1.html">https://keith.github.io/xcode-man-pages/fileurltool.1.html</a></p>

- **check**: Flags: --by-path, --by-ref, --help, -h
- **get**: Flags: --by-path, --by-ref, --cf1, --cfm, --ns1, --nsm, --print-type, --print-cache, --leaks, --help, -h
- **getflags**: Flags: --by-path, --by-ref, --help, -h
- **getvolflags**: Flags: --by-path, --by-ref, --help, -h
- **keys**: Flags: --help, -h
- Allowed standalone flags: --help, -h

### `flake8`
<p class="cmd-url"><a href="https://flake8.pycqa.org/en/latest/user/invocation.html">https://flake8.pycqa.org/en/latest/user/invocation.html</a></p>

- Allowed standalone flags: --benchmark, --count, --help, --quiet, --show-pep8, --show-source, --statistics, --verbose, --version, -V, -h, -q, -v
- Allowed valued flags: --config, --exclude, --extend-exclude, --extend-ignore, --filename, --format, --ignore, --max-complexity, --max-line-length, --output-file, --per-file-ignores, --select
- Bare invocation allowed

### `flay`
<p class="cmd-url"><a href="https://github.com/seattlerb/flay">https://github.com/seattlerb/flay</a></p>

- Allowed standalone flags: --diff, --help, --liberal, --summary, --verbose, --version, -d, -h, -l, -s, -v
- Allowed valued flags: --fuzzy, --mass, --timeout, -#, -f, -m, -t
- Hyphen-prefixed positional arguments accepted

### `flog`
<p class="cmd-url"><a href="https://github.com/seattlerb/flog">https://github.com/seattlerb/flog</a></p>

- Allowed standalone flags: --all, --blame, --continue, --details, --group, --help, --methods-only, --quiet, --score, --verbose, --version, -a, -b, -c, -d, -g, -h, -m, -q, -s, -v, --18, --19
- Allowed valued flags: --extra-options, --include, --require, -I, -e, -r
- Hyphen-prefixed positional arguments accepted

### `fpm`
<p class="cmd-url"><a href="https://fpm.readthedocs.io/">https://fpm.readthedocs.io/</a></p>

- Allowed standalone flags: --debug, --debug-workspace, --force, --help, --no-auto-depends, --no-depends, --source-date-epoch-from-changelog, --template-scripts, --verbose, --version, -f, -h
- Allowed valued flags: --after-install, --after-remove, --after-upgrade, --architecture, --before-install, --before-remove, --before-upgrade, --category, --chdir, --config-files, --conflicts, --depends, --description, --directories, --epoch, --exclude, --exclude-file, --fpm-options-file, --input-type, --inputs, --iteration, --license, --log, --maintainer, --name, --output-type, --package, --package-name-suffix, --prefix, --provides, --replaces, --source-date-epoch-default, --template-value, --url, --vendor, --version, --workdir, -C, -S, -a, -d, -m, -n, -p, -s, -t, -v, -x

**Examples:**

- `fpm --workdir ./tmp ./pkg`

### `frames`
<p class="cmd-url"><a href="https://github.com/viticci/frames-cli">https://github.com/viticci/frames-cli</a></p>

- Allowed standalone flags: --help, --version, -h, -V, --json, --copy, --merge, -m, --no-scale, -f, --no-subfolder
- Allowed valued flags: --color, -c, --spacing, -s, --batch, -b, --output, -o, --device, -d, --subfolder, --assets
- Hyphen-prefixed positional arguments accepted

### `fzf`
<p class="cmd-url"><a href="https://github.com/junegunn/fzf#readme">https://github.com/junegunn/fzf#readme</a></p>



**Examples:**

- `eval "$(fzf --bash)"`
- `eval "$(fzf --zsh)"`
- `eval "$(fzf --fish)"`
- `eval "$(fzf --nushell)"`

### `gatsby`
<p class="cmd-url"><a href="https://www.gatsbyjs.com/docs/reference/gatsby-cli/">https://www.gatsbyjs.com/docs/reference/gatsby-cli/</a></p>

- **build**: Flags: --graphql-tracing, --help, --log-pages, --no-color, --no-uglify, --open-tracing-config-file, --prefix-paths, --profile, --verbose, --write-to-file, -V, -h
- **clean**: Flags: --help, -h
- **help**: Positional args accepted
- **info**: Flags: --clipboard, --help, -h, -C
- **telemetry**: Flags: --disable, --enable, --help, -d, -e, -h
- **version**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h, -v

### `gcc`
<p class="cmd-url"><a href="https://gcc.gnu.org/onlinedocs/gcc/Overall-Options.html">https://gcc.gnu.org/onlinedocs/gcc/Overall-Options.html</a></p>

Aliases: `g++`, `cc`, `c++`

- Allowed standalone flags: --help, --version, -v

### `ghostty`
<p class="cmd-url"><a href="https://ghostty.org/docs/help/cli">https://ghostty.org/docs/help/cli</a></p>

- **+crash-report**: Flags: --help
- **+help**: Flags: --help
- **+list-actions**: Flags: --docs, --help
- **+list-colors**: Flags: --help, --plain
- **+list-fonts**: Flags: --help, --bold, --italic. Valued: --family, --style, --bold, --italic
- **+list-keybinds**: Flags: --default, --docs, --help, --plain
- **+list-themes**: Flags: --help, --path, --plain. Valued: --color
- **+show-config**: Flags: --changes-only, --default, --docs, --help
- **+show-face**: Flags: --help. Valued: --cp, --string
- **+validate-config**: Flags: --help. Valued: --config-file
- **+version**: Flags: --help
- Allowed standalone flags: --help, --version

**Examples:**

- `ghostty +list-actions`
- `ghostty +list-keybinds --default --plain`
- `ghostty +list-fonts --family=Menlo`
- `ghostty +show-config --changes-only`
- `ghostty +validate-config --config-file=./ghostty.conf`

### `gitleaks`
<p class="cmd-url"><a href="https://github.com/gitleaks/gitleaks">https://github.com/gitleaks/gitleaks</a></p>

- **detect**: Flags: --help, --no-banner, --no-color, --redact, --verbose, -h, -v. Valued: --baseline-path, --config, --exit-code, --gitleaks-ignore-path, --log-level, --max-target-megabytes, --report-format, --report-path, --source, -c, -l, -r, -s
- **protect**: Flags: --help, --no-banner, --no-color, --redact, --staged, --verbose, -h, -v. Valued: --config, --exit-code, --gitleaks-ignore-path, --log-level, --max-target-megabytes, --report-format, --report-path, --source, -c, -l, -r, -s
- **version**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h

**Examples:**

- `gitleaks detect`
- `gitleaks detect --report-path report.json`
- `gitleaks protect --staged -r build/report.json`

### `gpg`
<p class="cmd-url"><a href="https://www.gnupg.org/documentation/manuals/gnupg/Invoking-GPG.html">https://www.gnupg.org/documentation/manuals/gnupg/Invoking-GPG.html</a></p>

- Requires --check-sigs, --check-trustdb, --fingerprint, --list-config, --list-keys, --list-public-keys, --list-secret-keys, --list-sigs, --list-trustdb, --print-md, --show-keys, --show-sigs, --version, -K, -k.
- Allowed standalone flags: --check-sigs, --check-trustdb, --fingerprint, --help, --list-config, --list-keys, --list-options, --list-public-keys, --list-secret-keys, --list-sigs, --list-trustdb, --no-tty, --print-md, --quiet, --show-keys, --show-sigs, --verbose, --version, -K, -h, -k, -q, -v
- Allowed valued flags: --digest-algo, --homedir, --keyring

**Examples:**

- `gpg --list-keys`
- `gpg -k`
- `gpg --fingerprint`
- `gpg --version`

### `gron`
<p class="cmd-url"><a href="https://github.com/tomnomnom/gron">https://github.com/tomnomnom/gron</a></p>

- Allowed standalone flags: --help, --json, --monochrome, --no-sort, --stream, --ungron, --values, --version, -c, -j, -k, -m, -s, -u, -v
- Bare invocation allowed

### `grype`
<p class="cmd-url"><a href="https://github.com/anchore/grype">https://github.com/anchore/grype</a></p>

- Allowed standalone flags: --add-cpes-if-none, --by-cve, --help, --only-fixed, --only-notfixed, --quiet, --verbose, --version, -h, -q, -v
- Allowed valued flags: --config, --distro, --exclude, --fail-on, --file, --key, --name, --output, --platform, --scope, -c, -o
- Hyphen-prefixed positional arguments accepted

### `haml-lint`
<p class="cmd-url"><a href="https://github.com/sds/haml-lint">https://github.com/sds/haml-lint</a></p>

- Allowed standalone flags: --auto-correct, --auto-correct-all, --auto-gen-config, --color, --debug, --display-cop-names, --fail-fast, --help, --no-color, --no-summary, --parallel, --show-linters, --show-reporters, --stdin, --trace, --version, -A, -a, -d, -h, -p, -v
- Allowed valued flags: --config, --exclude, --exclude-linter, --fail-level, --file, --format, --include-linter, --reporter, -c, -e, -f, -i, -r, -x
- Bare invocation allowed

### `hdiutil`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/hdiutil.1.html">https://keith.github.io/xcode-man-pages/hdiutil.1.html</a></p>

- **checksum**: Flags: -verbose, -quiet, -debug, -plist, -puppetstrings, -help, -h. Valued: -imagekey, -srcimagekey, -type
- **help**: Positional args accepted
- **imageinfo**: Flags: -verbose, -quiet, -debug, -plist, -puppetstrings, -format, -checksum, -encryption, -bookmark, -help, -h. Valued: -imagekey, -srcimagekey
- **info**: Flags: -verbose, -quiet, -debug, -plist, -puppetstrings, -help, -h
- **isencrypted**: Flags: -verbose, -quiet, -debug, -plist, -puppetstrings, -help, -h
- **plugins**: Flags: -verbose, -quiet, -debug, -plist, -puppetstrings, -help, -h
- **pmap**: Flags: -verbose, -quiet, -debug, -plist, -puppetstrings, -help, -h
- **udifderez**: Flags: -verbose, -quiet, -debug, -plist, -puppetstrings, -help, -h. Valued: -xml
- **verify**: Flags: -verbose, -quiet, -debug, -plist, -puppetstrings, -help, -h. Valued: -imagekey, -srcimagekey
- Allowed standalone flags: --help, -h

### `helmfile`
<p class="cmd-url"><a href="https://helmfile.readthedocs.io/">https://helmfile.readthedocs.io/</a></p>

- **cache info**: Flags: --help, -h
- **cache list**: Flags: --help, -h
- **diff**: Flags: --context, --detailed-exitcode, --help, --include-needs, --include-tests, --include-transitive-needs, --no-hooks, --skip-cleanup, --skip-deps, --skip-needs, --suppress-diff, --suppress-secrets, --three-way-merge, -h. Valued: --concurrency, --reset-values, --retain-values-files, --selector, --set, --show-only, --values, -l
- **fetch**: Flags: --help, --skip-cleanup, --skip-deps, -h. Valued: --concurrency, --output-dir, --selector, -l
- **help**: Positional args accepted
- **lint**: Flags: --help, --include-transitive-needs, --skip-deps, --skip-needs, -h. Valued: --concurrency, --selector, --values, -l
- **list**: Flags: --help, --keep-temp-dir, --output, --skip-charts, -h. Valued: --output, --selector, -l
- **status**: Flags: --help, -h. Valued: --concurrency, --selector, -l
- **template**: Flags: --debug, --help, --include-crds, --include-needs, --include-transitive-needs, --no-hooks, --skip-cleanup, --skip-deps, --skip-needs, --skip-tests, --validate, -h. Valued: --concurrency, --output-dir, --output-dir-template, --selector, --set, --show-only, --values, -l
- **version**: Flags: --full, --help, --output, -h. Valued: --output, -o
- Allowed standalone flags: --help, --version, -h, -v

**Examples:**

- `helmfile list`
- `helmfile -f ./helmfile.yaml list`
- `helmfile template --output-dir ./out`

### `herb`
<p class="cmd-url"><a href="https://herb-tools.dev">https://herb-tools.dev</a></p>

- **analyze**: Flags: --help, --json, -h, -j. Valued: --config, --format
- **format**: Flags: --check, --color, --help, --no-color, --write, -h, -w. Valued: --config
- **lint**: Flags: --disable-failing, --fix, --fix-unsafely, --force, --github, --help, -h, --ignore-disable-comments, --init, --json, --no-custom-rules, --no-github, --simple, --upgrade, --version, -v. Valued: --config-file, -c, --fail-level, --format, --jobs, -j, --theme
- **parse**: Flags: --help, --json, --no-color, -h, -j
- Allowed standalone flags: --help, --version, -h, -V

**Examples:**

- `herb parse app/views/layouts/application.html.erb`
- `herb lint app/views`
- `herb lint --fix app/views/home/index.html.erb`
- `herb format --check app/views`
- `herb format --write app/views/home/index.html.erb`

### `hexo`
<p class="cmd-url"><a href="https://hexo.io/docs/commands">https://hexo.io/docs/commands</a></p>

- **clean**: Flags: --help, -h
- **config**: Flags: --help, -h. Positional args accepted
- **g**: Flags: --bail, --debug, --deploy, --draft, --drafts, --force, --help, --silent, --verbose, --watch, -d, -f, -h, -w. Valued: --concurrency, -c
- **g**: Flags: --bail, --debug, --deploy, --draft, --drafts, --force, --help, --silent, --verbose, --watch, -d, -f, -h, -w. Valued: --concurrency, -c
- **generate**: Flags: --bail, --debug, --deploy, --draft, --drafts, --force, --help, --silent, --verbose, --watch, -d, -f, -h, -w. Valued: --concurrency, -c
- **help**: Positional args accepted
- **init**: Flags: --clone, --debug, --draft, --drafts, --help, --no-clone, --silent, --verbose, -h. Positional args accepted
- **list**: Flags: --help, -h. Positional args accepted
- **new**: Flags: --draft, --drafts, --help, --replace, --slug, -h, -r, -s. Valued: --path, -p. Positional args accepted
- **render**: Flags: --help, -h. Valued: -o, --output, -e, --engine. Positional args accepted
- **version**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h, -v

**Examples:**

- `hexo version`
- `hexo list page`
- `hexo config`
- `hexo generate`
- `hexo g`
- `hexo render source/_posts/hello.md -o ./rendered.html`

### `hiutil`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/hiutil.1.html">https://keith.github.io/xcode-man-pages/hiutil.1.html</a></p>

- Allowed standalone flags: --help, -h, --version, -V

### `http-server`
<p class="cmd-url"><a href="https://github.com/http-party/http-server">https://github.com/http-party/http-server</a></p>

- Allowed standalone flags: --help, --version, -h, -v

### `hugo`
<p class="cmd-url"><a href="https://gohugo.io/commands/hugo/">https://gohugo.io/commands/hugo/</a></p>

- **build**: Flags: --cleanDestinationDir, --debug, --panicOnWarning, --disableFastRender, --enableGitInfo, --forceSyncStatic, --gc, --help, --ignoreCache, --minify, --noBuildLock, --noChmod, --noTimes, --printI18nWarnings, --printMemoryUsage, --printPathWarnings, --printUnusedTemplates, --quiet, --renderToMemory, --templateMetrics, --templateMetricsHints, --verbose, -D, -E, -F, -h, -q, -v. Valued: --baseURL, --cacheDir, --clock, --contentDir, --destination, --environment, --i18n, --configDir, --layoutDir, --logFile, --logLevel, --memstats, --source, --themesDir, --trace, --workers, -b, -d, -e, -l, -s
- **check ulimit**: Flags: --help, -h
- **completion**: Flags: --help, -h. Positional args accepted
- **config mounts**: Flags: --help, -h
- **config print**: Flags: --help, -h
- **config**: Flags: --help, -h
- **env**: Flags: --help, -h
- **gen autocomplete**: Flags: --help, --type, -h. Valued: --completionfile, --type
- **gen chromastyles**: Flags: --help, -h. Valued: --highlightStyle, --linesStyle, --lineNumbersInlineStyle, --style
- **gen docs**: Flags: --help, -h. Valued: --dir
- **gen man**: Flags: --help, -h. Valued: --dir
- **help**: Positional args accepted
- **list all**: Flags: --help, -h. Valued: --source, -s
- **list drafts**: Flags: --help, -h. Valued: --source, -s
- **list expired**: Flags: --help, -h. Valued: --source, -s
- **list future**: Flags: --help, -h. Valued: --source, -s
- **list published**: Flags: --help, -h. Valued: --source, -s
- **new**: Flags: --force, --help, --quiet, -f, -h. Valued: --baseURL, --contentDir, --environment, --kind, --source, -b, -c, -e, -k, -s
- **version**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h, -V

**Examples:**

- `hugo build -d ./public`
- `hugo build -s ./site`
- `hugo list drafts -s .`
- `hugo new content posts/x.md`

### `husky`
<p class="cmd-url"><a href="https://typicode.github.io/husky/">https://typicode.github.io/husky/</a></p>

- Allowed standalone flags: --help, --version, -h
- Bare invocation allowed

**Examples:**

- `husky`

### `identify`
<p class="cmd-url"><a href="https://imagemagick.org/script/identify.php">https://imagemagick.org/script/identify.php</a></p>

- Allowed standalone flags: --help, --verbose, --version, -V, -h, -ping, -quiet, -regard-warnings, -verbose
- Allowed valued flags: -channel, -define, -density, -depth, -features, -format, -fuzz, -interlace, -limit, -list, -log, -moments, -monitor, -precision, -seed, -set, -size, -strip, -unique, -virtual-pixel

### `ifne`
<p class="cmd-url"><a href="https://joeyh.name/code/moreutils/">https://joeyh.name/code/moreutils/</a></p>

- Allowed standalone flags: --help, -n

### `isort`
<p class="cmd-url"><a href="https://pycqa.github.io/isort/docs/configuration/options.html">https://pycqa.github.io/isort/docs/configuration/options.html</a></p>

- Requires --check-only, --diff, -c.
- Allowed standalone flags: --check-only, --diff, --help, --quiet, --show-config, --verbose, --version, -c, -V, -h, -q, -v
- Allowed valued flags: --filter-files, --line-length, --multi-line, --profile, --project, --settings-file, --skip, --skip-glob, --src, -l, -m

### `isutf8`
<p class="cmd-url"><a href="https://joeyh.name/code/moreutils/">https://joeyh.name/code/moreutils/</a></p>

- Allowed standalone flags: --help, --invert, --list, --quiet, -h, -i, -l, -q
- Hyphen-prefixed positional arguments accepted

### `jasmine`
<p class="cmd-url"><a href="https://jasmine.github.io/">https://jasmine.github.io/</a></p>

- Allowed standalone flags: --color, --filter, --help, --no-color, --random, --seed, --stop-on-failure, --version, -h
- Allowed valued flags: --config, --reporter, --require
- Bare invocation allowed

**Examples:**

- `jasmine`

### `java`
<p class="cmd-url"><a href="https://docs.oracle.com/en/java/javase/21/docs/specs/man/java.html">https://docs.oracle.com/en/java/javase/21/docs/specs/man/java.html</a></p>

- Allowed standalone flags: --help, --version, -h, -version
- Bare invocation allowed

**Examples:**

- `java`
- `java --version`
- `java -version`

### `jc`
<p class="cmd-url"><a href="https://kellyjonbrazil.github.io/jc/">https://kellyjonbrazil.github.io/jc/</a></p>

- Allowed standalone flags: --about, --bash-comp, --force-color, --help, --meta-out, --monochrome, --pretty, --quiet, --raw, --unbuffer, --version, --yaml-out, --zsh-comp, -C, -M, -a, -h, -m, -p, -q, -r, -u, -y
- Hyphen-prefixed positional arguments accepted

### `jsonlint`
<p class="cmd-url"><a href="https://github.com/zaach/jsonlint">https://github.com/zaach/jsonlint</a></p>

- Allowed standalone flags: --compact, --help, --in-place, --insert-final-newline, --prettify, --quiet, --sort-keys, --version, -V, -c, -h, -i, -p, -q, -s, -v
- Allowed valued flags: --indent, --mode, -m, -t
- Bare invocation allowed

**Examples:**

- `jsonlint file.json`
- `jsonlint --version`

### `just`
<p class="cmd-url"><a href="https://just.systems/man/en/">https://just.systems/man/en/</a></p>

- Inspection modes: `--dump`, `--list`, `-l`, `--summary`, `--variables` (with optional `--list-submodules`, `--unsorted`, `-u`, `--color`, `--dump-format`, `--list-heading`, `--list-prefix`, `-f`, `--justfile`)
- Project evaluation: `--evaluate` (with the same options, evaluated as project code)
- Bare `--help`

**Examples:**

- `just --list`
- `just --dump`
- `just --summary`
- `just --variables`
- `just --list --list-submodules`
- `just --evaluate`
- `just -f ./justfile --evaluate`

### `knex`
<p class="cmd-url"><a href="https://knexjs.org/guide/migrations.html">https://knexjs.org/guide/migrations.html</a></p>

- **help**: Positional args accepted
- **init**: Flags: --cjs, --esm, --help, -h, -x. Valued: --client
- **migrate:currentVersion**: Flags: --help, -h. Valued: --env, --knexfile, --knexpath
- **migrate:list**: Flags: --help, -h. Valued: --env, --knexfile, --knexpath
- **migrate:make**: Flags: --help, --cjs, --esm, --stub, --timestamp-filename-date, -h. Valued: --knexfile, --knexpath, --specific
- **migrate:status**: Flags: --help, -h. Valued: --env, --knexfile, --knexpath
- **seed:make**: Flags: --cjs, --esm, --help, -h. Valued: --knexfile, --knexpath, --stub, --timestamp-filename-date
- Allowed standalone flags: --help, --version, -h, -V

### `knip`
<p class="cmd-url"><a href="https://knip.dev/reference/cli">https://knip.dev/reference/cli</a></p>

- Allowed standalone flags: --debug, --dependencies, --exports, --files, --help, --include-entry-exports, --include-libs, --isolate-workspaces, --no-config-hints, --no-exit-code, --no-gitignore, --no-progress, --performance, --production, --strict, --version, -V, -h
- Allowed valued flags: --cache-location, --config, --exclude, --include, --max-issues, --reporter, --tags, --tsConfig, --workspace, -W, -c, -t
- Bare invocation allowed

### `kramdown`
<p class="cmd-url"><a href="https://kramdown.gettalong.org/">https://kramdown.gettalong.org/</a></p>

- Allowed standalone flags: --auto-id-prefix, --auto-ids, --enable-coderay, --gfm-quirks, --hard-wrap, --help, --no-auto-ids, --no-config-file, --no-hard-wrap, --smart-quotes, --version, -h, -v
- Allowed valued flags: --config-file, --coderay-line-numbers, --entity-output, --footnote-nr, --header-offset, --input, --math-engine, --output, --syntax-highlighter, --toc-levels, -i, -o
- Bare invocation allowed

### `ldd`
<p class="cmd-url"><a href="https://man7.org/linux/man-pages/man1/ldd.1.html">https://man7.org/linux/man-pages/man1/ldd.1.html</a></p>

- Allowed standalone flags: --help, --version, -d, -r, -u, -v

**Examples:**

- `ldd ./app`
- `ldd --version`

### `license-checker`
<p class="cmd-url"><a href="https://github.com/davglass/license-checker">https://github.com/davglass/license-checker</a></p>

- Allowed standalone flags: --color, --csv, --customFormat, --development, --direct, --help, --json, --long, --markdown, --no-color, --production, --relativeLicensePath, --start, --summary, --unknown, --version
- Allowed valued flags: --clarificationsFile, --customPath, --excludeLicenses, --excludePackages, --excludePackagesStartingWith, --excludePrivatePackages, --failOn, --files, --from, --onlyAllow, --onlyunknown, --out
- Bare invocation allowed

### `lint-staged`
<p class="cmd-url"><a href="https://github.com/lint-staged/lint-staged">https://github.com/lint-staged/lint-staged</a></p>

- Allowed standalone flags: --debug, --diff, --help, --no-stash, --print-config, --quiet, --relative, --shell, --verbose, --version, -d, -h, -p, -q, -V, -v
- Allowed valued flags: --allow-empty, --concurrent, --config, --cwd, --diff-filter, --max-arg-length, -c, -r

### `lnav`
<p class="cmd-url"><a href="https://docs.lnav.org/en/latest/cli.html">https://docs.lnav.org/en/latest/cli.html</a></p>

- Allowed standalone flags: --help, --version, -h, -V

### `logger`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/logger.1.html">https://keith.github.io/xcode-man-pages/logger.1.html</a></p>

- Allowed standalone flags: -i, -s
- Allowed valued flags: -f, -p, -t
- Bare invocation allowed

### `lua`
<p class="cmd-url"><a href="https://www.lua.org/manual/5.4/readme.html">https://www.lua.org/manual/5.4/readme.html</a></p>

- Allowed standalone flags: --help, --version, -v

### `madge`
<p class="cmd-url"><a href="https://github.com/pahen/madge">https://github.com/pahen/madge</a></p>

- Allowed standalone flags: --circular, --debug, --dot, --help, --include-npm, --json, --leaves, --no-color, --no-count, --no-spinner, --orphans, --stdin, --summary, --version, --warning
- Allowed valued flags: --basedir, --exclude, --extensions, --layout, --rankdir, --require-config, --ts-config, --webpack-config

### `man`
<p class="cmd-url"><a href="https://man7.org/linux/man-pages/man1/man.1.html">https://man7.org/linux/man-pages/man1/man.1.html</a></p>

- Allowed standalone flags: --all, --apropos, --default, --help, --local-file, --regex, --update, --version, --whatis, --where, --where-cat, --wildcard, -V, -a, -f, -h, -k, -l, -u, -w
- Allowed valued flags: --encoding, --extension, --locale, --manpath, --sections, --systems, -E, -L, -M, -S, -e, -m

### `markdownlint`
<p class="cmd-url"><a href="https://github.com/igorshubovych/markdownlint-cli">https://github.com/igorshubovych/markdownlint-cli</a></p>

- Allowed standalone flags: --dot, --fix, --help, --quiet, --stdin, --version, -d, -f, -h, -q, -s, -V
- Allowed valued flags: --config, --ignore, --ignore-path, --output, --rules, -c, -i, -o, -r
- Bare invocation allowed

### `markdownlint-cli2`
<p class="cmd-url"><a href="https://github.com/DavidAnson/markdownlint-cli2">https://github.com/DavidAnson/markdownlint-cli2</a></p>

- Allowed standalone flags: --fix, --help, --no-globs, --no-inline-config, --quiet
- Allowed valued flags: --config, --directories, --no-globs
- Bare invocation allowed

### `marp`
<p class="cmd-url"><a href="https://github.com/marp-team/marp-cli">https://github.com/marp-team/marp-cli</a></p>

- Allowed standalone flags: --bespoke.osc, --bespoke.progress, --bespoke.transition, --browser-protocol, --config-file, --description, --engine, --help, --html, --image, --images, --input-dir, --no-config-file, --no-stdin, --ogImage, --output, --pdf, --pdf-notes, --pdf-outlines, --pdf-outlines.headings, --pdf-outlines.pages, --pptx, --pptx-editable, --preview, --quiet, --server, --stdin, --template, --theme, --themeSet, --title, --toc, --url, --version, --watch, -h, -p, -q, -s, -t, -v, -w
- Allowed valued flags: --allow-local-files, --browser, --browser-path, --browser-protocol, --browser-timeout, --config-file, --description, --engine, --input-dir, --ogImage, --output, --parallel, --pdf-notes, --theme, --themeSet, --title, --url, -c, -I, -o

### `mc`
<p class="cmd-url"><a href="https://min.io/docs/minio/linux/reference/minio-mc.html">https://min.io/docs/minio/linux/reference/minio-mc.html</a></p>

- **alias list**: Flags: --help, -h
- **cat**: Flags: --encrypt-key, --help, --rewind, -h. Valued: --encrypt-key, --rewind, --version-id. Positional args accepted
- **completion**: Flags: --help, -h. Positional args accepted
- **du**: Flags: --depth, --help, --recursive, --rewind, --versions, -d, -h, -r. Valued: --depth, --rewind. Positional args accepted
- **find**: Flags: --help, --ignore, --metadata, --name, --newer-than, --older-than, --path, --print, --recursive, --regex, --rewind, --versions, --watch, -h, -r. Valued: --maxdepth, --mindepth, --name, --newer-than, --older-than, --path, --print, --regex
- **head**: Flags: --encrypt-key, --help, --rewind, -h. Valued: --encrypt-key, -n, --lines, --rewind, --version-id. Positional args accepted
- **help**: Positional args accepted
- **ls**: Flags: --help, --incomplete, --metadata, --no-color, --recursive, --rewind, --summarize, --versions, -I, -h, -r, -S. Positional args accepted
- **stat**: Flags: --encrypt-key, --help, --no-list, --recursive, --rewind, --versions, -h, -r. Valued: --encrypt-key, --rewind, --version-id. Positional args accepted
- **tree**: Flags: --depth, --files, --help, --no-color, -d, -f, -h. Valued: --depth. Positional args accepted
- **version**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h, -v

**Examples:**

- `mc ls bucket`
- `mc find bucket --name foo`
- `mc version`
- `mc --config-dir ./.mc ls x`

### `mdbook`
<p class="cmd-url"><a href="https://rust-lang.github.io/mdBook/">https://rust-lang.github.io/mdBook/</a></p>

- **build**: Flags: --help, --open, -h, -o. Valued: --dest-dir, -d
- **clean**: Flags: --help, -h. Valued: --dest-dir, -d
- **test**: Flags: --help, -h. Valued: --dest-dir, --library-path, -L, -d
- Allowed standalone flags: --help, --version, -V, -h

### `mix`
<p class="cmd-url"><a href="https://hexdocs.pm/mix/Mix.html">https://hexdocs.pm/mix/Mix.html</a></p>

- Allowed standalone flags: --help, --version, -h, -v

### `monolith`
<p class="cmd-url"><a href="https://github.com/Y2Z/monolith">https://github.com/Y2Z/monolith</a></p>

- Allowed standalone flags: -a, -c, -e, -f, -F, -h, -i, -I, -j, -k, -m, -M, -n, -q, -v, -V, --help, --version, --no-audio, --no-css, --no-fonts, --no-frames, --no-images, --isolate, --no-js, --insecure, --unwrap-noscript, --silent, --no-video, --no-metadata
- Allowed valued flags: -b, -B, -C, -d, -E, -t, -u, --base-url, --blacklist-domains, --cookies, --domain, --encoding, --timeout, --user-agent

### `mypy`
<p class="cmd-url"><a href="https://mypy.readthedocs.io/en/stable/command_line.html">https://mypy.readthedocs.io/en/stable/command_line.html</a></p>

- Allowed standalone flags: --help, --no-error-summary, --no-incremental, --pretty, --show-column-numbers, --show-error-codes, --show-error-context, --strict, --verbose, --version, --warn-redundant-casts, --warn-return-any, --warn-unreachable, --warn-unused-ignores, -V, -h, -v
- Allowed valued flags: --cache-dir, --config-file, --exclude, --follow-imports, --ignore-missing-imports, --module, --namespace-packages, --package, --python-executable, --python-version, -m, -p

### `ncu`
<p class="cmd-url"><a href="https://github.com/raineorshine/npm-check-updates">https://github.com/raineorshine/npm-check-updates</a></p>

- Allowed standalone flags: --cwd, --deep, --dep, --deprecated, --enginesNode, --errorLevel, --global, --groupFunction, --help, --install, --interactive, --jsonAll, --jsonDeps, --jsonUpgraded, --loglevel, --mergeConfig, --minimal, --no-color, --packageManager, --peer, --pre, --prefix, --root, --silent, --stdin, --target, --timeout, --upgrade, --verbose, --version, -c, -d, -e, -g, -h, -i, -j, -l, -m, -p, -r, -s, -t, -u, -v, -w
- Allowed valued flags: --color, --concurrency, --configFileName, --configFilePath, --cwd, --filter, --filterResults, --filterVersion, --format, --packageData, --packageFile, --registry, --reject, --registryType, --rejectVersion, --workspace, -f, -x
- Bare invocation allowed

### `node`
<p class="cmd-url"><a href="https://nodejs.org/api/cli.html">https://nodejs.org/api/cli.html</a></p>

- Allowed: `--version`/`--help` (informational), `--check`/`-c FILE` (parse-only syntax check that reads the named file and runs no code), and running a WORKSPACE-local script (`node server.js`, `node ./src/main.js`) — the dev loop. The first positional is the script to run; further positionals are its arguments.

- **Without a subcommand:**
- Allowed standalone flags: --help, --version, -h, -v
- Allowed valued flags: --check, -c

**Examples:**

- `node --version`
- `node --help`
- `node --check app.js`
- `node server.js`
- `node ./src/main.js`

### `nodemon`
<p class="cmd-url"><a href="https://github.com/remy/nodemon">https://github.com/remy/nodemon</a></p>

- Allowed standalone flags: --dump, --help, --quiet, --version, -h, -q, -v

### `nomad`
<p class="cmd-url"><a href="https://developer.hashicorp.com/nomad/docs/commands">https://developer.hashicorp.com/nomad/docs/commands</a></p>

- **agent-info**: Flags: --help, -h. Valued: -address
- **alloc-status**: Flags: --help, -h, -short, -stats, -verbose, -json. Valued: -address, -namespace, -region, -token, -token-file, -t. Positional args accepted
- **fmt**: Flags: --check, --help, --list, --recursive, --write, -c, -h, -l, -recursive, -w. Positional args accepted
- **help**: Positional args accepted
- **monitor**: Flags: --help, -h, -json, -no-color. Valued: -address, -region, -namespace, -token, -token-file, -log-level, -node-id, -server-id. Positional args accepted
- **node-status**: Flags: --help, -h, -short, -stats, -verbose, -self, -allocs, -json. Valued: -address, -class, -namespace, -region, -token, -token-file, -t, -pool. Positional args accepted
- **status**: Flags: --help, -h. Valued: -address, -namespace, -region, -token, -token-file. Positional args accepted
- **validate**: Flags: --help, -h. Valued: -vault-namespace, -vault-token. Positional args accepted
- **version**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h, -v

**Examples:**

- `nomad status`
- `nomad node-status`
- `nomad node-status -short`
- `nomad alloc-status abc123`
- `nomad agent-info`
- `nomad version`
- `nomad fmt --check ./jobs`
- `nomad fmt -w ./jobs/web.nomad.hcl`

### `notifyutil`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/notifyutil.1.html">https://keith.github.io/xcode-man-pages/notifyutil.1.html</a></p>

- Allowed standalone flags: -q, -v, -M, -R, -port, -file, -check, -dispatch
- Allowed valued flags: -z, -p, -w, -g, -s, -signal
- Bare invocation allowed
- Hyphen-prefixed positional arguments accepted

### `npm-run-all`
<p class="cmd-url"><a href="https://github.com/mysticatea/npm-run-all">https://github.com/mysticatea/npm-run-all</a></p>

Aliases: `run-p`, `run-s`

- Allowed standalone flags: --help, --version, -h, -v

### `nyc`
<p class="cmd-url"><a href="https://github.com/istanbuljs/nyc">https://github.com/istanbuljs/nyc</a></p>

- **check-coverage**: Flags: --help, -h, --per-file. Valued: --branches, --functions, --lines, --statements
- **help**: Positional args accepted
- **instrument**: Flags: --complete-copy, --delete, --help, --in-place, -h. Valued: --exclude, --include, --require, --source-map. Positional args accepted
- **merge**: Flags: --help, -h. Positional args accepted
- **report**: Flags: --all, --clean, --help, -h. Valued: --reporter, --report-dir, --temp-directory, -r
- Allowed standalone flags: --help, --version, -h, -v

**Examples:**

- `nyc report --report-dir ./coverage`

### `objdump`
<p class="cmd-url"><a href="https://man7.org/linux/man-pages/man1/objdump.1.html">https://man7.org/linux/man-pages/man1/objdump.1.html</a></p>

- Allowed standalone flags: --all-headers, --archive-headers, --debugging, --disassemble, --disassemble-all, --dynamic-reloc, --dynamic-syms, --file-headers, --full-contents, --headers, --help, --info, --line-numbers, --no-addresses, --no-show-raw-insn, --private-headers, --reloc, --section-headers, --source, --stabs, --syms, --version, --wide, -C, -D, -G, -R, -S, -T, -V, -W, -a, -d, -f, -g, -h, -l, -p, -r, -s, -t, -w, -x
- Allowed valued flags: --demangle, --disassemble-symbols, --dwarf, --section, --start-address, --stop-address, --target, -M, -b, -j, -m

### `op`
<p class="cmd-url"><a href="https://developer.1password.com/docs/cli/reference/">https://developer.1password.com/docs/cli/reference/</a></p>

- **account get**: Flags: --help, -h. Valued: --account, --format
- **account list**: Flags: --help, --format, -h. Valued: --format
- **completion**: Flags: --help, -h. Positional args accepted
- **document get**
- **document list**: Flags: --help, --include-archive, -h. Valued: --account, --format, --vault
- **group get**: Flags: --help, -h. Valued: --account, --format
- **group list**: Flags: --help, -h. Valued: --account, --format, --user, --vault
- **group list-groups**: Flags: --help, -h
- **group list-users**: Flags: --help, -h
- **help**: Positional args accepted
- **item get**
- **item list**: Flags: --favorite, --long, --help, --include-archive, -h. Valued: --account, --categories, --format, --include-archive, --tags, --vault
- **item template**: Flags: --help, -h. Valued: --account, --format
- **read**: Positional args accepted
- **user get**: Flags: --fingerprint, --public-key, --help, --me, -h. Valued: --account, --format
- **user list**: Flags: --help, -h. Valued: --account, --format, --group, --vault
- **vault get**: Flags: --help, -h. Valued: --account, --format
- **vault list**: Flags: --help, -h. Valued: --account, --format, --group, --user
- **vault list-groups**: Flags: --help, -h
- **vault list-users**: Flags: --help, -h
- **version**: Flags: --help, -h
- **whoami**: Flags: --help, -h. Valued: --account, --format
- Allowed standalone flags: --help, --version, -h, -v

### `open`
<p class="cmd-url"><a href="https://ss64.com/mac/open.html">https://ss64.com/mac/open.html</a></p>

- Bare invocation allowed
- Allowed standalone flags: -e, -t, -f, -F, -W, -R, -n, -g, -j, -h
- Allowed valued flags: -u

### `osacompile`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/osacompile.1.html">https://keith.github.io/xcode-man-pages/osacompile.1.html</a></p>

- Allowed standalone flags: -d, -x, -s, -u
- Allowed valued flags: -l, -e, -o, -r, -t, -c
- Bare invocation allowed

### `osadecompile`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/osadecompile.1.html">https://keith.github.io/xcode-man-pages/osadecompile.1.html</a></p>

- Positional arguments only

### `osalang`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/osalang.1.html">https://keith.github.io/xcode-man-pages/osalang.1.html</a></p>

- Allowed standalone flags: -d, -l, -L
- Bare invocation allowed

### `oxlint`
<p class="cmd-url"><a href="https://oxc.rs/docs/guide/usage/linter/cli">https://oxc.rs/docs/guide/usage/linter/cli</a></p>

- Allowed standalone flags: --deny-warnings, --disable-nested-config, --help, --import-plugin, --quiet, --report-unused-disable-directives, --rules, --version, -V, -h
- Allowed valued flags: --allow, --config, --deny, --format, --max-warnings, --tsconfig, --warn, -A, -D, -W, -f
- Bare invocation allowed

### `pandoc`
<p class="cmd-url"><a href="https://pandoc.org/MANUAL.html">https://pandoc.org/MANUAL.html</a></p>

- Bare invocation allowed
- Allowed standalone flags: --bash-completion, --biblatex, --citeproc, --help, --list-highlight-languages, --list-highlight-styles, --list-input-formats, --list-output-formats, --natbib, --no-highlight, --quiet, --standalone, --verbose, --version, -C, -N, -h, -i, -p, -s, -v, --ascii, --atx-headers, --epub-title-page, --fail-if-warnings, --file-scope, --gladtex, --html-q-tags, --incremental, --katex, --link-images, --list-extensions, --listings, --mathjax, --mathml, --no-check-certificate, --number-sections, --preserve-tabs, --reference-links, --sandbox, --section-divs, --strip-comments, --table-of-contents, --toc, --trace, --webtex
- Allowed valued flags: --abbreviations, --base-header-level, --bibliography, --citation-abbreviations, --columns, --csl, --css, --data-dir, --default-image-extension, --dpi, --email-obfuscation, --eol, --epub-chapter-level, --epub-cover-image, --epub-embed-font, --epub-metadata, --epub-stylesheet, --epub-subdirectory, --figure-caption-position, --from, --highlight-style, --id-prefix, --include-after-body, --include-before-body, --include-in-header, --indented-code-classes, --ipynb-output, --katex-stylesheet, --markdown-headings, --metadata, --metadata-file, --number-offset, --print-default-data-file, --print-default-template, --print-highlight-style, --read, --reference-doc, --reference-location, --request-header, --resource-path, --shift-heading-level-by, --slide-level, --split-level, --syntax-definition, --syntax-highlighting, --tab-stop, --table-caption-position, --template, --title-prefix, --to, --toc-depth, --top-level-division, --track-changes, --variable, --variable-json, --wrap, --write, -A, -B, -D, -H, -M, -T, -V, -c, -f, -r, -t, -w, --ascii, --atx-headers, --epub-title-page, --fail-if-warnings, --file-scope, --gladtex, --html-q-tags, --incremental, --katex, --link-images, --list-extensions, --listings, --mathjax, --mathml, --no-check-certificate, --number-sections, --preserve-tabs, --reference-links, --sandbox, --section-divs, --strip-comments, --table-of-contents, --toc, --trace, --webtex
- Any `+RTS`, `-RTS` or `--RTS` argument is refused (GHC runtime options can write statistics to a named file).

**Examples:**

- `pandoc README.md`
- `pandoc -f markdown -t html README.md`
- `pandoc --from=gfm --to=plain --wrap=none README.md`
- `pandoc -s --toc --toc-depth=2 -V title=Spec docs/spec.md`
- `pandoc --citeproc --bibliography=refs.bib --csl=ieee.csl paper.md`
- `pandoc --standalone --mathjax --syntax-highlighting=pygments notes.md`
- `pandoc --data-dir=./data README.md`
- `pandoc --list-input-formats`
- `pandoc --list-output-formats`
- `pandoc --version`

### `parallel`
<p class="cmd-url"><a href="https://www.gnu.org/software/parallel/">https://www.gnu.org/software/parallel/</a></p>

- Allowed standalone flags: --help, --version, -h

### `parcel`
<p class="cmd-url"><a href="https://parceljs.org/">https://parceljs.org/</a></p>

- **build**: Flags: --detailed-report, --help, --no-cache, --no-content-hash, --no-optimize, --no-scope-hoist, --no-source-maps, --profile, --watch-for-stdin, -h. Valued: --cache-dir, --config, --dist-dir, --log-level, --public-url, --reporter, --target
- **help**: Positional args accepted
- **watch**: Flags: --help, -h. Valued: --cache-dir, --config, --dist-dir, --target
- Allowed standalone flags: --help, --version, -h, -v, -V

**Examples:**

- `parcel build --dist-dir ./dist`

### `pass`
<p class="cmd-url"><a href="https://www.passwordstore.org/">https://www.passwordstore.org/</a></p>

- **find**: Flags: --help, -h. Positional args accepted
- **grep**: Positional args accepted
- **help**: Positional args accepted
- **list**: Flags: --help, -h. Positional args accepted
- **ls**: Flags: --help, -h. Positional args accepted
- **search**: Flags: --help, -h. Positional args accepted
- **show**: Positional args accepted
- **version**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h, -V

### `pee`
<p class="cmd-url"><a href="https://joeyh.name/code/moreutils/">https://joeyh.name/code/moreutils/</a></p>

- Allowed standalone flags: --help, --ignore-sigpipe, --ignore-write-errors, --no-ignore-sigpipe, --no-ignore-write-errors

### `php`
<p class="cmd-url"><a href="https://www.php.net/manual/en/features.commandline.options.php">https://www.php.net/manual/en/features.commandline.options.php</a></p>

- Routing: the handler walks `-d KEY=VALUE` directives (KEY allowlist in Rust because the validation is custom — see is_safe_ini_pair), then basename-normalizes the next token. `--help` / `--version` / etc. as the final token match [command.fallback]; `artisan` and `please` (or any path whose basename is one of those) match the corresponding [[command.sub]] and re-dispatch via the top-level `artisan` / `please` command.

- **artisan**: delegates to inner command
- **please**: delegates to inner command

- **Without a subcommand:**
- Allowed standalone flags: --help, --info, --ini, --modules, --version, -V, -h, -i, -m, -v

### `pkg-config`
<p class="cmd-url"><a href="https://www.freedesktop.org/wiki/Software/pkg-config/">https://www.freedesktop.org/wiki/Software/pkg-config/</a></p>

- Allowed standalone flags: --atleast-pkgconfig-version, --atleast-version, --cflags, --cflags-only-I, --cflags-only-other, --debug, --define-prefix, --define-variable, --digit-cflags, --dont-define-prefix, --errors-to-stdout, --exact-version, --exists, --help, --keep-system-cflags, --keep-system-libs, --libs, --libs-only-L, --libs-only-l, --libs-only-other, --list-all, --list-package-names, --max-version, --maximum-traverse-depth, --modversion, --msvc-syntax, --newlines, --no-cache, --no-uninstalled, --print-errors, --print-provides, --print-requires, --print-requires-private, --print-variables, --short-errors, --silence-errors, --static, --uninstalled, --usage, --validate, --variable, --version, -?
- Allowed valued flags: --atleast-version, --define-variable, --exact-version, --max-version, --maximum-traverse-depth, --prefix-variable, --variable
- Hyphen-prefixed positional arguments accepted

### `PlistBuddy`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/PlistBuddy.8.html">https://keith.github.io/xcode-man-pages/PlistBuddy.8.html</a></p>

- Allowed standalone flags: -x, -l, -h
- Allowed valued flags: -c

### `pm2`
<p class="cmd-url"><a href="https://pm2.keymetrics.io/">https://pm2.keymetrics.io/</a></p>

- **describe**: Flags: --help, -h. Positional args accepted
- **help**: Positional args accepted
- **jlist**: Flags: --help, -h
- **list**: Flags: --help, -h
- **ls**: Flags: --help, -h
- **prettylist**: Flags: --help, -h
- **show**: Flags: --help, -h. Positional args accepted
- **status**: Flags: --help, -h
- **version**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h, -v

### `prettier`
<p class="cmd-url"><a href="https://prettier.io/docs/en/cli.html">https://prettier.io/docs/en/cli.html</a></p>

- Requires --check, --list-different, -c, -l.
- Allowed standalone flags: --check, --list-different, --no-config, --no-editorconfig, --no-semi, --single-quote, --jsx-single-quote, --bracket-same-line, --help, --version, -c, -l
- Allowed valued flags: --config, --ignore-path, --parser, --plugin, --print-width, --tab-width, --trailing-comma, --end-of-line, --prose-wrap

**Examples:**

- `prettier --check --config ./.prettierrc.js src`
- `prettier --check --plugin ./plugin.js src`

### `prisma`
<p class="cmd-url"><a href="https://www.prisma.io/docs/orm/reference/prisma-cli-reference">https://www.prisma.io/docs/orm/reference/prisma-cli-reference</a></p>

- **format**: Flags: --help, --check, -h. Valued: --schema
- **generate**: Flags: --allow-no-models, --data-proxy, --help, --no-engine, --no-hints, --watch, -h. Valued: --generator, --schema, --sql
- **help**: Positional args accepted
- **init**: Flags: --help, -h, --with-model. Valued: --datasource-provider, --output, --url
- **validate**: Flags: --help, -h. Valued: --schema
- **version**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h, -v

**Examples:**

- `prisma version`
- `prisma validate`
- `prisma format`
- `prisma generate`
- `prisma init --output ./src/generated/prisma`

### `productutil`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/productutil.1.html">https://keith.github.io/xcode-man-pages/productutil.1.html</a></p>

- Allowed standalone flags: --help, -h
- Bare invocation allowed

### `pup`
<p class="cmd-url"><a href="https://github.com/ericchiang/pup">https://github.com/ericchiang/pup</a></p>

- Allowed standalone flags: --color, --help, --number, --plain, --version, -c, -h, -n, -p
- Allowed valued flags: --charset, --file, -f
- Bare invocation allowed
- Hyphen-prefixed positional arguments accepted

### `pv`
<p class="cmd-url"><a href="https://www.ivarch.com/programs/pv.shtml">https://www.ivarch.com/programs/pv.shtml</a></p>

- Allowed standalone flags: --help, --version, -0, -8, -I, -T, -V, -a, -b, -c, -e, -f, -g, -h, -k, -l, -n, -p, -q, -r, -t, -v, -W
- Allowed valued flags: -A, -B, -D, -F, -H, -J, -L, -N, -i, -m, -s, -u, -w
- Bare invocation allowed

**Examples:**

- `pv`
- `pv -L 1M`
- `pv -s 100M -N input`
- `pv --help`

### `pylint`
<p class="cmd-url"><a href="https://pylint.readthedocs.io/en/latest/user_guide/usage/run.html">https://pylint.readthedocs.io/en/latest/user_guide/usage/run.html</a></p>

- Allowed standalone flags: --errors-only, --help, --list-msgs, --list-msgs-enabled, --long-help, --persistent, --py-version, --recursive, --verbose, --version, -E, -V, -h, -v
- Allowed valued flags: --disable, --enable, --extension-pkg-allow-list, --fail-under, --generated-members, --ignore, --ignore-paths, --ignore-patterns, --jobs, --load-plugins, --max-line-length, --msg-template, --output-format, --rcfile, --reports, -d, -e, -f, -j

**Examples:**

- `pylint --rcfile ./.pylintrc src`

### `pyright`
<p class="cmd-url"><a href="https://github.com/microsoft/pyright">https://github.com/microsoft/pyright</a></p>

- Allowed standalone flags: --dependencies, --help, --lib, --outputjson, --skipunannotated, --stats, --verbose, --version, --warnings, -h
- Allowed valued flags: --exclude, --ignore, --level, --project, --pythonpath, --pythonplatform, --pythonversion, --threads, --typeshedpath, --verifytypes, -p
- Bare invocation allowed

### `python3`
<p class="cmd-url"><a href="https://docs.python.org/3/using/cmdline.html">https://docs.python.org/3/using/cmdline.html</a></p>

Aliases: `python`

- Allowed: `--version`/`--help` (informational), and running a WORKSPACE-local script (`python3 ./task.py`, `python3 scripts/build.py`) — the dev loop. The first positional is the script to run; further positionals are its arguments.

- **Without a subcommand:**
- Allowed standalone flags: --help, --version, -V, -h

**Examples:**

- `python3 --version`
- `python3 --help`
- `python --version`
- `python3 ./task.py`
- `python3 scripts/build.py`
- `python3 ./task.py --flag arg`

### `qsv`
<p class="cmd-url"><a href="https://github.com/jqnatividad/qsv">https://github.com/jqnatividad/qsv</a></p>

- Allowed standalone flags: --envlist, --help, --list, --update, --version, -h
- Hyphen-prefixed positional arguments accepted

### `rclone`
<p class="cmd-url"><a href="https://rclone.org/commands/">https://rclone.org/commands/</a></p>

- **about**: Flags: --full, --help, --json, -h. Positional args accepted
- **cat**: Flags: --head, --help, --tail, -h. Valued: --count, --head, --offset, --tail. Positional args accepted
- **check**: Flags: --checkfile, --combined, --differ, --download, --error, --help, --match, --missing-on-dst, --missing-on-src, --one-way, -h. Valued: --checkfile, --combined, --differ, --error, --match, --missing-on-dst, --missing-on-src. Positional args accepted
- **completion**: Flags: --help, -h. Positional args accepted
- **hashsum**: Flags: --base64, --checkfile, --download, --help, -h. Valued: --checkfile, --output-file. Positional args accepted
- **help**: Positional args accepted
- **ls**: Flags: --help, -h. Positional args accepted
- **lsd**: Flags: --help, -R, -h. Positional args accepted
- **lsf**: Flags: --absolute, --csv, --dir-slash, --files-only, --dirs-only, --help, --recursive, -R, -h. Valued: --format, --separator, --time-format, -F. Positional args accepted
- **lsjson**: Flags: --dirs-only, --encrypted, --files-only, --help, --no-mimetype, --no-modtime, --original, --recursive, --stat, -h, -M, -R. Positional args accepted
- **lsl**: Flags: --help, -h. Positional args accepted
- **md5sum**: Flags: --base64, --checkfile, --download, --help, -h. Valued: --checkfile, --output-file. Positional args accepted
- **sha1sum**: Flags: --base64, --checkfile, --download, --help, -h. Valued: --checkfile, --output-file. Positional args accepted
- **size**: Flags: --help, --json, -h. Positional args accepted
- **tree**: Flags: --all, --dirs-only, --full-path, --help, --noindent, --protections, --quote, --size, --sort-ctime, --sort-modtime, --sort-reverse, --unsorted, -D, -Q, -a, -c, -d, -h, -r, -s, -t. Positional args accepted
- **version**: Flags: --check, --deps, --help, -h
- Allowed standalone flags: --help, --version, -h, -V

### `rdoc`
<p class="cmd-url"><a href="https://docs.ruby-lang.org/en/master/RDoc/RDoc.html">https://docs.ruby-lang.org/en/master/RDoc/RDoc.html</a></p>

- Allowed standalone flags: --ri, --ri-site, --write-options, -p, -r, --all, --coverage-report, --dcov, --debug, --dry-run, --exclude, --extend, --force-output, --force-update, --help, --hyperlink-all, --ignore-invalid, --line-numbers, --no-debug, --no-dcov, --no-force-update, --no-line-numbers, --no-pipe, --pipe, --quiet, --root, --show-hash, --verbose, --version, -C, -D, -N, -O, -P, -Q, -U, -V, -X, -d, -f, -h, -q, -x
- Allowed valued flags: --charset, --copy-files, --dcov-class-method-sig, --dcov-method-signature, --dcov-source, --encoding, --extension, --format, --include, --locale, --locale-data-dir, --main, --markup, --op, --page-dir, --ri-system, --server, --style, --tab-width, --template, --template-stylesheets, --title, --visibility, -c, -e, -i, -m, -o, -t, -w
- Bare invocation allowed

### `readelf`
<p class="cmd-url"><a href="https://man7.org/linux/man-pages/man1/readelf.1.html">https://man7.org/linux/man-pages/man1/readelf.1.html</a></p>

- Allowed standalone flags: --all, --arch-specific, --archive-index, --debug-dump, --dynamic, --file-header, --headers, --help, --histogram, --notes, --program-headers, --relocs, --section-headers, --segments, --symbols, --syms, --unwind, --version, --version-info, --wide, -A, -I, -S, -V, -W, -a, -d, -e, -g, -h, -l, -n, -p, -r, -s, -u
- Allowed valued flags: --decompress, --dwarf-depth, --dwarf-start, --hex-dump, --relocated-dump, --section-details, --string-dump, -D, -R, -w, -x, -z

### `reek`
<p class="cmd-url"><a href="https://github.com/troessner/reek">https://github.com/troessner/reek</a></p>

- Allowed standalone flags: --documentation, --force-exclusion, --help, --no-documentation, --no-progress, --no-wiki-links, --progress, --show-configuration-path, --single-line, --smell, --sort-by-issue-count, --stdin-filename, --success-message, --todo, --verbose, --version, --wiki-links, -V, -h, -n, -s, -v
- Allowed valued flags: --config, --exclude-paths, --failure-exit-code, --format, --line-numbers-format, --report-format, --success-exit-code, --template, -c, -f
- Bare invocation allowed

### `reset`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/tput.1.html">https://keith.github.io/xcode-man-pages/tput.1.html</a></p>

- Allowed standalone flags: -V
- Allowed valued flags: -T
- Bare invocation allowed

### `ResMerger`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/ResMerger.1.html">https://keith.github.io/xcode-man-pages/ResMerger.1.html</a></p>

- Allowed standalone flags: -append, -a
- Allowed valued flags: -fileCreator, -fileType, -srcIs, -dstIs, -skip, -o

### `resolveLinks`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/resolveLinks.1.html">https://keith.github.io/xcode-man-pages/resolveLinks.1.html</a></p>

- Allowed standalone flags: -a, -D, -h, -n, -N, -P
- Allowed valued flags: -b, -d, -i, -r, -s, -S, -t, -x

### `restic`
<p class="cmd-url"><a href="https://restic.readthedocs.io/">https://restic.readthedocs.io/</a></p>

- **cat**: Flags: --help, -h. Positional args accepted
- **check**: Flags: --help, --read-data, --with-cache, -h. Valued: --read-data-subset
- **completion**: Flags: --help, -h. Positional args accepted
- **diff**: Flags: --help, --metadata, -h. Positional args accepted
- **dump**: Flags: --archive, --help, -a, -h. Valued: --host, --path, --tag, -H. Positional args accepted
- **find**: Flags: --blob, --help, --ignore-case, --long, --newest, --oldest, --pack, --show-pack-id, --tree, -h, -i, -l. Valued: --host, --path, --snapshot, --tag, -H, -N, -O, -s. Positional args accepted
- **help**: Positional args accepted
- **list**: Flags: --help, -h. Positional args accepted
- **ls**: Flags: --help, --long, --recursive, -h, -l. Valued: --host, --path, --tag, -H. Positional args accepted
- **snapshots**: Flags: --compact, --help, --latest, -c, -h. Valued: --group-by, --host, --path, --tag, -H. Positional args accepted
- **stats**: Flags: --help, -h. Valued: --host, --mode, --path, --tag, -H. Positional args accepted
- **version**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h

### `Rez`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/Rez.1.html">https://keith.github.io/xcode-man-pages/Rez.1.html</a></p>

- Allowed standalone flags: -a, -align, -append, -m, -modification, -noResolve, -ov, -p, -progress, -rd, -ro, -useDF
- Allowed valued flags: -arch, -c, -creator, -d, -define, -F, -i, -is, -isysroot, -o, -s, -script, -t, -type, -u, -undef
- Hyphen-prefixed positional arguments accepted

### `rollup`
<p class="cmd-url"><a href="https://rollupjs.org/">https://rollupjs.org/</a></p>

- Allowed standalone flags: --bundleConfigAsCjs, --compact, --config, --context, --esModule, --exports, --extend, --externalImportAttributes, --externalLiveBindings, --failAfterWarnings, --filterLogs, --forceExit, --freeze, --generatedCode, --help, --inlineDynamicImports, --input, --logLevel, --noConflict, --no-treeshake, --outro, --perf, --preserveEntrySignatures, --preserveModules, --preserveSymlinks, --silent, --sourcemap, --sourcemapDebugIds, --strict, --strictDeprecations, --treeshake, --validate, --version, --waitForBundleInput, --watch, -c, -h, -v, -w
- Allowed valued flags: --amd.autoId, --amd.basePath, --amd.define, --amd.id, --assetFileNames, --banner, --chunkFileNames, --dir, --entryFileNames, --exports, --external, --file, --footer, --format, --globals, --hashCharacters, --input, --intro, --name, --outro, --plugin, --sourcemap, --sourcemapBaseUrl, --sourcemapExcludeSources, --sourcemapFile, --watch.buildDelay, --watch.chokidar.useFsEvents, --watch.exclude, --watch.include, --watch.skipWrite, -d, -e, -f, -i, -m, -n, -o, -p

### `rspec`
<p class="cmd-url"><a href="https://rspec.info/documentation/">https://rspec.info/documentation/</a></p>

- Allowed standalone flags: --backtrace, --bisect, --color, --colour, --drb, --dry-run, --fail-fast, --force-color, --force-colour, --help, --init, --next-failure, --no-color, --no-colour, --no-drb, --no-fail-fast, --no-profile, --only-failures, --profile, --version, --warnings, -X, -b, -c, -h, -n, -p, -v, -w
- Allowed valued flags: --bisect, --default-path, --deprecation-out, --drb-port, --error-exit-code, --example, --example-matches, --exclude-pattern, --fail-fast, --failure-exit-code, --format, --options, --order, --out, --pattern, --profile, --require, --seed, --tag, -E, -I, -O, -P, -e, -f, -o, -p, -r, -t
- Bare invocation allowed

### `rsync`
<p class="cmd-url"><a href="https://rsync.samba.org/">https://rsync.samba.org/</a></p>

- Allowed standalone flags: --8-bit-output, --acls, --append, --archive, --atimes, --backup, --blocking-io, --checksum, --compress, --copy-devices, --copy-dirlinks, --copy-links, --copy-unsafe-links, --cvs-exclude, --delete, --delete-after, --delete-before, --delete-during, --delete-excluded, --delete-missing-args, --devices, --dirs, --dry-run, --executability, --existing, --fake-super, --fileflags, --force, --from0, --fsync, --fuzzy, --group, --hard-links, --help, --human-readable, --ignore-errors, --ignore-existing, --ignore-missing-args, --ignore-times, --inc-recursive, --inplace, --ipv4, --ipv6, --itemize-changes, --keep-dirlinks, --links, --list-only, --mkpath, --msgs2stderr, --munge-links, --no-D, --no-W, --no-blocking-io, --no-detach, --no-i-r, --no-iconv, --no-implied-dirs, --no-inc-recursive, --no-incremental, --no-links, --no-motd, --no-o, --no-perms, --no-relative, --no-specials, --no-times, --no-whole-file, --no-xattrs, --numeric-ids, --old-args, --old-d, --omit-dir-times, --omit-link-times, --one-file-system, --owner, --partial, --perms, --preallocate, --progress, --protect-args, --prune-empty-dirs, --quiet, --recursive, --relative, --remove-source-files, --safe-links, --secluded-args, --size-only, --sparse, --specials, --stats, --super, --times, --update, --verbose, --version, --whole-file, -0, -4, -6, -8, -A, -C, -D, -E, -F, -H, -I, -J, -K, -L, -N, -O, -P, -R, -S, -U, -V, -W, -X, -a, -b, -c, -d, -g, -h, -i, -k, -l, -m, -n, -o, -p, -q, -r, -s, -t, -u, -v, -x, -y, -z
- Allowed valued flags: --address, --bwlimit, --checksum-choice, --chmod, --chown, --compress-level, --contimeout, --debug, --exclude, --exclude-from, --files-from, --filter, --groupmap, --include, --include-from, --info, --log-file, --log-file-format, --max-alloc, --max-delete, --max-size, --min-size, --modify-window, --out-format, --partial-dir, --password-file, --port, --protocol, --read-batch, --remote-option, --rsh, --skip-compress, --sockopts, --stop-after, --stop-at, --suffix, --temp-dir, --timeout, --usermap, --write-batch, -B, -M, -T, -e, -f

**Examples:**

- `rsync -a src/ dst/`
- `rsync -e ssh host:src/ downloads/`
- `rsync -a --log-file=./rsync.log src/ dst/`

### `rubocop`
<p class="cmd-url"><a href="https://docs.rubocop.org/rubocop/usage/basic_usage.html">https://docs.rubocop.org/rubocop/usage/basic_usage.html</a></p>

- Allowed standalone flags: --disable-pending-cops, --enable-pending-cops, --auto-correct, --auto-correct-all, --autocorrect, --autocorrect-all, --color, --debug, --display-cop-names, --display-only-correctable, --display-only-safe-correctable, --display-style-guide, --extra-details, --fail-fast, --fix-layout, --help, --lint, --list-target-files, --no-color, --parallel, --safe-auto-correct, --safe-autocorrect, --show-cops, --show-docs-url, --version, -A, -L, -P, -V, -a, -d, -h, -l, -x
- Allowed valued flags: --cache-root, --config, --except, --exclude-limit, --fail-level, --format, --only, --out, --require, --stdin, -c, -f, -o, -r
- Bare invocation allowed

**Examples:**

- `rubocop`
- `rubocop app/models`
- `rubocop --format json`
- `rubocop -a`
- `rubocop -a app/models/user.rb`
- `rubocop --autocorrect-all lib`
- `rubocop -x app`
- `rubocop -o ./rubocop-report.txt`

### `ruby-audit`
<p class="cmd-url"><a href="https://github.com/civisanalytics/ruby_audit">https://github.com/civisanalytics/ruby_audit</a></p>

- **check**: Flags: --help, --no-update, -h, -n. Valued: --ignore, -i
- **version**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h, -v

### `rubycritic`
<p class="cmd-url"><a href="https://github.com/whitesmith/rubycritic">https://github.com/whitesmith/rubycritic</a></p>

- Requires --no-browser.
- Allowed standalone flags: --deduplicate-symlinks, --help, --mode-ci, --no-browser, --suppress-ratings, --version, -h, -v
- Allowed valued flags: --branch, --format, --maximum-decrease, --minimum-score, --path, -f, -p, -s

### `ruff`
<p class="cmd-url"><a href="https://docs.astral.sh/ruff/">https://docs.astral.sh/ruff/</a></p>

- **check**: Flags: --help, --no-fix, --quiet, --show-files, --show-settings, --statistics, --verbose, --watch, -e, -h, -q, -v. Valued: --config, --exclude, --extend-exclude, --extend-select, --ignore, --line-length, --output-format, --select, --target-version
- **config**: Flags: --help, -h
- **format** (requires --check): Flags: --check, --diff, --help, --quiet, --verbose, -h, -q, -v. Valued: --config, --exclude, --extend-exclude, --line-length, --target-version
- **rule**: Flags: --all, --help, --output-format, -h
- **version**: Flags: --help, --output-format, -h
- Allowed standalone flags: --help, --version, -V, -h

### `rustc`
<p class="cmd-url"><a href="https://doc.rust-lang.org/rustc/">https://doc.rust-lang.org/rustc/</a></p>

- Creates or updates its file operands within your workspace.
- Flag handling follows the command's own grammar (see examples).

**Examples:**

- `rustc +nightly --version`
- `rustc +1.99.1 --help`
- `rustc -o out.bin ./src/main.rs`
- `rustc --out-dir ./target ./src/lib.rs`
- `rustc --emit=metadata=foo.rmeta ./src/lib.rs`

### `safe-chains`
<p class="cmd-url"><a href="https://github.com/michaeldhopkins/safe-chains">https://github.com/michaeldhopkins/safe-chains</a></p>

- Checks a command given as an argument, or a hook envelope on stdin with `hook <TOOL>`. Subcommands: `config list`, `trust <FOLDER>`.

- **config list**: Flags: --help, -h
- **trust**: Flags: --help, -h. At least 1 positional argument

- **Without a subcommand:**
- Allowed standalone flags: --explain, --help, --list-commands, --list-tools, --log, --log-everything, --suggest, --version, -V, -h, -v
- Allowed valued flags: --cwd, --level, --root, --session-id, --unknown-folder

**Examples:**

- `safe-chains --version`
- `safe-chains -v`
- `safe-chains --list-tools`
- `safe-chains --list-commands`
- `safe-chains 'pod install'`
- `safe-chains --level safe-write 'pod install'`
- `safe-chains --explain 'cat foo'`
- `safe-chains --cwd /w --root /w --level reader 'cat ../peer/src/main.rs'`
- `safe-chains --session-id abc12345 'cat foo'`
- `safe-chains hook claude`
- `safe-chains hook codex`
- `safe-chains hook codex --unknown-folder reads`
- `safe-chains --unknown-folder developer --explain 'cargo fmt'`
- `safe-chains hook cursor`
- `safe-chains hook gemini`
- `safe-chains hook copilot`
- `safe-chains hook qwen`
- `safe-chains hook droid`
- `safe-chains hook opencode`
- `safe-chains help`
- `safe-chains help hook`
- `safe-chains --log hook claude`
- `safe-chains --log-everything hook claude`
- `safe-chains --log 'cat foo'`
- `safe-chains config list`
- `safe-chains trust .`
- `safe-chains 'git config --get user.name'`

### `screen`
<p class="cmd-url"><a href="https://www.gnu.org/software/screen/manual/screen.html">https://www.gnu.org/software/screen/manual/screen.html</a></p>

- Bare invocation allowed
- Allowed standalone flags: -a, -A, -d, -D, --help, -l, -L, -list, -ls, -O, -q, -r, -R, -U, -v, --version, -wipe, -x
- Allowed valued flags: -e, -h, -p, -S, -t, -T

**Examples:**

- `screen -r work`
- `screen -dr work`
- `screen -x work`
- `screen -ls work`
- `screen -h 5000 -r work`

### `scutil`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/scutil.8.html">https://keith.github.io/xcode-man-pages/scutil.8.html</a></p>

- Allowed standalone flags: --dns, --proxy, --help, -h
- Allowed valued flags: --get, -r, -w, -t
- Bare invocation allowed

### `sdef`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/sdef.1.html">https://keith.github.io/xcode-man-pages/sdef.1.html</a></p>

- Positional arguments only

### `sdp`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/sdp.1.html">https://keith.github.io/xcode-man-pages/sdp.1.html</a></p>

- Allowed standalone flags: -A, --hidden
- Allowed valued flags: -f, -o, -V, -N, --basename, -i

### `secretlint`
<p class="cmd-url"><a href="https://github.com/secretlint/secretlint">https://github.com/secretlint/secretlint</a></p>

- Allowed standalone flags: --help, --no-color, --no-maskSecrets, --no-terminalLink, --profile, --version, -h
- Allowed valued flags: --format, --locale, --secretlintignore, --secretlintrc, --secretlintrcJSON

### `sem`
<p class="cmd-url"><a href="https://github.com/Ataraxy-Labs/sem">https://github.com/Ataraxy-Labs/sem</a></p>

- **blame**: Flags: --help, --json
- **context**: Flags: --help, --json, --no-default-excludes. Valued: --budget
- **diff**: Flags: --help, --json, --staged, --verbose, -v. Valued: --commit, --file-exts, --format, --from, --to
- **entities**: Flags: --help, --json, --no-default-excludes
- **impact**: Flags: --dependents, --deps, --help, --json, --no-default-excludes, --tests. Valued: --file
- **log**: Flags: --help, --json, --verbose, -v. Valued: --limit
- Allowed standalone flags: --help, --version

**Examples:**

- `sem --version`
- `sem diff`
- `sem diff --staged`
- `sem diff --commit HEAD~5`
- `sem diff --from main --to HEAD --format json`
- `sem blame src/auth.ts`
- `sem log my_function --limit 20`
- `sem impact my_function --tests --json`
- `sem entities src/`
- `sem context my_function --budget 4000`

### `semgrep`
<p class="cmd-url"><a href="https://semgrep.dev/docs/cli-reference/">https://semgrep.dev/docs/cli-reference/</a></p>

- **ci**: Flags: --debug, --dryrun, --help, --json, --quiet, --sarif, --text, --verbose, -h, -q. Valued: --config, --exclude, --include, --metrics, --output, -c, -o
- **scan**: Flags: --debug, --dryrun, --emacs, --error, --help, --json, --junit-xml, --no-autofix, --no-git-ignore, --no-rewrite-rule-ids, --quiet, --sarif, --strict, --text, --time, --verbose, --vim, -e, -h, -q, -v. Valued: --config, --exclude, --include, --lang, --max-target-bytes, --metrics, --output, --pattern, --timeout, -c, -f, -l, -o
- Allowed standalone flags: --help, --version, -h

**Examples:**

- `semgrep scan --config auto`
- `semgrep scan --config auto --json -o ./findings.json`
- `semgrep scan --config auto --sarif --output=./findings.sarif`
- `semgrep ci --config auto`
- `semgrep ci -o ./ci-findings.json`

### `sequelize`
<p class="cmd-url"><a href="https://github.com/sequelize/cli">https://github.com/sequelize/cli</a></p>

- **help**: Positional args accepted
- **init**: Flags: --force, --help, -h. Valued: --config-path, --migrations-path, --models-path, --seeders-path
- **migration:generate**: Flags: --help, -h. Valued: --name
- **model:generate**: Flags: --force, --help, -h. Valued: --attributes, --name, --underscored
- **seed:generate**: Flags: --help, -h. Valued: --name
- Allowed standalone flags: --help, --version, -h, -v

**Examples:**

- `sequelize init --migrations-path ./migrations`

### `serve`
<p class="cmd-url"><a href="https://github.com/vercel/serve">https://github.com/vercel/serve</a></p>

- Allowed standalone flags: --help, --version, -h, -v

### `SetFile`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/SetFile.1.html">https://keith.github.io/xcode-man-pages/SetFile.1.html</a></p>

- Allowed standalone flags: -P
- Allowed valued flags: -a, -c, -d, -m, -t

### `shazam`
<p class="cmd-url"><a href="https://developer.apple.com/documentation/shazamkit">https://developer.apple.com/documentation/shazamkit</a></p>

- **custom-catalog display**: Flags: --help, -h. Valued: --input
- **signature**: Flags: --help, -h. Valued: --input, --output
- Allowed standalone flags: --help, -h

### `shellcheck`
<p class="cmd-url"><a href="https://www.shellcheck.net/wiki/">https://www.shellcheck.net/wiki/</a></p>

- Allowed standalone flags: --color, --external-sources, --help, --list-optional, --norc, --version, -C, -V, -a, -h, -x
- Allowed valued flags: --enable, --exclude, --format, --include, --rcfile, --severity, --shell, --source-path, --wiki-link-count, -P, -S, -W, -e, -f, -i, -o, -s
- Any `+RTS`, `-RTS` or `--RTS` argument is refused (GHC runtime options can write statistics to a named file).

**Examples:**

- `shellcheck script.sh`
- `shellcheck -x -s bash script.sh`

### `shfmt`
<p class="cmd-url"><a href="https://github.com/mvdan/sh">https://github.com/mvdan/sh</a></p>

- Allowed standalone flags: --apply-ignore, --from-json, --help, --list, -V, -bn, -ci, -d, -fn, -h, -i, -kp, -l, -ln, -mn, -p, -s, -sr, -tojson, -from-json, -version, -w, --write
- Allowed valued flags: --check, --filename, --lang, -filename, -i, -lang, -ln
- Bare invocation allowed

**Examples:**

- `shfmt -w ./script.sh`
- `shfmt -w ./a.sh ./b.sh`
- `shfmt -l .`
- `shfmt -d ./script.sh`

### `size-limit`
<p class="cmd-url"><a href="https://github.com/ai/size-limit">https://github.com/ai/size-limit</a></p>

- Allowed standalone flags: --debug, --help, --hide-passed, --highlight-less, --json, --silent, --version, --watch, --why
- Allowed valued flags: --compare-with, --config, --limit
- Bare invocation allowed

### `skaffold`
<p class="cmd-url"><a href="https://skaffold.dev/docs/references/cli/">https://skaffold.dev/docs/references/cli/</a></p>

- **completion**: Flags: --help, -h. Positional args accepted
- **diagnose**: Flags: --enable-templating, --enable-rpc, --help, --yaml-only, -h. Valued: --filename, --output, -f, -o, --rpc-port
- **find-configs**: Flags: --help, -h. Valued: --directory, --output, -d, -o
- **help**: Positional args accepted
- **inspect**: Flags: --help, -h. Valued: -f, --filename, -o, --output, --module, -m. Positional args accepted
- **version**: Flags: --help, -h. Valued: --output, -o
- Allowed standalone flags: --help, --version, -h, -v

**Examples:**

- `skaffold version`
- `skaffold version -o {{.Version}}`
- `skaffold diagnose`
- `skaffold diagnose --yaml-only`
- `skaffold diagnose -o ./diagnose.yaml`
- `skaffold find-configs -o json`
- `skaffold inspect build-env list -o json`

### `slim-lint`
<p class="cmd-url"><a href="https://github.com/sds/slim-lint">https://github.com/sds/slim-lint</a></p>

- Allowed standalone flags: --color, --help, --no-color, --no-summary, --parallel, --show-linters, --show-reporters, --version, -h, -p, -v
- Allowed valued flags: --config, --exclude, --exclude-linter, --include-linter, --reporter, --stdin-file-path, -c, -e, -i, -r, -x
- Bare invocation allowed

### `smbutil`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/smbutil.1.html">https://keith.github.io/xcode-man-pages/smbutil.1.html</a></p>

- **dfs**: Flags: -h, --help
- **help**: Positional args accepted
- **identity**: Flags: -N, -h, --help
- **lookup**: Flags: -e, -h, --help. Valued: -w, -t
- **multichannel**: Flags: -a, -i, -c, -s, -x, -h, --help. Valued: -m, -f
- **smbstat**: Flags: -h, --help. Valued: -f
- **snapshot**: Flags: -a, -h, --help. Valued: -m, -f
- **statshares**: Flags: -a, -h, --help. Valued: -m, -f
- **status**: Flags: -a, -e, -h, --help
- **view**: Flags: -A, -N, -G, -g, -a, -f, -h, --help
- Allowed standalone flags: -h, --help, -v

**Examples:**

- `smbutil view -f //server`
- `smbutil view //server`
- `smbutil statshares -a`

### `snyk`
<p class="cmd-url"><a href="https://docs.snyk.io/snyk-cli">https://docs.snyk.io/snyk-cli</a></p>

- **code test**: Flags: --help, --json, --sarif, --severity-threshold, -h. Valued: --org. Positional args accepted
- **container test**: Flags: --help, --json, --severity-threshold, -h. Valued: --exclude-base-image-vulns, --file, --org, --platform. Positional args accepted
- **iac test**: Flags: --help, --json, --sarif, --scan, --severity-threshold, -h. Valued: --detection-depth, --org, --rules, --target-name. Positional args accepted
- **test**: Flags: --all-projects, --all-sub-projects, --detection-depth, --dev, --fail-on, --help, --json, --print-deps, --prune-repeated-subdependencies, --sarif, --scan-all-unmanaged, --severity-threshold, --strict-out-of-sync, -h. Valued: --command, --configuration-attributes, --configuration-matching, --exclude, --file, --org, --package-manager, --packages-folder, --project-name, --reachable, --reachable-timeout, --severity-threshold, --sub-project, --target-reference. Positional args accepted
- **version**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h

### `sops`
<p class="cmd-url"><a href="https://github.com/getsops/sops">https://github.com/getsops/sops</a></p>

- **decrypt**
- **filestatus**: Flags: --help, -h. Valued: --input-type
- Allowed standalone flags: --help, --version, -h, -v

**Examples:**

- `sops --version`
- `sops filestatus secrets.yaml`

### `specdiff`
<p class="cmd-url"><a href="https://github.com/michaeldhopkins/specdiff">https://github.com/michaeldhopkins/specdiff</a></p>

- Allowed standalone flags: --changed-only, --help, --no-color, --print, --version, -V, -h, -p
- Allowed valued flags: --base, --base-dir, --filter, --format, --framework, --head, --head-dir
- Bare invocation allowed

### `SplitForks`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/SplitForks.1.html">https://keith.github.io/xcode-man-pages/SplitForks.1.html</a></p>

- Allowed standalone flags: -s, -v

### `sponge`
<p class="cmd-url"><a href="https://joeyh.name/code/moreutils/">https://joeyh.name/code/moreutils/</a></p>

- Allowed standalone flags: --help, -a, -h
- Hyphen-prefixed positional arguments accepted

### `standardrb`
<p class="cmd-url"><a href="https://github.com/standardrb/standard">https://github.com/standardrb/standard</a></p>

- Allowed standalone flags: --auto-correct, --auto-correct-all, --autocorrect, --autocorrect-all, --color, --debug, --display-cop-names, --fail-fast, --fix, --fix-layout, --help, --lint, --list-target-files, --no-color, --no-fix, --parallel, --safe-auto-correct, --safe-autocorrect, --show-cops, --version, -A, -V, -a, -d, -h, -l
- Allowed valued flags: --cache-root, --config, --except, --fail-level, --format, --only, --out, --require, --stdin, -c, -f, -o, -r
- Bare invocation allowed

**Examples:**

- `standardrb`
- `standardrb lib`
- `standardrb --format json`
- `standardrb --fix`
- `standardrb --fix lib`
- `standardrb -a app/models/user.rb`
- `standardrb --no-fix lib`
- `standardrb -o ./standard-report.txt`

### `stylelint`
<p class="cmd-url"><a href="https://stylelint.io/user-guide/cli/">https://stylelint.io/user-guide/cli/</a></p>

- Allowed standalone flags: --allow-empty-input, --cache, --color, --disable-default-ignores, --help, --no-color, --quiet, --version, -h, -q
- Allowed valued flags: --config, --config-basedir, --custom-formatter, --custom-syntax, --formatter, --ignore-path, --ignore-pattern, --max-warnings, --output-file, --report-descriptionless-disables, --report-invalid-scope-disables, --report-needless-disables, -f, -o

### `svelte-check`
<p class="cmd-url"><a href="https://svelte.dev/docs/cli/sv-check">https://svelte.dev/docs/cli/sv-check</a></p>

- Allowed standalone flags: --fail-on-warnings, --help, --no-tsconfig, --preserveWatchOutput, --version, --watch, -h
- Allowed valued flags: --compiler-warnings, --diagnostic-sources, --ignore, --output, --threshold, --tsconfig, --workspace
- Bare invocation allowed

### `swc`
<p class="cmd-url"><a href="https://swc.rs/docs/usage/cli">https://swc.rs/docs/usage/cli</a></p>

- Allowed standalone flags: --copy-files, --delete-dir-on-start, --help, --ignore-dir, --include-dotfiles, --no-swcrc, --only, --quiet, --source-maps, --source-maps-inline, --strip-leading-paths, --sync, --version, --watch, -D, -d, -h, -q, -w
- Allowed valued flags: --config, --config-file, --env-name, --extensions, --filename, --ignore, --out-dir, --out-file, --source-file-name, --source-map-target, --source-root, -C, -o

### `swiftc`
<p class="cmd-url"><a href="https://www.swift.org/documentation/swift-compiler/">https://www.swift.org/documentation/swift-compiler/</a></p>

- Requires --help, --version, -help, -parse, -typecheck, -version.
- Allowed standalone flags: --color-diagnostics, --help, --no-color-diagnostics, --version, -application-extension, -application-extension-library, -color-diagnostics, -continue-building-after-errors, -enable-bare-slash-regex, -help, -no-color-diagnostics, -no-warnings-as-errors, -no-whole-module-optimization, -nostdimport, -nostdlibimport, -parse, -parse-as-library, -parseable-output, -strict-memory-safety, -suppress-notes, -suppress-remarks, -suppress-warnings, -typecheck, -version, -warn-concurrency, -warn-implicit-overrides, -warnings-as-errors, -whole-module-optimization
- Allowed valued flags: -D, -F, -Fsystem, -I, -Isystem, -default-isolation, -diagnostic-style, -disable-experimental-feature, -disable-upcoming-feature, -enable-experimental-feature, -enable-upcoming-feature, -j, -language-mode, -module-name, -package-name, -sdk, -strict-concurrency, -swift-version, -target
- Bare invocation allowed

**Examples:**

- `swiftc`
- `swiftc --version`
- `swiftc -parse Sources/App.swift`
- `swiftc -typecheck -swift-version 6 Sources/App.swift`
- `swiftc -parse -I ./Sources -F ./Frameworks Sources/App.swift`

### `syft`
<p class="cmd-url"><a href="https://github.com/anchore/syft">https://github.com/anchore/syft</a></p>

- Allowed standalone flags: --help, --quiet, --verbose, --version, -h, -q, -v
- Allowed valued flags: --config, --exclude, --file, --from, --name, --output, --platform, --scope, --source-name, --source-version, -c, -o
- Hyphen-prefixed positional arguments accepted

### `systemstats`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/systemstats.8.html">https://keith.github.io/xcode-man-pages/systemstats.8.html</a></p>

- Allowed standalone flags: --help, -h
- Bare invocation allowed
- Hyphen-prefixed positional arguments accepted

### `tap`
<p class="cmd-url"><a href="https://node-tap.org/">https://node-tap.org/</a></p>

- **dump-config**: Flags: --help, -h
- **help**: Positional args accepted
- **report**: Flags: --help, -h. Valued: --coverage-reporter. Positional args accepted
- **versions**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h, -V

### `terraform-docs`
<p class="cmd-url"><a href="https://terraform-docs.io/">https://terraform-docs.io/</a></p>

- Allowed standalone flags: --anchor, --default, --escape, --footer-from, --header-from, --help, --hide, --hide-all, --html, --indent, --lockfile, --no-color, --no-anchor, --no-default, --no-escape, --no-footer-from, --no-header-from, --no-html, --no-required, --no-sensitive, --no-type, --read-comments, --recursive, --required, --sensitive, --show, --show-all, --sort, --sort-by, --type, --version, -c, -h
- Allowed valued flags: --config, --footer-from, --header-from, --lockfile, --mode, --output, --output-file, --output-mode, --output-template, --output-values-from, --output-values, --recursive-path, --sort-by, -O, -c, -l
- Bare invocation allowed

### `terragrunt`
<p class="cmd-url"><a href="https://terragrunt.gruntwork.io/">https://terragrunt.gruntwork.io/</a></p>

- **graph-dependencies**: Flags: --help, -h
- **help**: Positional args accepted
- **render-json**: Flags: --help, --with-metadata, -h. Valued: --out
- **terragrunt-info**: Flags: --help, -h
- **validate-inputs**: Flags: --help, --strict, -h
- **version**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h

### `tflint`
<p class="cmd-url"><a href="https://github.com/terraform-linters/tflint">https://github.com/terraform-linters/tflint</a></p>

- Allowed standalone flags: --call-module-type, --chdir, --config, --color, --disable-rule, --disable-plugins, --enable-rule, --enable-plugin, --filter, --fix, --force, --format, --help, --ignore-module, --init, --minimum-failure-severity, --module, --no-color, --no-module, --only, --quiet, --recursive, --var-file, --version, -c, -f, -h, -q, -v
- Allowed valued flags: --act-as-bundled-plugin, --config, --filter, --format, --ignore-module, --module, --var, --var-file, -v
- Bare invocation allowed

### `tfsec`
<p class="cmd-url"><a href="https://github.com/aquasecurity/tfsec">https://github.com/aquasecurity/tfsec</a></p>

- Allowed standalone flags: --allow-checks-to-panic, --color, --concise-output, --config-file, --custom-check-dir, --custom-check-url, --debug, --exclude-downloaded-modules, --exclude-paths, --filter-results, --force-all-dirs, --format, --gif, --help, --ignore-warnings, --include-ignored, --include-passed, --minimum-severity, --no-code, --no-color, --no-colour, --no-ignores, --no-module-downloads, --out, --rego-policy-dir, --run-statistics, --single-thread, --soft-fail, --tfvars-file, --update, --var-file, --verbose, --version, --workspace, -h
- Allowed valued flags: --config-file, --custom-check-dir, --custom-check-url, --exclude-paths, --format, --minimum-severity, --out, --rego-policy-dir, --tfvars-file, --var-file, --workspace
- Bare invocation allowed

### `tilt`
<p class="cmd-url"><a href="https://docs.tilt.dev/cli/tilt">https://docs.tilt.dev/cli/tilt</a></p>

- Routing: a K8s tilt sub name selects that sub; otherwise the Ruby template-engine fallback grammar applies, with the first positional required to look like a path so bare words (e.g. `tilt up`) are rejected as unknown K8s subcommands.

- **completion**: Flags: --help, -h
- **describe**: Flags: --help, --no-headers, --show-labels, --watch, -A, -h, -w. Valued: --context, --field-selector, --kubeconfig, --namespace, --output, --selector, -l, -n, -o
- **doctor**: Flags: --help, -h
- **get**: Flags: --help, --no-headers, --show-labels, --watch, -A, -h, -w. Valued: --context, --field-selector, --kubeconfig, --namespace, --output, --selector, -l, -n, -o
- **help**: Flags: --help, -h
- **verify-install**: Flags: --help, -h
- **version**: Flags: --help, -h

- **Without a subcommand:**
- Bare invocation allowed
- Allowed standalone flags: --help, --list, --version, -V, -h, -l, -v
- Allowed valued flags: --layout, --type, -t, -y
- First positional must look like a path (contains `/`, `.`, or is `-` for stdin)

**Examples:**

- `tilt`
- `tilt --help`
- `tilt -h`
- `tilt --version`
- `tilt -v`
- `tilt -V`
- `tilt --list`
- `tilt -l`
- `tilt template.erb`
- `tilt views/index.haml`
- `tilt --type erb template.erb`
- `tilt -t erb template.erb`
- `tilt --type=erb template.erb`
- `tilt --layout layout.erb page.erb`
- `tilt -y layout.erb page.erb`
- `tilt get pod --kubeconfig ./kube.yaml`
- `tilt page.erb -t erb`
- `tilt version`
- `tilt version --help`
- `tilt doctor`
- `tilt verify-install`
- `tilt completion bash`
- `tilt help`
- `tilt help up`
- `tilt get pod`
- `tilt get pod my-pod`
- `tilt get pod -n default`
- `tilt get pod --namespace=default`
- `tilt get pod -A`
- `tilt describe pod my-pod`
- `tilt describe pod my-pod -n prod`

### `tldr`
<p class="cmd-url"><a href="https://tldr.sh/">https://tldr.sh/</a></p>

- Allowed standalone flags: --help, --list, --version, -h, -l, -v
- Allowed valued flags: --language, --platform, -L, -p
- Hyphen-prefixed positional arguments accepted

### `tokei`
<p class="cmd-url"><a href="https://github.com/XAMPPRocky/tokei#readme">https://github.com/XAMPPRocky/tokei#readme</a></p>

- Allowed standalone flags: --compact, --files, --help, --hidden, --no-ignore, --no-ignore-dot, --no-ignore-parent, --no-ignore-vcs, --verbose, --version, -C, -V, -f, -h
- Allowed valued flags: --columns, --exclude, --input, --languages, --num-format, --output, --sort, --type, -c, -e, -i, -l, -o, -s, -t
- Bare invocation allowed

### `trivy`
<p class="cmd-url"><a href="https://aquasecurity.github.io/trivy/">https://aquasecurity.github.io/trivy/</a></p>

- **config**: Flags: --help, --json, --quiet, -h, -q. Valued: --exit-code, --format, --ignorefile, --output, --severity, --skip-dirs, --skip-files, --template, -f, -o, -s. Positional args accepted
- **fs**: Flags: --help, --ignore-unfixed, --json, --quiet, --severity, -h, -q. Valued: --cache-dir, --config, --exit-code, --format, --ignorefile, --output, --scanners, --severity, --skip-dirs, --skip-files, --template, --timeout, -f, -o, -s. Positional args accepted
- **image**: Flags: --help, --ignore-unfixed, --json, --quiet, -h, -q. Valued: --cache-dir, --config, --exit-code, --format, --ignorefile, --output, --scanners, --severity, --skip-dirs, --skip-files, --template, --timeout, -f, -o, -s. Positional args accepted
- **sbom**: Flags: --help, --json, --quiet, -h, -q. Valued: --artifact-type, --cache-dir, --format, --output, -f, -o. Positional args accepted
- **version**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h

**Examples:**

- `trivy --version`
- `trivy version`
- `trivy fs .`
- `trivy fs --format json .`
- `trivy fs --output ./trivy-report.json .`
- `trivy fs -o ./report.json .`
- `trivy image alpine:3.20`
- `trivy config ./terraform`
- `trivy sbom ./sbom.json`

### `ts`
<p class="cmd-url"><a href="https://joeyh.name/code/moreutils/">https://joeyh.name/code/moreutils/</a></p>

- Allowed standalone flags: --help, -i, -m, -r, -s
- Bare invocation allowed
- Hyphen-prefixed positional arguments accepted

### `ts-node`
<p class="cmd-url"><a href="https://github.com/TypeStrong/ts-node">https://github.com/TypeStrong/ts-node</a></p>

- Allowed standalone flags: --help, --version, -h, -v

### `tsc`
<p class="cmd-url"><a href="https://www.typescriptlang.org/docs/handbook/compiler-options.html">https://www.typescriptlang.org/docs/handbook/compiler-options.html</a></p>

- Requires --help, --noEmit, --version, -h, -v.
- Allowed standalone flags: --allowJs, --checkJs, --esModuleInterop, --forceConsistentCasingInFileNames, --help, --incremental, --isolatedModules, --noEmit, --noFallthroughCasesInSwitch, --noImplicitAny, --noImplicitReturns, --noUnusedLocals, --noUnusedParameters, --pretty, --resolveJsonModule, --skipLibCheck, --strict, --strictNullChecks, --version, -h, -v
- Allowed valued flags: --baseUrl, --jsx, --lib, --module, --moduleResolution, --project, --rootDir, --target, -m, -p, -t

**Examples:**

- `tsc --noEmit`
- `tsc -p tsconfig.test.json --noEmit`
- `tsc --project ./sub/tsconfig.json --noEmit`
- `tsc src/index.ts --noEmit --pretty`
- `tsc -t es2020 -m esnext --noEmit`

### `tsup`
<p class="cmd-url"><a href="https://tsup.egoist.dev/">https://tsup.egoist.dev/</a></p>

- Allowed standalone flags: --bundle, --clean, --cjs, --dts, --dts-only, --dts-resolve, --esm, --external, --global-name, --help, --keep-names, --legacy-output, --metafile, --minify, --no-clean, --no-config, --shims, --silent, --skip-node-modules-bundle, --source-map, --splitting, --sourcemap, --terser, --treeshake, --version, --watch, -h, -w
- Allowed valued flags: --cjs-interop, --config, --define, --entry, --env, --external, --format, --inject, --name, --no-external, --out-dir, --platform, -d, --public-dir, --target, --tsconfig
- Bare invocation allowed

### `tsx`
<p class="cmd-url"><a href="https://github.com/privatenumber/tsx">https://github.com/privatenumber/tsx</a></p>

- Allowed standalone flags: --help, --version, -h, -v

### `typedoc`
<p class="cmd-url"><a href="https://typedoc.org/">https://typedoc.org/</a></p>

- Allowed standalone flags: --cleanOutputDir, --disableSources, --emit, --exclude, --excludeExternals, --excludeInternal, --excludePrivate, --excludeProtected, --excludeReferences, --gitRevision, --help, --includeVersion, --json, --logLevel, --logfile, --name, --readme, --showConfig, --skipErrorChecking, --sort, --treatWarningsAsErrors, --validation, --version, --watch
- Allowed valued flags: --basePath, --cname, --customCss, --entryPoints, --entryPointStrategy, --excludeNotDocumented, --excludeTags, --externalSymbolLinkMappings, --gitRemote, --githubPages, --hideGenerator, --htmlLang, --lightHighlightTheme, --darkHighlightTheme, --media, --out, --options, --plugin, --requiredToBeDocumented, --searchInComments, --theme, --titleLink, --tsconfig, --visibilityFilters

### `umtool`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/umtool.1.html">https://keith.github.io/xcode-man-pages/umtool.1.html</a></p>

- **sysdiagnose**: Flags: --help, -h
- Allowed standalone flags: --help, -h

### `uttype`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/uttype.1.html">https://keith.github.io/xcode-man-pages/uttype.1.html</a></p>

- Allowed standalone flags: --all, --verbose, --help, -h
- Allowed valued flags: --extension, --conformsto, --tag, --mime-type, --description
- Bare invocation allowed

### `valet`
<p class="cmd-url"><a href="https://laravel.com/docs/12.x/valet">https://laravel.com/docs/12.x/valet</a></p>

- **diagnose**: Flags: --help, --ignore-output, --plain, -h
- **help**: Positional args accepted
- **isolated**: Flags: --help, -h
- **links**: Flags: --help, -h
- **list**: Flags: --help, --raw, -h. Valued: --format. Positional args accepted
- **log**: Flags: --help, -f, -h. Positional args accepted
- **on-latest-version**: Flags: --help, -h
- **parked**: Flags: --help, -h
- **paths**: Flags: --help, -h
- **php-versions**: Flags: --help, -h
- **restart**: Flags: --help, -h. Positional args accepted
- **start**: Flags: --help, -h. Positional args accepted
- **status**: Flags: --help, -h
- **stop**: Flags: --help, -h. Positional args accepted
- **which**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -V, -h

### `vault`
<p class="cmd-url"><a href="https://developer.hashicorp.com/vault/docs/commands">https://developer.hashicorp.com/vault/docs/commands</a></p>

- **help**: Positional args accepted
- **kv get**
- **kv list**: Flags: --help, --mount, -h. Valued: --address, --format, --namespace
- **kv metadata**
- **list**: Flags: --detailed, --help, --mount, -h. Valued: --address, --format, --namespace. Positional args accepted
- **read**
- **status**: Flags: --format, --help, -h. Valued: --address, --format
- **version**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h, -v

### `vidir`
<p class="cmd-url"><a href="https://joeyh.name/code/moreutils/">https://joeyh.name/code/moreutils/</a></p>

- Allowed standalone flags: --help, --verbose

### `vipe`
<p class="cmd-url"><a href="https://joeyh.name/code/moreutils/">https://joeyh.name/code/moreutils/</a></p>

- Allowed standalone flags: --help, --suffix

### `vite`
<p class="cmd-url"><a href="https://vite.dev/">https://vite.dev/</a></p>

- **build**: Flags: --app, --emptyOutDir, --help, --manifest, --minify, --no-watch, --sourcemap, --ssr, --ssrManifest, --watch, --write, -h, -w. Valued: --assetsDir, --assetsInlineLimit, --outDir, --target
- **help**: Positional args accepted
- **optimize**: Flags: --force, --help, -h
- **preview**: Flags: --cors, --help, --https, --open, --strictPort, -h. Valued: --host, --port
- Allowed standalone flags: --help, --version, -h, -v

### `vitepress`
<p class="cmd-url"><a href="https://vitepress.dev/reference/cli">https://vitepress.dev/reference/cli</a></p>

- **build**: Flags: --help, --mpa, -h. Valued: --base, --cache-dir, --out-dir, --outDir. Positional args accepted
- **help**: Positional args accepted
- **init**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h, -v

**Examples:**

- `vitepress --version`
- `vitepress init`
- `vitepress build`
- `vitepress build docs`
- `vitepress build docs --outDir ./dist`
- `vitepress build docs --out-dir ./dist`
- `vitepress build docs --base /docs/`

### `watchexec`
<p class="cmd-url"><a href="https://watchexec.github.io/">https://watchexec.github.io/</a></p>

- Recursively validates the inner command.

### `wdutil`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/wdutil.8.html">https://keith.github.io/xcode-man-pages/wdutil.8.html</a></p>

- **info**: Flags: --help, -h
- Allowed standalone flags: --help, -h

### `webpack`
<p class="cmd-url"><a href="https://webpack.js.org/api/cli/">https://webpack.js.org/api/cli/</a></p>

- Allowed standalone flags: --analyze, --bail, --cache, --color, --devtool, --disable-interpret, --env, --extends, --fail-on-warnings, --help, --hot, --json, --mode, --no-cache, --no-color, --no-stats, --no-watch, --no-watch-options-stdin, --profile, --progress, --target, --version, --watch, --watch-options-stdin, -d, -h, -j, -v, -w
- Allowed valued flags: -c, -o, -t, --config, --config-name, --entry, --merge, --name, --node-env, --output-clean, --output-filename, --output-path, --output-public-path, --source-map, --stats
- Bare invocation allowed

### `workon`
<p class="cmd-url"><a href="https://github.com/michaeldhopkins/workon">https://github.com/michaeldhopkins/workon</a></p>

- **attach**: Flags: --help, -h. Valued: --config, -c
- **create**: Flags: --help, --json, --skip-copy-ignored, -h. Valued: --base, --config, --name, -c
- **destroy**: Flags: --help, --json, -h
- **list**: Flags: --help, --json, -h
- **path**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -V, -h
- Bare invocation allowed

**Examples:**

- `workon list`
- `workon create --name feat`
- `workon create --name feat --base default@-`

### `xip`
<p class="cmd-url"><a href="https://keith.github.io/xcode-man-pages/xip.1.html">https://keith.github.io/xcode-man-pages/xip.1.html</a></p>

- Allowed standalone flags: --help, -h
- Allowed valued flags: --expand

### `xpath`
<p class="cmd-url"><a href="https://metacpan.org/pod/XML::XPath">https://metacpan.org/pod/XML::XPath</a></p>

- Allowed standalone flags: -n, -q
- Allowed valued flags: -e, -s, -p
- Bare invocation allowed

### `xsv`
<p class="cmd-url"><a href="https://github.com/BurntSushi/xsv">https://github.com/BurntSushi/xsv</a></p>

- Allowed standalone flags: --help, --version, -h
- Hyphen-prefixed positional arguments accepted

### `yamllint`
<p class="cmd-url"><a href="https://yamllint.readthedocs.io/">https://yamllint.readthedocs.io/</a></p>

- Allowed standalone flags: --help, --list-files, --no-warnings, --strict, --version, -h, -s, -v
- Allowed valued flags: --config-data, --config-file, --format, -c, -d, -f
- Bare invocation allowed
- Hyphen-prefixed positional arguments accepted

### `yard`
<p class="cmd-url"><a href="https://yardoc.org/guides/index.html">https://yardoc.org/guides/index.html</a></p>

- **config**: Flags: --debug, --help, --list, --quiet, --verbose, -a, -h, -l, -q
- **doc**: Flags: --debug, --embed-mixins, --exclude-tag, --fail-on-warning, --has-tag, --help, --hide-void-return, --list-undoc, --no-cache, --no-output, --no-private, --no-api, --no-progress, --no-protected, --no-public, --no-save, --no-stats, --one-file, --private, --protected, --quiet, --single, --verbose, --visibility, -D, -T, -h, -n, -q. Valued: --api, --charset, --db, --default-return, --exclude, --hide-api, --hide-tag, --locale, --main, --markup, --output-dir, --readme, --title, --transitive-tag, --markup-provider, -M, -b, -m, -o, -r
- **graph**: Flags: --all, --debug, --dependencies, --full, --help, --no-color, --no-public, --no-private, --no-protected, --private, --protected, --quiet, --verbose, -d, -h, -q. Valued: --db, --file, -F, -f
- **help**: Positional args accepted
- **list**: Flags: --all, --attr, --class, --constant, --debug, --exception, --extra, --full, --has-tag, --help, --inherit, --inherited, --kind, --macro, --method, --module, --module-function, --no-color, --no-api, --no-private, --no-protected, --no-public, --protected, --quiet, --single, --verbose, --visibility, -a, -h, -q. Valued: --api, --db, --exclude
- **ri**: Flags: --debug, --help, --no-pager, --quiet, --verbose, -T, -h, -q. Valued: --db, -b
- **stats**: Flags: --all, --compact, --debug, --help, --list-incomplete, --list-undoc, --no-cache, --quiet, --verbose, -a, -h, -q. Valued: --db, --exclude
- Allowed standalone flags: --help, --version, -h, -v

**Examples:**

- `yard doc -o ./doc lib`
- `yard doc -r README.md`
- `yard graph -f classes.dot`

### `yardoc`
<p class="cmd-url"><a href="https://yardoc.org/guides/index.html">https://yardoc.org/guides/index.html</a></p>

- Allowed standalone flags: --debug, --embed-mixins, --exclude-tag, --fail-on-warning, --has-tag, --help, --hide-void-return, --list-undoc, --no-cache, --no-output, --no-private, --no-api, --no-progress, --no-public, --no-save, --no-stats, --one-file, --private, --protected, --quiet, --single, --verbose, --version, --visibility, -D, -T, -h, -n, -q
- Allowed valued flags: --api, --charset, --db, --default-return, --exclude, --hide-api, --hide-tag, --locale, --main, --markup, --output-dir, --readme, --title, --transitive-tag, --markup-provider, -M, -b, -m, -o, -r
- Bare invocation allowed

**Examples:**

- `yardoc -o ./doc lib`
- `yardoc -r README.md`

### `zig`
<p class="cmd-url"><a href="https://ziglang.org/documentation/">https://ziglang.org/documentation/</a></p>

- Allowed standalone flags: --help, --version

### `zola`
<p class="cmd-url"><a href="https://www.getzola.org/documentation/getting-started/cli-usage/">https://www.getzola.org/documentation/getting-started/cli-usage/</a></p>

- **build**: Flags: --drafts, --force, --help, --minify, -h. Valued: --base-url, --config, --output-dir, --root, -c, -o, -r, -u
- **check**: Flags: --drafts, --help, --skip-external-links, -h. Valued: --config, --root
- **completion**: Flags: --help, -h. Positional args accepted
- **help**: Positional args accepted
- **init**: Flags: --force, --help, -f, -h. Positional args accepted
- Allowed standalone flags: --help, --version, -h, -V

### `zoxide`
<p class="cmd-url"><a href="https://github.com/ajeetdsouza/zoxide">https://github.com/ajeetdsouza/zoxide</a></p>

- **init**: Flags: --help, --no-aliases, --no-cmd, -h
- **query**: Flags: --all, --exclude, --help, --interactive, --list, --score, -a, -h, -i, -l, -s
- Allowed standalone flags: --help, --version, -V, -h

**Examples:**

- `eval "$(zoxide init bash)"`
- `eval "$(zoxide init zsh --no-cmd)"`
- `eval "$(zoxide init fish --no-aliases)"`

### `zsh`
<p class="cmd-url"><a href="https://zsh.sourceforge.io/Doc/Release/Invocation.html">https://zsh.sourceforge.io/Doc/Release/Invocation.html</a></p>

- Allowed standalone flags: --help, --version
- Allowed valued flags: -n

