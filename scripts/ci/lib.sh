# shellcheck shell=bash
# Sourced by every scripts/ci/*.sh. These scripts run on Actions runners, some with a write
# token or the deploy key, while reading text that strangers wrote (PR events, artifacts,
# results.jsonl). The rules they follow:
# - every value from the environment or a file is checked against a regex before use;
# - $GITHUB_OUTPUT is written only through `out`, which refuses any value its regex refuses
#   (a newline in a value would otherwise forge another output);
# - workflow commands (::error:: and the like) never carry an unchecked value;
# - nothing from a PR is evaluated, and commit messages carry only checked values.
# Runs on macOS bash 3.2 and Ubuntu bash 5.
set -euo pipefail
# Regexes and ranges such as [a-z] mean bytes, whatever the runner's locale.
export LC_ALL=C

# The shapes every value a job outputs or reads from another job must have.
RE_SLUG='^[a-z0-9][a-z0-9-]{0,62}$'
RE_ID='^[a-z0-9][a-z0-9-]{2,62}$'
RE_LOGIN='^[A-Za-z0-9-]{1,39}$'
RE_NUM='^[0-9]{1,12}$'
RE_SHA='^[0-9a-f]{40}$'
RE_STAGE='^(baseline|promotion)$'
RE_FLAG='^(true|false)$'
# Not in the table: an entry's status as cb record writes it, and owner/name.
RE_STATUS='^[a-z_]{1,40}$'
RE_REPO='^[A-Za-z0-9_.-]{1,100}/[A-Za-z0-9_.-]{1,100}$'
# The sourcing scripts read these; shellcheck cannot see that.
: "$RE_SLUG" "$RE_ID" "$RE_LOGIN" "$RE_NUM" "$RE_SHA" "$RE_STAGE" "$RE_FLAG" "$RE_STATUS" "$RE_REPO"

die() {
  printf '::error::%s\n' "$*"
  exit 1
}
note() { printf '::notice::%s\n' "$*"; }
warn() { printf '::warning::%s\n' "$*"; }

# valid <value> <regex>: the whole value matches (a newline or CR never does).
valid() {
  case $1 in *$'\n'* | *$'\r'*) return 1 ;; esac
  [[ $1 =~ $2 ]]
}

# need <NAME> <regex>: the environment variable NAME is set and matches. The value is not
# echoed: it may be what an attacker chose.
need() {
  local v=${!1-}
  valid "$v" "$2" || die "$1 is missing or malformed"
}

# out <key> <regex> <value>: appends key=value to $GITHUB_OUTPUT (./outputs.env off a
# runner), or dies without writing anything.
out() {
  valid "$1" '^[a-z][a-z_]{0,31}$' || die "out: bad output key"
  valid "$3" "$2" || die "output $1: the value does not match $2"
  printf '%s=%s\n' "$1" "$3" >>"${GITHUB_OUTPUT:-./outputs.env}"
}

# cb: CB_BIN if set, else the cb on PATH (get-cb.sh puts it there on the runner).
# `command` skips this function: without it, CB_BIN unset would make cb call itself.
cb() { command "${CB_BIN:-cb}" "$@"; }

# git as the bot that commits results (the author of a landing commit is set by --author).
bot() {
  git -c user.name=cb-bot -c user.email=cb-bot@users.noreply.github.com -c commit.gpgsign=false "$@"
}

# runner_hygiene: for a script that runs a participant's program. No core dumps (a judge
# killed at the memory cap would otherwise leave one), and on a runner the judge cache is
# under $RUNNER_TEMP, which no later job trusts.
runner_hygiene() {
  ulimit -c 0
  if [ "${GITHUB_ACTIONS:-}" = true ]; then
    [ -n "${RUNNER_TEMP:-}" ] || die "RUNNER_TEMP is not set"
    CB_UPLC_CACHE=$RUNNER_TEMP/cb-uplc-judge
    export CB_UPLC_CACHE
  fi
}

