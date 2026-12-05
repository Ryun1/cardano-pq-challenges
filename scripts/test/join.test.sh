#!/usr/bin/env bash
# Tests for scripts/join.sh. No network: a temporary repository holds copies of join.sh and
# get-cb.sh, and its cb.pin names a fake cb "released" over file://. The fake cb, gh and rustup
# log their argv.
set -euo pipefail

HERE=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
REPO=$(CDPATH='' cd -- "$HERE/../.." && pwd)
JOIN="$REPO/scripts/join.sh"

BASE=$(mktemp -d "${TMPDIR:-/tmp}/join-test.XXXXXX")
trap 'rm -rf "$BASE"' EXIT
BASE=$(CDPATH='' cd -- "$BASE" && pwd -P)
LOG="$BASE/argv.log"
FAKE="$BASE/fake"
SRV="$BASE/srv"
mkdir -p "$FAKE" "$SRV"

# Test repositories get an identity and no signing; the user's own git config is never read.
export GIT_CONFIG_NOSYSTEM=1
export GIT_CONFIG_GLOBAL=$BASE/gitconfig
printf '[user]\n\tname = tester\n\temail = tester@example.invalid\n[init]\n\tdefaultBranch = main\n[commit]\n\tgpgsign = false\n' >"$GIT_CONFIG_GLOBAL"

FAILS=0
ok() { printf 'ok %s\n' "$1"; }
fail() {
  printf 'FAIL %s: %s\n' "$1" "$2"
  FAILS=$((FAILS + 1))
}

# The fake cb, served as the pinned release: `cb work <slug>` makes work/<slug>/ as the real one does.
cat >"$SRV/cb" <<EOF
#!/bin/sh
if [ "\$1" = --version ]; then echo 'cb 9.9.9'; exit 0; fi
echo "cb \$*" >>'$LOG'
if [ "\$1" = work ]; then mkdir -p "work/\$2" && echo baseline >"work/\$2/program.flat.hex"; fi
EOF
cp "$SRV/cb" "$SRV/cb-x86_64-unknown-linux-gnu"
cp "$SRV/cb" "$SRV/cb-aarch64-apple-darwin"
h=$(shasum -a 256 <"$SRV/cb")
h=${h%% *}

cat >"$FAKE/gh" <<EOF
#!/bin/sh
echo "gh \$*" >>'$LOG'
case "\$1 \$2" in
  'auth status') exit 0 ;;
  'api user') echo Alice ;;
  *) exit 1 ;;
esac
EOF
cat >"$FAKE/rustup" <<EOF
#!/bin/sh
echo "rustup \$*" >>'$LOG'
EOF
chmod 755 "$FAKE/gh" "$FAKE/rustup"

# A fresh clone of a fork: join.sh, get-cb.sh, a cb.pin for the fake cb, one challenge.
CLONE="$BASE/clone"
mkdir -p "$CLONE/scripts" "$CLONE/challenges/aiken-lms"
cp "$JOIN" "$REPO/scripts/get-cb.sh" "$CLONE/scripts/" 2>/dev/null || true
printf 'version=9.9.9\nx86_64-unknown-linux-gnu=%s\naarch64-apple-darwin=%s\n' "$h" "$h" >"$CLONE/cb.pin"
echo '# aiken-lms' >"$CLONE/challenges/aiken-lms/README.md"
printf '.cb/\nwork/\n' >"$CLONE/.gitignore"
git -C "$CLONE" init -q
git -C "$CLONE" add -A
git -C "$CLONE" commit -q -m init

export CB_URL_BASE="file://$SRV"
export CB_UNAME_S=Linux CB_UNAME_M=x86_64 CB_GLIBC=2.39
unset CB_BIN CB_LOGIN

# run <out-file> <args...>: join.sh in the clone with the fakes first on PATH; sets RC.
run() {
  local out=$1
  shift
  RC=0
  (cd "$CLONE" && PATH="$FAKE:$PATH" bash scripts/join.sh "$@") >"$out" 2>&1 || RC=$?
}

