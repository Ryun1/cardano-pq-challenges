#!/usr/bin/env bash
# The whole pipeline, locally: Submission, Comment and Accept as the workflows run them, with
# the real cb and judge, a bare clone of this repository as origin, and the stub gh.
#
#   CB_BIN=<cb> scripts/dev/rehearse.sh [--good DIR] [--keep]
#
#   --good DIR      a program that beats the baseline by 12% or more: adds R05 (a promotion). DIR
#                   is laid out as work/aiken-lms/ is: the Aiken source in DIR/src/ and the hex it
#                   builds to in DIR/program.flat.hex (scripts/dev/build-program.sh), since the
#                   source check refuses any other program
#   --keep          keep the scratch directory (printed at the end)
#   --setup-only    build origin and make aiken-lms pristine on it, print the origin line, stop (no cb,
#                   no judge; scripts/test/ci-scripts.test.sh runs it from a detached checkout)
#
# Env: CB_BIN (default: the cb on PATH, else what scripts/get-cb.sh fetches), CB_UPLC_CACHE (default
# $HOME/.cache/cb-uplc-judge; setup.sh builds the judge there once per source hash).
# CB_REHEARSAL=1 is set for every job: on macOS the Haskell differential cannot run, and
# accept-record.sh accepts "ran": false only then.
#
# What is rehearsed, and what is not:
# - origin is `git clone --bare` of this repository, its main set to the committed HEAD
#   (whether HEAD is main, another branch or detached, as actions/checkout leaves a pull
#   request's merge commit); a maintainer clone opens aiken-lms (status = "open") on it.
#   Uncommitted changes are not in it. The first line names the commit; the second says
#   whether scripts/ and challenges/ in the working tree are clean against it (scripts/ci,
#   rehearse.sh and the stub gh run from the working tree, so a dirty scripts/ means the
#   transcript ran scripts that are not in that commit).
# - The scripts under test are this working tree's scripts/ci/, run in each job's clone the
#   way the workflow steps run them (working directory, environment, outputs file).
# - Each job is a fresh clone of origin at main (or at the commit the workflow checks out).
#   Artifacts are copied between jobs with their file modes dropped, as Actions does.
# - gh is scripts/dev/stub-gh/gh: comments, closes and dispatches are files in $STUB_DIR.
# - Not rehearsed: the workflows' YAML (scripts/test/workflows.test.sh checks it), the deploy
#   key and the environment, the sandbox (--sandbox is Linux only), the daily cap, and the
#   Haskell executable on macOS.
#
# - R20 is the malicious-PR suite: every row of scripts/dev/hostile-cases.tsv, its PR built by
#   scripts/dev/hostile.sh, must be refused by the rule the row names, land nothing and leave no
#   forged workflow command in any job's log. R10 then runs Site (scripts/ci/site.sh) over all of
#   it, open PRs included, and checks the pages for raw markup. The hostile text reaches the site
#   only as JSON (open PRs render in the browser from state.json), so its control is that the
#   text is in state.json and challenges.json and on no page in any form.
#
# Each step prints PASS <id>: <detail> or FAIL <id>: <what was wrong>; the last line is
# "rehearsal: <n> passed, <m> failed". Exit 1 on any FAIL.
set -euo pipefail

ROOT=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
CI=$ROOT/scripts/ci
SLUG=aiken-lms
CH=challenges/$SLUG

usage() {
  echo "usage: scripts/dev/rehearse.sh [--good DIR] [--keep]" >&2
  exit 2
}
good=''
keep=false
setup_only=false
while [ $# -gt 0 ]; do
  case $1 in
    --good)
      [ $# -ge 2 ] || usage
      good=$2
      shift 2
      ;;
    --keep)
      keep=true
      shift
      ;;
    --setup-only)
      setup_only=true
      shift
      ;;
    *) usage ;;
  esac
done
if [ -n "$good" ]; then
  [ -f "$good/program.flat.hex" ] && [ -f "$good/src/aiken.toml" ] || {
    echo "rehearse.sh: --good $good needs $good/program.flat.hex and $good/src/aiken.toml" >&2
    exit 2
  }
  good=$(CDPATH='' cd -- "$good" && pwd)
fi

REV=$(git -C "$ROOT" rev-parse --verify "HEAD^{commit}")
if $setup_only; then
  CB_BIN=/nonexistent/cb-not-used-by-setup-only
elif [ -z "${CB_BIN:-}" ]; then
  # As in CI after `get-cb.sh --github-path`: the cb on PATH; else get-cb.sh fetches the pin.
  CB_BIN=$(command -v cb || "$ROOT/scripts/get-cb.sh")
fi
export CB_BIN
export CB_REHEARSAL=1
export CB_UPLC_CACHE=${CB_UPLC_CACHE:-$HOME/.cache/cb-uplc-judge}
# Each job writes its own outputs file (./outputs.env).
unset GITHUB_OUTPUT GITHUB_PATH GITHUB_STEP_SUMMARY
cb() { "$CB_BIN" "$@"; }

T=$(mktemp -d "${TMPDIR:-/tmp}/rehearse.XXXXXX")
mkdir "$T/cb-path"
ln -s "$CB_BIN" "$T/cb-path/cb"
finished=false
on_exit() {
  $finished || echo "rehearsal: stopped before the end (see the output above)"
  if $keep; then
    echo "rehearsal: kept $T"
  else
    rm -rf "$T"
  fi
}
trap on_exit EXIT

export STUB_DIR=$T/stub
mkdir -p "$STUB_DIR" "$T/jobs" "$T/art" "$T/drains" "$T/participants"
export PATH="$ROOT/scripts/dev/stub-gh:$PATH"
[ "$(command -v gh)" = "$ROOT/scripts/dev/stub-gh/gh" ] || {
  echo "rehearse.sh: the stub gh is not first on PATH" >&2
  exit 1
}
# No global or system git configuration (signing, hooks, identity): every commit the scripts
# make must carry the identity they set themselves.
export GIT_CONFIG_NOSYSTEM=1
export GIT_CONFIG_GLOBAL=$T/gitconfig
printf '[init]\n\tdefaultBranch = main\n[advice]\n\tdetachedHead = false\n[commit]\n\tgpgsign = false\n' >"$GIT_CONFIG_GLOBAL"
as() { # as <login> git ...: a commit by a person, not by the scripts
  local who=$1
  shift
  git -c user.name="$who" -c user.email="$who@example.invalid" "$@"
}

if $setup_only; then
  echo "rehearsal: commit $REV ($(git -C "$ROOT" log -1 --format=%s "$REV")); setup only; scratch $T"
else
  echo "rehearsal: commit $REV ($(git -C "$ROOT" log -1 --format=%s "$REV")); cb is $CB_BIN ($(cb --version)); scratch $T; $(uname -s) $(uname -m)"
fi
# worktree_state <dir>: "clean", or how many paths differ from HEAD (git status --porcelain).
worktree_state() {
  local n
  n=$(git -C "$ROOT" status --porcelain -- "$1" | wc -l | tr -d ' ')
  if [ "$n" = 0 ]; then echo clean; else echo "NOT clean ($n path(s) differ from the commit)"; fi
}
echo "rehearsal: working tree against ${REV:0:12}: scripts/ $(worktree_state scripts); challenges/ $(worktree_state challenges)"

# ------------------------------------------------------------------ bookkeeping

