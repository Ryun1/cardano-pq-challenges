#!/usr/bin/env bash
# A local tool (not run in CI; the golden pages of web/test/golden.test.ts are the gate): parity of web/ (the TypeScript site generator) with cb: both build the site from the same
# challenges and the files that web/ owns must be byte-identical.
#
#   scripts/test/web-parity.sh [--repo DIR [--hostile] | --all] [--only GLOB]...
#
# Needs the pinned cb on PATH (scripts/get-cb.sh, then PATH="$PWD/.cb/bin:$PATH") and node.
# Runs `cb feed --root DIR/challenges` into A (with the repo as the working directory, as cb
# runs git there), copies A to B, runs `node web/build.ts` on B, then compares A and B:
#   - the same list of files, and
#   - `diff -r` of the paths web/ owns (web/src/site.ts OWNED, each listed challenge's
#     <slug>/index.html, agent.md and s/), or only the paths matching GLOB (relative to the
#     site, e.g. 'assets/*'; repeatable: a path matching any GLOB is compared).
# Exits 0 only when everything compared is equal; otherwise it prints each differing path and
# the first 40 lines of `diff -u`. --repo defaults to the repository this script is in; web/ is
# always this repository's. --all runs this repository and the hostile, edge and private
# fixtures of scripts/dev/web-fixture.sh. --hostile (which --all gives the hostile fixture)
# also fails when a page of web/'s carries the fixture's markup raw (`<img src=x`,
# `<svg onload`) or no page shows `&lt;/script&gt;`, i.e. the needles did not land escaped.
set -euo pipefail

HERE=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
SELF=$(CDPATH='' cd -- "$HERE/../.." && pwd)
REPO=$SELF
ONLY=()
ALL=0
HOSTILE=0

while [ $# -gt 0 ]; do
  case $1 in
    --repo)
      [ $# -ge 2 ] || { echo 'web-parity.sh: --repo needs a directory' >&2; exit 2; }
      REPO=$(CDPATH='' cd -- "$2" && pwd)
      shift 2
      ;;
    --all)
      ALL=1
      shift
      ;;
    --hostile)
      HOSTILE=1
      shift
      ;;
    --only)
      [ $# -ge 2 ] || { echo 'web-parity.sh: --only needs a glob' >&2; exit 2; }
      ONLY+=("$2")
      shift 2
      ;;
    *)
      echo "web-parity.sh: unknown argument: $1" >&2
      exit 2
      ;;
  esac
done

