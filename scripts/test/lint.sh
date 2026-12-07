#!/usr/bin/env bash
# The repository's lint and script tests (CI's lint job; run it locally before a PR).
#
#   scripts/test/lint.sh
#
# 1. actionlint 1.7.12 on .github/workflows. Installed into ${RUNNER_TEMP:-$TMPDIR}/actionlint
#    from the release tarball for this platform, checked against its sha256 before anything is
#    extracted from it; a verified tarball already there is reused (and the binary re-extracted
#    from it, so only verified bytes are ever run). A tarball with any other hash is refused and
#    leaves nothing behind.
# 2. shellcheck -S warning on every scripts/**/*.sh and scripts/dev/stub-gh/gh.
# 3. The script tests: workflows.test.sh, get-cb.test.sh, ci-scripts.test.sh and join.test.sh.
# 4. .gitattributes: `git check-attr text -- x.patch` is `unset`.
# 5. cb.pin parses: scripts/get-cb.sh, pointed at a release URL that does not exist and an
#    empty directory, so it never downloads; its exit 4 (bad cb.pin) is a failure.
# 6. web/: `npm ci --prefix web --ignore-scripts`, `tsc -p web` and the web tests, when node is
#    24 or newer (otherwise a skip line is printed). node_modules is ignored by web/.gitignore.
#
# Every check runs; the script exits 1 if any failed. Needs curl, tar, shasum, git, shellcheck,
# ruby (workflows.test.sh) and jq.
#
# Overrides, for tests of the install path only: LINT_ACTIONLINT_URL (the tarball's URL; file://
# is allowed) and LINT_ACTIONLINT_SHA256 (its expected sha256).
set -euo pipefail

ROOT=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
cd "$ROOT"

ACTIONLINT_VERSION=1.7.12
SHA_LINUX_AMD64=8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8
SHA_DARWIN_ARM64=aba9ced2dee8d27fecca3dc7feb1a7f9a52caefa1eb46f3271ea66b6e0e6953f
# The files named in the plan: a missing one is a failure, not a skip.
REQUIRED="scripts/dev/stub-gh/gh scripts/test/workflows.test.sh scripts/test/get-cb.test.sh scripts/test/ci-scripts.test.sh scripts/test/join.test.sh"

FAILED=''
pass() { printf 'ok %s\n' "$1"; }
failed() {
  printf 'FAIL %s\n' "$1" >&2
  FAILED="$FAILED $1"
}
sha256() { shasum -a 256 <"$1" | cut -c1-64; }

# install_actionlint: sets ACTIONLINT to a binary extracted from a verified tarball, or returns 1.
install_actionlint() {
  local plat expected url dir tarball part got xdir created=false
  case "$(uname -s) $(uname -m)" in
    'Linux x86_64') plat=linux_amd64 expected=$SHA_LINUX_AMD64 ;;
    'Darwin arm64') plat=darwin_arm64 expected=$SHA_DARWIN_ARM64 ;;
    *)
      echo "lint.sh: no pinned actionlint for $(uname -s) $(uname -m) (linux_amd64 and darwin_arm64 only)" >&2
      return 1
      ;;
  esac
  expected=${LINT_ACTIONLINT_SHA256:-$expected}
  url=${LINT_ACTIONLINT_URL:-https://github.com/rhysd/actionlint/releases/download/v$ACTIONLINT_VERSION/actionlint_${ACTIONLINT_VERSION}_$plat.tar.gz}
  dir=${RUNNER_TEMP:-${TMPDIR:-/tmp}}
  dir=${dir%/}/actionlint
  tarball=$dir/actionlint_${ACTIONLINT_VERSION}_$plat.tar.gz
  if [ ! -d "$dir" ]; then created=true; fi
  mkdir -p "$dir"

  if [ -f "$tarball" ] && [ "$(sha256 "$tarball")" = "$expected" ]; then
    echo "lint.sh: reusing the verified $tarball"
  else
    rm -f "$tarball" "$dir/actionlint"
    part=$(mktemp "$dir/.part.XXXXXXXX")
    if ! curl -fsSL --proto '=https,file' --proto-redir '=https' --retry 3 --max-time 300 \
      --max-filesize 67108864 -o "$part" "$url"; then
      rm -f "$part"
      if $created; then rmdir "$dir" 2>/dev/null || true; fi
      echo "lint.sh: actionlint download failed: $url" >&2
      return 1
    fi
    got=$(sha256 "$part")
    if [ "$got" != "$expected" ]; then
      rm -f "$part"
      if $created; then rmdir "$dir" 2>/dev/null || true; fi
      echo "lint.sh: actionlint tarball sha256 mismatch: expected $expected, got $got; refused" >&2
      return 1
    fi
    mv -f "$part" "$tarball"
  fi

  # Only now, from verified bytes: extract the one member, then make it executable.
  xdir=$(mktemp -d "$dir/.x.XXXXXXXX")
  if ! tar -xzf "$tarball" -C "$xdir" actionlint || [ ! -f "$xdir/actionlint" ] || [ -L "$xdir/actionlint" ]; then
    rm -rf "$xdir"
    echo "lint.sh: no regular file named actionlint in $tarball" >&2
    return 1
  fi
  chmod 755 "$xdir/actionlint"
  mv -f "$xdir/actionlint" "$dir/actionlint"
  rm -rf "$xdir"
  ACTIONLINT=$dir/actionlint
}