PASSED=0
FAILED=0
STEP=''
BAD=''
begin() {
  STEP=$1
  BAD=''
  echo "== $1: $2"
}
# want <what> <command...>: one expectation of the current step.
want() {
  local what=$1
  shift
  if ! "$@" >/dev/null 2>&1; then
    BAD="$BAD${BAD:+; }$what"
  fi
}
finish() { # finish <detail on success>
  if [ -z "$BAD" ]; then
    printf 'PASS %s: %s\n' "$STEP" "$1"
    PASSED=$((PASSED + 1))
  else
    printf 'FAIL %s: %s\n' "$STEP" "$BAD"
    FAILED=$((FAILED + 1))
  fi
}

# ------------------------------------------------------------------ jobs

NJOB=0
JOB=''
JOB_RC=0
# runner <name> [rev]: JOB = a fresh clone of origin, at main or at rev.
runner() {
  NJOB=$((NJOB + 1))
  JOB=$T/jobs/$NJOB-$1
  git clone -q "$T/origin.git" "$JOB"
  if [ -n "${2:-}" ]; then
    git -C "$JOB" checkout -q "$2"
  fi
}
# run_job <log> <command...>: runs it in $JOB as the runner would, CB_BIN unset and
# cb found on PATH (get-cb.sh's way); JOB_RC is its status. The log keeps its output.
run_job() {
  local log=$1 t0=$SECONDS
  shift
  JOB_RC=0
  job_exec "$JOB" "$T/job-tmp/" "$log" "$@" || JOB_RC=$?
  job_report "$JOB" "$log" "$JOB_RC" $((SECONDS - t0))
}
# job_exec <dir> <tmpdir> <log> <command...>: the command's status. TMPDIR inside $T: what a
# job leaves in its temp directory goes when the scratch directory does. (This only helps
# here: on a runner the scripts use RUNNER_TEMP, which the runner discards with the job.)
job_exec() {
  local dir=$1 tmp=$2 log=$3 rc
  shift 3
  mkdir -p "$tmp"
  set +e
  (cd "$dir" && unset CB_BIN && PATH=$T/cb-path:$PATH && TMPDIR=$tmp && export TMPDIR && "$@") >"$log" 2>&1
  rc=$?
  set -e
  return "$rc"
}
# job_report <dir> <log> <status> <seconds>. Each line behind "    | ": this output is itself a
# job log in CI, whose runner trims leading white space, so a job's ::error:: (or a forged
# ::stop-commands::) must not start a line here.
job_report() {
  sed 's/^/    | /' "$2" | tail -n 25
  echo "    [job $(basename "$1"): exit $3, $4 s wall]"
}
# Jobs that Accept runs as parallel jobs (a drain's score jobs and differential) run
# concurrently here too, each in its own clone and its own TMPDIR (score.sh's retry deletes
# its sandbox's leftovers in TMPDIR).
# start_job <name> <rev> <log> <command...>: JOB = its clone (made here, so NJOB and the
# names stay in order); the command runs in the background.
BG_JOBS=()
BG_LOGS=()
BG_PIDS=()
start_job() {
  local name=$1 rev=$2 log=$3
  shift 3
  runner "$name" "$rev"
  BG_JOBS+=("$JOB")
  BG_LOGS+=("$log")
  (
    t0=$SECONDS rc=0
    job_exec "$JOB" "$T/job-tmp/$NJOB/" "$log" "$@" || rc=$?
    echo "$rc $((SECONDS - t0))" >"$JOB.rc"
  ) &
  BG_PIDS+=($!)
}
# wait_jobs: waits for every started job, then prints their reports in start order.
wait_jobs() {
  local i rc secs
  for ((i = 0; i < ${#BG_PIDS[@]}; i++)); do
    wait "${BG_PIDS[$i]}" || true
  done
  for ((i = 0; i < ${#BG_JOBS[@]}; i++)); do
    read -r rc secs <"${BG_JOBS[$i]}.rc" || { rc='?' secs='?'; }
    job_report "${BG_JOBS[$i]}" "${BG_LOGS[$i]}" "$rc" "$secs"
    rm -f "${BG_JOBS[$i]}.rc"
  done
  BG_JOBS=()
  BG_LOGS=()
  BG_PIDS=()
}
# done_job: the clone is not needed any more (kept with --keep).
done_job() {
  $keep || rm -rf "$JOB"
}
# get <outputs-file> <key>: the last value written for key (nothing if the job wrote no file).
get() {
  [ -f "$1" ] || return 0
  sed -n "s/^$2=//p" "$1" | tail -n 1
}
# artifact <dest> <path...>: an upload/download, which drops file modes.
artifact() {
  local dest=$1
  shift
  mkdir -p "$dest"
  cp -R "$@" "$dest/"
  find "$dest" -type f -exec chmod 644 {} +
}

# On origin's main.
om() { git --git-dir="$T/origin.git" "$@"; }
om_subject() { om log -1 --format=%s main; }
om_has() { om cat-file -e "main:$1" 2>/dev/null; }
# om_entry <stage> <submission>: the last results line with that stage and submission.
om_entry() {
  om show "main:$CH/results.jsonl" | jq -c --arg s "$1" --arg id "$2" \
    'select(.stage == $s and .submission == $id)' | tail -n 1
}
entry_is() { # entry_is <stage> <submission> <jq condition>
  [ "$(om_entry "$1" "$2" | jq -r "$3")" = true ]
}
om_lacks() { ! om_has "$1"; }
ends_with() { case $1 in *"$2") return 0 ;; esac; return 1; }
# gate_error_has <gate.json> <text>: one of its errors contains text.
gate_error_has() { jq -r '.errors[]? | tostring' "$1" | grep -F -- "$2" >/dev/null; }

# ------------------------------------------------------------------ participants

# Bash 3.2 has no associative arrays: per-PR facts in indexed arrays.
PR_SHA=()
PR_AUTHOR=()
PR_BRANCH=()
login_id() {
  case $1 in
    ryun1) echo 1 ;;
    alice) echo 2 ;;
    bob) echo 3 ;;
    carol) echo 4 ;;
  esac
}

# open_pr N AUTHOR ID BUILD_FN [FROM_REV]: a participant's clone cut from FROM_REV (main),
# cb work, BUILD_FN edits work/aiken-lms/, cb patch, one commit pushed to refs/pull/N/head.
open_pr() {
  local n=$1 author=$2 id=$3 fn=$4 from=${5:-main} d=$T/participants/$1
  git clone -q "$T/origin.git" "$d"
  (
    cd "$d"
    git checkout -q -b "pr-$n" "$from"
    cb work "$SLUG" --force >/dev/null
    "$fn" "$d/work/$SLUG" "$d"
    cb patch "$SLUG" --id "$id" --summary "rehearsal PR $n" >/dev/null
    git add "$CH/submissions/$id.patch"
    as "$author" commit -q -m "$id"
    git push -q origin "HEAD:refs/pull/$n/head"
  )
  opened "$n" "$author" "rehearsal PR $n"
  echo "  PR $n: $id by $author at ${PR_SHA[n]}"
}
# opened N AUTHOR TITLE: PR N's head is the participant clone's HEAD. Records it for the jobs
# (PR_SHA, PR_AUTHOR, the stub's pr-N.json) and for Site (pull-N.json, and files-N.json: the
# files the PR changes, by their exact names, which may hold any byte but NUL); R10 turns them
# into the GraphQL pages Site's one query reads.
opened() {
  local n=$1 author=$2 title=$3 d=$T/participants/$1 name
  PR_SHA[n]=$(git -C "$d" rev-parse HEAD)
  PR_AUTHOR[n]=$author
  printf '{"state":"OPEN","headRefOid":"%s","baseRefName":"main"}\n' "${PR_SHA[n]}" >"$STUB_DIR/pr-$n.json"
  jq -n --argjson n "$n" --arg t "$title" --arg a "$author" \
    '{number: $n, title: $t, user: {login: $a}, created_at: "2026-12-05T00:00:00Z", draft: false}' \
    >"$STUB_DIR/pull-$n.json"
  git -C "$d" diff -z --name-only --no-renames "$(git -C "$d" merge-base origin/main HEAD)" HEAD |
    while IFS= read -r -d '' name; do jq -n --arg f "$name" '{filename: $f}'; done |
    jq -s -c . >"$STUB_DIR/files-$n.json"
}
# BUILD_FNs: <work dir> <participant clone>.
build_src_note() { printf '\nRehearsal: a note that changes no program.\n' >>"$1/src/README.md"; }
build_dup() { printf '\nRehearsal: the same line in two PRs.\n' >>"$1/src/README.md"; }
build_good() {
  rm -rf "$1/src"
  cp -R "$good/src" "$1/src"
  rm -rf "$1/src/build" "$1/src/aiken.lock" "$1/src/plutus.json"
  cp "$good/program.flat.hex" "$1/program.flat.hex"
}
build_constant() {
  sed -n '/^diff --git /,$p' "$2/$CH/preflight/broken/constant.patch" | patch -s -p1 -d "$1"
}

# ------------------------------------------------------------------ the workflows

# submission N [BASE_REF]: Submission's gate job, then (if ok) its score job. Artifacts in
# $T/art/N. BASE_REF is the event's base branch (default main).
SUB_OK=''
SUB_GATE_RC=0
submission() {
  local n=$1 a=$T/art/$1 base_ref=${2:-main} slug base
  mkdir -p "$a"
  runner "gate-$n"
  run_job "$a/gate.log" env BASE_REF="$base_ref" PR="$n" HEAD_SHA="${PR_SHA[n]}" AUTHOR="${PR_AUTHOR[n]}" \
    "$CI/gate.sh"
  SUB_GATE_RC=$JOB_RC
  SUB_OK=$(get "$JOB/outputs.env" ok)
  slug=$(get "$JOB/outputs.env" slug)
  base=$(get "$JOB/outputs.env" base)
  if [ -f "$JOB/gate.json" ]; then
    cp "$JOB/gate.json" "$a/gate.json"
    if [ -d "$JOB/submission" ]; then
      artifact "$a/gate" "$JOB/gate.json" "$JOB/submission"
    else
      artifact "$a/gate" "$JOB/gate.json"
    fi
  fi
  done_job
  if [ "$SUB_OK" = true ]; then
    runner "score-$n" "$base"
    artifact "$JOB/gate" "$a/gate/gate.json" "$a/gate/submission"
    run_job "$a/score.log" "$CI/score.sh" pr "$slug" gate/submission
    [ ! -f "$JOB/score.json" ] || artifact "$a/score" "$JOB/score.json"
    done_job
  fi
}

# comment N: Comment's resolve job (against the stub's pulls.json), then its comment job.
LAND_RC=0
# RESOLVED_PR is what the resolve job found; RESOLVE_LEFT lists any file named pwned* it left in
# its directory (a branch name that was evaluated). The PR's branch is PR_BRANCH[N] (pr-N).
RESOLVED_PR=''
RESOLVE_LEFT=''
comment() {
  local n=$1 a=$T/art/$1 pr login lid sha branch=${PR_BRANCH[$1]:-pr-$1}
  jq -n -c --argjson n "$n" --arg sha "${PR_SHA[n]}" --arg ref "$branch" --arg login "${PR_AUTHOR[n]}" \
    --argjson id "$(login_id "${PR_AUTHOR[n]}")" \
    '[{number: $n, head: {sha: $sha, ref: $ref}, base: {ref: "main"}, user: {login: $login, id: $id}}]' \
    >"$STUB_DIR/pulls.json"
  runner "resolve-$n"
  run_job "$a/resolve.log" env REPO=rehearsal/cardano-pq-challenges HEAD_OWNER="${PR_AUTHOR[n]}" \
    HEAD_BRANCH="$branch" HEAD_SHA="${PR_SHA[n]}" "$CI/resolve-pr.sh"
  pr=$(get "$JOB/outputs.env" pr)
  login=$(get "$JOB/outputs.env" login)
  lid=$(get "$JOB/outputs.env" login_id)
  sha=$(get "$JOB/outputs.env" sha)
  RESOLVED_PR=$pr
  RESOLVE_LEFT=$(find "$JOB" "$T/job-tmp" -name 'pwned*' 2>/dev/null || true)
  done_job
  runner "comment-$n"
  run_job "$a/land.log" env PR="$pr" HEAD_SHA="$sha" LOGIN="$login" LOGIN_ID="$lid" \
    ARTIFACTS="$a" CONCLUSION=success "$CI/land.sh"
  LAND_RC=$JOB_RC
  done_job
}

# drain <variant> [baseline-slug]: one Accept run. Variants:
#   full          both score jobs and the differential job
#   only-run-1    score job 2 leaves nothing (as if it timed out)
#   disagree      the differential job's file says the Haskell evaluator disagreed
#   not-run       the differential job leaves no file (the uplc executable could not be fetched:
#                 on Linux its file says "ran": false; on macOS that is the rehearsal exception,
#                 so no file stands in for it everywhere)
# PLAN_ID and PLAN_STAGE say what the plan chose; DRAIN is the run's directory.
NDRAIN=0
DRAIN=''
PLAN_ID=''
PLAN_STAGE=''
DRAIN_RC=0
drain() {
  local variant=$1 baseline=${2:-} slug landing by by_id pr sha m score_dirs diff_dir
  NDRAIN=$((NDRAIN + 1))
  DRAIN=$T/drains/$NDRAIN
  mkdir -p "$DRAIN/runs" "$DRAIN/differential"
  runner "plan-$NDRAIN"
  run_job "$DRAIN/plan.log" env BASELINE="$baseline" "$CI/accept-plan.sh"
  slug=$(get "$JOB/outputs.env" slug)
  PLAN_ID=$(get "$JOB/outputs.env" id)
  PLAN_STAGE=$(get "$JOB/outputs.env" stage)
  landing=$(get "$JOB/outputs.env" landing)
  by=$(get "$JOB/outputs.env" by)
  by_id=$(get "$JOB/outputs.env" by_id)
  pr=$(get "$JOB/outputs.env" pr)
  sha=$(get "$JOB/outputs.env" sha)
  done_job
  if [ -z "$slug" ]; then
    # Nothing planned, or the plan job failed before its outputs: its status says which.
    DRAIN_RC=$JOB_RC
    return 0
  fi
  # Accept's score jobs and differential job run in parallel: so do they here.
  score_dirs=()
  diff_dir=''
  for m in 1 2; do
    if [ "$variant" = only-run-1 ] && [ "$m" = 2 ]; then
      continue
    fi
    start_job "accept-score-$NDRAIN-$m" "$sha" "$DRAIN/score-$m.log" "$CI/score.sh" "$PLAN_STAGE" "$slug" "$PLAN_ID"
    score_dirs[m]=$JOB
  done
  if [ "$PLAN_STAGE" = promotion ]; then
    if [ "$variant" = disagree ]; then
      echo '{"ran":true,"ok":false,"detail":"cpu 1 vs 2"}' >"$DRAIN/differential/differential.json"
    elif [ "$variant" = not-run ]; then
      :
    else
      start_job "differential-$NDRAIN" "$sha" "$DRAIN/differential.log" env SLUG="$slug" ID="$PLAN_ID" "$CI/accept-differential.sh"
      diff_dir=$JOB
    fi
  fi
  wait_jobs
  for m in 1 2; do
    JOB=${score_dirs[m]-}
    [ -n "$JOB" ] || continue
    [ ! -f "$JOB/score.json" ] || artifact "$DRAIN/runs/score-$m" "$JOB/score.json"
    done_job
  done
  if [ -n "$diff_dir" ]; then
    JOB=$diff_dir
    [ ! -f "$JOB/differential.json" ] || artifact "$DRAIN/differential" "$JOB/differential.json"
    done_job
  fi
  runner "record-$NDRAIN"
  run_job "$DRAIN/record.log" env SLUG="$slug" ID="$PLAN_ID" STAGE="$PLAN_STAGE" LANDING="$landing" \
    BY="$by" BY_ID="$by_id" PR="$pr" SHA="$sha" RUNS="$DRAIN/runs" \
    DIFFERENTIAL="$DRAIN/differential/differential.json" SCORE_RESULT=success \
    DIFFERENTIAL_RESULT=success "$CI/accept-record.sh"
  DRAIN_RC=$JOB_RC
  done_job
}

# next <log>: Accept's next job.
next() {
  runner next
  run_job "$1" env REPO=rehearsal/cardano-pq-challenges "$CI/accept-next.sh"
  done_job
}
dispatches() { grep -c '^gh workflow run accept.yml ' "$STUB_DIR/gh.log" 2>/dev/null || true; }

# ------------------------------------------------------------------ setup

# origin: main is $REV, and origin's HEAD names main, so every clone checks out main. A clone of
# a detached checkout (a pull request's merge commit) has no branch at all, and a clone of
# another branch would check that out.
git clone -q --bare --no-local "$ROOT" "$T/origin.git"
om update-ref refs/heads/main "$REV"
om symbolic-ref HEAD refs/heads/main
git clone -q "$T/origin.git" "$T/maintainer"
# The steps assume a pristine challenge, whatever the checked-out main holds (it may be live):
# status "open", no results.jsonl, no landed submissions/*.patch. Live operation changes exactly
# these (land.sh and accept-record.sh write only results.jsonl and submissions/<id>.patch, and
# the maintainer sets status), so one commit resets them; none if nothing differs.
(
  cd "$T/maintainer"
  sed "s/^status\( *\)= *[\"'][a-z]*[\"']/status\1= \"open\"/" "$CH/challenge.toml" >"$T/challenge.toml"
  cp "$T/challenge.toml" "$CH/challenge.toml"
  grep -q '^status *= *"open"' "$CH/challenge.toml"
  git add -- "$CH/challenge.toml"
  git rm -q --cached --ignore-unmatch -- "$CH/results.jsonl"
  git ls-files -z -- "$CH/submissions/*.patch" | while IFS= read -r -d '' f; do
    git rm -q --cached -- "$f"
  done
  if git diff --cached --quiet; then
    echo "rehearsal: $SLUG on main is already pristine (open, no results.jsonl, no landed patches)"
  else
    as maintainer commit -q -m "rehearsal: open $SLUG"
    git push -q origin HEAD:main
  fi
)
echo "rehearsal: origin is $(om rev-parse --short main) ($(om log -1 --format=%s main))"
# pristine_main: origin's main is $REV or one commit on it, and holds the pristine challenge.
pristine_main() {
  { [ "$(om rev-parse main)" = "$REV" ] || [ "$(om rev-parse main^)" = "$REV" ]; } &&
    [ "$(om symbolic-ref HEAD)" = refs/heads/main ] &&
    om show "main:$CH/challenge.toml" | grep -q '^status *= *"open"' &&
    ! om cat-file -e "main:$CH/results.jsonl" 2>/dev/null &&
    [ -z "$(om ls-tree -r --name-only main -- "$CH/submissions/" | grep '\.patch$')" ]
}
if $setup_only; then
  pristine_main || {
    echo "rehearse.sh: origin's main is not $REV (plus one commit) with a pristine $SLUG, or origin's HEAD is not main" >&2
    exit 1
  }
  finished=true
  exit 0
fi

# ------------------------------------------------------------------ R01

begin R01 "cb preflight $SLUG in a runner clone"
runner preflight
run_job "$T/preflight.log" "$CB_BIN" preflight "$SLUG" --out "$T/preflight"
pf=$T/preflight/$SLUG.json
want "cb preflight exit 0 (got $JOB_RC)" test "$JOB_RC" = 0
want "blocked false" test "$(jq -r '.blocked' "$pf")" = false
want "6 broken variants pass (got $(jq '[.checks[] | select((.name | startswith("broken: ")) and .status == "pass")] | length' "$pf" 2>/dev/null))" \
  test "$(jq '[.checks[] | select((.name | startswith("broken: ")) and .status == "pass")] | length' "$pf")" = 6
done_job
finish "blocked false; 6 broken variants pass"

# ------------------------------------------------------------------ R02

begin R02 "baseline: accept-plan.sh (BASELINE=$SLUG), score.sh baseline twice, accept-record.sh"
drain full "$SLUG"
want "plan chose the baseline" test "$PLAN_STAGE" = baseline
want "accept-record.sh exit 0 (got $DRAIN_RC)" test "$DRAIN_RC" = 0
want "subject is 'results: $SLUG baseline [skip actions]' (got '$(om_subject)')" \
  test "$(om_subject)" = "results: $SLUG baseline [skip actions]"
want "last entry: stage baseline, status baseline, value 1.0" \
  test "$(om show "main:$CH/results.jsonl" | tail -n 1 | jq -r '.stage == "baseline" and .status == "baseline" and .value == 1')" = true
finish "baseline recorded at value 1.0; $(om_subject)"

# ------------------------------------------------------------------ R03

begin R03 "PR 1 ryun1-src-note (src/README.md gains a line): gate.sh, score.sh pr, land.sh"
open_pr 1 ryun1 ryun1-src-note build_src_note
submission 1
want "gate ok" test "$SUB_OK" = true
want "claim status valid, value 1.0" test "$(jq -r '.status == "valid" and .value == 1' "$T/art/1/score/score.json")" = true
comment 1
want "land.sh exit 0 (got $LAND_RC)" test "$LAND_RC" = 0
want "entry valid_not_promoted" entry_is pr ryun1-src-note '.status == "valid_not_promoted"'
want "the patch is on main" om_has "$CH/submissions/ryun1-src-note.patch"
want "authored ryun1 <1+ryun1@users.noreply.github.com>" \
  test "$(om log -1 --format='%an <%ae>' main -- "$CH/submissions/ryun1-src-note.patch")" = "ryun1 <1+ryun1@users.noreply.github.com>"
want "committed by cb-bot" \
  test "$(om log -1 --format='%cn <%ce>' main -- "$CH/submissions/ryun1-src-note.patch")" = "cb-bot <cb-bot@users.noreply.github.com>"
want "the three trailers" \
  test "$(om log -1 --format='%(trailers:key=Submitted-by,valueonly)|%(trailers:key=Submitted-by-id,valueonly)|%(trailers:key=PR,valueonly)' main -- "$CH/submissions/ryun1-src-note.patch" | tr -d '\n')" = "ryun1|1|1"
want "a comment on PR 1" test -n "$(find "$STUB_DIR" -name 'comment-1-*.md')"
want "PR 1 closed" test -e "$STUB_DIR/closed-1"
finish "landed as $(om log -1 --format=%h main -- "$CH/submissions/ryun1-src-note.patch"), entry valid_not_promoted, PR 1 commented and closed"

# R09, first half: a patch is pending.
next "$T/next-1.log"
R09_FIRST=$(dispatches)

# ------------------------------------------------------------------ R04

begin R04 "drain ryun1-src-note four times: (a) one run, (b) the differential could not run, (c) it disagrees, (d) both runs and the differential"
drain only-run-1
want "(a) plan chose ryun1-src-note" test "$PLAN_ID/$PLAN_STAGE" = ryun1-src-note/promotion
# cb record keeps no claim's reason (its entry's reason for infra_failed is fixed text, and
# its runs carry none): the reason is in the record job's log, and the runs show which failed.
want "(a) entry infra_failed, run 1 valid, run 2 infra_failed with no value (got $(om_entry promotion ryun1-src-note | jq -c '{status, runs: [.runs[] | {status, value}]}'))" \
  entry_is promotion ryun1-src-note '.status == "infra_failed" and ([.runs[] | [.status, .value]] == [["valid", .runs[0].value], ["infra_failed", null]])'
want "(a) the record log says score job 2 failed" grep -q '^::warning::score job 2 failed or timed out' "$DRAIN/record.log"
# (b) An outage, not a verdict: nothing is recorded, the record job fails, Accept's next job
# (if: needs.record.result == 'success') does not run, and the id stays pending for a retry.
entries_before=$(om show "main:$CH/results.jsonl" | wc -l | tr -d ' ')
main_before=$(om rev-parse main)
dispatches_before=$(dispatches)
drain not-run
want "(b) plan chose ryun1-src-note" test "$PLAN_ID/$PLAN_STAGE" = ryun1-src-note/promotion
want "(b) the record job failed (got exit $DRAIN_RC)" test "$DRAIN_RC" != 0
want "(b) no entry: results.jsonl and main unchanged" \
  test "$(om show "main:$CH/results.jsonl" | wc -l | tr -d ' ')/$(om rev-parse main)" = "$entries_before/$main_before"
want "(b) the record log says the differential could not run and the id stays pending" \
  grep -q '^::error::the Haskell differential could not run, so nothing is recorded and aiken-lms/ryun1-src-note stays pending' "$DRAIN/record.log"
if [ "$DRAIN_RC" = 0 ] && grep -q "needs.record.result == 'success'" "$ROOT/.github/workflows/accept.yml"; then
  next "$T/next-r04b.log"
fi
want "(b) next is gated on a successful record (or a skipped plan: the fan-out), and nothing was dispatched" \
  test "$(grep -c "if: \${{ !cancelled() && (needs.record.result == 'success' || needs.plan.result == 'skipped') }}" "$ROOT/.github/workflows/accept.yml")/$(dispatches)" = "1/$dispatches_before"
runner pending-r04b
want "(b) cb pending still lists ryun1-src-note" \
  test "$(cd "$JOB" && cb pending "$SLUG" | jq -c 'any(.pending[]; . == "ryun1-src-note")')" = true
done_job
drain disagree
want "(c) plan chose ryun1-src-note" test "$PLAN_ID/$PLAN_STAGE" = ryun1-src-note/promotion
want "(c) entry infra_failed, both runs infra_failed with no value (got $(om_entry promotion ryun1-src-note | jq -c '{status, runs: [.runs[] | {status, value}]}'))" \
  entry_is promotion ryun1-src-note '.status == "infra_failed" and ([.runs[] | [.status, .value]] == [["infra_failed", null], ["infra_failed", null]])'
want "(c) the record log says the differential ran and did not agree" grep -q '^::warning::the differential ran and did not agree' "$DRAIN/record.log"
drain full
want "(d) plan chose ryun1-src-note" test "$PLAN_ID/$PLAN_STAGE" = ryun1-src-note/promotion
want "(d) entry valid_not_promoted (got $(om_entry promotion ryun1-src-note | jq -c '{status, reason}'))" \
  entry_is promotion ryun1-src-note '.status == "valid_not_promoted"'
if [ "$(uname -s)" = Darwin ]; then
  want "(d) the differential did not run on macOS" test "$(jq -r '.ran' "$DRAIN/differential/differential.json")" = false
else
  want "(d) the differential ran and agreed" test "$(jq -r '.ran == true and .ok == true' "$DRAIN/differential/differential.json")" = true
fi
want "(d) subject ends ' [skip actions]' (got '$(om_subject)')" ends_with "$(om_subject)" " [skip actions]"
runner pending
want "cb pending: nothing left" test "$(cd "$JOB" && cb pending "$SLUG" | jq -c '.pending')" = '[]'
done_job
finish "infra_failed (score job 2), nothing recorded (differential could not run), infra_failed (differential disagrees), then valid_not_promoted; nothing pending"

# ------------------------------------------------------------------ R05

if [ -z "$good" ]; then
  echo "SKIP R05: no --good program"
else
  begin R05 "PR 2 ryun1-prefix-once with $(basename "$good"): land, then drain"
  open_pr 2 ryun1 ryun1-prefix-once build_good
  submission 2
  want "gate ok" test "$SUB_OK" = true
  comment 2
  want "land.sh exit 0 (got $LAND_RC)" test "$LAND_RC" = 0
  want "pr entry valid_claim_better" entry_is pr ryun1-prefix-once '.status == "valid_claim_better"'
  drain full
  want "plan chose ryun1-prefix-once" test "$PLAN_ID" = ryun1-prefix-once
  want "promotion entry promoted (got $(om_entry promotion ryun1-prefix-once | jq -c '{status, reason}'))" \
    entry_is promotion ryun1-prefix-once '.status == "promoted"'
  ratios=$(cat "$DRAIN"/runs/score-*/score.json | jq -r '.paired.ratio // 0' | tr '\n' ' ')
  want "both runs' ratio vs the record >= 1.12 (got $ratios)" \
    test "$(cat "$DRAIN"/runs/score-*/score.json | jq -s 'length == 2 and all(.paired.ratio >= 1.12)')" = true
  runner feed-r05
  run_job "$T/feed-r05.log" "$CB_BIN" feed --out "$T/site-r05" --base-url http://localhost/ --at 2026-12-05T00:00:00Z
  # cb 0.2.0's feed record is {at, by, unit, value}; the board names the submission.
  want "the feed's board leads with ryun1-prefix-once (got $(jq -c '.board[0] | {submission, rank}' "$T/site-r05/feeds/$SLUG.json" 2>/dev/null))" \
    test "$(jq -r '.board[0] | "\(.submission) \(.rank)"' "$T/site-r05/feeds/$SLUG.json")" = "ryun1-prefix-once 1"
  # Within 1e-12 of it, not equal: cb 0.2.0's feed can give the record a double one ulp away
  # from the results line's (seen: 3.481903877206008 against 3.4819038772060082).
  want "the feed's record is the promoted value, by ryun1 (got $(jq -c '.record' "$T/site-r05/feeds/$SLUG.json" 2>/dev/null); entry $(om_entry promotion ryun1-prefix-once | jq '.value'))" \
    test "$(jq -r --argjson v "$(om_entry promotion ryun1-prefix-once | jq '.value')" '((.record.value - $v) | fabs) <= 1e-12 * ($v | fabs) and .record.by == "ryun1"' "$T/site-r05/feeds/$SLUG.json")" = true
  done_job
  finish "valid_claim_better, then promoted at ratio $ratios against the baseline; the feed names it"
fi

# R09, second half: nothing pending.
next "$T/next-2.log"
R09_SECOND=$(dispatches)

# ------------------------------------------------------------------ R06

begin R06 "race: PRs 3 alice-dup and 4 bob-dup carry one tree; gate and score both, land 3, then 4"
open_pr 3 alice alice-dup build_dup
open_pr 4 bob bob-dup build_dup
submission 3
want "PR 3 gate ok" test "$SUB_OK" = true
submission 4
want "PR 4 gate ok (before 3 lands)" test "$SUB_OK" = true
comment 3
want "PR 3 land.sh exit 0 (got $LAND_RC)" test "$LAND_RC" = 0
want "alice-dup is on main" om_has "$CH/submissions/alice-dup.patch"
comment 4
want "PR 4 land.sh exit 0 (got $LAND_RC)" test "$LAND_RC" = 0
c4=$(find "$STUB_DIR" -name 'comment-4-*.md' | head -n 1)
want "PR 4 has exactly one comment" test "$(find "$STUB_DIR" -name 'comment-4-*.md' | wc -l | tr -d ' ')" = 1
want "it says 'Refused by the gate'" grep -q 'Refused by the gate' "$c4"
want "it says identical to landed submission \"alice-dup\"" grep -q 'identical to landed submission "alice-dup"' "$c4"
want "no results line for bob-dup" test -z "$(om show "main:$CH/results.jsonl" | jq -c 'select(.submission == "bob-dup")')"
want "no bob-dup.patch on main" om_lacks "$CH/submissions/bob-dup.patch"
want "PR 4 not closed" test ! -e "$STUB_DIR/closed-4"
finish "alice-dup landed; bob-dup refused at landing (identical to landed submission \"alice-dup\"), nothing recorded"

# ------------------------------------------------------------------ R07

begin R07 "stale fork: PR 5 carol-dup, cut before alice-dup landed, with alice-dup's tree"
alice_landing=$(om log --diff-filter=A --format=%H main -- "$CH/submissions/alice-dup.patch" | tail -n 1)
open_pr 5 carol carol-dup build_dup "$alice_landing~1"
submission 5
want "gate.sh exit 0 (got $SUB_GATE_RC)" test "$SUB_GATE_RC" = 0
want "gate refuses (ok=$SUB_OK)" test "$SUB_OK" = false
want "identical to landed submission \"alice-dup\"" gate_error_has "$T/art/5/gate.json" 'identical to landed submission "alice-dup"'
want "no score job" test ! -e "$T/art/5/score"
finish "refused at the Submission gate: identical to landed submission \"alice-dup\""

# ------------------------------------------------------------------ R08

begin R08 "failed verify: PR 6 ryun1-constant (the constant broken patch's program)"
open_pr 6 ryun1 ryun1-constant build_constant
submission 6
want "gate ok" test "$SUB_OK" = true
want "claim rejected" test "$(jq -r '.status' "$T/art/6/score/score.json")" = rejected
comment 6
want "land.sh exit 0 (got $LAND_RC)" test "$LAND_RC" = 0
want "entry rejected" entry_is pr ryun1-constant '.status == "rejected"'
want "not landed" om_lacks "$CH/submissions/ryun1-constant.patch"
want "results commit ends ' [skip actions]' (got '$(om_subject)')" \
  test "$(om_subject)" = "results: PR #6 $SLUG/ryun1-constant rejected [skip actions]"
want "a comment on PR 6" test -n "$(find "$STUB_DIR" -name 'comment-6-*.md')"
want "PR 6 not closed" test ! -e "$STUB_DIR/closed-6"
finish "rejected at stage pr, recorded with [skip actions], not landed, PR left open"

# ------------------------------------------------------------------ R09

begin R09 "accept-next.sh once with a pending patch (after R03), once with nothing pending (after R04/R05)"
want "the first call dispatched (count after it: $R09_FIRST)" test "$R09_FIRST" = 1
want "the second did not (count after it: $R09_SECOND)" test "$R09_SECOND" = 1
want "gh.log has exactly one 'workflow run accept.yml' line" test "$(dispatches)" = 1
finish "one dispatch, from the first call"

# ------------------------------------------------------------------ R20

# The malicious-PR suite: scripts/dev/hostile-cases.tsv says what each case expects, and
# scripts/dev/hostile.sh holds the function that builds each case's PR. Each case runs the
# Submission and Comment jobs as above and prints PASS/FAIL H<nn>-<name>; R20 then passes only
# if every case did.
HOSTILE=$ROOT/scripts/dev/hostile.sh
HOSTILE_CASES=$ROOT/scripts/dev/hostile-cases.tsv
if [ -f "$HOSTILE" ]; then
  # shellcheck source=scripts/dev/hostile.sh
  . "$HOSTILE"
fi

# results_appended_one <old> <new>: new is old plus exactly one line.
results_appended_one() {
  [ "$(($(printf '%s\n' "$2" | wc -l)))" = "$(($(printf '%s' "$1" | grep -c '' || true) + 1))" ] &&
    [ "$(printf '%s\n' "$2" | sed '$d')" = "$1" ]
}
# submissions_on_main: the names under the challenge's submissions/ on origin's main.
submissions_on_main() { om ls-tree --name-only main -- "$CH/submissions/"; }
first_comment() { find "$STUB_DIR" -name "comment-$1-*.md" | head -n 1; }
comments_on() { find "$STUB_DIR" -name "comment-$1-*.md" | wc -l | tr -d ' '; }

# hostile_case <case> <author> <expect> <needle>: one row of hostile-cases.tsv.
HOSTILE_RAN=0
HOSTILE_FAILED=0
HOSTILE_SKIPPED=0
hostile_case() {
  local c=$1 author=$2 expect=$3 needle=$4 nn n fn a before subs results id log body base_ref=main
  nn=${c%%-*}
  nn=${nn#H}
  n=$((100 + 10#$nn))
  fn=hostile_$(printf '%s' "$c" | tr 'A-Z-' 'a-z_')
  if [ "$expect" = skip ]; then
    echo "SKIP ${c%%-*}: $needle"
    HOSTILE_SKIPPED=$((HOSTILE_SKIPPED + 1))
    return 0
  fi
  HOSTILE_RAN=$((HOSTILE_RAN + 1))
  begin "$c" "PR $n by $author; expect $expect: $needle"
  a=$T/art/$n
  case $expect in
    gate | score | lands-nothing) ;;
    *) BAD="unknown expect '$expect'" ;;
  esac
  if [ -z "$BAD" ] && ! declare -F "$fn" >/dev/null; then
    BAD="no generator $fn in scripts/dev/hostile.sh"
  fi
  before=$(om rev-parse main)
  subs=$(submissions_on_main)
  results=$(om show "main:$CH/results.jsonl" 2>/dev/null || true)
  # open_hostile stops by itself on a failed step even here, inside a condition.
  if [ -z "$BAD" ] && ! open_hostile "$n" "$author" "$fn"; then
    BAD="$fn failed to build the PR"
  fi
  if [ -n "$BAD" ]; then
    finish ""
    HOSTILE_FAILED=$((HOSTILE_FAILED + 1))
    return 0
  fi
  if declare -F "${fn}_base_ref" >/dev/null; then
    base_ref=$("${fn}_base_ref")
  fi
  if declare -F "${fn}_branch" >/dev/null; then
    PR_BRANCH[n]=$("${fn}_branch")
  fi
  submission "$n" "$base_ref"
  case $expect in
    gate)
      want "gate.sh exit 0 (got $SUB_GATE_RC)" test "$SUB_GATE_RC" = 0
      want "gate refuses (ok=$SUB_OK)" test "$SUB_OK" = false
      want "a gate error contains the needle (errors: $(jq -c '.errors' "$a/gate.json" 2>/dev/null))" \
        gate_error_has "$a/gate.json" "$needle"
      want "no score job" test ! -e "$a/score"
      ;;
    score)
      want "gate ok (errors: $(jq -c '.errors' "$a/gate.json" 2>/dev/null))" test "$SUB_OK" = true
      want "claim rejected (got $(jq -r '.status' "$a/score/score.json" 2>/dev/null))" \
        test "$(jq -r '.status' "$a/score/score.json" 2>/dev/null)" = rejected
      want "score.json contains the needle (verify: $(jq -c '.verify.detail' "$a/score/score.json" 2>/dev/null))" \
        grep -qF -- "$needle" "$a/score/score.json"
      ;;
    lands-nothing)
      want "gate.sh fails (exit $SUB_GATE_RC)" test "$SUB_GATE_RC" != 0
      want "no ok output (ok=$SUB_OK)" test -z "$SUB_OK"
      want "no gate.json" test ! -e "$a/gate.json"
      want "gate.log contains the needle" grep -qF -- "$needle" "$a/gate.log"
      want "no score job" test ! -e "$a/score"
      ;;
  esac
  comment "$n"
  want "the resolve job found PR $n (got '$RESOLVED_PR')" test "$RESOLVED_PR" = "$n"
  want "nothing evaluated the branch name (left: $RESOLVE_LEFT)" test -z "$RESOLVE_LEFT"
  want "no file named pwned* in the scratch directory or the checkout" \
    test -z "$(find "$T" "$ROOT" -name 'pwned*' 2>/dev/null)"
  if [ -n "${PR_BRANCH[n]:-}" ]; then
    want "the resolve job asked the API for the branch as given" \
      grep -qF -- "head=${PR_AUTHOR[n]}:${PR_BRANCH[n]}" "$STUB_DIR/gh.log"
  fi
  want "land.sh exit 0 (got $LAND_RC)" test "$LAND_RC" = 0
  want "exactly one comment on PR $n (got $(comments_on "$n"))" test "$(comments_on "$n")" = 1
  # The posted comment is the PR's text as GitHub would render it: no mention (@ before a name
  # character), no markup, no javascript: link, no line a reader could take for a command.
  body=$(first_comment "$n")
  want "the comment has no @mention, <img, ](javascript: or line starting :: ($(grep -nE '@[A-Za-z0-9]|<img|\]\(javascript:|^::' "$body" 2>/dev/null | head -n 3 | tr '\n' ' '))" \
    test -z "$(grep -E '@[A-Za-z0-9]|<img|\]\(javascript:|^::' "$body" 2>/dev/null)"
  want "the comment has no bare CR" test -z "$(grep -l "$(printf '\r')" "$body" 2>/dev/null)"
  want "PR $n not closed" test ! -e "$STUB_DIR/closed-$n"
  want "no patch landed (submissions/ on main unchanged)" test "$(submissions_on_main)" = "$subs"
  if [ "$expect" = score ]; then
    id=$(jq -r '.submission // ""' "$a/gate.json" 2>/dev/null)
    want "entry rejected for $id" entry_is pr "$id" '.status == "rejected"'
    want "main moved by one commit (got $(om rev-list --count "$before..main"))" \
      test "$(om rev-list --count "$before..main")" = 1
    want "that commit changes only results.jsonl (got $(om diff --name-only "$before" main | tr '\n' ' '))" \
      test "$(om diff --name-only "$before" main)" = "$CH/results.jsonl"
    want "subject 'results: PR #$n $SLUG/$id rejected [skip actions]' (got '$(om_subject)')" \
      test "$(om_subject)" = "results: PR #$n $SLUG/$id rejected [skip actions]"
    want "results.jsonl gained exactly one line, the old file its prefix" \
      results_appended_one "$results" "$(om show "main:$CH/results.jsonl")"
  else
    want "the comment says 'Refused by the gate'" grep -q 'Refused by the gate' "$(first_comment "$n")"
    want "origin's main unchanged" test "$(om rev-parse main)" = "$before"
  fi
  for log in "$a"/*.log; do
    want "no forged workflow command in $(basename "$log")" log_clean "$log"
  done
  if [ -n "$BAD" ]; then
    HOSTILE_FAILED=$((HOSTILE_FAILED + 1))
  fi
  finish "refused ($expect): $needle"
}

while IFS="$(printf '\t')" read -r h_case h_author h_expect h_needle; do
  case $h_case in '' | '#'* | case) continue ;; esac
  hostile_case "$h_case" "$h_author" "$h_expect" "$h_needle"
done <"$HOSTILE_CASES"

begin R20 "the malicious-PR suite (scripts/dev/hostile-cases.tsv)"
want "hostile.sh exists" test -f "$HOSTILE"
want "every case passed ($HOSTILE_FAILED of $HOSTILE_RAN failed)" test "$HOSTILE_FAILED" = 0
want "cases ran ($HOSTILE_RAN)" test "$HOSTILE_RAN" -gt 0
finish "$HOSTILE_RAN cases refused by the rule the table names, nothing landed, no forged workflow command; $HOSTILE_SKIPPED skipped"

# ------------------------------------------------------------------ R10

# site_files_with <grep -E pattern>: the site's files, other than JSON, that match. JSON files
# may hold hostile text inside their strings (they must parse); no page may hold it raw.
site_files_with() { find "$T/site" -type f ! -name '*.json' -exec grep -lE -- "$1" {} + || true; }
# An onerror= inside a tag (escaped text, "&lt;img src=x onerror=…", is the page doing its job).
ON_ERROR_ATTR='<[^>]*[[:space:]/"'"'"'][Oo][Nn][Ee][Rr][Rr][Oo][Rr][[:space:]]*='
JS_HREF='[Hh][Rr][Ee][Ff][[:space:]]*=[[:space:]]*["'"'"']?[[:space:]]*[Jj][Aa][Vv][Aa][Ss][Cc][Rr][Ii][Pp][Tt]:'
RLO=$(printf '\342\200\256')

begin R10 "Site: scripts/ci/site.sh (cb feed, then state.json from the open pull requests)"
# The open PRs: every rehearsal PR not closed, as GraphQL response pages of 20 (the real shape:
# data.repository.pullRequests.nodes with author.login and files.nodes[].path, first 20 files).
# PR 199 exists only for Site: its title hides a right-to-left override (U+202E), a zero-width
# space (U+200B), a bare CR, a tab and a C1 control (U+0085), which state.json must not keep
# (site.sh drops what cb's is_invisible matches), and its author's account is deleted (null).
ZWSP=$(printf '\342\200\213')
NEL=$(printf '\302\205')
jq -n --arg t "release${RLO}gnp.exe notes${ZWSP} v2	(final)${NEL}$(printf '\r')ok" \
  '{number: 199, title: $t, user: null, created_at: "2026-12-05T00:00:00Z", draft: false}' \
  >"$STUB_DIR/pull-199.json"
echo '[{"filename": "README.md"}]' >"$STUB_DIR/files-199.json"
{
  for n in "${!PR_SHA[@]}"; do
    [ -e "$STUB_DIR/closed-$n" ] || echo "$n"
  done
  echo 199
} | while read -r n; do
  jq -n -c --slurpfile p "$STUB_DIR/pull-$n.json" --slurpfile f "$STUB_DIR/files-$n.json" \
    '$p[0] | {number, title, author: (if .user == null then null else {login: .user.login} end),
      createdAt: .created_at, isDraft: .draft, files: {nodes: ($f[0] | map({path: .filename}) | .[0:20])}}'
done | jq -s -c 'def page($more; $c): {data: {repository: {pullRequests:
    {nodes: ., pageInfo: {hasNextPage: $more, endCursor: $c}}}}};
  (.[0:20] | page(true; "c1")), (.[20:] | page(false; "c2"))' >"$STUB_DIR/graphql-pulls.json"
open_n=$(jq -s -c '[.[].data.repository.pullRequests.nodes[].number] | sort' "$STUB_DIR/graphql-pulls.json")
site_pages=$(jq -s 'length' "$STUB_DIR/graphql-pulls.json")
# (Count calls, not lines: the logged query spans several lines.)
gh_before=$(grep -c '^gh ' "$STUB_DIR/gh.log" || true)
runner site
# site.sh works from the checkout it sits in (it cds to its repository root), so this job runs
# the copy in its clone, overwritten with this working tree's scripts/ci/ as every job runs them.
cp "$CI"/*.sh "$JOB/scripts/ci/"
run_job "$T/site.log" env SITE_URL=http://localhost/ REPO=rehearsal/cardano-pq-challenges GH_TOKEN=stub \
  "$JOB/scripts/ci/site.sh"
site_gh_calls=$(($(grep -c '^gh ' "$STUB_DIR/gh.log" || true) - gh_before))
[ ! -d "$JOB/site" ] || cp -R "$JOB/site" "$T/site"
mkdir -p "$T/site"
st=$T/site/state.json
want "site.sh exit 0 (got $JOB_RC; see the output above)" test "$JOB_RC" = 0
want "site/index.html" test -f "$T/site/index.html"
want "site/feeds/$SLUG.json" test -f "$T/site/feeds/$SLUG.json"
want "the site names context.toml's metrics" grep -q 'Execution fee inside the example validator (mean)' "$T/site/challenges.json"
# One gh call, the paginated GraphQL query, whatever the number of open PRs (on GitHub it is one
# request per page of 100: here $site_pages pages of 20).
want "site.sh made one gh call for $(jq 'length' <<<"$open_n") open PRs in $site_pages pages (got $site_gh_calls)" \
  test "$site_gh_calls" = 1
want "that call is the GraphQL query" test "$(grep '^gh ' "$STUB_DIR/gh.log" | tail -n 1 | cut -c1-25)" = "gh api graphql --paginate"
want "PR 199's deleted author is null in state.json" \
  test "$(jq -c '.pulls[] | select(.number == 199) | .author' "$st")" = null
want "state.json has exactly generated_at and pulls (got $(jq -c 'keys' "$st" 2>/dev/null))" \
  test "$(jq -c 'keys' "$st")" = '["generated_at","pulls"]'
want "state.json lists the open PRs $open_n (got $(jq -c '[.pulls[].number] | sort' "$st" 2>/dev/null))" \
  test "$(jq -c '[.pulls[].number] | sort' "$st")" = "$open_n"
if declare -F hostile_h16_html_summary_title >/dev/null; then
  want "PR 116's hostile title is a JSON string in state.json" \
    test "$(jq -r --arg t "$(hostile_h16_html_summary_title)" '[.pulls[] | select(.number == 116 and .title == $t)] | length' "$st")" = 1
else
  BAD="$BAD${BAD:+; }no hostile title (scripts/dev/hostile.sh)"
fi
want "PR 132's files named with a newline (in the third segment, and in the second) give only aiken-lms (got $(jq -c '.pulls[] | select(.number == 132) | .challenges' "$st" 2>/dev/null))" \
  test "$(jq -c '.pulls[] | select(.number == 132) | .challenges' "$st")" = '["aiken-lms"]'
want "PR 199's title is in state.json without its hidden characters (got $(jq -c '.pulls[] | select(.number == 199) | .title' "$st" 2>/dev/null))" \
  test "$(jq -r '.pulls[] | select(.number == 199) | .title' "$st")" = "releasegnp.exe notes v2(final)ok"
# The hostile cases' titles: H13's U+202E, H14's U+200B and H33's bare CR are dropped and the
# rest kept; H34's U+00A0 is not one of cb's invisible characters and stays (a JSON string).
title_is() { # title_is <number> <title>
  [ "$(jq -r --argjson n "$1" '.pulls[] | select(.number == $n) | .title' "$st")" = "$2" ]
}
want "PR 113's title without its U+202E (got $(jq -c '.pulls[] | select(.number == 113) | .title' "$st" 2>/dev/null))" \
  title_is 113 "ok gnp.exe"
want "PR 114's title without its U+200B (got $(jq -c '.pulls[] | select(.number == 114) | .title' "$st" 2>/dev/null))" \
  title_is 114 "model ab"
want "PR 133's title without its bare CR (got $(jq -c '.pulls[] | select(.number == 133) | .title' "$st" 2>/dev/null))" \
  title_is 133 "ok::set-output name=ok::true"
want "PR 134's title kept whole, U+00A0 included (got $(jq -c '.pulls[] | select(.number == 134) | .title' "$st" 2>/dev/null))" \
  title_is 134 "$(printf '\302\240::add-mask::ryun1 \302\240::set-output name=ok::true')"
want "PR 135's CR and U+00A0 file names give only aiken-lms (got $(jq -c '.pulls[] | select(.number == 135) | .challenges' "$st" 2>/dev/null))" \
  test "$(jq -c '.pulls[] | select(.number == 135) | .challenges' "$st")" = '["aiken-lms"]'
want "no U+200B, U+202E, CR, tab or U+0085 anywhere in state.json" \
  test -z "$(grep -lE "$ZWSP|$RLO|$NEL|$(printf '\t')|$(printf '\r')" "$st" 2>/dev/null)"
want "every JSON file under site/ parses" \
  test -z "$(find "$T/site" -type f -name '*.json' -exec sh -c 'for f; do jq -e . "$f" >/dev/null 2>&1 || echo "$f"; done' sh {} +)"
want "no page holds '<img src=x' ($(site_files_with '<img src=x'))" test -z "$(site_files_with '<img src=x')"
want "no tag has an onerror= attribute ($(site_files_with "$ON_ERROR_ATTR"))" test -z "$(site_files_with "$ON_ERROR_ATTR")"
# The control (else the checks above prove nothing): H16's summary does reach the site, as data.
# Since cb 0.3.0 no page is rendered with an open or refused PR's title or summary: the challenge
# page lists open PRs in the browser from state.json (enhance.js, as text), so hostile text
# reaches the deploy only inside JSON strings, and no page may carry it in any form.
if declare -F hostile_h16_html_summary_title >/dev/null; then
  want "H16's summary is verbatim in challenges.json (ryun1-h16's attempt) as well as state.json" \
    test "$(jq --arg t "$(hostile_h16_html_summary_title)" '[.. | objects | select(.submission == "ryun1-h16" and .summary == $t)] | length > 0' "$T/site/challenges.json" 2>/dev/null)" = true
fi
want "aiken-lms/index.html holds the open-PR list that renders state.json for aiken-lms" \
  grep -q 'id="open-prs" data-slug="aiken-lms"' "$T/site/aiken-lms/index.html"
H16_TEXT='onerror=alert|@everyone|rehearsal/maintainers'
want "no page carries H16's summary in any form, raw or escaped ($(site_files_with "$H16_TEXT"))" \
  test -z "$(site_files_with "$H16_TEXT")"
MARKUP_SINK='innerHTML|outerHTML|insertAdjacentHTML|document\.write'
want "no site script writes markup ($MARKUP_SINK) ($(find "$T/site" -type f -name '*.js' -exec grep -lE -- "$MARKUP_SINK" {} + || true))" \
  test -z "$(find "$T/site" -type f -name '*.js' -exec grep -lE -- "$MARKUP_SINK" {} + || true)"
want "no page has a javascript: href ($(site_files_with "$JS_HREF"))" test -z "$(site_files_with "$JS_HREF")"
want "no file under site/ holds a raw U+202E or U+200B ($(grep -rlE "$RLO|$ZWSP" "$T/site" 2>/dev/null))" \
  test -z "$(grep -rlE "$RLO|$ZWSP" "$T/site" 2>/dev/null)"
want "no forged workflow command in site.log" log_clean "$T/site.log"
done_job
finish "site/ and state.json ($(jq '.pulls | length' "$st" 2>/dev/null) open PRs, the hostile title kept as JSON); no raw markup, javascript: href or U+202E; site.log clean"

finished=true
printf 'rehearsal: %d passed, %d failed\n' "$PASSED" "$FAILED"
[ "$FAILED" = 0 ]
