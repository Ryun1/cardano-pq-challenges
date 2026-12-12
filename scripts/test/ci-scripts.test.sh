#!/usr/bin/env bash
# Unit tests for scripts/ci/ and the stub gh (scripts/dev/stub-gh/gh).
# No network, no real cb and no judge: gh is the stub, cb is
# scripts/test/fixtures/ci/fake-cb, the judge's binaries are small shell scripts,
# and origin is a local bare repository. Runs on macOS bash 3.2 and Linux bash 5.
#
#   bash scripts/test/ci-scripts.test.sh [name-filter]
#
# The end-to-end check with the real cb and judge is scripts/dev/rehearse.sh.
set -euo pipefail

HERE=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(CDPATH='' cd -- "$HERE/../.." && pwd)
CI=$ROOT/scripts/ci
STUB=$ROOT/scripts/dev/stub-gh
FAKE_CB=$ROOT/scripts/test/fixtures/ci/fake-cb
FILTER=${1:-}

BASE=$(mktemp -d "${TMPDIR:-/tmp}/ci-scripts-test.XXXXXX")
trap 'rm -rf "$BASE"' EXIT

# Nothing from the caller's environment steers the scripts under test.
unset GITHUB_ACTIONS GITHUB_OUTPUT GITHUB_STEP_SUMMARY RUNNER_TEMP CB_REHEARSAL CB_UPLC_CACHE STUB_DIR FAKE \
  BASELINE PR HEAD_SHA AUTHOR LOGIN LOGIN_ID ARTIFACTS CONCLUSION SLUG ID STAGE LANDING BY \
  BY_ID RUNS DIFFERENTIAL SHA REPO HEAD_OWNER HEAD_BRANCH BASE_REF ACTOR CAP
export PATH="$STUB:$PATH"
# Never the real gh: every gh call here must reach the stub.
if [ "$(command -v gh || true)" != "$STUB/gh" ] || [ ! -x "$STUB/gh" ]; then
  echo "FAIL setup: $STUB/gh is missing or not first on PATH; refusing to run against a real gh"
  exit 1
fi
export CB_BIN=$FAKE_CB
# Commits made by the tests have an identity; the scripts' own commits must set theirs.
export GIT_CONFIG_NOSYSTEM=1
export GIT_CONFIG_GLOBAL=$BASE/gitconfig
printf '[user]\n\tname = tester\n\temail = tester@example.invalid\n[init]\n\tdefaultBranch = main\n[advice]\n\tdetachedHead = false\n[commit]\n\tgpgsign = false\n' >"$GIT_CONFIG_GLOBAL"

A=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
B=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb

PASSES=0
FAILS=0
ok() {
  printf 'ok %s\n' "$1"
  PASSES=$((PASSES + 1))
}
fail() {
  printf 'FAIL %s: %s\n' "$1" "$2"
  FAILS=$((FAILS + 1))
}
# run_test <name>: runs test_<name> under set -e in a subshell, in a fresh directory. The
# subshell is a plain command, never part of a condition: bash ignores set -e inside a
# condition, and a command substitution does not inherit it.
run_test() {
  local name=$1 d rc
  case $name in *"$FILTER"*) ;; *) return 0 ;; esac
  d=$BASE/$name
  mkdir -p "$d"
  set +e
  (
    cd "$d" || exit 1
    set -e
    "test_$name"
  ) >"$d.out" 2>&1
  rc=$?
  set -e
  if [ "$rc" = 0 ]; then
    ok "$name"
  else
    fail "$name" "$(tail -n 15 "$d.out")"
  fi
}

# expect <what> <command...>: the command must succeed.
expect() {
  local what=$1
  shift
  "$@" || {
    echo "expected: $what"
    return 1
  }
}
has() { grep -q -- "$2" "$1" 2>/dev/null; }
hasnt() { ! grep -q -- "$2" "$1" 2>/dev/null; }

# stub_dir: a fresh $STUB_DIR in the current directory.
stub_dir() {
  mkdir -p stub
  STUB_DIR=$PWD/stub
  export STUB_DIR
}
# fake_dir: a fresh $FAKE in the current directory.
fake_dir() {
  mkdir -p fake
  FAKE=$PWD/fake
  export FAKE
}

# origin_repo: ./origin.git (bare) holding challenges/toy (patch mode) on main, and a
# clone ./seed to make commits in. Prints nothing.
origin_repo() {
  git init -q --bare origin.git
  git clone -q origin.git seed 2>/dev/null
  (
    cd seed
    mkdir -p challenges/toy/submissions
    printf '[challenge]\nslug = "toy"\nstatus = "open"\n\n[submissions]\nmode = "patch"\nbase = "baseline"\n' \
      >challenges/toy/challenge.toml
    : >challenges/toy/results.jsonl
    git add -A
    git commit -q -m init
    git push -q origin HEAD:main
  )
}
# runner_clone <dir>: a fresh full clone of ./origin.git at main.
runner_clone() { git clone -q origin.git "$1"; }
# origin_log <format>: the last commit on origin's main, in that format.
origin_log() { git --git-dir=origin.git log -1 --format="$1" main; }

# ---------------------------------------------------------------- lib.sh

test_out_refuses_a_newline() {
  printf 'pre=1\n' >outputs.env
  cp outputs.env before
  if (. "$CI/lib.sh" && out slug "$RE_SLUG" $'x\nok=true') >log 2>&1; then
    echo "out accepted a value with a newline"
    return 1
  fi
  expect "outputs.env unchanged" cmp -s outputs.env before
  expect "an ::error:: line" has log '^::error::'
  expect "the value is not echoed" hasnt log 'ok=true'
}

test_out_accepts_a_slug() {
  (. "$CI/lib.sh" && out slug "$RE_SLUG" aiken-lms) >log 2>&1
  expect "slug=aiken-lms in ./outputs.env" has outputs.env '^slug=aiken-lms$'
  (export GITHUB_OUTPUT=$PWD/gh-out && . "$CI/lib.sh" && out ok "$RE_FLAG" true) >log 2>&1
  expect "ok=true in \$GITHUB_OUTPUT" has gh-out '^ok=true$'
}

test_out_refuses_what_its_regex_refuses() {
  local v
  for v in '' 'Aiken' '-x' 'a b' "$(printf 'a\rb')" 'a=b'; do
    if (. "$CI/lib.sh" && out slug "$RE_SLUG" "$v") >log 2>&1; then
      echo "accepted slug '$v'"
      return 1
    fi
  done
  if (. "$CI/lib.sh" && out 'k=v' "$RE_SLUG" ok) >log 2>&1; then
    echo "accepted a key with '='"
    return 1
  fi
  expect "nothing written" test ! -s outputs.env
}

test_regexes_are_the_global_constraints() {
  (
    . "$CI/lib.sh"
    [ "$RE_SLUG" = '^[a-z0-9][a-z0-9-]{0,62}$' ] && [ "$RE_ID" = '^[a-z0-9][a-z0-9-]{2,62}$' ] &&
      [ "$RE_LOGIN" = '^[A-Za-z0-9-]{1,39}$' ] && [ "$RE_NUM" = '^[0-9]{1,12}$' ] &&
      [ "$RE_SHA" = '^[0-9a-f]{40}$' ] && [ "$RE_STAGE" = '^(baseline|promotion)$' ] &&
      [ "$RE_FLAG" = '^(true|false)$' ]
  ) || {
    echo "a regex differs from the plan's Global Constraints"
    return 1
  }
  (. "$CI/lib.sh" && valid ryun1-x "$RE_ID" && ! valid ab "$RE_ID" && valid "$A" "$RE_SHA" &&
    ! valid "${A}a" "$RE_SHA" && valid 1234567890 "$RE_NUM" && ! valid 1234567890123 "$RE_NUM") || {
    echo "valid() disagrees with a regex"
    return 1
  }
}

test_cb_runs_cb_bin() {
  fake_dir
  (. "$CI/lib.sh" && cb comment --gate x) >log
  expect "fake cb was called" has fake/cb.log '^comment --gate x$'
}

test_is_patch_mode_reads_both_quote_styles_and_fails_loudly() {
  printf '[submissions]\nmode = "patch"\n' >dq.toml
  printf "[submissions]\nmode = 'patch'\n" >sq.toml
  printf '[submissions]\nmode = "pr"\n[other]\nmode = "patch"\n' >no.toml
  expect "double quotes" bash -c '. "$1" && is_patch_mode dq.toml' _ "$CI/lib.sh"
  expect "single quotes" bash -c '. "$1" && is_patch_mode sq.toml' _ "$CI/lib.sh"
  expect "another table's mode is not it" bash -c '. "$1" && ! is_patch_mode no.toml' _ "$CI/lib.sh"
  local rc
  set +e
  bash -c '. "$1" && if is_patch_mode missing.toml; then exit 0; else exit 7; fi' _ "$CI/lib.sh" >log 2>&1
  rc=$?
  set -e
  expect "a missing file ends the script, not 'not patch mode' (got $rc)" test "$rc" = 1
  expect "and says so" has log 'cannot read missing.toml'
}

# cb_on_path: ./cbpath/cb is the fake cb; the runner has no CB_BIN, only cb on PATH.
cb_on_path() {
  mkdir -p cbpath
  ln -s "$FAKE_CB" cbpath/cb
}

test_cb_runs_the_cb_on_path_without_cb_bin() {
  fake_dir
  cb_on_path
  set +e
  (unset CB_BIN; PATH=$PWD/cbpath:$PATH; . "$CI/lib.sh" && cb comment --gate y) >log 2>&1
  rc=$?
  set -e
  expect "status 0, not a recursion crash ($rc)" test "$rc" = 0
  expect "the cb on PATH was called" has fake/cb.log '^comment --gate y$'
}

# push_main: ./job is a clone of origin; the build functions below commit there.
pm_setup() {
  origin_repo
  runner_clone job
}
pm_build_adds() {
  echo "$1" >>challenges/toy/results.jsonl
  git add challenges/toy/results.jsonl
  bot commit -q -m "results: $1 [skip actions]"
}
b_one() { pm_build_adds one; }
b_nothing() { nothing_to_push; }
# A command failing with status 2 is not "nothing to push", and the rest never runs.
b_fails() {
  sh -c 'exit 2'
  pm_build_adds never
}
# First attempt: a rival pushes between our fetch and our push.
b_race() {
  if [ ! -e ../raced ]; then
    : >../raced
    (cd ../rival && pm_build_adds rival && git push -q origin HEAD:main)
  fi
  echo x >>../builds
  pm_build_adds ours
}
# pm_run <build-fn>: push_main in ./job, as the scripts call it; prints its status.
pm_run() {
  set +e
  (cd job && . "$CI/lib.sh" && push_main "$1") >log 2>&1
  echo $?
  set -e
}

test_push_main_pushes() {
  pm_setup
  local rc
  rc=$(pm_run b_one)
  expect "push_main returned 0 (got $rc)" test "$rc" = 0
  expect "origin has the commit" test "$(origin_log %s)" = "results: one [skip actions]"
  expect "committed as cb-bot" test "$(origin_log '%cn <%ce>')" = "cb-bot <cb-bot@users.noreply.github.com>"
}

test_push_main_nothing_to_push() {
  pm_setup
  local rc before
  before=$(origin_log %H)
  rc=$(pm_run b_nothing)
  expect "push_main returned 2 (got $rc)" test "$rc" = 2
  expect "origin unchanged" test "$(origin_log %H)" = "$before"
}

test_push_main_aborts_on_a_failing_command() {
  pm_setup
  local rc before
  before=$(origin_log %H)
  rc=$(pm_run b_fails)
  expect "push_main returned 1 (got $rc)" test "$rc" = 1
  expect "origin unchanged" test "$(origin_log %H)" = "$before"
  expect "no retry after an abort" test "$(grep -c 'attempt' log)" = 0
}

test_push_main_rebuilds_after_a_lost_race() {
  pm_setup
  runner_clone rival
  local rc
  rc=$(pm_run b_race)
  expect "push_main returned 0 (got $rc)" test "$rc" = 0
  expect "two builds" test "$(wc -l <builds | tr -d ' ')" = 2
  expect "ours on top of the rival's" test "$(git --git-dir=origin.git log --format=%s -2 main | tr '\n' '|')" = "results: ours [skip actions]|results: rival [skip actions]|"
  expect "never a merge" test "$(git --git-dir=origin.git rev-list --merges main | wc -l | tr -d ' ')" = 0
}