for f in $REQUIRED; do
  if [ -f "$f" ]; then pass "present: $f"; else failed "missing: $f"; fi
done

# 1. actionlint (it also runs shellcheck on each `run:` when shellcheck is on PATH).
ACTIONLINT=''
if install_actionlint; then
  if "$ACTIONLINT"; then pass actionlint; else failed actionlint; fi
else
  failed 'actionlint: not installed'
fi

# 2. shellcheck.
if command -v shellcheck >/dev/null 2>&1; then
  scripts=()
  while IFS= read -r f; do scripts+=("$f"); done < <(find scripts -type f -name '*.sh' | LC_ALL=C sort)
  if [ -f scripts/dev/stub-gh/gh ]; then scripts+=(scripts/dev/stub-gh/gh); fi
  if shellcheck -S warning "${scripts[@]}"; then
    pass "shellcheck (${#scripts[@]} files)"
  else
    failed shellcheck
  fi
else
  failed 'shellcheck: not on PATH'
fi

# 3. The script tests.
for t in workflows get-cb ci-scripts join; do
  f=scripts/test/$t.test.sh
  if [ ! -f "$f" ]; then continue; fi # reported as missing above
  echo "--- $f"
  if bash "$f"; then pass "$f"; else failed "$f"; fi
done

# 4. Patches are never touched by line-ending conversion.
attr=$(git check-attr text -- x.patch)
if [ "$attr" = 'x.patch: text: unset' ]; then pass '.gitattributes: *.patch -text'; else failed ".gitattributes: got '$attr'"; fi

# 5. cb.pin parses. get-cb.sh reads the pin first (exit 4 if bad), then checks the platform and
# the sha256 tool (exit 3), then downloads (exit 2 if that fails). With an empty CB_DEST and a
# file:// release that does not exist, an accepted pin can end in only two ways, each with
# get-cb.sh's own last line: exit 2 "download failed: <that URL>", or exit 3 on a platform it
# has no binary for (or no glibc / sha256 tool). Anything else (0, 1, 4, 5, 126, 127, a bash
# error) is a failure; exit 2 from a bash syntax error is told apart by the message.
pin_check() {
  local dest rc=0 last
  if [ ! -f scripts/get-cb.sh ] || [ ! -x scripts/get-cb.sh ]; then
    failed 'cb.pin: scripts/get-cb.sh is missing or not executable'
    return
  fi
  if ! bash -n scripts/get-cb.sh 2>/dev/null; then
    failed 'cb.pin: scripts/get-cb.sh has a syntax error'
    return
  fi
  dest=$(mktemp -d "${TMPDIR:-/tmp}/lint-cb.XXXXXXXX")
  CB_DEST=$dest CB_URL_BASE="file://$dest/no-such-release" scripts/get-cb.sh >/dev/null 2>"$dest.err" || rc=$?
  last=$(tail -n 1 "$dest.err")
  case "$rc:$last" in
    "2:get-cb.sh: download failed: file://$dest/no-such-release/"*)
      pass "cb.pin parses (get-cb.sh exit 2: the nonexistent release, nothing downloaded)" ;;
    "3:get-cb.sh: no cb binary for "* | "3:get-cb.sh: no glibc found"* | "3:get-cb.sh: glibc "* | "3:get-cb.sh: no sha256 tool"*)
      pass "cb.pin parses (get-cb.sh exit 3: $last)" ;;
    *) failed "cb.pin: get-cb.sh exit $rc, expected 2 or 3 after an accepted pin: $last" ;;
  esac
  rm -rf "$dest" "$dest.err"
}
pin_check

# 6. web/ (Node 24 or newer: the tests use the built-in TypeScript support).
# Locally a missing or old node skips web/; in CI (CI set) it fails, so a broken setup-node
# cannot pass the job green.
web_skip() {
  if [ -n "${CI:-}" ]; then failed "web: $1"; else echo "lint.sh: skip web/ checks: $1"; fi
}
web_check() {
  local major
  if ! command -v node >/dev/null 2>&1; then
    web_skip 'node not found (needs node 24 or newer)'
    return
  fi
  major=$(node -p 'process.versions.node.split(".")[0]' 2>/dev/null || echo 0)
  if [ "$major" -lt 24 ]; then
    web_skip "node $(node --version) is older than 24"
    return
  fi
  echo '--- web/'
  if npm ci --prefix web --ignore-scripts --no-audit --no-fund; then pass 'web: npm ci'; else
    failed 'web: npm ci'
    return
  fi
  if npx --prefix web tsc -p web; then pass 'web: tsc'; else failed 'web: tsc'; fi
  if node --test "web/test/*.test.*"; then pass 'web: tests'; else failed 'web: tests'; fi
}
web_check

if [ -n "$FAILED" ]; then
  echo "lint.sh: FAILED:$FAILED" >&2
  exit 1
fi
echo 'lint.sh: all passed'