# --all: this repository, then each fixture of scripts/dev/web-fixture.sh, each in a fresh
# directory, with the same --only globs. Exits 0 only when every run does.
if [ "$ALL" -eq 1 ]; then
  [ "$REPO" = "$SELF" ] || { echo 'web-parity.sh: --all and --repo do not go together' >&2; exit 2; }
  FIX=$(mktemp -d "${TMPDIR:-/tmp}/web-fixtures.XXXXXX")
  trap 'rm -rf "$FIX"' EXIT
  ARGS=()
  for g in ${ONLY[@]+"${ONLY[@]}"}; do ARGS+=(--only "$g"); done
  BAD=()
  echo '== this repository'
  "$HERE/web-parity.sh" ${ARGS[@]+"${ARGS[@]}"} || BAD+=(repository)
  for m in hostile edge private; do
    echo "== fixture: $m"
    EXTRA=()
    [ "$m" != hostile ] || EXTRA=(--hostile)
    if "$SELF/scripts/dev/web-fixture.sh" "$m" "$FIX/$m" >/dev/null; then
      "$HERE/web-parity.sh" --repo "$FIX/$m" ${EXTRA[@]+"${EXTRA[@]}"} ${ARGS[@]+"${ARGS[@]}"} || BAD+=("$m")
    else
      echo "web-parity.sh: web-fixture.sh $m failed" >&2
      BAD+=("$m")
    fi
  done
  if [ ${#BAD[@]} -ne 0 ]; then
    echo "web-parity.sh: --all failed: ${BAD[*]}" >&2
    exit 1
  fi
  echo 'web-parity.sh: --all identical (this repository, hostile, edge, private)'
  exit 0
fi

command -v cb >/dev/null 2>&1 || { echo 'web-parity.sh: cb is not on PATH (scripts/get-cb.sh)' >&2; exit 2; }
command -v node >/dev/null 2>&1 || { echo 'web-parity.sh: node is not on PATH' >&2; exit 2; }

TMP=$(mktemp -d "${TMPDIR:-/tmp}/web-parity.XXXXXX")
trap 'rm -rf "$TMP"' EXIT
A=$TMP/A
B=$TMP/B

(cd "$REPO" && cb feed --root "$REPO/challenges" --out "$A" --base-url https://improve.blue --at 2026-12-07T00:00:00Z) >"$TMP/cb.log" 2>&1 ||
  { cat "$TMP/cb.log" >&2; echo 'web-parity.sh: cb feed failed' >&2; exit 1; }
cp -R "$A" "$B"
node "$SELF/web/build.ts" --data "$B" --site-toml "$REPO/site.toml" --base-url https://improve.blue

FAILS=0

# The paths to compare: every file of A (cb's output) that is owned, or matches a --only glob.
owned() {
  local f=${1#./} slug
  case $f in
    index.html | 404.html | agent.md | assets/* | join/* | how/* | people/*) return 0 ;;
  esac
  for slug in ${SLUGS[@]+"${SLUGS[@]}"}; do
    case $f in
      "$slug"/index.html | "$slug"/agent.md | "$slug"/s/*) return 0 ;;
    esac
  done
  return 1
}
wanted() {
  local g
  if [ ${#ONLY[@]} -eq 0 ]; then owned "$1"; return; fi
  for g in "${ONLY[@]}"; do
    # shellcheck disable=SC2254 # the glob is the point
    case ${1#./} in $g) return 0 ;; esac
  done
  return 1
}
(cd "$A" && find . -type f | LC_ALL=C sort) >"$TMP/a.list"
SLUGS=()
while IFS= read -r s; do SLUGS+=("$s"); done < <(cd "$A" && find . -mindepth 2 -maxdepth 2 -name index.html | sed 's#^\./##; s#/index.html$##' | grep -v -x -E 'assets|join|how|people' || true)

# With --only, the lists are cut to the same globs.
(cd "$B" && find . -type f | LC_ALL=C sort) >"$TMP/b.all"
if [ ${#ONLY[@]} -eq 0 ]; then
  cp "$TMP/a.list" "$TMP/a.sel"
  cp "$TMP/b.all" "$TMP/b.sel"
else
  while IFS= read -r f; do wanted "$f" && echo "$f"; done <"$TMP/a.list" >"$TMP/a.sel"
  while IFS= read -r f; do wanted "$f" && echo "$f"; done <"$TMP/b.all" >"$TMP/b.sel"
fi
if ! cmp -s "$TMP/a.sel" "$TMP/b.sel"; then
  echo 'FAIL file lists differ (< cb, > web):'
  diff "$TMP/a.sel" "$TMP/b.sel" | head -40 || true
  FAILS=$((FAILS + 1))
fi

COMPARED=0
while IFS= read -r f; do
  wanted "$f" || continue
  COMPARED=$((COMPARED + 1))
  if ! cmp -s "$A/$f" "$B/$f"; then
    echo "FAIL differs: ${f#./}"
    diff -u "$A/$f" "$B/$f" 2>&1 | head -40 || true
    FAILS=$((FAILS + 1))
  fi
done <"$TMP/a.list"
if [ "$COMPARED" -eq 0 ]; then
  echo 'FAIL no file matched what is to be compared'
  FAILS=$((FAILS + 1))
fi

# --hostile: the needles of web-fixture.sh's hostile fixture reached web/'s pages, escaped.
if [ "$HOSTILE" -eq 1 ]; then
  RAW=$(cd "$B" && grep -rlE --include='*.html' '<img src=x|<svg onload' . || true)
  if [ -n "$RAW" ]; then
    echo "FAIL raw needle markup in: $RAW"
    FAILS=$((FAILS + 1))
  fi
  if ! (cd "$B" && grep -rqF --include='*.html' '&lt;/script&gt;' .); then
    echo 'FAIL no page shows the escaped needle &lt;/script&gt;'
    FAILS=$((FAILS + 1))
  fi
fi

if [ "$FAILS" -ne 0 ]; then
  echo "web-parity.sh: $FAILS problem(s)" >&2
  exit 1
fi
echo "web-parity.sh: $COMPARED file(s) identical"
