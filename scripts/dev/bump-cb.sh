#!/usr/bin/env bash
# Point cb.pin at another cb release.
#
#   scripts/dev/bump-cb.sh <version>      e.g. scripts/dev/bump-cb.sh 0.2.0
#
# What it checks, all read-only, before it rewrites cb.pin (otherwise it exits
# 1 and leaves cb.pin untouched):
#  - Each pinned asset's sha256 as GitHub reports it (`gh api`, `.digest`)
#    equals the one in the release's SHA256SUMS. Both are computed from the
#    same uploaded files, so this guards against a corrupted or partial
#    upload, NOT against a compromised release: whoever can write the
#    builder's releases can replace an asset and SHA256SUMS together.
#  - Against that, the release's author and every pinned asset's uploader is
#    exactly `github-actions[bot]` (uploaded by the release workflow, not with
#    a person's token), and the release is immutable (its assets can no longer
#    be replaced). CB_BUMP_ALLOW_MUTABLE=1 accepts a mutable release, with a
#    warning; cb-v0.1.0 needs it.
#  - The tag resolves to a commit, printed with the release's dates so the
#    reviewer of the pin diff has something to check against the builder's
#    history.
# Known gap: there is no build-provenance attestation yet, so nothing proves
# the assets were built from that commit.
#
# Everything read from the API is untrusted text: each value is checked
# against a strict pattern before it is used or printed.
# Override for tests: CB_PIN (default <repo>/cb.pin).
set -euo pipefail

REPO=Ryun1/auto-research-challenge-builder
TARGETS="x86_64-unknown-linux-gnu aarch64-apple-darwin"
BOT='github-actions[bot]'

die() {
  printf 'bump-cb.sh: %s\n' "$1" >&2
  exit 1
}