# 1. The first run: branch alice-x, cb work, .cb/env, the closing lines.
run "$BASE/out1" aiken-lms x
branch=$(git -C "$CLONE" rev-parse --abbrev-ref HEAD)
if [ "$RC" = 0 ] && [ "$branch" = alice-x ]; then ok "first run: on branch alice-x"; else
  fail "first run" "rc=$RC branch=$branch: $(cat "$BASE/out1")"
fi
if [ "$(grep -c '^cb work aiken-lms$' "$LOG" 2>/dev/null)" = 1 ]; then ok "first run: cb work aiken-lms"; else
  fail "first run: cb work" "$(cat "$LOG" 2>/dev/null)"
fi
if [ -f "$CLONE/work/aiken-lms/program.flat.hex" ]; then ok "first run: work/aiken-lms/ made"; else
  fail "first run: work" "no work/aiken-lms/program.flat.hex"
fi
want=$(printf '%s\n' \
  'next: edit work/aiken-lms/, then cb score aiken-lms' \
  'when it'\''s good: cb submit aiken-lms --summary "what you changed"' \
  'another attempt later: cb submit aiken-lms --id alice-<new-name> …')
if [ "$(tail -n 3 "$BASE/out1")" = "$want" ]; then ok "first run: the closing lines"; else
  fail "first run: closing lines" "$(tail -n 3 "$BASE/out1")"
fi
# .cb/env puts the cb get-cb.sh fetched first on PATH.
got=$(cd "$CLONE" && env -i HOME="$BASE" PATH=/usr/bin:/bin bash -c '. .cb/env && command -v cb') || true
if [ "$got" = "$CLONE/.cb/bin/cb" ]; then ok ".cb/env: cb on PATH"; else fail ".cb/env" "got '$got': $(cat "$CLONE/.cb/env" 2>/dev/null)"; fi
if ! grep -q 'rustup' "$BASE/out1"; then ok "rustup present: no warning"; else
  fail "rustup" "warned with rustup on PATH: $(cat "$BASE/out1")"
fi

# 2. A second run keeps work/ and does not run cb work again.
echo mine >"$CLONE/work/aiken-lms/marker"
run "$BASE/out2" aiken-lms x
if [ "$RC" = 0 ] && [ "$(cat "$CLONE/work/aiken-lms/marker" 2>/dev/null)" = mine ]; then ok "second run: marker kept"; else
  fail "second run" "rc=$RC: $(cat "$BASE/out2")"
fi
if [ "$(grep -c '^cb work' "$LOG")" = 1 ]; then ok "second run: no second cb work"; else fail "second run: cb work" "$(cat "$LOG")"; fi
if grep -q 'keeping your work/aiken-lms/' "$BASE/out2"; then ok "second run: says it keeps work/"; else
  fail "second run: message" "$(cat "$BASE/out2")"
fi
if [ "$(git -C "$CLONE" rev-parse --abbrev-ref HEAD)" = alice-x ]; then ok "second run: still on alice-x"; else
  fail "second run: branch" "$(git -C "$CLONE" rev-parse --abbrev-ref HEAD)"
fi

# 3. CB_LOGIN overrides gh's login; the default short name is try-<YYYYMMDD>.
git -C "$CLONE" switch -q main
rm -rf "$CLONE/work"
CB_LOGIN=Bob run "$BASE/out3" aiken-lms
want_branch="bob-try-$(date +%Y%m%d)"
if [ "$RC" = 0 ] && [ "$(git -C "$CLONE" rev-parse --abbrev-ref HEAD)" = "$want_branch" ]; then ok "CB_LOGIN and dated default: $want_branch"; else
  fail "CB_LOGIN" "rc=$RC branch=$(git -C "$CLONE" rev-parse --abbrev-ref HEAD): $(cat "$BASE/out3")"
fi

# 4. Bad input is refused before anything changes.
for args in "no-such-challenge x" "../aiken-lms x" "aiken-lms Bad_Name" "aiken-lms -x"; do
  # shellcheck disable=SC2086 # split on purpose
  run "$BASE/out4" $args
  if [ "$RC" != 0 ]; then ok "refused: $args"; else fail "refused: $args" "exit 0: $(cat "$BASE/out4")"; fi
done
run "$BASE/out4"
if [ "$RC" != 0 ] && grep -q 'usage: scripts/join.sh <slug> \[short-name\]' "$BASE/out4"; then ok "no slug: usage"; else
  fail "no slug" "rc=$RC: $(cat "$BASE/out4")"
fi

# 5. A missing gh, and a missing rustup: a PATH of links to the tools join.sh needs (with CB_BIN,
# so get-cb.sh is not run), without gh or rustup.
NOGH="$BASE/nogh"
mkdir -p "$NOGH"
for t in git bash dirname basename tr date sed cat mkdir; do
  p=$(command -v "$t") && ln -s "$p" "$NOGH/$t"
done
cp "$SRV/cb" "$BASE/cb-bin" && chmod 755 "$BASE/cb-bin"
NORUST="$BASE/norust"
mkdir -p "$NORUST"
cp -R "$NOGH/." "$NORUST/" && cp "$FAKE/gh" "$NORUST/gh"
git -C "$CLONE" switch -q main
rm -rf "$CLONE/work"
RC=0
(cd "$CLONE" && CB_BIN="$BASE/cb-bin" PATH="$NORUST" "$NORUST/bash" scripts/join.sh aiken-lms z) >"$BASE/out7" 2>&1 || RC=$?
if [ "$RC" = 0 ] && grep -q 'warning: rustup is missing' "$BASE/out7" &&
  [ "$(git -C "$CLONE" rev-parse --abbrev-ref HEAD)" = alice-z ] && [ -d "$CLONE/work/aiken-lms" ]; then
  ok "missing rustup: a warning only; CB_BIN used"
else
  fail "missing rustup" "rc=$RC: $(cat "$BASE/out7")"
fi
RC=0
(cd "$CLONE" && PATH="$NOGH" "$NOGH/bash" scripts/join.sh aiken-lms y) >"$BASE/out5" 2>&1 || RC=$?
if [ "$RC" != 0 ] && grep -q 'install the GitHub CLI' "$BASE/out5"; then ok "missing gh: install the GitHub CLI"; else
  fail "missing gh" "rc=$RC: $(cat "$BASE/out5")"
fi

# 6. gh not signed in.
cat >"$BASE/gh-out" <<'EOF'
#!/bin/sh
exit 1
EOF
mkdir -p "$BASE/fake2" && cp "$FAKE/rustup" "$BASE/fake2/" && mv "$BASE/gh-out" "$BASE/fake2/gh" && chmod 755 "$BASE/fake2/gh"
RC=0
(cd "$CLONE" && PATH="$BASE/fake2:$PATH" bash scripts/join.sh aiken-lms y) >"$BASE/out6" 2>&1 || RC=$?
if [ "$RC" != 0 ] && grep -q 'gh auth login' "$BASE/out6"; then ok "gh signed out: gh auth login"; else
  fail "gh signed out" "rc=$RC: $(cat "$BASE/out6")"
fi

# 7. Static checks.
if bash -n "$JOIN" 2>/dev/null; then ok "bash -n"; else fail "bash -n" "syntax error in $JOIN"; fi
if ! command -v shellcheck >/dev/null 2>&1; then
  fail shellcheck "not on PATH"
elif shellcheck "$JOIN"; then ok shellcheck; else fail shellcheck "$JOIN"; fi
if [ -x "$JOIN" ]; then ok "executable"; else fail "executable" "$JOIN is not executable"; fi

if [ "$FAILS" != 0 ]; then
  echo "join.test.sh: $FAILS failed" >&2
  exit 1
fi
echo 'join.test.sh: all passed'
