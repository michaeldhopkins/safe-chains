# Mutation testing: findings of pre-release runs

What past pre-release runs and earlier slices found and which tests killed each miss. Add an entry when you kill a pre-release run's misses. The pre-release check, profile and exclusions are in `mutation-testing.md`.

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
- **Land run 6 (P7842, 2026-12-19):** three MISSED after the lines moved.
  `matches_hooks_config`'s filter `&&` (`metadata.rs` 38:69) is killed by
  `a_dot_or_empty_segment_still_freezes_a_hooks_config`: `classify_text` already drops `.` and
  empty segments, so the earlier hooks paths never reach that filter. The hooks-config `>`
  (`metadata.rs` 59:74) is killed by `a_hooks_config_replaces_only_a_weaker_write`; the earlier
  equal-write test uses `repo/.git/config`, which returns on the metadata node. The `||` before
  `UNRESOLVED_CWD` in `CanonPath::resolve_dir` moved from line 12 to line 11 and stays excluded:
  the constant contains `__SAFE_CHAINS_`, and turning that `||` into `&&` only also skips
  `UNKNOWN_WORKDIR`, which is not a directory.

## 0.247.0

The change tests over the release diff missed mutants in how a call's argument is read as one known
word (`known_word::spliced` and `variable`), in the check for a body that assigns a position, in the
substitutions a written-out parameter reaches (`positional::inside`), at the end of an unclosed
`$((`, in `values` on a sub with sub-subs or a `first_arg`, and in two value readers. Each has a
unit or verdict test beside the code it covers.
