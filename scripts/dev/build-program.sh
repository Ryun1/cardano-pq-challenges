#!/usr/bin/env bash
# Builds an Aiken project's `<module>.<function>` into a program.flat.hex
# file. Local only: CI never builds Aiken sources, it scores the committed hex.
#
# usage: scripts/dev/build-program.sh <aiken-project-dir> <out.flat.hex> [<slug> <module> <function>]
#   e.g. scripts/dev/build-program.sh challenges/aiken-lms/baseline/src out.hex
#        scripts/dev/build-program.sh challenges/plutus-slh-dsa/baseline/src out.hex \
#            plutus-slh-dsa slh slh_verify
# Exactly two or five arguments; with two, the challenge is aiken-lms and the
# function lms.hss_verify.
#
# Needs `aiken` (the project's aiken.toml names the compiler version, v1.1.21
# for the baselines), `jq`, and the challenge's judge built by its setup.sh:
#   (cd challenges/<slug> && ./setup.sh)
# Steps: `aiken export --module <module> --name <function> --trace-level silent`,
# take `.compiledCode` (hex of the flat program in one CBOR bytestring),
# `uplc-judge import` it (unwraps and checks the program), then lowercase hex
# in lines of 80 columns with a final newline.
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
judge=$here/../../challenges/$slug/judge/bin/uplc-judge
[ -x "$judge" ] || die "no $judge: run (cd challenges/$slug && ./setup.sh) first"
command -v aiken >/dev/null 2>&1 || die "aiken is not on PATH"
command -v jq >/dev/null 2>&1 || die "jq is not on PATH"
[ -f "$project/aiken.toml" ] || die "$project has no aiken.toml"

tmp=$(mktemp -d "${TMPDIR:-/tmp}/build-program.XXXXXX") || die "cannot create a temporary directory"
trap 'rm -rf "$tmp"' EXIT

(cd "$project" && aiken export --module "$module" --name "$fn" --trace-level silent) \
    >"$tmp/export.json" || die "aiken export failed (see stderr)"
jq -r .compiledCode "$tmp/export.json" >"$tmp/code.hex" || die "the export has no compiledCode"
"$judge" import "$tmp/code.hex" --out "$tmp/program.hex" >"$tmp/import.json" ||
    die "uplc-judge import refused the program: $(cat "$tmp/import.json")"
tr -d ' \n\r\t' <"$tmp/program.hex" | tr 'A-F' 'a-f' | fold -w 80 >"$tmp/folded.hex"
printf '\n' >>"$tmp/folded.hex"
mv -f "$tmp/folded.hex" "$out"
echo "build-program.sh: wrote $out ($(tr -d '\n' <"$out" | wc -c | tr -d ' ') hex digits)" >&2
