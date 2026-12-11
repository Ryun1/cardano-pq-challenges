#!/usr/bin/env bash
# Preflight's one job: the launch checks for one challenge, on a runner, before it opens (or
# after the judge or the pin changes). Dispatched by a maintainer with the slug.
#
# Env: SLUG (the dispatch input; checked against RE_SLUG before anything runs). On a runner,
# RUNNER_TEMP (off a runner it falls back to TMPDIR) and GITHUB_STEP_SUMMARY.
# Working directory: anywhere in a checkout of main; it runs from the repository root.
#
# The steps, in order; every one runs, whatever happened to the ones before:
#   cb-preflight   cb preflight SLUG --out preflight-out         preflight-out/SLUG.json
#   setup          (cd challenges/SLUG && ./setup.sh)           (builds judge/bin/)
#   fetch-uplc     judge/differential/fetch-uplc.sh RUNNER_TEMP/uplc   fetch-uplc.json
#   run-ci         judge/differential/run-ci.sh <uplc> <uplc-judge>    run-ci.json (its last line)
#   diff-seed-1    scripts/ci/differential.sh on baseline/program.flat.hex, seed 1
#                                                               differential-seed-1.json
#   diff-fresh     the same with a fresh random seed            differential-fresh.json
#   crosscheck     judge/bin/cases --seed 7 --set verify --raw | python3 -I <ref> --check -, with
#                  <ref> the one judge/crosscheck/*_ref.py (none: skipped; more than one: failed,
#                  none run)                                    crosscheck.json
#   koios          judge/cost-model/check-koios.sh               koios.json
# Each step's whole output is also in preflight-out/<step>.log (and in the job log, grouped).
# A table of the steps and their outcomes goes to $GITHUB_STEP_SUMMARY, a row as each step ends
# (off a runner: preflight-out/summary.md, printed at the end). A failing `cases` in the
# cross-check is named as such, not as a mismatch.
#
# Exit: 0 every step passed (a skipped cross-check counts as passed); 1 any step failed, named
# in the ::error:: line. Off a Linux x86_64 runner fetch-uplc.sh refuses (exit 3), so run-ci and
# both differentials cannot run either: that is expected on a laptop.
set -euo pipefail
here=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=scripts/ci/lib.sh
. "$here/lib.sh"

need SLUG "$RE_SLUG"
runner_hygiene

root=$(CDPATH='' cd -- "$here/../.." && pwd)
cd "$root"
[ -f "challenges/$SLUG/challenge.toml" ] || die "no challenges/$SLUG/challenge.toml"

j=$root/challenges/$SLUG/judge
rt=${RUNNER_TEMP:-${TMPDIR:-/tmp}}
rt=${rt%/}
uplc=$rt/uplc/uplc-x86_64-linux-ghc96
OUT=preflight-out
mkdir -p "$OUT"
tmpd=$(mktemp -d "$rt/preflight.XXXXXX")
trap 'rm -rf "$tmpd"' EXIT

seed=$(od -An -N4 -tu4 /dev/urandom | tr -d ' ')
valid "$seed" "$RE_NUM" || die "could not draw a seed"

# The challenge's cross-check: its judge/crosscheck/*_ref.py. nref counts them, ref is the
# last one's path, refs their basenames (each after a space).
nref=0 ref='' refs=''
for f in "$j"/crosscheck/*_ref.py; do
  [ -f "$f" ] || continue
  nref=$((nref + 1))
  ref=$f
  refs="$refs ${f##*/}"
done

# Each s_* runs in a subshell with set -e; its stdout and stderr go to the log. A step that
# writes a JSON file writes it itself.
s_cb_preflight() { cb preflight "$SLUG" --out "$OUT"; }

s_setup() { (cd "challenges/$SLUG" && ./setup.sh); }

s_fetch_uplc() {
  local rc=0
  "$j/differential/fetch-uplc.sh" "$rt/uplc" >"$OUT/fetch-uplc.json" || rc=$?
  cat "$OUT/fetch-uplc.json"
  return "$rc"
}

s_run_ci() {
  local rc=0
  "$j/differential/run-ci.sh" "$uplc" "$j/bin/uplc-judge" >"$OUT/run-ci.out" || rc=$?
  cat "$OUT/run-ci.out"
  # The log always ends with one JSON summary line (run-ci.sh's header).
  tail -n 1 "$OUT/run-ci.out" >"$OUT/run-ci.json"
  rm -f "$OUT/run-ci.out"
  return "$rc"
}

s_diff_seed_1() {
  "$here/differential.sh" "$SLUG" "challenges/$SLUG/baseline/program.flat.hex" 1 "$uplc" \
    "$OUT/differential-seed-1.json"
}

s_diff_fresh() {
  "$here/differential.sh" "$SLUG" "challenges/$SLUG/baseline/program.flat.hex" "$seed" "$uplc" \
    "$OUT/differential-fresh.json"
}

