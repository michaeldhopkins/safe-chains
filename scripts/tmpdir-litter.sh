#!/bin/bash
# Fail when the three measured test commands leave `.tmp*` entries in `$TMPDIR`.
#
# A `tempfile::TempDir` stored in a static is never dropped, so each test process
# used to leave an empty `.tmpXXXXXX` directory behind. Each command runs with
# `TMPDIR` set to its own fresh directory. The count printed for a command is the
# number of `.tmp*` entries in that directory after the command exits.

set -uo pipefail

fail=0

count_tmp() {
  find "$1" -mindepth 1 -maxdepth 1 -name '.tmp*' -print | wc -l | tr -d ' '
}

run_one() {
  name=$1
  shift
  probe=$(mktemp -d /tmp/sc-p8043-tmpdir.XXXXXX)
  echo "== $name"
  echo "tmpdir $probe"
  TMPDIR="$probe" "$@"
  status=$?
  echo "exit $status"
  leaked=$(count_tmp "$probe")
  echo "leaked $leaked"
  if [ "$leaked" != "0" ]; then
    find "$probe" -mindepth 1 -maxdepth 1 -name '.tmp*' -print
    fail=1
  fi
  if [ "$status" -ne 0 ]; then
    fail=1
  fi
  rm -rf "$probe"
}

cd "$(dirname "$0")/.." || exit

run_one "cargo test --lib handlers::direct_script" \
  cargo test --lib handlers::direct_script
run_one "cargo test --test suggest_write_scope" \
  cargo test --test suggest_write_scope
run_one "cargo nextest run --lib -E test(/^handlers::/)" \
  cargo nextest run --lib -E 'test(/^handlers::/)'

echo "result $fail"
exit "$fail"
