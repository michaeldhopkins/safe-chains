#!/bin/bash
#
# Run `cargo mutants` in the pre-release check under a wall-clock budget, and decide the verdict
# from mutants.out/missed.txt rather than from cargo-mutants' exit status.
#
# Usage: scripts/mutants-run.sh [cargo-mutants args...]
#
#   The script passes `--output .` itself, so a caller's own `--output` is a usage error.
#
#   MUTANTS_BUDGET         seconds cargo-mutants may run before it is stopped (default 900) so a
#                          cluster of hung mutants cannot run unbounded
#   MUTANTS_BUDGET_PASSES  1 when running out of budget is an acceptable result (a bounded pass
#                          whose remainder is owed); default 0, where it exits 124 so a partial
#                          pre-release `--in-diff` run is never read as a pass
#   MUTANTS_GRACE          seconds between TERM and KILL when stopping at the budget (default 30)
#   MUTANTS_STATUS         file that receives "complete" or "budget" (default mutants-run-status.txt)
#
# Exit 2: missed.txt is non-empty (unless cargo-mutants exited with a fault). Exit 0: nothing
# missed (a TIMEOUT counts as caught). Exit 124 (or 0 with MUTANTS_BUDGET_PASSES=1): stopped at
# the budget. Cargo-mutants faults (4: baseline failed; 5 and 6: bad diff) print one plain line
# and keep their exit before missed.txt is read; any previous mutants.out is cleared beforehand.
# Anything else is cargo-mutants' own code, or 1 when it exits 2 yet reports no missed mutant.
#
# Why: a mutant that hangs (a `+=` made `-=` never advances its loop) runs until the test timeout,
# and several of them in one diff can stall an unattended check unless bounded; stopping at the
# budget still checks missed.txt for every mutant tested so far. Exit 3 used to be mapped to 0
# outright, which also passed a run that had missed mutants.

set -uo pipefail

budget="${MUTANTS_BUDGET:-900}"
if [[ ! $budget =~ ^[0-9]+$ ]]; then
  echo "::error::MUTANTS_BUDGET must be a whole number of seconds, got '$budget'"
  exit 70
fi
status_file="${MUTANTS_STATUS:-mutants-run-status.txt}"
hit_budget="$(mktemp -u)"
results=mutants.out

if [ "$results" != "mutants.out" ]; then
  echo "::error::unexpected mutants output folder '$results'"
  exit 70
fi
if [ -L "$results" ]; then
  echo "::error::refusing to remove symlink '$results'"
  exit 70
fi
if [ -e "$results" ] && [ ! -d "$results" ]; then
  echo "::error::expected '$results' to be a directory"
  exit 70
fi
if [ -d "$results" ]; then
  rm -rf ./mutants.out
fi

outside_dev=""
outside_dev_file=""
outside_vol=""
outside_dir=""
# shellcheck disable=SC2329 # run by the EXIT trap below
cleanup_outside() {
  local dev="$outside_dev"
  if [ -z "$dev" ] && [ -n "$outside_dev_file" ] && [ -s "$outside_dev_file" ]; then
    dev="$(awk '{print $1; exit}' "$outside_dev_file")"
  fi
  if [ -n "$dev" ]; then
    hdiutil detach -force "$dev" >/dev/null 2>&1 || true
  elif [ -n "$outside_vol" ] && [ -d "/Volumes/$outside_vol" ]; then
    hdiutil detach -force "/Volumes/$outside_vol" >/dev/null 2>&1 || true
  fi
  outside_dev=""
  outside_vol=""
  if [ -n "$outside_dev_file" ]; then
    rm -f "$outside_dev_file"
    outside_dev_file=""
  fi
  if [ -n "$outside_dir" ]; then
    rm -rf "$outside_dir"
    outside_dir=""
  fi
}
trap cleanup_outside EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