# The report is printed whatever the verdict; a failing `cases` (left of the pipe) is named as
# such rather than read as the reference's mismatch.
s_crosscheck() {
  local left right
  set +e
  "$j/bin/cases" --seed 7 --set verify --raw |
    python3 -I "$ref" --check - >"$OUT/crosscheck.json"
  left=${PIPESTATUS[0]} right=${PIPESTATUS[1]}
  set -e
  cat "$OUT/crosscheck.json"
  if [ "$left" != 0 ]; then
    echo "cases failed (status $left)"
    echo "failed: cases failed (status $left)" >"$tmpd/outcome"
    return "$left"
  fi
  return "$right"
}

s_koios() {
  local rc=0
  "$j/cost-model/check-koios.sh" >"$OUT/koios.json" || rc=$?
  cat "$OUT/koios.json"
  return "$rc"
}

# outcome <step> <exit>: the word for the summary table.
outcome() {
  case "$1 $2" in
    *' 0') echo passed ;;
    'fetch-uplc 1') echo 'failed: size or sha256 mismatch' ;;
    'fetch-uplc 3') echo 'failed: refused (not a Linux x86_64 runner)' ;;
    'run-ci 1' | 'diff-seed-1 1' | 'diff-fresh 1') echo 'failed: disagreement' ;;
    'run-ci 3' | 'diff-seed-1 3' | 'diff-fresh 3') echo 'failed: not run' ;;
    'crosscheck 1') echo 'failed: mismatch' ;;
    'koios 1') echo 'failed: mainnet differs from the pin' ;;
    'koios 2') echo 'failed: could not compare' ;;
    'fetch-uplc 2' | 'run-ci 2' | 'diff-seed-1 2' | 'diff-fresh 2') echo 'failed: error' ;;
    *) echo failed ;;
  esac
}

# The summary: $GITHUB_STEP_SUMMARY on a runner; off one, preflight-out/summary.md, printed at
# the end. Each step's row is appended as soon as the step ends, so a job killed by its timeout
# still shows the steps that finished.
summary=${GITHUB_STEP_SUMMARY:-$OUT/summary.md}
[ -n "${GITHUB_STEP_SUMMARY:-}" ] || : >"$summary"
{
  echo "## Preflight: $SLUG"
  echo
  echo "| Step | Command | Exit | Outcome |"
  echo "|---|---|---|---|"
} >>"$summary"
# row <step> <command shown> <exit> <outcome>
row() { printf '| %s | `%s` | %s | %s |\n' "$1" "$2" "$3" "$4" >>"$summary"; }

failed=''
# step <name> <command shown> <function>: runs the function, logs it, appends its table row (a
# `|` in the command shown is written `\|`, for the Markdown table). A function that knows
# better than outcome() writes its outcome to $tmpd/outcome.
step() {
  local name=$1 shown=$2 fn=$3 rc what
  : >"$tmpd/outcome"
  echo "::group::$name"
  set +e
  (
    set -e
    "$fn"
  ) 2>&1 | tee "$OUT/$name.log"
  rc=${PIPESTATUS[0]}
  set -e
  echo "::endgroup::"
  echo "-- $name: exit $rc"
  [ "$rc" = 0 ] || failed="$failed $name"
  if [ "$rc" != 0 ] && [ -s "$tmpd/outcome" ]; then
    what=$(head -n 1 "$tmpd/outcome")
  else
    what=$(outcome "$name" "$rc")
  fi
  row "$name" "$shown" "$rc" "$what"
}

step cb-preflight "cb preflight $SLUG" s_cb_preflight
step setup "challenges/$SLUG/setup.sh" s_setup
# The Haskell differential exists only for UPLC challenges (judge/differential/); a C verify
# kit challenge's verify runs its own reference and oracle on every case.
if [ -d "$j/differential" ]; then
  step fetch-uplc "fetch-uplc.sh" s_fetch_uplc
  step run-ci "run-ci.sh" s_run_ci
  step diff-seed-1 "differential.sh, seed 1" s_diff_seed_1
  step diff-fresh "differential.sh, seed $seed" s_diff_fresh
else
  for s in fetch-uplc run-ci diff-seed-1 diff-fresh; do
    row "$s" - - 'skipped: no judge/differential/ (not a UPLC challenge)'
  done
fi
case $nref in
  0) row crosscheck '*_ref.py --check' - 'skipped: no judge/crosscheck/*_ref.py' ;;
  1) step crosscheck "cases --seed 7 --set verify --raw \| ${ref##*/} --check -" s_crosscheck ;;
  *)
    # Nothing is run: which reference is this challenge's is not for Preflight to guess.
    echo "-- crosscheck: failed: more than one judge/crosscheck/*_ref.py:$refs"
    row crosscheck '*_ref.py --check' - "failed: more than one judge/crosscheck/*_ref.py:$refs"
    failed="$failed crosscheck"
    ;;
esac
if [ -f "$j/cost-model/check-koios.sh" ]; then
  step koios "check-koios.sh" s_koios
else
  row koios - - 'skipped: no judge/cost-model/check-koios.sh'
fi

{
  echo
  if [ -n "$failed" ]; then
    echo "Failed:$failed. Each step's output is in the \`preflight\` artifact."
  else
    echo "Every step passed."
  fi
} >>"$summary"
[ -n "${GITHUB_STEP_SUMMARY:-}" ] || cat "$summary"

[ -z "$failed" ] || die "preflight $SLUG: failed:$failed"
note "preflight $SLUG: every step passed"
