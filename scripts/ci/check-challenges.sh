#!/usr/bin/env bash
# Checks every challenge (CI's challenges job; run it locally before a PR that touches one).
#
#   scripts/ci/check-challenges.sh [--no-preflight]
#
# For each challenges/<slug>/, in judge/: `rustup toolchain install` (what rust-toolchain.toml
# names), `cargo fmt --all --check`, `cargo clippy --locked --all-targets -- -D warnings`,
# `cargo build --locked --release` and `cargo test --locked --release`, workspace-wide (the
# harness tests run the workspace's own release uplc-judge, which only a workspace-wide build
# makes; the explicit build makes sure it exists before any test runs). Then, from the
# repository root, `cb preflight <slug> --out preflight-out`.
#
# --no-preflight skips the `cb preflight` step: CI's challenges job passes it, because the
# rehearsal (scripts/dev/rehearse.sh, R01) runs the same `cb preflight aiken-lms` in the same
# CI run and asserts more of its result. Run it without the flag locally.
#
# Stops at the first failure. Needs rustup, cargo and the pinned cb (CB_BIN, or cb on PATH:
# scripts/get-cb.sh).
set -euo pipefail
usage() {
  echo "usage: scripts/ci/check-challenges.sh [--no-preflight]" >&2
  exit 2
}
preflight=true
case $# in
  0) ;;
  1) [ "$1" = --no-preflight ] || usage; preflight=false ;;
  *) usage ;;
esac
here=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=scripts/ci/lib.sh
. "$here/lib.sh"
runner_hygiene

root=$(CDPATH='' cd -- "$here/../.." && pwd)
cd "$root"

# in_judge <command...>: runs it in $judge (set by the loop), or dies naming it. Each command is
# checked here: set -e does not apply inside a subshell that is the left side of `||`.
in_judge() {
  (cd "$judge" && "$@") || die "$slug: '$*' failed in $judge"
}

n=0
for dir in challenges/*/; do
  [ -d "$dir" ] || continue
  slug=$(basename "$dir")
  if ! valid "$slug" "$RE_SLUG"; then
    # The name, quoted, on stderr only: never inside a workflow command.
    printf 'check-challenges.sh: challenges/%q is not a valid slug (%s)\n' "$slug" "$RE_SLUG" >&2
    die "challenges/: a directory name is not a valid slug"
  fi
  judge=challenges/$slug/judge
  # Every challenge so far has a Rust judge; a kit without one must change this check.
  [ -f "$judge/Cargo.toml" ] || die "$slug: no judge/Cargo.toml"
  echo "=== $slug: judge"
  in_judge rustup toolchain install
  in_judge cargo fmt --all --check
  in_judge cargo clippy --locked --all-targets -- -D warnings
  in_judge cargo build --locked --release
  in_judge cargo test --locked --release
  if ! $preflight; then
    echo "=== $slug: cb preflight skipped (the rehearsal's R01 runs it)"
    n=$((n + 1))
    continue
  fi
  echo "=== $slug: cb preflight"
  # Not lib.sh's cb(): with CB_BIN unset (cb on PATH from get-cb.sh), "${CB_BIN:-cb}" inside a
  # function named cb calls the function again. `command` skips functions.
  command "${CB_BIN:-cb}" preflight "$slug" --out preflight-out || die "$slug: cb preflight failed"
  n=$((n + 1))
done
[ "$n" -gt 0 ] || die "no challenges/*/ found"
echo "check-challenges.sh: $n challenge(s) passed"