if [ -z "${SAFE_CHAINS_TEST_OUTSIDE_DIR:-}" ]; then
  case "$(uname -s)" in
    Darwin)
      vol="sc-outside-$$-${RANDOM}"
      outside_vol="$vol"
      outside_dev_file="$(mktemp)" || {
        echo "::error::could not create temporary file for RAM disk device"
        exit 70
      }
      sig_rc=0
      trap 'sig_rc=130' INT
      trap 'sig_rc=143' TERM
      hdiutil attach -nomount ram://262144 > "$outside_dev_file"
      outside_dev="$(awk '{print $1; exit}' "$outside_dev_file")"
      trap 'exit 130' INT
      trap 'exit 143' TERM
      if [ "$sig_rc" -ne 0 ]; then
        exit "$sig_rc"
      fi
      if [ -z "$outside_dev" ] || ! diskutil erasevolume APFS "$vol" "$outside_dev" >/dev/null; then
        echo "::error::could not create outside RAM disk for tests"
        exit 70
      fi
      export SAFE_CHAINS_TEST_OUTSIDE_DIR="/Volumes/$vol"
      ;;
    Linux)
      base="${RUNNER_TOOL_CACHE:-/opt}"
      outside_dir="$(mktemp -d "${base}/safe-chains-outside.XXXXXX")" || {
        echo "::error::could not create outside folder under ${base}"
        exit 70
      }
      export SAFE_CHAINS_TEST_OUTSIDE_DIR="$outside_dir"
      ;;
    *)
      echo "::error::set SAFE_CHAINS_TEST_OUTSIDE_DIR for $(uname -s)"
      exit 70
      ;;
  esac
fi
export SAFE_CHAINS_REQUIRE_OUTSIDE=1

# An explicit --output outranks CARGO_MUTANTS_OUTPUT, the config's `output`, --dir and
# --manifest-path, any of which would otherwise leave this script reading an empty folder and
# passing what was missed.
# Mutants share one build folder, so a failing input proptest saves for one would fail the next.
PROPTEST_DISABLE_FAILURE_PERSISTENCE=1 cargo mutants --output . "$@" &
miner=$!
(
  trap - EXIT INT TERM
  deadline=$((SECONDS + budget))
  while [ "$SECONDS" -lt "$deadline" ]; do sleep 1; done
  : > "$hit_budget"
  kill -TERM "$miner" 2>/dev/null
  for ((i = 0; i < ${MUTANTS_GRACE:-30}; i++)); do
    kill -0 "$miner" 2>/dev/null || exit 0
    sleep 1
  done
  kill -KILL "$miner" 2>/dev/null
# Stopped before it has reset its traps, bash prints two warnings of its own.
) 2>/dev/null &
watcher=$!

wait "$miner"
rc=$?
kill "$watcher" 2>/dev/null
wait "$watcher" 2>/dev/null

stopped=0
if [ -e "$hit_budget" ]; then
  rm -f "$hit_budget"
  case "$rc" in
    0 | 1 | 137 | 143) stopped=1 ;;
  esac
fi

if [ "$stopped" -eq 1 ]; then
  echo "budget" > "$status_file"
  echo "::warning::cargo-mutants stopped after ${budget}s; the rest of this run went untested. Outcomes so far are in $results."
else
  echo "complete" > "$status_file"
fi

if [ "$stopped" -eq 0 ]; then
  case "$rc" in
    4)
      echo "::error::cargo-mutants baseline tests failed (exit 4)"
      exit 4
      ;;
    5 | 6)
      echo "::error::cargo-mutants bad diff (exit $rc)"
      exit "$rc"
      ;;
  esac
fi

if [ -s "$results/missed.txt" ]; then
  echo "::error::mutants MISSED; see $results/missed.txt"
  exit 2
fi

if [ "$stopped" -eq 1 ]; then
  [ "${MUTANTS_BUDGET_PASSES:-0}" = 1 ] && exit 0
  exit 124
fi

case "$rc" in
  0) exit 0 ;;
  3)
    echo "::notice::timeouts counted as caught; see $results/timeout.txt"
    exit 0
    ;;
  2)
    echo "::error::cargo-mutants exited 2 but missed.txt is empty or absent"
    exit 1
    ;;
  *) exit "$rc" ;;
esac