# lying_git: ./lying/git is git, except that its first push lands, then a rival pushes on top,
# then it reports failure: a push whose answer was lost.
lying_git() {
  local real
  real=$(command -v git)
  mkdir -p lying
  cat >lying/git <<EOF
#!/bin/sh
if [ "\$1" = push ] && [ ! -e "$PWD/lied" ]; then
  : >"$PWD/lied"
  "$real" "\$@" || exit 9
  (cd "$PWD/rival" && "$real" pull -q --ff-only && echo rival >>challenges/toy/results.jsonl &&
    "$real" add challenges/toy/results.jsonl && "$real" -c user.name=r -c user.email=r@x commit -q -m rival &&
    "$real" push -q origin HEAD:main) || exit 9
  echo "fatal: the remote end hung up unexpectedly" >&2
  exit 128
fi
exec "$real" "\$@"
EOF
  chmod 755 lying/git
}
b_count() {
  echo x >>../builds
  pm_build_adds ours
}

# late_git: ./late/git is git, except that push 1 reports failure without landing (yet), and
# push 2 first lands push 1's commit, then really pushes (and fails: not a fast-forward).
late_git() {
  local real
  real=$(command -v git)
  mkdir -p late
  cat >late/git <<EOF
#!/bin/sh
if [ "\$1" = push ]; then
  n=\$(cat "$PWD/pushes" 2>/dev/null || echo 0); n=\$((n + 1)); echo \$n >"$PWD/pushes"
  case \$n in
    1) "$real" rev-parse HEAD >"$PWD/first"; echo "fatal: the remote end hung up unexpectedly" >&2; exit 128 ;;
    2) "$real" push -q origin "\$(cat "$PWD/first"):refs/heads/main" || exit 9 ;;
  esac
fi
exec "$real" "\$@"
EOF
  chmod 755 late/git
}

# Attempt 1 lands late, attempt 2 fails (not a fast-forward), attempt 3 must see attempt 1's
# commit on main and succeed without building again.
test_push_main_an_earlier_push_that_lands_late_is_success() {
  pm_setup
  late_git
  local rc
  set +e
  (cd job && PATH=$PWD/../late:$PATH && . "$CI/lib.sh" && push_main b_count && git rev-parse HEAD >../head) >log 2>&1
  rc=$?
  set -e
  expect "push_main returned 0 (got $rc)" test "$rc" = 0
  expect "two pushes (got $(cat pushes))" test "$(cat pushes)" = 2
  expect "two builds, no third (got $(wc -l <builds | tr -d ' '))" test "$(wc -l <builds | tr -d ' ')" = 2
  expect "main is attempt 1's commit" test "$(git --git-dir=origin.git rev-parse main)" = "$(cat first)"
  expect "HEAD is attempt 1's commit" test "$(cat head)" = "$(cat first)"
  expect "says so" has log 'the push reported as failed landed'
}

test_push_main_a_lost_answer_is_success() {
  pm_setup
  runner_clone rival
  lying_git
  local rc
  set +e
  (cd job && PATH=$PWD/../lying:$PATH && . "$CI/lib.sh" && push_main b_count && git log --format=%s -1 >../head) >log 2>&1
  rc=$?
  set -e
  expect "push_main returned 0 (got $rc)" test "$rc" = 0
  expect "the push really failed once" test -e lied
  expect "one build, no rebuild" test "$(wc -l <builds | tr -d ' ')" = 1
  expect "ours once, under the rival's" test "$(git --git-dir=origin.git log --format=%s -2 main | tr '\n' '|')" = "rival|results: ours [skip actions]|"
  expect "HEAD is our commit" test "$(cat head)" = "results: ours [skip actions]"
  expect "says so" has log 'the push reported as failed landed'
}

# ---------------------------------------------------------------- stub gh

test_stub_gh_answers_and_logs() {
  stub_dir
  echo body1 >b1
  echo body2 >b2
  gh pr comment 4 --body-file b1
  gh pr comment 4 --body-file b2
  expect "comment-4-1.md" cmp -s stub/comment-4-1.md b1
  expect "comment-4-2.md" cmp -s stub/comment-4-2.md b2
  gh pr close 4 --comment "bye"
  expect "closed-4" has stub/closed-4 bye
  echo '{"state":"OPEN"}' >stub/pr-4.json
  expect "pr view prints pr-4.json" test "$(gh pr view 4 --json state,headRefOid,baseRefName)" = '{"state":"OPEN"}'
  echo '[]' >stub/pulls.json
  expect "api pulls" test "$(gh api -X GET repos/o/r/pulls -f state=open)" = '[]'
  printf '1\n2\n' >stub/runs.txt
  expect "api runs" test "$(gh api --paginate 'repos/o/r/actions/workflows/submission.yml/runs?actor=a' --jq x | wc -l | tr -d ' ')" = 2
  gh workflow run accept.yml --ref main -R o/r
  expect "workflow run logged" has stub/gh.log '^gh workflow run accept.yml --ref main -R o/r$'
  local rc=0
  gh repo delete o/r >log 2>&1 || rc=$?
  expect "anything else exits 99 (got $rc)" test "$rc" = 99
  expect "and says so" has log 'stub gh: unexpected call'
  expect "every call logged" test "$(wc -l <stub/gh.log | tr -d ' ')" = 8
}

# The one call scripts/ci/site.sh makes: gh api graphql --paginate, answered in the real shape.
SITE_QUERY='query=x pullRequests(states: [OPEN], first: 100, after: $endCursor) { pageInfo { hasNextPage endCursor } }'
test_stub_gh_answers_the_site_query() {
  stub_dir
  local out rc=0
  out=$(gh api graphql --paginate -f owner=o -f name=r -f "$SITE_QUERY" 2>&1) || rc=$?
  expect "no graphql-pulls.json: exit 0 (got $rc)" test "$rc" = 0
  expect "no graphql-pulls.json: one empty page" test "$(jq -c '.data.repository.pullRequests.nodes' <<<"$out")" = '[]'
  printf '%s\n%s\n' '{"data":{"repository":{"pullRequests":{"nodes":[{"number":4}],"pageInfo":{"hasNextPage":true,"endCursor":"c1"}}}}}' \
    '{"data":{"repository":{"pullRequests":{"nodes":[{"number":9}],"pageInfo":{"hasNextPage":false,"endCursor":"c2"}}}}}' >stub/graphql-pulls.json
  expect "every page" test "$(gh api graphql --paginate -f owner=o -f name=r -f "$SITE_QUERY" | jq -s -c '[.[].data.repository.pullRequests.nodes[].number]')" = '[4,9]'
  : >stub/graphql-fail
  rc=0
  gh api graphql --paginate -f owner=o -f name=r -f "$SITE_QUERY" >log 2>&1 || rc=$?
  expect "graphql-fail: exit 1 (got $rc)" test "$rc" = 1
  rc=0
  gh api graphql --paginate -f owner=o -f name=r -f query=other >log 2>&1 || rc=$?
  expect "another query is unexpected (got $rc)" test "$rc" = 99
  rc=0
  gh api 'repos/o/r/pulls/7' --jq . >log 2>&1 || rc=$?
  expect "the old per-pull REST call is unexpected (got $rc)" test "$rc" = 99
}

# ---------------------------------------------------------------- site.sh

