# Mutation testing: findings of past runs

What past pre-release runs and earlier slices found and which tests killed each miss. Add an entry when you kill a pre-release run's misses. The pre-release check, profile and exclusions are in `mutation-testing.md`.

- **Findings of the first slices (2026-09-27):** slice 128/256 had 5 MISSED of 20 viable (75%): no
  test pinned which word `sed -e`/`-l` consume, that a trailing `-l` fails closed, or that an unknown
  byte in a short cluster fails closed when the script itself is harmless (`sed -Q ./foo` was caught
  only because `./foo` is an unknown sed command). Four now have
  `sed_short_flags_consume_exactly_their_own_value`; the fifth is the equivalent one above.
  `gen-fuzz-corpus` was never built by `cargo test` and had no tests; it now has four, and a run
  over the file caught 27 of 28 viable (the 28th is the excluded `main`).
- **CI slice 1/256 (run 36363446362):** 1 MISSED of 17 viable: `!=` to `==` in `facet_breakdown`'s
  one-segment guard. Nothing called the function directly. Now killed by
  `facet_breakdown_profiles_a_single_command_and_declines_a_chain` in `tests/facet_breakdown.rs`. Writing it
  showed that a PIPELINE is one segment to `cst::explain`, so `facet_breakdown("cat x | rm -rf /")`
  still gets the flat split the guard exists to prevent (a diagnostic only, not a verdict; see
  TODO.md).
- **CI slice of run 37348486489 (2026-10-05):** 3 MISSED of 10 viable: `print_docs` emptied,
  `--explain`'s exit code inverted, and `||` to `&&` in `canonicalize_home`'s no-home guard. Killed
  by `list_commands_prints_the_command_reference` and `explain_exits_with_the_verdict` in
  `tests/cli_gate.rs`, and the property `without_a_usable_home_every_word_is_left_alone`.
- **CI slice of run 37362532620:** 2 MISSED of 9 viable, both in `src/allowlist.rs`: the bare-`~`
  guard in `canonicalize_home` set to `false`, and `Matcher::is_empty` returning `true` (only ever
  asserted on empty matchers). Killed by `a_usable_home_expands_both_tilde_spellings` and a
  non-empty assertion in `parse_exact_pattern` and `parse_legacy_colon_star`. The next slice
  (run 37365593962) missed `-` to `+` in `glob_matches`; a local run over the whole file then found
  two more in its middle-piece loop. `a_glob_match_holds_every_piece` and
  `a_glob_prefix_and_suffix_may_not_overlap` kill all three, and the file now has no survivors.
- **CI slice of run 37505805989 (2026-10-06):** 3 MISSED of 9 viable: `normalize_redirs` emptied
  (the roundtrip property renders the normalized form, so a dropped redirect round-trips cleanly),
  and `*` to `+` in either factor of `ROTATE_AT_BYTES`. Killed by the property
  `normalizing_keeps_every_redirect` in `src/cst/normalize_tests.rs` and
  `the_rotation_cap_is_sixteen_mebibytes` in `src/decisionlog/tests.rs`. The next slice (run
  37508602217) missed `Outcome`'s `Display` returning nothing; `an_outcome_displays_as_its_log_name`
  kills it. Run 37511064101 missed `rotate_if_large` emptied and `<` to `<=` at the rotation cap;
  `appending_to_a_full_log_starts_a_fresh_one` (a sparse file at the real cap) and
  `a_file_exactly_at_the_cap_rotates_and_one_byte_under_does_not` kill them. Run 37511608360
  missed `unix_millis` returning 0 or 1; `the_clock_reads_the_current_time_in_milliseconds` kills
  both. Run 37515672271 missed `-` to `+` or `/` in `civil_from_days`'s negative-era branch;
  `civil_from_days_handles_dates_before_year_zero` kills both. Five slices in a row landed in `src/decisionlog.rs`: a whole-file local run over it
  (128 mutants) is owed, in `TODO.md`.
- **CI slice 113/1024 (run 39045369068, 2026-10-17):** 1 MISSED (`delete !` on `!flag.starts_with("--")` in
  `output_flag_value`, `src/registry/mod.rs:409:52`), and stopped at the 15-minute budget during `delete !` on
  `!r.is_empty()` (`410:84`) with `flag_present` (`423`–`426`) still queued. `data_export_gates_its_output_file`
  asserted only `Verdict::Denied` on `supabase db dump -f/etc/passwd`, which still held when `output_flag_value`
  dropped the glued short path because `presents_unlisted_flag` also marks `-f/etc/passwd` `unclassified`. Now killed
  by asserting the `SystemIntegrity` `Create` capability in `data_export_gates_its_output_file` (`src/engine/resolve.rs`)
  and by `output_flag_value_extracts_every_spelling_and_rejects_non_short_glued_forms` and
  `flag_present_matches_bare_glued_and_short_clusters_only` in `src/registry/arity_tests.rs`.