[ $# = 1 ] || die "usage: scripts/dev/bump-cb.sh <version>"
version=$1
re_version='^[0-9]+\.[0-9]+\.[0-9]+$'
[[ $version =~ $re_version ]] || die "version must match $re_version"
root=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
pin=${CB_PIN:-$root/cb.pin}
tag="cb-v$version"

re_sha40='^[0-9a-f]{40}$'
re_digest='^sha256:[0-9a-f]{64}$'
re_hash='^[0-9a-f]{64}$'
re_time='^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z$'
re_login='^[A-Za-z0-9-]{1,39}(\[bot\])?$'
TAB=$(printf '\t')

# A login for a message: itself if it looks like one, else a placeholder.
shown() { if [[ $1 =~ $re_login ]]; then printf '%s' "$1"; else printf '(not a login)'; fi; }
# rows <file> <first field> [<second field>]: the tab-separated lines that match exactly.
rows() { awk -F '\t' -v a="$2" -v b="${3:-}" '$1 == a && (b == "" || $2 == b)' "$1"; }

tmp=$(mktemp -d "${TMPDIR:-/tmp}/bump-cb.XXXXXX")
new="$pin.new.$$"
trap 'rm -rf "$tmp"; rm -f "$new"' EXIT

# The release. @tsv escapes tabs and newlines, so one value cannot spill
# into another field or line.
gh api "repos/$REPO/releases/tags/$tag" --jq '
  (["release", (.immutable | tostring), (.author.login // ""), (.created_at // ""), (.published_at // "")] | @tsv),
  (.assets[] | ["asset", .name, (.uploader.login // ""), (.digest // "")] | @tsv)' >"$tmp/api" ||
  die "gh api could not read release $tag"

[ "$(rows "$tmp/api" release | wc -l | tr -d ' ')" = 1 ] || die "unexpected answer from the release API"
IFS="$TAB" read -r _ immutable author created published rest <<<"$(rows "$tmp/api" release)"
[ -z "$rest" ] || die "unexpected answer from the release API"
[ "$author" = "$BOT" ] || die "release $tag was made by $(shown "$author"), not $BOT"
[[ $created =~ $re_time ]] || die "release $tag: created_at is not a UTC timestamp"
[[ $published =~ $re_time ]] || die "release $tag: published_at is not a UTC timestamp"
case "$immutable" in
  true) ;;
  false | null)
    if [ "${CB_BUMP_ALLOW_MUTABLE:-}" = 1 ]; then
      printf '%s\n' \
        "bump-cb.sh: WARNING: release $tag is NOT immutable: its assets can still be replaced." \
        "bump-cb.sh: WARNING: proceeding only because CB_BUMP_ALLOW_MUTABLE=1." >&2
    else
      die "release $tag is not immutable (its assets can still be replaced); CB_BUMP_ALLOW_MUTABLE=1 to accept it"
    fi
    ;;
  *) die "unexpected answer from the release API (immutable)" ;;
esac

# The commit the tag points to (through one annotated tag object, if any).
ref=$(gh api "repos/$REPO/git/ref/tags/$tag" --jq '[.object.type, .object.sha] | @tsv') ||
  die "tag $tag does not resolve"
IFS="$TAB" read -r kind sha rest <<<"$ref"
[ -z "$rest" ] && [[ $sha =~ $re_sha40 ]] || die "tag $tag does not resolve to an object id"
tag_object=''
if [ "$kind" = tag ]; then
  tag_object=$sha
  ref=$(gh api "repos/$REPO/git/tags/$tag_object" --jq '[.object.type, .object.sha] | @tsv') ||
    die "annotated tag $tag ($tag_object) does not resolve"
  IFS="$TAB" read -r kind sha rest <<<"$ref"
  [ -z "$rest" ] && [[ $sha =~ $re_sha40 ]] || die "annotated tag $tag does not resolve to an object id"
fi
[ "$kind" = commit ] || die "tag $tag does not point to a commit"

curl -fsSL --proto '=https' --proto-redir '=https' --retry 3 --max-time 60 --max-filesize 65536 \
  -o "$tmp/sums" "https://github.com/$REPO/releases/download/$tag/SHA256SUMS" ||
  die "could not download SHA256SUMS of $tag"

hashes=''
for t in $TARGETS; do
  name="cb-$t"
  [ "$(rows "$tmp/api" asset "$name" | wc -l | tr -d ' ')" = 1 ] ||
    die "the release does not have exactly one asset $name"
  IFS="$TAB" read -r _ _ uploader digest rest <<<"$(rows "$tmp/api" asset "$name")"
  [ -z "$rest" ] || die "unexpected answer from the release API for $name"
  [ "$uploader" = "$BOT" ] || die "$name was uploaded by $(shown "$uploader"), not $BOT"
  [[ $digest =~ $re_digest ]] || die "$name: the release API gives no sha256 digest"
  a=${digest#sha256:}
  lines=$(grep -c -E "^[0-9a-f]{64}  \*?$name\$" "$tmp/sums" || true)
  [ "$lines" = 1 ] || die "SHA256SUMS does not list exactly one $name"
  s=$(grep -E "^[0-9a-f]{64}  \*?$name\$" "$tmp/sums")
  s=${s%% *}
  [[ $s =~ $re_hash ]] || die "SHA256SUMS: bad hash for $name"
  [ "$a" = "$s" ] || die "$name: the release API says $a, SHA256SUMS says $s"
  hashes="$hashes$t=$a
"
done

{
  echo '# cb release pinned by this repository: scripts/get-cb.sh checks these before running anything.'
  echo '# Bump with scripts/dev/bump-cb.sh <version>; review the diff.'
  echo "version=$version"
  printf '%s' "$hashes"
} >"$new"
mv -f -- "$new" "$pin"
echo "$tag: commit $sha${tag_object:+ (annotated tag object $tag_object)}"
echo "$tag: created $created, published $published, author and uploader $BOT, immutable: $immutable"
echo "cb.pin -> $version"
echo 'now run node --test "web/test/*.test.*" (golden pages and shape check), with the new cb on PATH'
