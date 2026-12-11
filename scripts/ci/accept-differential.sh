#!/usr/bin/env bash
# Accept's differential job: the Haskell differential on a landed submission, before its
# verdict (no promotion unless the Haskell evaluator agrees with ours). Writes ./differential.json
# (scripts/ci/differential.sh). The record job records the claims if it ran and agreed, turns
# every valid claim into infra_failed if it ran and disagreed, and records nothing (the patch
# stays pending) if it could not run.
#
# Env: SLUG ID (the plan job's outputs). RUNNER_TEMP (falls back to TMPDIR, for the rehearsal).
# Working directory: a checkout of the planned commit of main. The judge is built by the
# challenge's setup.sh from that checkout (trusted); the participant's program is data that
# the judge and the Haskell executable evaluate. This job holds no secret.
set -euo pipefail
here=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=scripts/ci/lib.sh
. "$here/lib.sh"
runner_hygiene

need SLUG "$RE_SLUG"
need ID "$RE_ID"
rt=${RUNNER_TEMP:-${TMPDIR:-/tmp}}
rt=${rt%/}

# A challenge without judge/differential/ (the C verify kit's) has no Haskell evaluator to
# compare with: its verify already runs a frozen reference and an independent oracle on every
# case. Say so; accept-record.sh accepts this only for such a challenge.
if [ ! -d "challenges/$SLUG/judge/differential" ]; then
  note "$SLUG has no judge/differential/: no Haskell differential applies"
  jq -n --arg slug "$SLUG" \
    '{ran: false, ok: null, not_applicable: true, detail: ("no Haskell differential: " + $slug + " is not a UPLC challenge (no judge/differential/)")}' \
    >differential.json
  exit 0
fi

cb work "$SLUG" --from "$ID" --force
(cd "challenges/$SLUG" && ./setup.sh)
# fetch-uplc.sh refuses anywhere but a Linux x86_64 runner; differential.sh then reports
# what happened (not run, or an executable that is not the pinned one) in differential.json.
fetched=0
"challenges/$SLUG/judge/differential/fetch-uplc.sh" "$rt/uplc" || fetched=$?
[ "$fetched" = 0 ] || warn "fetch-uplc.sh exited $fetched: the differential cannot run"

seed=$(od -An -N4 -tu4 /dev/urandom | tr -d ' ')
valid "$seed" "$RE_NUM" || die "could not draw a seed"
note "differential for $SLUG/$ID with seed $seed"
"$here/differential.sh" "$SLUG" "work/$SLUG/program.flat.hex" "$seed" \
  "$rt/uplc/uplc-x86_64-linux-ghc96" differential.json || true
[ -f differential.json ] || die "differential.sh wrote no differential.json"