- **Pre-release runs (2026-10-23):** the first run over the stack (763 mutants) missed 8 and the
  second, over the link-following gate fix (40), missed 6, all killed by tests named in their
  commits. Three were equivalent and went by refactor; one, `&&` to `||` in `gated_policy`, is
  excluded in `.cargo/mutants.toml` with its reason. Traps met on the way:
  - A prover that restores a file without touching it leaves cargo's stale build in place, so the
    next mutant reports KILLED for the previous one's binary. Touch the file after restoring it,
    and count a KILLED only when the unmutated baseline passed in the same run.
  - Given a custom `--output`, the run script read the wrong `missed.txt` and passed a run with
    21 MISSED; it now pins `--output .`.
  - `functions.rs:88` (`||` to `&&`) was a TIMEOUT on a slow runner and MISSED on a fast one: a
    timeout that ends a recursion cap is not always a catch, so give such a guard a test that
    shows both sides of the cap.
  - Setting the build directory under `/tmp` moves `CARGO_TARGET_TMPDIR` there too, and the
    tests that build scratch projects in it then read them as temporary folders and fail.
- **Pre-release run (2026-10-25):** 24 MISSED of 132 viable (154 total: 96 caught, 24 missed, 12
  timeouts, 22 unviable) across `src/handlers/df.rs` (5), `src/handlers/pandoc.rs` (5), and
  `src/registry/policy.rs` (14). Killed by tests for separate-word and glued valued flags before
  `--libxo` and `--to`, repeated separators in pandoc format strings (`html++smart`), short-flag
  clusters and prefix guards in `passthrough_tests`, and by dropping redundant index increments and
  unreachable or duplicate checks in `libxo_values_are_known`, `format_values_are_plain`,
  `has_unvalued_flag`, and `check_with_passthrough`.
- **Pre-release run (2026-10-29):** 9 MISSED over `pager_set.rs` (`||` to `&&` where `cmd_sets` joins a
  loop's or branch's condition and body), `ruby/gemfile.rs` (the `--gemfile` spellings and the
  `exec` exemption), `handlers/mod.rs` (the `zip` arm of `refuses_its_arguments`),
  `env_print.rs` (`ps` swallowing the word after any alphabetic one) and `followed_read.rs`
  (`+` to `*` after `--` in `zip_roots`). Killed by tests in `tests/bundle_gemfile.rs`,
  `tests/recursive_reach.rs`, `pager_set.rs` and `env_print.rs`. The `zip` arm is observable only
  with `-y` (which turns off the link-following reader) and a pipe of unknown names. The four
  `+=` mutants on `zip_roots`' index went from timeouts to an exclusion in `.cargo/mutants.toml`:
  the loop pushes onto a `Vec` every pass, so it ate 44 GB before the timeout and hung the Mac.
- **Pre-release run (0.245.0, 2026-12-18):** 150 in-diff mutants across `main@origin..@-`; initial
  shards surfaced 13 survivors across `src/handlers/perl/alarm.rs` (2: `!cmd.starts_with('-')` guard
  in `alarm_exec_inner` and `denied` returning `Default::default()`, because every tested denied
  inner command resolved to a profile rather than falling back to `denied`),
  `src/registry/docs_behavior.rs` (4: `TransferSource::Relocate`, valued flags, recursive flags, and
  stdin-mode `&&`), `src/registry/route/wrapper.rs` (2: `i += 1` in the `valued=value` branch), and
  `src/registry/types_tables.rs` (5: `TomlWrapper::only_selects_a_toolchain`). Killed by unit and
  property tests in `alarm.rs`, `docs_behavior.rs`, `route/wrapper.rs`, `types_tables.rs` (including
  `has_flat_flag_grammar`), and `registry/tests.rs`; re-verification batches covered all 150 mutants
  with 0 missed.
- **Pre-release run (0.246.0, 2026-12-19):** 20 MISSED on hook install paths and project roots.
  Killed by `deny_unapproved_keeps_only_a_harness_that_always_vetoes` and
  `an_install_message_names_the_harness_and_what_happened_to_its_settings` (`targets/mod.rs`),
  `both_antigravity_decisions_are_offered` (`agy.rs`),
  `a_confined_unknown_directory_says_the_folder_is_missing` (`hook_cli.rs`),
  `resolve_dir_accepts_only_an_absolute_directory_with_an_ordinary_name`,
  `an_explicit_root_rejects_a_misplaced_cwd_and_a_root_spelled_as_a_secret`,
  `an_explicit_working_directory_rejects_a_hooks_directory_on_either_spelling`,
  `an_explicit_working_directory_rejects_a_persistence_directory_on_either_spelling`,
  `an_unknown_working_directory_reports_the_project_root_and_does_not_run_there`, and
  `an_unrooted_plain_folder_is_kept_and_every_other_spelling_is_the_unknown_folder` (`declared.rs`),
  plus `linux_hooks_roots_are_only_the_plain_names` and
  `a_metadata_directory_replaces_only_a_weaker_write` (`regions/metadata.rs`). The `||` before
  `UNRESOLVED_CWD` in `CanonPath::resolve_dir` is excluded; see `mutation-testing.md`.