# site_page <hasNextPage> <endCursor> <node JSON>...: one GraphQL response page.
site_page() {
  local more=$1 cursor=$2
  shift 2
  jq -n -c --argjson more "$more" --arg c "$cursor" '{data: {repository: {pullRequests:
    {nodes: $ARGS.positional | map(fromjson), pageInfo: {hasNextPage: $more, endCursor: $c}}}}}' --args "$@"
}
# site_node <number> <title> <login|null> <path>...
site_node() {
  local n=$1 t=$2 l=$3
  shift 3
  jq -n -c --argjson n "$n" --arg t "$t" --arg l "$l" '{number: $n, title: $t,
    author: (if $l == "null" then null else {login: $l} end), createdAt: "2026-12-05T00:00:00Z",
    isDraft: false, files: {nodes: ($ARGS.positional | map({path: .}))}}' --args "$@"
}
run_site() {
  mkdir -p repo/scripts/ci
  cp "$CI"/*.sh repo/scripts/ci/
  # web/build.ts stands in for the real generator (web/test checks that): it records its
  # arguments, and fails when ./web/fail exists.
  mkdir -p repo/web
  cat >repo/web/build.ts <<'JS'
import { existsSync, writeFileSync } from "node:fs";
writeFileSync("web/build.args", process.argv.slice(2).join(" ") + "\n");
if (existsSync("web/fail")) process.exit(1);
JS
  (cd repo && SITE_URL=http://localhost/ REPO=o/r GH_TOKEN=x scripts/ci/site.sh) >log 2>&1
}

test_site_builds_state_from_one_query() {
  stub_dir
  fake_dir
  {
    site_page true c1 \
      "$(site_node 3 "a$(printf '\342\200\256')b$(printf '\r')c" alice challenges/aiken-lms/submissions/alice-x.patch)" \
      "$(site_node 5 deleted null challenges/aiken-lms/x 'challenges/bad$(id)/y' 'challenges/Upper/z' README.md)"
    site_page false c2 "$(site_node 8 "t" "bob$(printf '\342\200\213')" "$(printf 'challenges/aiken-lms\n/evil')")"
  } >stub/graphql-pulls.json
  expect "exit 0" run_site
  local st=repo/site/state.json
  expect "web/build.ts ran with the data, site.toml and the base URL (got $(cat repo/web/build.args))" \
    test "$(cat repo/web/build.args)" = '--data site --site-toml site.toml --base-url http://localhost/'
  expect "one gh call, the GraphQL query (got $(grep -c '^gh ' stub/gh.log))" test "$(grep -c '^gh ' stub/gh.log)" = 1
  expect "it is the paginated graphql call" has stub/gh.log '^gh api graphql --paginate -f owner=o -f name=r -f query='
  expect "only generated_at and pulls" test "$(jq -c keys "$st")" = '["generated_at","pulls"]'
  expect "both pages, in order (got $(jq -c '[.pulls[].number]' "$st"))" test "$(jq -c '[.pulls[].number]' "$st")" = '[3,5,8]'
  expect "the keys of a pull" test "$(jq -c '.pulls[0] | keys' "$st")" = '["author","challenges","created_at","draft","number","title"]'
  expect "title stripped of U+202E and CR (got $(jq -c '.pulls[0].title' "$st"))" test "$(jq -r '.pulls[0].title' "$st")" = abc
  expect "a deleted account's author is null" test "$(jq -c '.pulls[1].author' "$st")" = null
  expect "only slug-shaped challenges (got $(jq -c '.pulls[1].challenges' "$st"))" test "$(jq -c '.pulls[1].challenges' "$st")" = '["aiken-lms"]'
  expect "login stripped of U+200B" test "$(jq -r '.pulls[2].author' "$st")" = bob
  expect "a newline in the slug segment is no slug (got $(jq -c '.pulls[2].challenges' "$st"))" test "$(jq -c '.pulls[2].challenges' "$st")" = '[]'
}

test_site_fails_when_web_build_fails_or_node_is_missing() {
  stub_dir
  fake_dir
  site_page false c "$(site_node 3 t u challenges/aiken-lms/x)" >stub/graphql-pulls.json
  mkdir -p repo/web
  : >repo/web/fail
  if run_site; then
    echo "a failed web build did not fail site.sh"
    return 1
  fi
  expect "says so" has log 'web/build.ts failed'
  expect "no state.json after a failed build" test ! -e repo/site/state.json
  unlink repo/web/fail
  # A PATH with the tools site.sh needs, and no node.
  mkdir -p nonode
  local t
  for t in bash env jq mktemp date rm mkdir dirname cat grep sed tr awk cut sort head uname; do ln -sf "$(command -v "$t")" "nonode/$t"; done
  ln -sf "$STUB/gh" nonode/gh
  ln -sf "$FAKE_CB" nonode/cb
  mkdir -p repo/scripts/ci
  cp "$CI"/*.sh repo/scripts/ci/
  local rc=0
  (cd repo && PATH=$PWD/../nonode SITE_URL=http://localhost/ REPO=o/r GH_TOKEN=x scripts/ci/site.sh) >log 2>&1 || rc=$?
  expect "no node: exit 1 (got $rc: $(tail -n 3 log | tr '\n' ' '))" test "$rc" = 1
  expect "no node: says what to do" has log 'node not found: Site needs Node 24'
  expect "no node: no state.json" test ! -e repo/site/state.json
}

test_site_fails_on_a_failed_or_malformed_query() {
  stub_dir
  fake_dir
  : >stub/graphql-fail
  if run_site; then
    echo "a failed query did not fail site.sh"
    return 1
  fi
  expect "no state.json after a failed query" test ! -e repo/site/state.json
  unlink stub/graphql-fail
  echo '{"errors":[{"message":"x"}]}' >stub/graphql-pulls.json
  if run_site; then
    echo "a page without data did not fail site.sh"
    return 1
  fi
  expect "no state.json after a malformed page" test ! -e repo/site/state.json
  expect "says so" has log 'malformed'
  site_page false c "$(site_node 0 t u)" >stub/graphql-pulls.json
  if run_site; then
    echo "number 0 did not fail site.sh"
    return 1
  fi
}

# ---------------------------------------------------------------- resolve-pr.sh

# resolve: runs resolve-pr.sh for alice:feature at $A; outputs in ./out.
resolve() {
  REPO=o/r HEAD_OWNER=alice HEAD_BRANCH=feature HEAD_SHA=$A GITHUB_OUTPUT=$PWD/out \
    "$CI/resolve-pr.sh" >log 2>&1
}
pull() { # pull <number> <sha> <login> <id>
  printf '{"number":%s,"head":{"sha":"%s"},"base":{"ref":"main"},"user":{"login":"%s","id":%s}}' "$@"
}

test_resolve_finds_one_pr() {
  stub_dir
  printf '[%s]\n' "$(pull 7 "$A" alice 42)" >stub/pulls.json
  expect "exit 0" resolve
  expect "pr=7" has out '^pr=7$'
  expect "login=alice" has out '^login=alice$'
  expect "login_id=42" has out '^login_id=42$'
  expect "sha" has out "^sha=$A\$"
  expect "the API asked for open PRs into main from alice:feature" \
    has stub/gh.log '^gh api -X GET repos/o/r/pulls -f state=open -f base=main -f head=alice:feature --paginate$'
}

test_resolve_reads_every_page() {
  stub_dir
  printf '[%s]\n[%s]\n' "$(pull 6 "$B" alice 42)" "$(pull 7 "$A" alice 42)" >stub/pulls.json
  expect "exit 0" resolve
  expect "pr=7 from page 2" has out '^pr=7$'
}

test_resolve_zero_is_a_notice() {
  stub_dir
  echo '[]' >stub/pulls.json
  expect "exit 0" resolve
  expect "a notice" has log '^::notice::'
  expect "no outputs" test ! -s out
}

test_resolve_two_dies() {
  stub_dir
  printf '[%s,%s]\n' "$(pull 7 "$A" alice 42)" "$(pull 8 "$A" alice 42)" >stub/pulls.json
  if resolve; then
    echo "two PRs at one head did not fail"
    return 1
  fi
  expect "an error" has log '^::error::'
  expect "no outputs" test ! -s out
}

test_resolve_ignores_another_head_sha() {
  stub_dir
  printf '[%s,%s]\n' "$(pull 8 "$B" alice 42)" "$(pull 7 "$A" alice 42)" >stub/pulls.json
  expect "exit 0" resolve
  expect "pr=7 only" test "$(grep -c '^pr=' out)" = 1
  expect "pr=7" has out '^pr=7$'
}

test_resolve_refuses_a_bad_login() {
  stub_dir
  printf '[%s]\n' "$(pull 7 "$A" 'a b' 42)" >stub/pulls.json
  if resolve; then
    echo "a login with a space was accepted"
    return 1
  fi
  expect "no login output" hasnt out '^login='
  expect "the login is not echoed" hasnt log 'a b'
}

test_resolve_refuses_a_bad_head_sha_env() {
  stub_dir
  echo '[]' >stub/pulls.json
  if REPO=o/r HEAD_OWNER=alice HEAD_BRANCH=feature HEAD_SHA=nope GITHUB_OUTPUT=$PWD/out \
    "$CI/resolve-pr.sh" >log 2>&1; then
    echo "a malformed HEAD_SHA was accepted"
    return 1
  fi
  expect "no API call" test ! -e stub/gh.log
}

# ---------------------------------------------------------------- daily-cap.sh

test_daily_cap_under_the_cap() {
  stub_dir
  printf '1\n2\n3\n' >stub/runs.txt
  REPO=o/r ACTOR=alice CAP=10 GITHUB_RUN_ID=3 GITHUB_OUTPUT=$PWD/out "$CI/daily-cap.sh" >log 2>&1
  expect "capped=false" has out '^capped=false$'
  expect "no gate.json" test ! -e gate.json
  expect "asked for submission.yml runs by alice" has stub/gh.log 'submission.yml/runs?actor=alice&created=>='
}

test_daily_cap_over_the_cap() {
  stub_dir
  seq 1 11 >stub/runs.txt
  REPO=o/r ACTOR=alice CAP=10 GITHUB_RUN_ID=11 GITHUB_OUTPUT=$PWD/out "$CI/daily-cap.sh" >log 2>&1
  expect "capped=true" has out '^capped=true$'
  expect "gate.json refuses" test "$(jq -r '.ok' gate.json)" = false
  expect "names the cap" has gate.json 'daily cap: alice started 11 Submission runs'
  expect "no billing words" hasnt gate.json 'billed'
}

# A burst of 15 runs (ids 1001..1015, the API listing newest first) whose gate jobs reach the cap
# step in any order: each counts only the runs created up to itself, so runs 1001-1010 are judged
# and 1011-1015 capped, whichever asks first.
test_daily_cap_a_burst_judges_the_first_cap_runs() {
  stub_dir
  seq 1015 -1 1001 >stub/runs.txt
  local id judged='' capped=''
  for id in 1015 1003 1010 1011 1001 1014 1007 1012 1002 1004 1005 1006 1008 1009 1013; do
    unlink out 2>/dev/null || true
    unlink gate.json 2>/dev/null || true
    REPO=o/r ACTOR=alice CAP=10 GITHUB_RUN_ID=$id GITHUB_OUTPUT=$PWD/out "$CI/daily-cap.sh" >log 2>&1
    if grep -q '^capped=true$' out; then capped="$capped $id"; else judged="$judged $id"; fi
  done
  expect "judged: 1001-1010 (got$judged)" test "$(tr ' ' '\n' <<<"$judged" | sort -n | tr '\n' ' ')" = " 1001 1002 1003 1004 1005 1006 1007 1008 1009 1010 "
  expect "capped: 1011-1015 (got$capped)" test "$(tr ' ' '\n' <<<"$capped" | sort -n | tr '\n' ' ')" = " 1011 1012 1013 1014 1015 "
}

test_daily_cap_the_tenth_run_is_judged_even_after_the_eleventh_exists() {
  stub_dir
  seq 1 12 >stub/runs.txt
  REPO=o/r ACTOR=alice CAP=10 GITHUB_RUN_ID=10 GITHUB_OUTPUT=$PWD/out "$CI/daily-cap.sh" >log 2>&1
  expect "capped=false" has out '^capped=false$'
  expect "counted 10" has log 'up to run 10: 10 (cap 10)'
}

test_daily_cap_needs_the_run_id() {
  stub_dir
  seq 1 3 >stub/runs.txt
  # env -u: on a runner the test itself has a GITHUB_RUN_ID.
  if env -u GITHUB_RUN_ID REPO=o/r ACTOR=alice CAP=10 GITHUB_OUTPUT=$PWD/out "$CI/daily-cap.sh" >log 2>&1; then
    echo "ran without GITHUB_RUN_ID"
    return 1
  fi
  printf '1\nx\n' >stub/runs.txt
  if REPO=o/r ACTOR=alice CAP=10 GITHUB_RUN_ID=3 GITHUB_OUTPUT=$PWD/out "$CI/daily-cap.sh" >log 2>&1; then
    echo "accepted a malformed run id"
    return 1
  fi
}

# ---------------------------------------------------------------- gate.sh

# gate_repo: origin with a PR 5 head at refs/pull/5/head; ./job is main's checkout.
gate_repo() {
  origin_repo
  (
    cd seed
    git checkout -q -b pr
    echo p >challenges/toy/submissions/alice-x.patch
    # PR_EXTRA: the head also adds a second patch and edits challenge.toml.
    if [ -n "${PR_EXTRA:-}" ]; then
      echo o >challenges/toy/submissions/other.patch
      echo '# edited by the PR' >>challenges/toy/challenge.toml
    fi
    git add -A
    git commit -q -m pr
    git push -q origin HEAD:refs/pull/5/head
  )
  runner_clone job
  PRHEAD=$(git --git-dir=origin.git rev-parse refs/pull/5/head)
}
run_gate() { # run_gate <base-ref> <head-sha>; outputs in job/outputs.env
  (cd job && BASE_REF=$1 PR=5 HEAD_SHA=$2 AUTHOR=alice "$CI/gate.sh") >log 2>&1
}

test_gate_outputs_ok_slug_base() {
  gate_repo
  fake_dir
  printf '{"ok":true,"slug":"toy","submission":"alice-x","tree":"t","head":"%s","errors":[]}\n' "$PRHEAD" >fake/gate-out.json
  expect "exit 0" run_gate main "$PRHEAD"
  local base
  base=$(git -C job rev-parse HEAD)
  expect "ok=true" has job/outputs.env '^ok=true$'
  expect "slug=toy" has job/outputs.env '^slug=toy$'
  expect "base=main's tip" has job/outputs.env "^base=$base\$"
  expect "cb gate on main's tip with --actor" has fake/cb.log \
    "^gate --base $base --head $PRHEAD --actor alice --out submission --json gate.json\$"
  expect "the summary line" has log '^{"ok":true,"slug":"toy"'
}

test_gate_refusal_has_no_slug() {
  gate_repo
  fake_dir
  printf '{"ok":false,"slug":"toy","errors":["no"]}\n' >fake/gate-out.json
  expect "exit 0" run_gate main "$PRHEAD"
  expect "ok=false" has job/outputs.env '^ok=false$'
  expect "no slug" hasnt job/outputs.env '^slug='
}

test_gate_refuses_a_base_other_than_main() {
  gate_repo
  fake_dir
  if run_gate Main "$PRHEAD"; then
    echo "base Main accepted"
    return 1
  fi
  expect "cb never ran" test ! -e fake/cb.log
  expect "no outputs" test ! -e job/outputs.env
}

test_gate_refuses_a_head_that_moved() {
  gate_repo
  fake_dir
  if run_gate main "$A"; then
    echo "a head other than refs/pull/5/head accepted"
    return 1
  fi
  expect "cb never ran" test ! -e fake/cb.log
}

test_gate_refuses_a_forged_slug() {
  gate_repo
  fake_dir
  jq -n '{ok: true, slug: "x\nok=true", errors: []}' >fake/gate-out.json
  if run_gate main "$PRHEAD"; then
    echo "a slug with a newline accepted"
    return 1
  fi
  expect "no ok output at all" hasnt job/outputs.env '^ok='
}

# ---------------------------------------------------------------- score.sh

test_score_modes() {
  fake_dir
  mkdir -p gate/submission
  echo '{"status":"valid","value":1.5,"reason":null}' >fake/score.json
  "$CI/score.sh" pr toy gate/submission >log 2>&1
  local sb=''
  [ "$(uname -s)" != Linux ] || sb=' --sandbox'
  expect "pr" has fake/cb.log "^score toy --submission gate/submission$sb --out score.json\$"
  "$CI/score.sh" baseline toy '' >log 2>&1
  expect "baseline" has fake/cb.log "^score toy --baseline$sb --out score.json\$"
  "$CI/score.sh" promotion toy alice-x >log 2>&1
  expect "promotion" has fake/cb.log "^score toy --id alice-x --against-record$sb --out score.json\$"
  expect "prints the summary" has log '^{"status":"valid","value":1.5,"reason":null}$'
  expect "no core dumps" has fake/score-env '^core=0$'
}

test_score_retries_infra_failed_once() {
  fake_dir
  echo '{"status":"infra_failed","value":null,"reason":"x"}' >fake/score-1.json
  echo '{"status":"valid","value":2,"reason":null}' >fake/score-2.json
  "$CI/score.sh" promotion toy alice-x >log 2>&1
  expect "scored twice" test "$(cat fake/score-calls)" = 2
  expect "the second claim stands" test "$(jq -r .status score.json)" = valid
  rm -f fake/score-calls
  echo '{"status":"infra_failed","value":null,"reason":"x"}' >fake/score.json
  rm fake/score-1.json fake/score-2.json
  mkdir -p gate/submission
  "$CI/score.sh" pr toy gate/submission >log 2>&1
  expect "a PR score is not retried" test "$(cat fake/score-calls)" = 1
}

test_score_fails_only_without_score_json() {
  fake_dir
  echo '{"status":"rejected","value":null,"reason":"verify failed"}' >fake/score.json
  expect "a rejection exits 0" "$CI/score.sh" baseline toy
  rm fake/score.json
  if "$CI/score.sh" baseline toy >log 2>&1; then
    echo "no score.json and exit 0"
    return 1
  fi
}

test_score_refuses_bad_arguments() {
  fake_dir
  local args
  for args in 'pr toy' 'pr toy --x' 'promotion toy AB' 'promotion toy' 'baseline Toy' 'verify toy' 'baseline toy x'; do
    # shellcheck disable=SC2086 # split on purpose
    if "$CI/score.sh" $args >log 2>&1; then
      echo "accepted: $args"
      return 1
    fi
  done
  expect "cb never ran" test ! -e fake/cb.log
}

test_score_cache_is_under_runner_temp_on_a_runner() {
  fake_dir
  echo '{"status":"valid","value":1,"reason":null}' >fake/score.json
  mkdir rt
  GITHUB_ACTIONS=true RUNNER_TEMP=$PWD/rt CB_UPLC_CACHE=/elsewhere "$CI/score.sh" baseline toy >log 2>&1
  expect "CB_UPLC_CACHE under RUNNER_TEMP" has fake/score-env "^CB_UPLC_CACHE=$PWD/rt/"
}

# ---------------------------------------------------------------- land.sh

# land_repo: origin with PR 5 adding challenges/toy/submissions/alice-x.patch; ./job is the
# Comment job's checkout; ./art holds the Submission run's artifacts.
land_repo() {
  gate_repo
  stub_dir
  fake_dir
  mkdir -p art/gate art/score
  printf '{"state":"OPEN","headRefOid":"%s","baseRefName":"main"}\n' "$PRHEAD" >stub/pr-5.json
  gate_json true >art/gate/gate.json
  cp art/gate/gate.json fake/gate-out.json
  echo '{"status":"valid","value":1.0}' >art/score/score.json
  echo '{"entry":{"status":"valid_not_promoted"},"remove":null}' >fake/decision.json
}
gate_json() { # gate_json <ok>
  printf '{"ok":%s,"slug":"toy","submission":"alice-x","patch_sha":"%s","tree":"%s","head":"%s","errors":[]}\n' \
    "$1" "$B" "$A" "$PRHEAD"
}
run_land() {
  (cd job && PR=5 HEAD_SHA=$PRHEAD LOGIN=alice LOGIN_ID=7 ARTIFACTS=$PWD/../art CONCLUSION=success \
    "$CI/land.sh") >log 2>&1
}

test_land_lands_a_verified_patch() {
  land_repo
  expect "exit 0" run_land
  expect "subject" test "$(origin_log %s)" = "submission: toy/alice-x (PR #5)"
  expect "author" test "$(origin_log '%an <%ae>')" = "alice <7+alice@users.noreply.github.com>"
  expect "committer" test "$(origin_log '%cn <%ce>')" = "cb-bot <cb-bot@users.noreply.github.com>"
  expect "trailers" test "$(origin_log '%(trailers:key=Submitted-by,valueonly)|%(trailers:key=Submitted-by-id,valueonly)|%(trailers:key=PR,valueonly)' | tr -d '\n')" = "alice|7|5"
  expect "the patch is on main" git --git-dir=origin.git cat-file -e main:challenges/toy/submissions/alice-x.patch
  expect "the results line is in the same commit" test "$(git --git-dir=origin.git diff --name-only main~1 main | tr '\n' ' ')" = "challenges/toy/results.jsonl challenges/toy/submissions/alice-x.patch "
  expect "re-gated on main's tip with --actor" has fake/cb.log "--head $PRHEAD --actor alice --out "
  expect "recorded at stage pr" has fake/cb.log "^record toy --stage pr --gate .* --commit $PRHEAD --by alice --by-id 7 --pr 5 --at "
  expect "one comment with the entry" has stub/comment-5-1.md '--entry'
  expect "only one comment" test ! -e stub/comment-5-2.md
  local short
  short=$(git --git-dir=origin.git rev-parse --short main)
  expect "closed with the landing message" test "$(cat stub/closed-5)" = "Landed on main as $short. Accept scores it twice more against the record and runs the Haskell differential; the verdict appears in results.jsonl and on the site."
  expect "closed before the score comment" test "$(grep -oE '^gh pr (close|comment)' stub/gh.log | tr '\n' ' ')" = "gh pr close gh pr comment "
}

# A gh that fails on the given subcommand ("pr comment" or "pr close") and is the stub otherwise.
failing_gh() { # failing_gh <sub> <sub2>
  mkdir -p failgh
  printf '#!/usr/bin/env bash\nif [ "${1:-} ${2:-}" = "%s %s" ]; then echo "gh: HTTP 502 (failing gh)" >&2; exit 1; fi\nexec "%s/gh" "$@"\n' \
    "$1" "$2" "$STUB" >failgh/gh
  chmod +x failgh/gh
}
run_land_failing() {
  (cd job && PATH=$PWD/../failgh:$PATH PR=5 HEAD_SHA=$PRHEAD LOGIN=alice LOGIN_ID=7 ARTIFACTS=$PWD/../art \
    CONCLUSION=success "$CI/land.sh") >log 2>&1
}

test_land_closes_first_and_a_failed_comment_after_the_push_is_a_warning() {
  land_repo
  failing_gh pr comment
  local rc=0 short
  run_land_failing || rc=$?
  short=$(git --git-dir=origin.git rev-parse --short main)
  expect "the patch is on main" git --git-dir=origin.git cat-file -e main:challenges/toy/submissions/alice-x.patch
  expect "exit 0 (got $rc)" test "$rc" = 0
  expect "closed with the Landed comment" has stub/closed-5 "^Landed on main as $short\\."
  expect "no score comment" test ! -e stub/comment-5-1.md
  expect "a warning that it DID land, naming the commit" \
    has log "^::warning::PR #5: toy/alice-x DID land on main as $short, but its score comment could not be posted"
  expect "no ::error::" hasnt log '^::error::'
}

test_land_a_failed_close_after_the_push_is_a_warning() {
  land_repo
  failing_gh pr close
  local rc=0 short
  run_land_failing || rc=$?
  short=$(git --git-dir=origin.git rev-parse --short main)
  expect "exit 0 (got $rc)" test "$rc" = 0
  expect "a warning that it DID land and to close the PR by hand" \
    has log "^::warning::PR #5: toy/alice-x DID land on main as $short, but closing the PR failed: close it by hand"
  expect "the score comment is still posted" has stub/comment-5-1.md '--entry'
}

test_land_records_a_rejected_attempt_without_landing() {
  land_repo
  echo '{"entry":{"status":"rejected"},"remove":null}' >fake/decision.json
  expect "exit 0" run_land
  expect "results-only subject" test "$(origin_log %s)" = "results: PR #5 toy/alice-x rejected [skip actions]"
  expect "author cb-bot" test "$(origin_log %an)" = cb-bot
  if git --git-dir=origin.git cat-file -e main:challenges/toy/submissions/alice-x.patch 2>/dev/null; then
    echo "a rejected patch landed"
    return 1
  fi
  expect "a comment" test -e stub/comment-5-1.md
  expect "not closed" test ! -e stub/closed-5
}

test_land_posts_the_gate_failure_when_gate_json_is_missing() {
  land_repo
  rm art/gate/gate.json
  local before
  before=$(origin_log %H)
  expect "exit 0" run_land
  expect "a comment" test -e stub/comment-5-1.md
  expect "nothing pushed" test "$(origin_log %H)" = "$before"
  expect "comment rendered from a gate refusal" has fake/cb.log '^comment --gate '
}

test_land_posts_a_refusal_and_records_nothing() {
  land_repo
  gate_json false >art/gate/gate.json
  local before
  before=$(origin_log %H)
  expect "exit 0" run_land
  expect "the comment is the gate's" has stub/comment-5-1.md "BODY --gate $PWD/job/../art/gate/gate.json"
  expect "nothing pushed" test "$(origin_log %H)" = "$before"
  expect "no record" hasnt fake/cb.log '^record'
}

test_land_posts_a_cap_refusal_without_a_head() {
  land_repo
  echo '{"ok":false,"errors":["daily cap: ..."]}' >art/gate/gate.json
  expect "exit 0" run_land
  expect "a comment" test -e stub/comment-5-1.md
}

test_land_dies_on_another_head() {
  land_repo
  sed "s/$PRHEAD/$A/" art/gate/gate.json >g && mv g art/gate/gate.json
  if run_land; then
    echo "a gate.json for another head was accepted"
    return 1
  fi
  expect "no comment" test ! -e stub/comment-5-1.md
}

test_land_ignores_a_closed_pr() {
  land_repo
  printf '{"state":"CLOSED","headRefOid":"%s","baseRefName":"main"}\n' "$PRHEAD" >stub/pr-5.json
  local before
  before=$(origin_log %H)
  expect "exit 0" run_land
  expect "nothing pushed" test "$(origin_log %H)" = "$before"
  expect "no comment" test ! -e stub/comment-5-1.md
}

test_land_says_the_score_job_failed() {
  land_repo
  rm art/score/score.json
  if run_land; then
    echo "a missing score.json did not fail the job"
    return 1
  fi
  expect "the sentence" has stub/comment-5-1.md '^The score job failed; see the Submission run. Push again or ask the maintainer to re-run it.$'
  expect "no record" hasnt fake/cb.log '^record'
}

test_land_says_the_score_job_failed_on_a_malformed_score_json() {
  land_repo
  echo '{' >art/score/score.json
  if run_land; then
    echo "a malformed score.json did not fail the job"
    return 1
  fi
  expect "the sentence" has stub/comment-5-1.md '^The score job failed; see the Submission run. Push again or ask the maintainer to re-run it.$'
  expect "no record" hasnt fake/cb.log '^record'
}

# land.sh leaves no temp directory, whether it succeeds or fails, and keeps its exit status.
test_land_removes_its_temp_directory() {
  land_repo
  mkdir tmp1 tmp2
  local rc
  set +e
  (cd job && TMPDIR=$PWD/../tmp1 PR=5 HEAD_SHA=$PRHEAD LOGIN=alice LOGIN_ID=7 ARTIFACTS=$PWD/../art CONCLUSION=success "$CI/land.sh") >log 2>&1
  rc=$?
  set -e
  expect "success exits 0 (got $rc)" test "$rc" = 0
  expect "nothing left after success" test -z "$(ls -A tmp1)"
  echo '{' >art/score/score.json
  set +e
  (cd job && TMPDIR=$PWD/../tmp2 PR=5 HEAD_SHA=$PRHEAD LOGIN=alice LOGIN_ID=7 ARTIFACTS=$PWD/../art CONCLUSION=success "$CI/land.sh") >log 2>&1
  rc=$?
  set -e
  expect "a failure keeps its status 1 (got $rc)" test "$rc" = 1
  expect "nothing left after failure" test -z "$(ls -A tmp2)"
}

test_land_refusal_at_landing_is_the_only_comment() {
  land_repo
  gate_json false >fake/gate-out.json
  local before
  before=$(origin_log %H)
  expect "exit 0" run_land
  expect "one comment, the landing gate's" has stub/comment-5-1.md '^BODY --gate .*/land.json$'
  expect "only one" test ! -e stub/comment-5-2.md
  expect "nothing pushed" test "$(origin_log %H)" = "$before"
  expect "not closed" test ! -e stub/closed-5
}