# is_patch_mode <challenge.toml>: has a [submissions] table with mode = "patch" (or 'patch':
# TOML allows both quote styles). A file it cannot read is an error that ends the script, never
# "not patch mode".
is_patch_mode() {
  local rc=0
  [ -f "$1" ] && [ -r "$1" ] || die "is_patch_mode: cannot read $1"
  awk -v q="'" '/^[[:space:]]*\[/ { s = ($0 ~ /^[[:space:]]*\[submissions\][[:space:]]*(#.*)?$/) }
       s && $0 ~ ("^[[:space:]]*mode[[:space:]]*=[[:space:]]*(\"patch\"|" q "patch" q ")") { f = 1 }
       END { exit (f ? 0 : 1) }' "$1" || rc=$?
  case $rc in
    0) return 0 ;;
    1) return 1 ;;
    *) die "is_patch_mode: reading $1 failed (awk exit status $rc)" ;;
  esac
}

# push_main <build_fn>: up to 5 attempts of: fetch origin's main, reset to it, run build_fn,
# push HEAD to main. Never a merge or a rebase: every attempt rebuilds the commit from scratch
# on the main it just fetched. Between attempts, 3-12 s of jitter.
# A push reported as failed may still have landed (the ref moved, the answer was lost). So
# after each fetch, if the commit of ANY earlier failed push is on origin's main (one may land
# late, after the next attempt has built and failed), that push landed: push_main returns 0
# with HEAD at that commit and does not build again (a rebuild would re-gate against its own
# landing). The check is by commit id, which a push keeps.
#
# build_fn runs in a subshell under set -e, so any failing command aborts it, and nothing it
# sets survives: it hands results back in files. It ends in one of three ways:
#   returns 0         push what it committed;
#   nothing_to_push   stop: nothing to push, and that is not a failure;
#   anything else     abort: no push, no retry.
# push_main returns 0 (pushed), 2 (nothing to push) or 1 (aborted, or every push failed).
#
# Call it as a plain command with set -e off, never inside a condition (`if push_main ...`,
# `push_main ... || ...`): bash ignores set -e inside a function called in a condition, even
# in a subshell that sets it again, so a failing command in build_fn would go unnoticed.
#   set +e; push_main build; rc=$?; set -e
push_main() {
  local rc errexit=false
  case $- in *e*) errexit=true ;; esac
  set +e
  push_main_attempts "$1"
  rc=$?
  if $errexit; then set -e; fi
  return "$rc"
}

# push_main_attempts <build_fn>: push_main's loop, run with set -e off.
push_main_attempts() {
  local fn=$1 i rc marker tried=''
  marker=$(mktemp "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/push-main.XXXXXX")
  for i in 1 2 3 4 5; do
    if [ "$i" -gt 1 ]; then
      note "push to main failed (attempt $((i - 1)) of 5); starting again from origin's main"
      sleep $((RANDOM % 10 + 3))
    fi
    if ! git fetch -q origin +refs/heads/main:refs/remotes/origin/main ||
      ! git reset -q --hard origin/main; then
      continue
    fi
    if push_main_landed $tried; then
      rm -f "$marker"
      return 0
    fi
    rm -f "$marker"
    (
      set -e
      PUSH_MAIN_NOTHING=$marker
      "$fn"
    )
    rc=$?
    if [ "$rc" = 2 ] && [ -e "$marker" ]; then
      rm -f "$marker"
      return 2
    fi
    if [ "$rc" != 0 ]; then
      rm -f "$marker"
      printf '::error::%s\n' "the commit for main could not be built (status $rc); nothing pushed"
      return 1
    fi
    if git push -q origin HEAD:main; then
      rm -f "$marker"
      return 0
    fi
    tried="$tried $(git rev-parse HEAD)"
  done
  rm -f "$marker"
  if git fetch -q origin +refs/heads/main:refs/remotes/origin/main && push_main_landed $tried; then
    return 0
  fi
  printf '::error::%s\n' "five pushes to main failed"
  return 1
}

# push_main_landed <commit>...: the first of the commits (ids; none means no) that is on
# origin's main as last fetched; HEAD is set to it.
push_main_landed() {
  local c
  for c in "$@"; do
    if git merge-base --is-ancestor "$c" refs/remotes/origin/main 2>/dev/null; then
      note "the push reported as failed landed: $c is on main; not building again"
      git reset -q --hard "$c"
      return 0
    fi
  done
  return 1
}

# nothing_to_push: inside a build_fn, ends it with "nothing to push" (status 2 alone could be
# any failing command's).
nothing_to_push() {
  : >"${PUSH_MAIN_NOTHING:?nothing_to_push is for a push_main build function}"
  exit 2
}
