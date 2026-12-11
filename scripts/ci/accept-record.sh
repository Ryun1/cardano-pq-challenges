#!/usr/bin/env bash
# Accept's record job: decides the planned attempt from its two claims (and, for a promotion,
# the Haskell differential), appends the verdict to results.jsonl and pushes it to main.
#
# Env: SLUG ID STAGE LANDING BY BY_ID PR SHA (the plan job's outputs), RUNS (the score-1/ and
# score-2/ artifacts), DIFFERENTIAL (the differential job's differential.json),
# SCORE_RESULT DIFFERENTIAL_RESULT (the jobs' results; logged only).
# Working directory: a full checkout of main whose origin can push (the deploy key).
#
# A missing claim is recorded as infra_failed. For a promotion, the Haskell differential
# decides first:
# - ran and agreed: the claims are recorded as they are;
# - ran and did not agree ("ran": true, "ok" not true): every valid claim becomes infra_failed
#   with no value, so a landed program is never promoted (or its value recorded) unless the
#   Haskell evaluator agreed with ours; such entries count towards cb pending's strikes, since
#   a disagreement needs a person;
# - could not run (no differential.json, or "ran" not true: the executable could not be
#   fetched, say): NOTHING is recorded and the job fails, so the patch stays pending; Accept's
#   next job does not dispatch after a failed record, and the daily run or the next landing
#   tries again. An outage must not give an honest patch strikes.
# The one exception is the macOS rehearsal (CB_REHEARSAL=1 on Darwin, "ran": false), where the
# Haskell executable cannot run: it passes.
# A rejected promotion's patch is deleted in the same commit as its verdict.
set -euo pipefail
here=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=scripts/ci/lib.sh
. "$here/lib.sh"

need SLUG "$RE_SLUG"
need STAGE "$RE_STAGE"
need SHA "$RE_SHA"
if [ "$STAGE" = promotion ]; then
  need ID "$RE_ID"
  need LANDING "$RE_SHA"
  need BY "$RE_LOGIN"
  need BY_ID "$RE_NUM"
  need PR "$RE_NUM"
else
  [ -z "${ID:-}" ] || die "a baseline has no id"
fi
[ -n "${RUNS:-}" ] || die "RUNS is not set"
for r in "${SCORE_RESULT:-}" "${DIFFERENTIAL_RESULT:-}"; do
  valid "$r" '^[a-z_]{0,20}$' || die "SCORE_RESULT or DIFFERENTIAL_RESULT is malformed"
done
note "score jobs: ${SCORE_RESULT:-unknown}; differential job: ${DIFFERENTIAL_RESULT:-unknown}"

T=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/record.XXXXXX")
# The temp directory goes on any exit; the exit status is the script's.
trap 'rm -rf "$T"' EXIT
regular() { [ -f "$1" ] && [ ! -L "$1" ]; }

# The claims.
for n in 1 2; do
  f=$RUNS/score-$n/score.json
  if regular "$f" && jq -e 'type == "object"' "$f" >/dev/null 2>&1; then
    cp "$f" "$T/r$n.json"
  else
    reason="score job $n failed or timed out"
    [ ! -e "$f" ] || reason="score job $n left an unreadable score.json"
    warn "$reason: recorded as infra_failed"
    jq -n --arg slug "$SLUG" --arg sub "${ID:-baseline}" --arg reason "$reason" \
      '{slug: $slug, submission: $sub, status: "infra_failed", reason: $reason, value: null, metrics: {}}' \
      >"$T/r$n.json"
  fi
done

# The differential.
if [ "$STAGE" = promotion ]; then
  f=${DIFFERENTIAL:-}
  pass=false
  ran=false
  passed_as='ran and agreed'
  detail='the differential job left no differential.json'
  if [ -n "$f" ] && regular "$f" && jq -e 'type == "object"' "$f" >/dev/null 2>&1; then
    detail=$(jq -r '.detail // "no detail" | tostring' "$f")
    [ "$(jq -r '.ran == true' "$f")" = true ] && ran=true
    if [ "$(jq -r '.ran == true and .ok == true' "$f")" = true ]; then
      pass=true
    elif [ "$(jq -r '.not_applicable == true' "$f")" = true ] &&
      [ ! -d "challenges/$SLUG/judge/differential" ]; then
      # Only a challenge that has no differential (accept-differential.sh) may skip it.
      pass=true
      passed_as='not applicable (no judge/differential/)'
    elif [ "${CB_REHEARSAL:-}" = 1 ] && [ "$(uname -s)" = Darwin ] &&
      [ "$(jq -r '.ran == false' "$f")" = true ]; then
      warn "differential not run (macOS rehearsal)"
      pass=true
      passed_as='accepted without a run (macOS rehearsal only)'
    fi
  fi
  if $pass; then
    note "differential: $passed_as"
  elif ! $ran; then
    # The detail is the differential's own text: cut, one line, after fixed words.
    printf '::error::%s\n' "the Haskell differential could not run, so nothing is recorded and $SLUG/$ID stays pending (the daily Accept run or the next landing retries it): $(printf '%s' "$detail" | tr -c '[:print:]' ' ' | cut -c1-200)"
    exit 1
  else
    warn "the differential ran and did not agree: every valid claim is recorded as infra_failed"
    for n in 1 2; do
      jq --arg d "$detail" 'if .status == "valid" then
          .status = "infra_failed"
          | .value = null
          | .reason = ("differential: " + ($d | gsub("[[:cntrl:]]"; " ") | .[0:200]))
        else . end' "$T/r$n.json" >"$T/r$n.tmp"
      mv "$T/r$n.tmp" "$T/r$n.json"
    done
  fi
fi

# One attempt: record on origin's main as just fetched, commit (push_main runs it in a subshell).
build() {
  local at status remove suffix='' message
  at=$(date -u +%FT%TZ)
  if [ "$STAGE" = baseline ]; then
    cb record "$SLUG" --stage baseline --run "$T/r1.json" --run "$T/r2.json" --commit "$SHA" \
      --by baseline --at "$at" >"$T/decision.json"
  else
    cb record "$SLUG" --stage promotion --id "$ID" --run "$T/r1.json" --run "$T/r2.json" \
      --commit "$LANDING" --by "$BY" --by-id "$BY_ID" --pr "$PR" --at "$at" >"$T/decision.json"
  fi
  status=$(jq -r '.entry.status // ""' "$T/decision.json")
  valid "$status" "$RE_STATUS" || die "cb record: malformed status"
  remove=$(jq -r '.remove // ""' "$T/decision.json")
  git add -- "challenges/$SLUG/results.jsonl"
  if [ -n "$remove" ]; then
    [ "$STAGE" = promotion ] && [ "$remove" = "challenges/$SLUG/submissions/$ID.patch" ] ||
      die "cb record asked to remove a path other than challenges/$SLUG/submissions/$ID.patch"
    git rm -q -- "$remove"
    suffix="; removed submissions/$ID.patch"
  fi
  if [ "$STAGE" = baseline ]; then
    message="results: $SLUG baseline [skip actions]"
  else
    message="results: $SLUG $ID promotion $status$suffix [skip actions]"
  fi
  bot commit -q -m "$message"
}
set +e
push_main build
rc=$?
set -e
[ "$rc" = 0 ] || die "the verdict was not pushed to main"
jq -c '.entry | {stage, submission, status, value, reason}' "$T/decision.json"