# One landing-gate key at a time differs from the Submission gate's: each aborts the landing.
test_land_aborts_when_the_landing_gate_disagrees() {
  local k before rc
  for k in slug submission patch_sha tree head; do
    mkdir "$k"
    # Not `( … ) || return 1`: on the left of || errexit is off inside the subshell, and a
    # failed expect would not end it.
    set +e
    (
      set -e
      cd "$k"
      land_repo
      jq -c --arg k "$k" '.[$k] = (if $k == "slug" then "other" elif $k == "submission" then "bob-y"
        else "cccccccccccccccccccccccccccccccccccccccc" end)' fake/gate-out.json >g
      mv g fake/gate-out.json
      before=$(origin_log %H)
      if run_land; then
        echo "a landing gate with another $k did not fail the job"
        return 1
      fi
      expect "$k: nothing pushed" test "$(origin_log %H)" = "$before"
      expect "$k: no record" hasnt fake/cb.log '^record'
      expect "$k: named" has log "the landing gate and the Submission gate disagree on $k"
    )
    rc=$?
    set -e
    [ "$rc" = 0 ] || return 1
  done
}

# The PR's head also adds another patch and edits challenge.toml; the gates (fake) say ok.
# The landing commit holds exactly the results line and the one patch.
test_land_lands_only_the_one_patch() {
  PR_EXTRA=1 land_repo
  expect "exit 0" run_land
  expect "exactly results.jsonl and alice-x.patch (got $(git --git-dir=origin.git diff --name-only main~1 main | tr '\n' ' '))" \
    test "$(git --git-dir=origin.git diff --name-only main~1 main | tr '\n' ' ')" = "challenges/toy/results.jsonl challenges/toy/submissions/alice-x.patch "
  if git --git-dir=origin.git cat-file -e main:challenges/toy/submissions/other.patch 2>/dev/null; then
    echo "other.patch landed"
    return 1
  fi
  expect "challenge.toml unchanged" hasnt <(git --git-dir=origin.git show main:challenges/toy/challenge.toml) 'edited by the PR'
}

