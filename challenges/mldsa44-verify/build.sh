#!/usr/bin/env bash
# Builds the candidate: the only step that compiles submission code. `cb`
# runs it from the workspace after setup.sh, with candidate/ holding the
# patched copy of baseline/. judge/bin/cbuild checks candidate/src against
# the source policy (RULES.md) before compiling anything, then builds the
# four runners .bin/gcc, .bin/clang, .bin/asan and .bin/ct (each: the
# preprocessed scan, the compile with the pinned compiler and flags, the
# object checks, the link with the frozen judge/c/runner.c).
#
# In CI this runs in the build sandbox: the workspace is read-only except
# those four files, which cb creates beforehand and cbuild overwrites in
# place (never replaced or renamed). Scratch work goes to $TMPDIR (or /tmp).
#
# stdout: cbuild's one JSON line, {"ok": true, "declassify": [...]} or
# {"ok": false, "detail": "..."}; exit 0 built, 1 refused or failed, 2 the
# judge itself failed (a panic: {"ok": false, "infra": true, ...}). cb 0.6.3
# reads only the build's exit status, so it counts 2 as a failed build too.
set -uo pipefail
fail() {
    printf '{"ok": false, "detail": "build.sh: %s"}\n' "$1"
    exit 1
}
CDPATH='' cd -- "$(dirname -- "$0")" 2>/dev/null || fail "cannot enter the challenge directory"
[ -f judge/bin/cbuild ] && [ -x judge/bin/cbuild ] ||
    fail "judge/bin/cbuild is missing or not executable: run ./setup.sh first"
[ -d candidate/src ] || fail "no candidate/src: the candidate is a patched copy of baseline/"
exec ./judge/bin/cbuild
