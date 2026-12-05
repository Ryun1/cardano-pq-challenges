#!/usr/bin/env bash
# Builds an Aiken project's `<module>.<function>` into a program.flat.hex
# file. For a challenge with an aiken.pin (aiken-lms), this is exactly the
# build its source check repeats (challenges/<slug>/verifier/source-check): a
# submission's program.flat.hex must be what its src/ builds to.
#
# usage: scripts/dev/build-program.sh <aiken-project-dir> <out.flat.hex> [<slug> <module> <function>]
#   e.g. scripts/dev/build-program.sh challenges/aiken-lms/baseline/src out.hex
#        scripts/dev/build-program.sh challenges/plutus-slh-dsa/baseline/src out.hex \
#            plutus-slh-dsa slh slh_verify
# Exactly two or five arguments; with two, the challenge is aiken-lms and the
# function lms.hss_verify.
#
# Needs the challenge's judge built by its setup.sh:
#   (cd challenges/<slug> && ./setup.sh)
# Where the challenge has an aiken.pin, setup.sh also installs that exact Aiken
# as judge/bin/aiken, and that one is used (never an aiken on PATH), and an
# aiken.toml that declares dependencies is refused (the source check builds
# offline). Elsewhere, `aiken` on PATH (the project's aiken.toml names the
# compiler version, v1.1.21 for the baselines).
# Steps: `aiken export --module <module> --name <function> --trace-level silent`
# in a temporary copy of the project without build/, so nothing is left in the
# project (Aiken's diagnostics show on a terminal), `uplc-judge import`
# the export (unwraps and checks the program), then lowercase hex in lines of
# 80 columns with a final newline.
set -euo pipefail

die() {
    echo "build-program.sh: $*" >&2
    exit 1
}

usage="usage: build-program.sh <aiken-project-dir> <out.flat.hex> [<slug> <module> <function>]"
[ "$#" -eq 2 ] || [ "$#" -eq 5 ] || die "$usage"
project=$1
out=$2
slug=${3:-aiken-lms}
module=${4:-lms}
fn=${5:-hss_verify}
slug_re='^[a-z0-9][a-z0-9-]{0,62}$'
name_re='^[a-z_][a-z0-9_]*$'
[[ $slug =~ $slug_re ]] || die "bad slug '$slug'; $usage"
for name in "$module" "$fn"; do
    [[ $name =~ $name_re ]] || die "bad module or function name '$name'; $usage"
done

here=$(cd "$(dirname "$0")" && pwd) || die "cannot find the script's directory"
challenge=$here/../../challenges/$slug
judge=$challenge/judge/bin/uplc-judge
[ -x "$judge" ] || die "no $judge: run (cd challenges/$slug && ./setup.sh) first"
[ -f "$project/aiken.toml" ] || die "$project has no aiken.toml"
if [ -f "$challenge/aiken.pin" ]; then
    aiken=$challenge/judge/bin/aiken
    [ -x "$aiken" ] || die "no $aiken: run (cd challenges/$slug && ./setup.sh) first"
    if grep -Eq '^[[:space:]]*(\[+[[:space:]]*)?"?dependencies' "$project/aiken.toml"; then
        die "$project/aiken.toml declares dependencies; the source check builds offline, so put library code under lib/"
    fi
else
    aiken=$(command -v aiken) || die "aiken is not on PATH"
fi

tmp=$(mktemp -d "${TMPDIR:-/tmp}/build-program.XXXXXX") || die "cannot create a temporary directory"
trap 'rm -rf "$tmp"' EXIT

# Built in a copy without build/, as the source check does, so the build
# leaves nothing (build/, aiken.lock, plutus.json) in the project to clean up.
mkdir "$tmp/project" || die "cannot create $tmp/project"
cp -R "$project/." "$tmp/project/" || die "cannot copy $project"
rm -rf "$tmp/project/build"
chmod -R u+w "$tmp/project" || die "cannot make $tmp/project writable"
(cd "$tmp/project" && "$aiken" export --module "$module" --name "$fn" --trace-level silent) \
    >"$tmp/export.json" || die "aiken export failed (its diagnostics are above when run in a terminal; or run $aiken check in $project)"
if [ -f "$challenge/aiken.pin" ] && [ -d "$tmp/project/build/packages" ] &&
    [ -n "$(find "$tmp/project/build/packages" -mindepth 1 -maxdepth 1 -type d | head -n 1)" ]; then
    die "the build of $project fetched packages; the source check builds offline, so put library code under lib/"
fi
"$judge" import "$tmp/export.json" --out "$tmp/program.hex" >"$tmp/import.json" ||
    die "uplc-judge import refused the program: $(cat "$tmp/import.json")"
tr -d ' \n\r\t' <"$tmp/program.hex" | tr 'A-F' 'a-f' | fold -w 80 >"$tmp/folded.hex"
printf '\n' >>"$tmp/folded.hex"
mv -f "$tmp/folded.hex" "$out"
echo "build-program.sh: wrote $out ($(tr -d '\n' <"$out" | wc -c | tr -d ' ') hex digits)" >&2