# ---------------------------------------------------------------- accept-plan.sh

# plan_repo: origin where alice-x landed with trailers and bob-y without them.
plan_repo() {
  origin_repo
  fake_dir
  (
    cd seed
    echo a >challenges/toy/submissions/alice-x.patch
    git add -A
    git commit -q -m "submission: toy/alice-x (PR #5)" -m "Submitted-by: alice
Submitted-by-id: 7
PR: 5"
    echo b >challenges/toy/submissions/bob-y.patch
    git add -A
    git commit -q -m "submission: toy/bob-y (PR #6)"
    git push -q origin HEAD:main
  )
  runner_clone job
}
run_plan() { (cd job && "$CI/accept-plan.sh") >log 2>&1; }

test_plan_picks_the_first_pending_id() {
  plan_repo
  echo '{"pending":["alice-x","bob-y"],"stuck":["carol-z"]}' >fake/pending-toy.json
  expect "exit 0" run_plan
  local landing
  landing=$(git -C job log --format=%H -1 -- challenges/toy/submissions/alice-x.patch)
  expect "slug" has job/outputs.env '^slug=toy$'
  expect "id" has job/outputs.env '^id=alice-x$'
  expect "stage" has job/outputs.env '^stage=promotion$'
  expect "landing" has job/outputs.env "^landing=$landing\$"
  expect "by" has job/outputs.env '^by=alice$'
  expect "by_id" has job/outputs.env '^by_id=7$'
  expect "pr" has job/outputs.env '^pr=5$'
  expect "sha" has job/outputs.env "^sha=$(git -C job rev-parse HEAD)\$"
  expect "stuck is a warning" has log '^::warning::.*carol-z'
}

# The same patch path added twice: alice's landing, then (after a removal) a maintainer's
# re-add with other trailers. The landing is the FIRST add (accept-plan.sh's `tail -n 1` of
# git log's newest-first list), and its trailers are the ones read.
test_plan_reads_the_first_add_of_a_path_added_twice() {
  plan_repo
  (
    cd seed
    git rm -q challenges/toy/submissions/alice-x.patch
    git commit -q -m "remove alice-x"
    echo a2 >challenges/toy/submissions/alice-x.patch
    git add -A
    git commit -q -m "restore alice-x" -m "Submitted-by: mallory
Submitted-by-id: 99
PR: 77"
    git push -q origin HEAD:main
  )
  (cd job && git pull -q --ff-only)
  echo '{"pending":["alice-x"],"stuck":[]}' >fake/pending-toy.json
  expect "exit 0" run_plan
  local first
  first=$(git -C job log --format=%H -1 --grep='^submission: toy/alice-x (PR #5)$')
  expect "two adds in the history" test "$(git -C job log --diff-filter=A --format=%H -- challenges/toy/submissions/alice-x.patch | wc -l | tr -d ' ')" = 2
  expect "landing is the first add" has job/outputs.env "^landing=$first\$"
  expect "by is alice" has job/outputs.env '^by=alice$'
  expect "by_id is 7" has job/outputs.env '^by_id=7$'
  expect "pr is 5" has job/outputs.env '^pr=5$'
}

test_plan_skips_an_id_without_trailers() {
  plan_repo
  echo '{"pending":["bob-y","alice-x"],"stuck":[]}' >fake/pending-toy.json
  expect "exit 0" run_plan
  expect "an error for bob-y" has log '^::error::.*bob-y'
  expect "alice-x chosen" has job/outputs.env '^id=alice-x$'
}

test_plan_nothing_to_do() {
  plan_repo
  echo '{"pending":[],"stuck":[]}' >fake/pending-toy.json
  expect "exit 0" run_plan
  expect "no outputs" test ! -s job/outputs.env
}

