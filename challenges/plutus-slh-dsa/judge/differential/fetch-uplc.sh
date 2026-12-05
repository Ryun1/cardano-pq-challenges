#!/usr/bin/env bash
# fetch-uplc.sh <dir>: downloads the pinned Haskell uplc (uplc.pin) into
# <dir>/<asset>, checks its size and sha256, and makes it executable.
#
# The executable is a Linux x86_64 binary from a third-party release: it is
# fetched only on a GitHub Actions Linux x86_64 runner. Anywhere else this
# refuses before any network access.
#
# Prints one JSON object. Exit: 0 fetched and checked; 1 size or sha256
# mismatch (the file is deleted); 2 usage, pin or download error; 3 refused.
#
# Tests only: CB_UPLC_FETCH_TEST_PIN names another pin file. Its url must be
# http://127.0.0.1:<port>/..., and its sha256 must not be the real pin's, so
# the override can never fetch the real executable.
set -Eeuo pipefail

# A JSON string's content: backslashes and quotes escaped, control characters dropped.
esc() {
  printf '%s' "$1" | LC_ALL=C tr -d '\000-\037' | sed -e 's/\\/\\\\/g' -e 's/"/\\"/g'
}

finish() {
  # finish <exit> <detail>
  trap - ERR
  printf '{"ok": false, "detail": "%s"}\n' "$(esc "$2")"
  exit "$1"
}

# Every failure prints the one JSON object: commands whose failure is not
# handled where they run end here rather than in a bare `set -e` exit.
# Installed only now, so the trap never names a function not yet defined.
trap 'finish 2 "unexpected failure at line $LINENO of fetch-uplc.sh"' ERR

here=$(cd "$(dirname "$0")" && pwd)

[ $# -eq 1 ] && [ -n "$1" ] || finish 2 "usage: fetch-uplc.sh <dir>"
dir=$1

# read_pin <file>: sets pin_version pin_asset pin_url pin_size pin_sha256.
read_pin() {
  pin_version='' pin_asset='' pin_url='' pin_size='' pin_sha256=''
  local line key value
  while IFS= read -r line || [ -n "$line" ]; do
    [ -n "$line" ] || continue
    key=${line%%=*}
    value=${line#*=}
    case $key in
      version) pin_version=$value ;;
      asset) pin_asset=$value ;;
      url) pin_url=$value ;;
      size) pin_size=$value ;;
      sha256) pin_sha256=$value ;;
      source) ;;
      *) finish 2 "unknown key in $1: $key" ;;
    esac
  done < "$1"
  case $pin_asset in
    '' | *[!A-Za-z0-9._-]* | .*) finish 2 "bad asset name in $1" ;;
  esac
  case $pin_size in
    '' | *[!0-9]*) finish 2 "bad size in $1" ;;
  esac
  if ! printf '%s' "$pin_sha256" | grep -Eq '^[0-9a-f]{64}$'; then
    finish 2 "bad sha256 in $1"
  fi
}

[ -f "$here/uplc.pin" ] || finish 2 "missing $here/uplc.pin"
read_pin "$here/uplc.pin"
real_sha256=$pin_sha256
proto='=https'

if [ -n "${CB_UPLC_FETCH_TEST_PIN:-}" ]; then
  [ -f "$CB_UPLC_FETCH_TEST_PIN" ] || finish 2 "missing test pin $CB_UPLC_FETCH_TEST_PIN"
  read_pin "$CB_UPLC_FETCH_TEST_PIN"
  if ! printf '%s' "$pin_url" | grep -Eq '^http://127\.0\.0\.1:[0-9]+/[A-Za-z0-9._/-]*$'; then
    finish 3 "refused: a test pin may only name http://127.0.0.1:<port>/..."
  fi
  if [ "$pin_sha256" = "$real_sha256" ]; then
    finish 3 "refused: a test pin may not name the real executable"
  fi
  proto='=http'
else
  # The refusal on a developer's machine rests on uname (the executable is
  # Linux x86_64 only), not on GITHUB_ACTIONS, which anyone can set.
  os=$(uname -s) || finish 2 "uname failed"
  arch=$(uname -m) || finish 2 "uname failed"
  if [ "$os" != Linux ] || [ "$arch" != x86_64 ] || [ "${GITHUB_ACTIONS:-}" != true ]; then
    finish 3 "refused: the Haskell uplc $pin_version is a Linux x86_64 executable, fetched only on a GitHub Actions runner (here: $os $arch, GITHUB_ACTIONS=${GITHUB_ACTIONS:-unset}); nothing was downloaded"
  fi
  expected="https://github.com/IntersectMBO/plutus/releases/download/$pin_version/$pin_asset"
  [ "$pin_url" = "$expected" ] || finish 2 "the pinned url is not $expected"
fi

mkdir -p "$dir" || finish 2 "cannot create $dir"
out="$dir/$pin_asset"
part="$dir/.$pin_asset.part.$$"
trap 'rm -f "$part"' EXIT

if ! curl -fsSL --proto "$proto" --proto-redir "$proto" --max-time 600 --retry 3 \
  --max-filesize "$pin_size" -o "$part" "$pin_url" >&2; then
  finish 2 "the download of $pin_url failed"
fi

size=$(wc -c < "$part" | tr -d ' ') || finish 2 "cannot measure the download"
if [ "$size" != "$pin_size" ]; then
  finish 1 "size mismatch: got $size bytes, the pin says $pin_size; the file was deleted"
fi
sha=$(shasum -a 256 "$part" | cut -d ' ' -f 1) || finish 2 "cannot hash the download (shasum -a 256 failed)"
printf '%s' "$sha" | grep -Eq '^[0-9a-f]{64}$' || finish 2 "cannot hash the download (shasum -a 256 printed no hash)"
if [ "$sha" != "$pin_sha256" ]; then
  finish 1 "sha256 mismatch: got $sha, the pin says $pin_sha256; the file was deleted"
fi
chmod +x "$part" || finish 2 "cannot make $out executable"
mv -f "$part" "$out" || finish 2 "cannot move the download to $out"
trap - EXIT
printf '{"ok": true, "path": "%s", "sha256": "%s"}\n' "$(esc "$out")" "$sha"