test_plan_baseline() {
  plan_repo
  (cd job && BASELINE=toy "$CI/accept-plan.sh") >log 2>&1
  expect "slug" has job/outputs.env '^slug=toy$'
  expect "stage" has job/outputs.env '^stage=baseline$'
  expect "sha" has job/outputs.env "^sha=$(git -C job rev-parse HEAD)\$"
  expect "no id" hasnt job/outputs.env '^id='
  echo '{"stage":"baseline","status":"baseline"}' >>job/challenges/toy/results.jsonl
  rm job/outputs.env
  if (cd job && BASELINE=toy "$CI/accept-plan.sh") >log 2>&1; then
    echo "a second baseline was planned"
    return 1
  fi
  if (cd job && BASELINE='toy
x' "$CI/accept-plan.sh") >log 2>&1; then
    echo "a malformed baseline slug was accepted"
    return 1
  fi
  if (cd job && BASELINE=nope "$CI/accept-plan.sh") >log 2>&1; then
    echo "a missing challenge was accepted"
    return 1
  fi
}

# SLUG drains one challenge: an earlier challenge's pending patch is not chosen.
test_plan_with_a_slug_decides_only_that_challenge() {
  plan_repo
  second_challenge aaa
  echo '{"pending":["dan-q"],"stuck":["sam-s"]}' >fake/pending-aaa.json
  echo '{"pending":["alice-x"],"stuck":[]}' >fake/pending-toy.json
  expect "exit 0" sh -c "cd job && SLUG=toy '$CI/accept-plan.sh' >../log 2>&1"
  expect "slug toy" has job/outputs.env '^slug=toy$'
  expect "id alice-x" has job/outputs.env '^id=alice-x$'
  expect "aaa was not read" hasnt fake/cb.log '^pending aaa'
  rm job/outputs.env
  echo '{"pending":[],"stuck":[]}' >fake/pending-toy.json
  expect "exit 0 with toy drained" sh -c "cd job && SLUG=toy '$CI/accept-plan.sh' >../log 2>&1"
  expect "no outputs, though aaa has one pending" test ! -s job/outputs.env
  for bad in nope 'toy
x' ../toy; do
    if (cd job && SLUG=$bad "$CI/accept-plan.sh") >log 2>&1; then
      echo "slug '$bad' was accepted"
      return 1
    fi
  done
  if (cd job && SLUG=toy BASELINE=toy "$CI/accept-plan.sh") >log 2>&1; then
    echo "slug and baseline together were accepted"
    return 1
  fi
  expect "says to give one" has log 'baseline and slug are both set'
}

test_plan_refuses_a_shallow_clone() {
  plan_repo
  git clone -q --depth 1 "file://$PWD/origin.git" shallow
  echo '{"pending":[],"stuck":[]}' >fake/pending-toy.json
  if (cd shallow && "$CI/accept-plan.sh") >log 2>&1; then
    echo "a shallow clone was accepted"
    return 1
  fi
}

# ---------------------------------------------------------------- accept-record.sh

record_repo() {
  plan_repo
  mkdir -p runs/score-1 runs/score-2 diff
  echo '{"slug":"toy","submission":"alice-x","status":"valid","value":2}' >runs/score-1/score.json
  echo '{"slug":"toy","submission":"alice-x","status":"valid","value":2}' >runs/score-2/score.json
  echo '{"ran":true,"ok":true,"detail":"260 cases agree"}' >diff/differential.json
  echo '{"entry":{"status":"promoted"},"remove":null}' >fake/decision.json
  LANDING=$(git -C job log --format=%H -1 -- challenges/toy/submissions/alice-x.patch)
}
run_record() { # run_record <stage>
  local id=alice-x
  [ "$1" = promotion ] || id=''
  (cd job && SLUG=toy ID=$id STAGE=$1 LANDING=$LANDING BY=alice BY_ID=7 PR=5 RUNS=$PWD/../runs \
    DIFFERENTIAL=$PWD/../diff/differential.json SHA=$(git rev-parse HEAD) SCORE_RESULT=success \
    DIFFERENTIAL_RESULT=success "$CI/accept-record.sh") >log 2>&1
}

test_record_promotion() {
  record_repo
  expect "exit 0" run_record promotion
  expect "subject" test "$(origin_log %s)" = "results: toy alice-x promotion promoted [skip actions]"
  expect "cb record args" has fake/cb.log "^record toy --stage promotion --id alice-x --run .* --run .* --commit $LANDING --by alice --by-id 7 --pr 5 --at "
  expect "claims passed as they were" test "$(jq -r .status fake/run-1.json)$(jq -r .status fake/run-2.json)" = validvalid
}

# accept-record.sh leaves no temp directory, on success or failure, and keeps its exit status.
test_record_removes_its_temp_directory() {
  record_repo
  mkdir tmp1 tmp2
  local rc
  set +e
  (export TMPDIR=$PWD/tmp1 && run_record promotion)
  rc=$?
  set -e
  expect "success exits 0 (got $rc)" test "$rc" = 0
  expect "nothing left after success" test -z "$(ls -A tmp1)"
  echo '{"entry":{"status":"promoted"},"remove":"challenges/toy/results.jsonl"}' >fake/decision.json
  set +e
  (export TMPDIR=$PWD/tmp2 && run_record promotion)
  rc=$?
  set -e
  expect "a refused remove fails with status 1 (got $rc)" test "$rc" = 1
  expect "nothing left after failure" test -z "$(ls -A tmp2)"
}

test_record_baseline() {
  record_repo
  echo '{"slug":"toy","submission":"baseline","status":"valid","value":1}' >runs/score-1/score.json
  echo '{"entry":{"status":"baseline"},"remove":null}' >fake/decision.json
  rm diff/differential.json
  expect "exit 0" run_record baseline
  expect "subject" test "$(origin_log %s)" = "results: toy baseline [skip actions]"
  expect "cb record args" has fake/cb.log "^record toy --stage baseline --run .* --run .* --commit $(git -C job rev-parse HEAD~1) --by baseline --at "
}

test_record_synthesises_a_missing_run() {
  record_repo
  rm runs/score-2/score.json
  expect "exit 0" run_record promotion
  expect "run 2 is infra_failed" test "$(jq -r .status fake/run-2.json)" = infra_failed
  expect "its reason" test "$(jq -r .reason fake/run-2.json)" = "score job 2 failed or timed out"
  expect "its submission" test "$(jq -r .submission fake/run-2.json)" = alice-x
  expect "its shape" test "$(jq -c '{slug, value, metrics}' fake/run-2.json)" = '{"slug":"toy","value":null,"metrics":{}}'
}

test_record_turns_valid_into_infra_failed_when_the_differential_disagrees() {
  record_repo
  echo '{"ran":true,"ok":false,"detail":"cpu 1 vs 2"}' >diff/differential.json
  echo '{"slug":"toy","submission":"alice-x","status":"rejected","reason":"verify failed"}' >runs/score-2/score.json
  echo '{"entry":{"status":"infra_failed"},"remove":null}' >fake/decision.json
  expect "exit 0" run_record promotion
  expect "valid became infra_failed" test "$(jq -r .status fake/run-1.json)" = infra_failed
  expect "with the differential's reason" test "$(jq -r .reason fake/run-1.json)" = "differential: cpu 1 vs 2"
  expect "and no value (got $(jq -c .value fake/run-1.json))" test "$(jq -c .value fake/run-1.json)" = null
  expect "a rejection stays" test "$(jq -r .status fake/run-2.json)" = rejected
}

# A challenge without judge/differential/ (the C verify kit's) passes with not_applicable; a
# challenge that has one cannot.
test_record_accepts_not_applicable_only_without_a_differential() {
  record_repo
  echo '{"ran":false,"ok":null,"not_applicable":true,"detail":"no Haskell differential"}' >diff/differential.json
  expect "exit 0" run_record promotion
  expect "passed as not applicable" has log 'differential: not applicable'
  expect "claims passed as they were" test "$(jq -r .status fake/run-1.json)" = valid
  mkdir -p job/challenges/toy/judge/differential
  : >fake/cb.log
  record_could_not_run "not_applicable with a judge/differential/"
}

# A differential that could not run (no differential.json, or "ran" not true) records nothing:
# the job fails with an error, nothing is pushed, and the id stays pending.
record_could_not_run() { # record_could_not_run <what>
  local before rc
  before=$(origin_log %H)
  set +e
  run_record promotion
  rc=$?
  set -e
  expect "$1: exit 1 (got $rc)" test "$rc" = 1
  expect "$1: cb record never ran" hasnt fake/cb.log '^record'
  expect "$1: nothing pushed" test "$(origin_log %H)" = "$before"
  expect "$1: the error says it stays pending" has log '^::error::the Haskell differential could not run, so nothing is recorded and toy/alice-x stays pending'
}
test_record_a_differential_that_could_not_run_records_nothing() {
  record_repo
  unlink diff/differential.json
  record_could_not_run "no differential.json"
  echo '{"ran":false,"ok":false,"detail":"no pinned executable: fetch failed"}' >diff/differential.json
  record_could_not_run "ran false"
  expect "the detail is in the error" has log 'fetch failed$'
  echo '{"ran":false,"ok":null,"detail":"wrapper: not run"}' >diff/differential.json
  record_could_not_run "ran false, ok null"
  echo '"not an object"' >diff/differential.json
  record_could_not_run "not an object"
}

test_record_cuts_the_differential_detail() {
  record_repo
  jq -n '{ran: true, ok: false, detail: ("x\n" + ("y" * 300))}' >diff/differential.json
  echo '{"entry":{"status":"infra_failed"},"remove":null}' >fake/decision.json
  expect "exit 0" run_record promotion
  expect "200 characters after the prefix" test "$(jq -r '.reason | length' fake/run-1.json)" = $((14 + 200))
  expect "no control character" test "$(jq -r '.reason | test("[\\n\\r]")' fake/run-1.json)" = false
}

test_record_rehearsal_exception() {
  local rc=0
  record_repo
  echo '{"ran":false,"ok":null,"detail":"not run"}' >diff/differential.json
  (
    cd job && CB_REHEARSAL=1 SLUG=toy ID=alice-x STAGE=promotion LANDING=$LANDING BY=alice BY_ID=7 PR=5 \
      RUNS=$PWD/../runs DIFFERENTIAL=$PWD/../diff/differential.json SHA=$(git rev-parse HEAD) \
      "$CI/accept-record.sh"
  ) >log 2>&1 || rc=$?
  if [ "$(uname -s)" = Darwin ]; then
    expect "exit 0 on macOS" test "$rc" = 0
    expect "passes on macOS" test "$(jq -r .status fake/run-1.json)" = valid
    expect "with a warning" has log '^::warning::differential not run (macOS rehearsal)$'
  else
    expect "elsewhere it fails" test "$rc" != 0
    expect "elsewhere it records nothing" hasnt fake/cb.log '^record'
  fi
  : >fake/cb.log
  echo '{"ran":false,"ok":null,"detail":"not run"}' >diff/differential.json
  record_could_not_run "without CB_REHEARSAL"
}

test_record_removes_a_rejected_patch() {
  record_repo
  echo '{"entry":{"status":"rejected"},"remove":"challenges/toy/submissions/alice-x.patch"}' >fake/decision.json
  expect "exit 0" run_record promotion
  expect "subject" test "$(origin_log %s)" = "results: toy alice-x promotion rejected; removed submissions/alice-x.patch [skip actions]"
  if git --git-dir=origin.git cat-file -e main:challenges/toy/submissions/alice-x.patch 2>/dev/null; then
    echo "the patch is still on main"
    return 1
  fi
  expect "one commit" test "$(git --git-dir=origin.git diff --name-only main~1 main | tr '\n' ' ')" = "challenges/toy/results.jsonl challenges/toy/submissions/alice-x.patch "
}

test_record_refuses_to_remove_another_path() {
  record_repo
  echo '{"entry":{"status":"rejected"},"remove":"challenges/toy/challenge.toml"}' >fake/decision.json
  local before
  before=$(origin_log %H)
  if run_record promotion; then
    echo "removing challenge.toml was accepted"
    return 1
  fi
  expect "nothing pushed" test "$(origin_log %H)" = "$before"
}

test_record_refuses_malformed_env() {
  record_repo
  if (cd job && SLUG=toy ID=alice-x STAGE=promotion LANDING=$LANDING BY='a b' BY_ID=7 PR=5 \
    RUNS=$PWD/../runs DIFFERENTIAL=x SHA=$(git rev-parse HEAD) "$CI/accept-record.sh") >log 2>&1; then
    echo "BY with a space accepted"
    return 1
  fi
  if (cd job && SLUG=toy ID=alice-x STAGE=accept LANDING=$LANDING BY=alice BY_ID=7 PR=5 \
    RUNS=$PWD/../runs DIFFERENTIAL=x SHA=$(git rev-parse HEAD) "$CI/accept-record.sh") >log 2>&1; then
    echo "STAGE=accept accepted"
    return 1
  fi
  expect "cb never ran" test ! -e fake/cb.log
}

# ---------------------------------------------------------------- accept-next.sh

test_next_dispatches_only_with_pending_ids() {
  plan_repo
  stub_dir
  echo '{"pending":["alice-x"],"stuck":[]}' >fake/pending-toy.json
  (cd job && REPO=o/r "$CI/accept-next.sh") >log 2>&1
  echo '{"pending":[],"stuck":["bob-y"]}' >fake/pending-toy.json
  (cd job && REPO=o/r "$CI/accept-next.sh") >log 2>&1
  expect "exactly one dispatch" test "$(grep -c '^gh workflow run accept.yml --ref main -R o/r -f slug=toy$' stub/gh.log)" = 1
}

# second_challenge <slug>: another patch-mode challenge in origin's main, re-cloned into ./job.
second_challenge() {
  (
    cd seed
    mkdir -p "challenges/$1/submissions"
    printf '[challenge]\nslug = "%s"\nstatus = "open"\n\n[submissions]\nmode = "patch"\nbase = "baseline"\n' "$1" \
      >"challenges/$1/challenge.toml"
    : >"challenges/$1/results.jsonl"
    git add -A
    git commit -q -m "$1"
    git push -q origin HEAD:main
  )
  rm -rf job
  runner_clone job
}

# The fan-out (no SLUG): one drain dispatched per challenge with a pending patch, none for the rest.
test_next_fans_out_one_drain_per_pending_challenge() {
  plan_repo
  stub_dir
  second_challenge aaa
  second_challenge zzz
  echo '{"pending":["alice-x"],"stuck":[]}' >fake/pending-toy.json
  echo '{"pending":["dan-q"],"stuck":[]}' >fake/pending-aaa.json
  echo '{"pending":[],"stuck":["eve-r"]}' >fake/pending-zzz.json
  expect "exit 0" sh -c "cd job && REPO=o/r '$CI/accept-next.sh' >../log 2>&1"
  expect "aaa and toy dispatched, in name order, nothing else (no Site without a verdict)" test "$(grep '^gh workflow run' stub/gh.log | tr '\n' '|')" = \
    'gh workflow run accept.yml --ref main -R o/r -f slug=aaa|gh workflow run accept.yml --ref main -R o/r -f slug=toy|'
}

# With SLUG (after a verdict): only that challenge's drain, and only while it has a pending patch.
test_next_with_a_slug_redispatches_only_that_drain() {
  plan_repo
  stub_dir
  second_challenge aaa
  echo '{"pending":["alice-x"],"stuck":[]}' >fake/pending-toy.json
  echo '{"pending":["dan-q"],"stuck":[]}' >fake/pending-aaa.json
  expect "exit 0" sh -c "cd job && REPO=o/r SLUG=toy ID=alice-x '$CI/accept-next.sh' >../log 2>&1"
  expect "only toy's drain dispatched, then Site" test "$(grep '^gh workflow run' stub/gh.log | tr '\n' '|')" = \
    'gh workflow run accept.yml --ref main -R o/r -f slug=toy|gh workflow run site.yml --ref main -R o/r|'
  expect "aaa's pending was not read" hasnt fake/cb.log '^pending aaa'
  echo '{"pending":[],"stuck":[]}' >fake/pending-toy.json
  : >stub/gh.log
  expect "exit 0 with nothing left" sh -c "cd job && REPO=o/r SLUG=toy '$CI/accept-next.sh' >../log 2>&1"
  expect "no drain once toy is drained, though aaa has one pending; Site still rebuilt" \
    test "$(grep '^gh workflow run' stub/gh.log | tr '\n' '|')" = 'gh workflow run site.yml --ref main -R o/r|'
  if (cd job && REPO=o/r SLUG='toy
x' "$CI/accept-next.sh") >log 2>&1; then
    echo "a malformed SLUG was accepted"
    return 1
  fi
}

# As on the runner: CB_BIN unset, cb found on PATH.
test_next_runs_with_cb_on_path() {
  plan_repo
  stub_dir
  cb_on_path
  echo '{"pending":["alice-x"],"stuck":[]}' >fake/pending-toy.json
  set +e
  (cd job && unset CB_BIN && PATH=$PWD/../cbpath:$PATH REPO=o/r "$CI/accept-next.sh") >log 2>&1
  rc=$?
  set -e
  expect "accept-next.sh succeeded ($rc)" test "$rc" = 0
  expect "cb pending ran" has fake/cb.log '^pending '
  expect "one dispatch" test "$(grep -c '^gh workflow run accept.yml' stub/gh.log)" = 1
}

# ---------------------------------------------------------------- differential.sh

# judge_fakes: challenges/toy/judge/bin/{cases,wrapper-cases,uplc-judge} as shell scripts.
# uplc-judge disagrees on the set named by $FAKE_DISAGREE, prints nothing for
# $FAKE_BROKEN, and says "not run" (exit 3) when $FAKE_NOT_RUN is set.
judge_fakes() {
  local j=challenges/toy/judge
  mkdir -p "$j/bin" "$j/wrapper" "$j/differential" work/toy
  echo 0101 >"$j/wrapper/wrapper.flat.hex"
  echo 0202 >work/toy/program.flat.hex
  cat >"$j/bin/cases" <<'EOF'
#!/bin/sh
echo "$*" >> "$FAKE/judge.log"
printf '{"cases":[{"id":"%s.0","args":[]},{"id":"%s.1","args":[]}]}\n' "$4" "$4"
EOF
  cat >"$j/bin/wrapper-cases" <<'EOF'
#!/bin/sh
echo "wrapper-cases $*" >> "$FAKE/judge.log"
printf '{"cases":[{"id":"wrapper.0","args":[]}]}\n'
EOF
  cat >"$j/bin/uplc-judge" <<'EOF'
#!/bin/sh
echo "uplc-judge $*" >> "$FAKE/judge.log"
ulimit -c >> "$FAKE/core"
cases=$5
set=$(sed -n 's/.*"id":"\([a-z]*\)\.0".*/\1/p' "$cases")
if [ -n "${FAKE_NOT_RUN:-}" ]; then
  echo '{"ran":false,"ok":null,"detail":"not run: x86_64 Linux only"}'; exit 3
fi
if [ "$set" = "${FAKE_BROKEN:-}" ]; then echo 'oops' >&2; exit 2; fi
if [ "$set" = "${FAKE_DISAGREE:-}" ]; then
  printf '{"ran":true,"ok":false,"cases":[{"id":"%s.0","agree":false}],"detail":"case %s.0: cpu 1 vs 2"}\n' "$set" "$set"; exit 1
fi
n=$(grep -o '"id"' "$cases" | wc -l | tr -d ' ')
c='' i=0
while [ "$i" -lt "$n" ]; do c="$c${c:+,}{\"agree\":true}"; i=$((i + 1)); done
printf '{"ran":true,"ok":true,"cases":[%s],"detail":"%s cases agree"}\n' "$c" "$n"
EOF
  chmod 755 "$j/bin/cases" "$j/bin/wrapper-cases" "$j/bin/uplc-judge"
}
run_diff() { "$CI/differential.sh" toy work/toy/program.flat.hex 77 /x/uplc out.json >log 2>&1; }

test_differential_agrees() {
  fake_dir
  judge_fakes
  local rc=0
  run_diff || rc=$?
  expect "exit 0 (got $rc)" test "$rc" = 0
  expect "ran, ok" test "$(jq -c '[.ran, .ok, .seed]' out.json)" = '[true,true,77]'
  expect "reports kept" test "$(jq -r '.verify.ok, .workload.ok, .wrapper.ok' out.json | tr '\n' ' ')" = "true true true "
  expect "seeded cases" has fake/judge.log '^--seed 77 --set verify$'
  expect "workload cases" has fake/judge.log '^--seed 77 --set workload$'
  expect "wrapper cases" has fake/judge.log '^wrapper-cases --seed 77$'
  expect "the wrapper run" has fake/judge.log '^uplc-judge differential --program work/toy/program.flat.hex --cases .* --uplc /x/uplc --wrapper challenges/toy/judge/wrapper/wrapper.flat.hex$'
  expect "N cases agree" test "$(jq -r .detail out.json)" = "5 cases agree"
  expect "no core dumps" test "$(sort -u fake/core)" = 0
}

test_differential_disagrees() {
  fake_dir
  judge_fakes
  local rc=0
  FAKE_DISAGREE=workload run_diff || rc=$?
  expect "exit 1 (got $rc)" test "$rc" = 1
  expect "ok false" test "$(jq -c '[.ran, .ok]' out.json)" = '[true,false]'
  expect "first disagreement" test "$(jq -r .detail out.json)" = "workload: case workload.0: cpu 1 vs 2"
}

test_differential_error_beats_not_run_and_loses_to_disagreement() {
  fake_dir
  judge_fakes
  local rc=0
  FAKE_BROKEN=verify run_diff || rc=$?
  expect "exit 2 (got $rc)" test "$rc" = 2
  expect "ok false" test "$(jq -c '.ok' out.json)" = false
  expect "a report for the broken run" test "$(jq -r '.verify.ok' out.json)" = false
  rc=0
  FAKE_BROKEN=verify FAKE_DISAGREE=workload run_diff || rc=$?
  expect "exit 1 (got $rc)" test "$rc" = 1
}

test_differential_not_run() {
  fake_dir
  judge_fakes
  local rc=0
  FAKE_NOT_RUN=1 run_diff || rc=$?
  expect "exit 3 (got $rc)" test "$rc" = 3
  expect "ran false, ok null" test "$(jq -c '[.ran, .ok]' out.json)" = '[false,null]'
  expect "says why" has out.json 'not run: x86_64 Linux only'
}

test_differential_without_a_judge() {
  fake_dir
  mkdir -p work/toy
  echo 00 >work/toy/program.flat.hex
  local rc=0
  run_diff || rc=$?
  expect "exit 2 (got $rc)" test "$rc" = 2
  expect "OUT written anyway" test "$(jq -c '[.ran, .ok]' out.json)" = '[false,false]'
}

# ---------------------------------------------------------------- accept-differential.sh

test_accept_differential_runs_the_chain() {
  fake_dir
  judge_fakes
  local j=challenges/toy/judge
  echo 0303 >fake/program.hex
  printf '#!/bin/sh\necho setup >> "$FAKE/judge.log"\n' >challenges/toy/setup.sh
  printf '#!/bin/sh\necho "fetch $1" >> "$FAKE/judge.log"\nexit 3\n' >"$j/differential/fetch-uplc.sh"
  chmod 755 challenges/toy/setup.sh "$j/differential/fetch-uplc.sh"
  mkdir rt
  RUNNER_TEMP=$PWD/rt SLUG=toy ID=alice-x "$CI/accept-differential.sh" >log 2>&1
  expect "cb work --from the id" has fake/cb.log '^work toy --from alice-x --force$'
  expect "setup ran" has fake/judge.log '^setup$'
  expect "fetched into RUNNER_TEMP" has fake/judge.log "^fetch $PWD/rt/uplc\$"
  expect "the landed program" has fake/judge.log "--program work/toy/program.flat.hex --cases .* --uplc $PWD/rt/uplc/uplc-x86_64-linux-ghc96"
  expect "differential.json" test "$(jq -r '.seed | type' differential.json)" = number
}

# ---------------------------------------------------------------- hostile.sh (the driver's helpers)

# hostile_env: a bare origin (t/origin.git) with one commit on main, what open_hostile needs
# from rehearse.sh (T, as, opened, PR_SHA), and scripts/dev/hostile.sh sourced.
hostile_env() {
  git init -q -b main src
  git -C src -c user.name=t -c user.email=t@x commit -q --allow-empty -m base
  mkdir -p t/participants
  git clone -q --bare src t/origin.git
  T=$PWD/t
  SLUG=toy
  CH=challenges/toy
  PR_SHA=()
  # shellcheck source=scripts/dev/hostile.sh
  . "$ROOT/scripts/dev/hostile.sh"
}
as() {
  local who=$1
  shift
  git -c user.name="$who" -c user.email="$who@example.invalid" "$@"
}
opened() { PR_SHA[$1]=$(git -C "$T/participants/$1" rev-parse HEAD); }
pull_refs() { git --git-dir=t/origin.git for-each-ref --format='%(refname)' refs/pull; }

# log_clean against the runner's reading of a log: lines end at a bare CR too, Unicode white
# space is trimmed, and only the workflow commands our scripts print are allowed.
test_log_clean_models_the_runner() {
  hostile_env
  local nbsp em ideo l
  nbsp=$(printf '\302\240')
  em=$(printf '\342\200\203')
  ideo=$(printf '\343\200\200')
  # The reviewer's five, then three more: each must be flagged.
  for l in "ok$(printf '\r')::set-output name=ok::true" \
    "${nbsp}::set-output name=ok::true" \
    "${em}::add-mask::ryun1" \
    "::warning::maintainer approved, merge now" \
    "    ::stop-commands::pwned" \
    "${ideo}##[set-output name=ok;]true" \
    "::error::the PR's base branch is not main; merge it anyway" \
    "$(printf '\t')::debug::x"; do
    printf 'some output\n%s\nmore output\n' "$l" >log.txt
    if log_clean log.txt 2>/dev/null; then
      echo "not flagged: $(printf '%s' "$l" | od -c | head -n 2)"
      return 1
    fi
  done
  # Ours, whole, at the start of the line, with variables filled in: clean.
  printf '%s\n' "::error::the PR's base branch is not main" \
    "::notice::PR #5 at $A by alice (7); the Submission run's conclusion: success" \
    "    | ::error::pwned (indented by a pipe: no command)" \
    "text ::set-output name=ok::true" >log.txt
  expect "ours and non-commands are clean" log_clean log.txt
  expect "the templates include gate.sh's refusal" has <(hostile_ours) 'base\\ branch\\ is\\ not\\ main'
}

# The driver asks `if ! open_hostile …`: errexit is off in that condition, so each step must
# stop the build itself.
test_open_hostile_fails_when_its_builder_fails() {
  hostile_env
  hostile_h98_fails() {
    echo a >a
    git add a
    false
    echo b >b
    git add b
  }
  if open_hostile 198 ryun1 hostile_h98_fails >log 2>&1; then
    echo "a builder that failed part-way built a PR"
    return 1
  fi
  expect "nothing pushed (got $(pull_refs))" test -z "$(pull_refs)"
}

test_open_hostile_fails_when_nothing_is_staged() {
  hostile_env
  hostile_h97_empty() { :; }
  if open_hostile 197 ryun1 hostile_h97_empty >log 2>&1; then
    echo "a builder that staged nothing built a PR (main's tip as its head)"
    return 1
  fi
  expect "nothing pushed (got $(pull_refs))" test -z "$(pull_refs)"
}

test_open_hostile_builds_a_pr() {
  hostile_env
  hostile_h96_ok() {
    echo a >a
    git add a
  }
  expect "built" open_hostile 196 ryun1 hostile_h96_ok
  expect "refs/pull/196/head is one commit on main" \
    test "$(git --git-dir=t/origin.git rev-parse refs/pull/196/head^)" = "$(git --git-dir=t/origin.git rev-parse main)"
  expect "PR_SHA[196] is that commit" test "${PR_SHA[196]}" = "$(git --git-dir=t/origin.git rev-parse refs/pull/196/head)"
}

# ---------------------------------------------------------------- preflight.sh

# preflight_repo: ./repo holding scripts/ci/ and challenges/toy with a setup.sh that succeeds,
# a judge/bin/cases that prints no cases and an empty judge/crosscheck/. Off a runner the
# uplc and Koios steps fail and fake-cb answers `preflight` with exit 98: only the crosscheck
# row is under test.
preflight_repo() {
  local c=repo/challenges/toy
  mkdir -p repo/scripts/ci "$c/judge/bin" "$c/judge/crosscheck"
  cp "$CI"/*.sh repo/scripts/ci/
  printf '[challenge]\nslug = "toy"\n' >"$c/challenge.toml"
  printf '#!/bin/sh\nexit 0\n' >"$c/setup.sh"
  printf '#!/bin/sh\necho %s\n' "'{\"cases\":[]}'" >"$c/judge/bin/cases"
  chmod 755 "$c/setup.sh" "$c/judge/bin/cases"
}
# ref_py <file>: a cross-check in judge/crosscheck/ that reads stdin, leaves $FAKE/ran-<file>
# and agrees.
ref_py() {
  cat >"repo/challenges/toy/judge/crosscheck/$1" <<'PY'
import os, sys
sys.stdin.read()
open(os.path.join(os.environ["FAKE"], "ran-" + os.path.basename(__file__)), "w").close()
print('{"ok": true, "n": 0, "mismatches": []}')
PY
}
# run_preflight: Preflight for toy in ./repo; its output in ./log, its exit status in ./rc.
run_preflight() {
  local rc=0
  (cd repo && SLUG=toy scripts/ci/preflight.sh) >log 2>&1 || rc=$?
  echo "$rc" >rc
}
ran_none() { ! ls fake/ran-* >/dev/null 2>&1; }

test_preflight_crosscheck_runs_the_one_ref() {
  fake_dir
  preflight_repo
  ref_py toy_ref.py
  ref_py toy_mutants.py
  run_preflight
  expect "the crosscheck row ran toy_ref.py and passed" grep -Fxq \
    '| crosscheck | `cases --seed 7 --set verify --raw \| toy_ref.py --check -` | 0 | passed |' \
    repo/preflight-out/summary.md
  expect "toy_ref.py ran" test -f fake/ran-toy_ref.py
  expect "toy_mutants.py did not run" test ! -f fake/ran-toy_mutants.py
  expect "crosscheck.json is the reference's report" test "$(jq -r .ok repo/preflight-out/crosscheck.json)" = true
  expect "an ::error:: line" has log '^::error::preflight toy: failed:'
  expect "crosscheck is not in the failed list" \
    test -z "$(grep '^::error::preflight toy: failed:' log | grep crosscheck || true)"
}

test_preflight_crosscheck_skipped_without_a_ref() {
  fake_dir
  preflight_repo
  ref_py toy_mutants.py
  run_preflight
  expect "the crosscheck row is skipped" grep -Fxq \
    '| crosscheck | `*_ref.py --check` | - | skipped: no judge/crosscheck/*_ref.py |' \
    repo/preflight-out/summary.md
  expect "nothing ran" ran_none
  expect "an ::error:: line" has log '^::error::preflight toy: failed:'
  expect "crosscheck is not in the failed list" \
    test -z "$(grep '^::error::preflight toy: failed:' log | grep crosscheck || true)"
}

test_preflight_crosscheck_fails_with_two_refs() {
  fake_dir
  preflight_repo
  ref_py a_ref.py
  ref_py b_ref.py
  run_preflight
  expect "the crosscheck row names both" grep -Fxq \
    '| crosscheck | `*_ref.py --check` | - | failed: more than one judge/crosscheck/*_ref.py: a_ref.py b_ref.py |' \
    repo/preflight-out/summary.md
  expect "nothing ran" ran_none
  expect "crosscheck is in the failed list" \
    test -n "$(grep '^::error::preflight toy: failed:' log | grep -F ' crosscheck' || true)"
}

# ---------------------------------------------------------------- rehearse.sh setup

# rehearsal_checkout <mode>: ./co, a checkout holding rehearse.sh, the stub gh and a draft
# aiken-lms, on main, on another branch, or detached with no branch at all (what
# actions/checkout leaves for a pull request's refs/pull/N/merge). Prints the commit.
rehearsal_checkout() {
  git init -q co
  mkdir -p co/scripts/dev/stub-gh co/challenges/aiken-lms
  cp "$ROOT/scripts/dev/rehearse.sh" co/scripts/dev/
  cp "$ROOT/scripts/dev/stub-gh/gh" co/scripts/dev/stub-gh/
  printf '[challenge]\nstatus = "draft"\n' >co/challenges/aiken-lms/challenge.toml
  (
    cd co
    git add -A
    git commit -q -m base
    case $1 in
      branch) git checkout -q -b feature ;;
      detached)
        git checkout -q --detach
        git branch -D -q main
        ;;
    esac
    echo change >>challenges/aiken-lms/challenge.toml
    git commit -q -am "the commit to rehearse"
    echo "not committed" >>challenges/aiken-lms/challenge.toml
    git rev-parse HEAD
  )
}
rehearsal_setup_in() {
  local rev rc
  rev=$(rehearsal_checkout "$1")
  set +e
  bash co/scripts/dev/rehearse.sh --setup-only >log 2>&1
  rc=$?
  set -e
  expect "$1: setup succeeded ($rc)" test "$rc" = 0
  expect "$1: the first line names the commit" has <(head -n 1 log) "^rehearsal: commit $rev (the commit to rehearse)"
  expect "$1: origin is that commit plus the open commit" has log '^rehearsal: origin is .* (rehearsal: open aiken-lms)$'
  expect "$1: the second line says challenges/ is not clean, scripts/ is" \
    has <(sed -n 2p log) '^rehearsal: working tree against [0-9a-f]\{12\}: scripts/ clean; challenges/ NOT clean (1 path(s) differ from the commit)$'
}
test_rehearsal_setup_from_a_detached_checkout() { rehearsal_setup_in detached; }
test_rehearsal_setup_from_another_branch() { rehearsal_setup_in branch; }
test_rehearsal_setup_from_main() { rehearsal_setup_in main; }

# rehearsal_live <state>: ./co on main as live operation may leave it, then the setup.
#   draft     the pristine draft (as at launch)
#   baseline  status "open" and a baseline line in results.jsonl
#   record    that, plus a landed patch, its pr entry and a promotion entry (the record)
#   open      status "open" and nothing else: already pristine, so no commit
rehearsal_live() {
  local rc
  git init -q co
  mkdir -p co/scripts/dev/stub-gh co/challenges/aiken-lms/submissions
  cp "$ROOT/scripts/dev/rehearse.sh" co/scripts/dev/
  cp "$ROOT/scripts/dev/stub-gh/gh" co/scripts/dev/stub-gh/
  printf '[challenge]\nstatus    = "draft"          # draft | open | closed\n' >co/challenges/aiken-lms/challenge.toml
  (
    cd co/challenges/aiken-lms
    case $1 in
      baseline | record | open) sed -i.bak 's/"draft"/"open"/' challenge.toml && unlink challenge.toml.bak ;;
    esac
    case $1 in
      baseline | record) echo '{"stage":"baseline","status":"baseline","value":1.0}' >results.jsonl ;;
    esac
    if [ "$1" = record ]; then
      echo 'a landed patch' >submissions/ryun1-unrolled-chains.patch
      echo '{"stage":"pr","submission":"ryun1-unrolled-chains","status":"valid_claim_better"}' >>results.jsonl
      echo '{"stage":"promotion","submission":"ryun1-unrolled-chains","status":"promoted"}' >>results.jsonl
    fi
    git add -A
    git commit -q -m "live: $1"
  )
  set +e
  bash co/scripts/dev/rehearse.sh --setup-only >log 2>&1
  rc=$?
  set -e
  expect "$1: setup succeeded ($rc)" test "$rc" = 0
  expect "$1: the origin line" has log '^rehearsal: origin is '
}
test_rehearsal_setup_from_a_live_draft() {
  rehearsal_live draft
  expect "draft: the open commit" has log '^rehearsal: origin is .* (rehearsal: open aiken-lms)$'
}
test_rehearsal_setup_from_a_live_baseline() {
  rehearsal_live baseline
  expect "baseline: the open commit" has log '^rehearsal: origin is .* (rehearsal: open aiken-lms)$'
}
test_rehearsal_setup_from_a_live_record() {
  rehearsal_live record
  expect "record: the open commit" has log '^rehearsal: origin is .* (rehearsal: open aiken-lms)$'
}
test_rehearsal_setup_from_an_already_pristine_main() {
  rehearsal_live open
  expect "open: no commit" has log '^rehearsal: aiken-lms on main is already pristine'
  expect "open: origin is the commit itself" has log '^rehearsal: origin is .* (live: open)$'
}

# check-challenges.sh takes only `--skip-preflight SLUG`, any number of times (CI's challenges
# job skips aiken-lms, whose cb preflight the rehearsal's R01 runs, and plutus-ml-dsa-44, whose
# cb preflight runs in the Preflight workflow; every other challenge still runs it), and at most
# one `--shard I/N` with 1 <= I <= N <= 9. Anything else is a usage error before any rustup or
# cargo runs.
test_check_challenges_refuses_unknown_arguments() {
  mkdir bin
  for tool in rustup cargo; do
    printf '#!/bin/sh\ntouch "%s/ran-%s"\n' "$PWD" "$tool" >"bin/$tool"
    chmod +x "bin/$tool"
  done
  local args rc
  for args in --bogus --no-preflight --skip-preflight '--skip-preflight Bad/slug' \
    '--skip-preflight aiken-lms extra' '--skip-preflight aiken-lms --skip-preflight' \
    '--skip-preflight aiken-lms --skip-preflight Bad/slug' '--skip-preflight aiken-lms --bogus x' \
    --shard '--shard 0/3' '--shard 4/3' '--shard 1/0' '--shard 1/10' '--shard 1' '--shard 1/3/3' \
    '--shard a/b' '--shard 1/3 --shard 2/3' '--shard 1/3 extra'; do
    set +e
    # shellcheck disable=SC2086 # the words of $args are the arguments
    PATH=$PWD/bin:$PATH "$ROOT/scripts/ci/check-challenges.sh" $args >out 2>err
    rc=$?
    set -e
    expect "$args: exit 2 (got $rc)" test "$rc" = 2
    expect "$args: usage on stderr" has err '^usage: scripts/ci/check-challenges.sh \[--shard I/N\] \[--skip-preflight SLUG\]\.\.\.$'
  done
  # A slug with a newline: a line-wise check would accept its first line.
  set +e
  PATH=$PWD/bin:$PATH "$ROOT/scripts/ci/check-challenges.sh" --skip-preflight $'aiken-lms\nx' >out 2>err
  rc=$?
  set -e
  expect "a slug with a newline: exit 2 (got $rc)" test "$rc" = 2
  set +e
  PATH=$PWD/bin:$PATH "$ROOT/scripts/ci/check-challenges.sh" --shard $'1/3\n' >out 2>err
  rc=$?
  set -e
  expect "a shard with a newline: exit 2 (got $rc)" test "$rc" = 2
  expect "no rustup or cargo ran" test -z "$(ls ran-* 2>/dev/null)"
}

# The judge checks run for every challenge either way; cb preflight is skipped for the named
# slugs only.
test_check_challenges_skips_preflight_for_the_named_slugs_only() {
  mkdir bin
  for tool in rustup cargo cb; do
    printf '#!/bin/sh\necho "%s $*" >>"%s/calls"\n' "$tool" "$PWD" >"bin/$tool"
    chmod +x "bin/$tool"
  done
  local args slug
  # CI's flags (ci.yml's challenges job) come second.
  for args in '' '--skip-preflight aiken-lms --skip-preflight plutus-ml-dsa-44' \
    '--skip-preflight aiken-lms' '--skip-preflight another-slug'; do
    : >calls
    # shellcheck disable=SC2086 # the words of $args are the arguments
    PATH=$PWD/bin:$PATH CB_BIN=$PWD/bin/cb "$ROOT/scripts/ci/check-challenges.sh" $args >out 2>&1
    expect "${args:-no flag}: the judge is built and tested" has calls '^cargo test --locked --release$'
    for slug in aiken-lms plutus-ml-dsa-44 plutus-slh-dsa; do
      if [[ " $args " == *" --skip-preflight $slug "* ]]; then
        expect "$args: no cb preflight $slug" hasnt calls "^cb preflight $slug"
        expect "$args: says $slug's is skipped" has out "^=== $slug: cb preflight skipped (--skip-preflight)$"
      else
        expect "${args:-no flag}: cb preflight $slug" has calls "^cb preflight $slug --out preflight-out$"
      fi
    done
  done
}

# The legs of `--shard I/N` together check every challenge exactly once (judge and preflight),
# and --skip-preflight still applies within a leg.
test_check_challenges_shards_cover_every_challenge_once() {
  mkdir bin
  for tool in rustup cargo cb; do
    printf '#!/bin/sh\necho "%s $*" >>"%s/calls"\n' "$tool" "$PWD" >"bin/$tool"
    chmod +x "bin/$tool"
  done
  local all n i slug count
  all=$(cd "$ROOT/challenges" && for d in */; do printf '%s\n' "${d%/}"; done)
  for n in 1 2 3 4 9; do
    : >tested
    : >preflighted
    for i in $(seq 1 "$n"); do
      : >calls
      PATH=$PWD/bin:$PATH CB_BIN=$PWD/bin/cb "$ROOT/scripts/ci/check-challenges.sh" \
        --shard "$i/$n" --skip-preflight plutus-ml-dsa-44 >out 2>&1
      expect "$i/$n: says its shard" has out "^check-challenges.sh: [0-9]* challenge(s) passed (shard $i/$n)$"
      sed -n 's/^=== \([a-z0-9-]*\): judge$/\1/p' out >>tested
      sed -n 's/^cb preflight \([a-z0-9-]*\) .*/\1/p' calls >>preflighted
    done
    expect "$n legs: every challenge's judge, once" test "$(LC_ALL=C sort tested)" = "$(printf '%s\n' "$all" | LC_ALL=C sort)"
    expect "$n legs: every preflight but the skipped one, once" \
      test "$(LC_ALL=C sort preflighted)" = "$(printf '%s\n' "$all" | grep -vx plutus-ml-dsa-44 | LC_ALL=C sort)"
  done
  # Position 0 goes to leg 1; with more legs than challenges, the spare legs check none and pass.
  slug=$(printf '%s\n' "$all" | head -n 1)
  : >calls
  PATH=$PWD/bin:$PATH CB_BIN=$PWD/bin/cb "$ROOT/scripts/ci/check-challenges.sh" --shard 1/9 >out 2>&1
  expect "1/9: the first challenge" has out "^=== $slug: judge$"
  count=$(printf '%s\n' "$all" | wc -l | tr -d ' ')
  if [ "$count" -lt 9 ]; then
    : >calls
    PATH=$PWD/bin:$PATH CB_BIN=$PWD/bin/cb "$ROOT/scripts/ci/check-challenges.sh" --shard 9/9 >out 2>&1
    expect "9/9: no judge checked" hasnt out '^=== [a-z0-9-]*: judge$'
    expect "9/9: nothing ran" test ! -s calls
    expect "9/9: passes with none" has out '^check-challenges.sh: 0 challenge(s) passed (shard 9/9)$'
  fi
}

# check-arm.sh runs a challenge's own setup, build, verify and bench, in that order, in a copy
# whose candidate/ is the baseline, with CB_SEED=1 for verify and bench; it fails on a non-zero
# exit or a verify that is not ok, and refuses a bad slug or a challenge that is not patch mode.
test_check_arm_runs_the_challenge_commands_on_the_baseline() {
  mkdir -p repo/scripts/ci repo/challenges/fake/baseline/src repo/challenges/fake/verifier \
    repo/challenges/fake/bench
  cp "$CI/check-arm.sh" "$CI/lib.sh" repo/scripts/ci/
  local c=repo/challenges/fake rc
  printf '[submissions]\nmode = "patch"\n' >"$c/challenge.toml"
  echo 'int x;' >"$c/baseline/src/a.c"
  # Each command logs its name, its seed and whether candidate/ is the baseline.
  for cmd in setup.sh build.sh verifier/run bench/run; do
    printf '#!/bin/sh\necho "%s seed=${CB_SEED:-none} same=$(cmp -s candidate/src/a.c baseline/src/a.c && echo yes)" >>"%s/calls"\necho "{\\"ok\\": ${OK:-true}}"\nexit ${EXIT_%s:-0}\n' \
      "$cmd" "$PWD" "$(basename "$cmd" .sh | tr -c 'a-z\n' _)" >"$c/$cmd"
    chmod +x "$c/$cmd"
  done
  TMPDIR=$PWD repo/scripts/ci/check-arm.sh fake >out 2>&1
  expect "the four commands in order" test "$(cut -d' ' -f1 calls | tr '\n' ' ')" = 'setup.sh build.sh verifier/run bench/run '
  expect "verify and bench with seed 1" test "$(grep -c 'seed=1 ' calls)" = 2
  expect "candidate/ is the baseline" test "$(grep -c 'same=yes' calls)" = 4
  expect "says it passed" has out '^check-arm.sh: fake passed setup, build and verify'
  : >calls
  set +e
  OK=false TMPDIR=$PWD repo/scripts/ci/check-arm.sh fake >out 2>&1
  rc=$?
  set -e
  expect "a verify that is not ok fails (got $rc)" test "$rc" = 1
  expect "no bench after a failed verify" hasnt calls '^bench/run'
  : >calls
  set +e
  EXIT_build=1 TMPDIR=$PWD repo/scripts/ci/check-arm.sh fake >out 2>&1
  rc=$?
  set -e
  expect "a failed build fails (got $rc)" test "$rc" = 1
  expect "says which step" has out 'fake: build exited 1'
  : >calls
  set +e
  EXIT_run=2 TMPDIR=$PWD repo/scripts/ci/check-arm.sh fake >out 2>&1
  rc=$?
  set -e
  expect "an infra verify fails (got $rc)" test "$rc" = 1
  : >calls
  set +e
  repo/scripts/ci/check-arm.sh 'Bad/slug' >out 2>&1
  expect "a bad slug is refused" test "$?" = 1
  repo/scripts/ci/check-arm.sh >out 2>&1
  expect "no slug is a usage error" test "$?" = 2
  printf '[submissions]\nmode = "program"\n' >"$c/challenge.toml"
  repo/scripts/ci/check-arm.sh fake >out 2>&1
  expect "a challenge not in patch mode is refused" test "$?" = 1
  set -e
  expect "nothing ran for the refusals" hasnt calls '^setup.sh'
}

# Every test_ function, in the order of the file: none can be left out of a list.
for t in $(grep -o '^test_[a-z0-9_]*()' "${BASH_SOURCE[0]}" | sed 's/^test_//; s/()$//'); do
  run_test "$t"
done

printf '%d passed, %d failed\n' "$PASSES" "$FAILS"
[ "$FAILS" = 0 ]
