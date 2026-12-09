#!/usr/bin/env bash
# Compares mainnet's live protocol parameters (Koios cli_protocol_params) with
# the pin in mainnet.json next to this script. Read-only: one GET.
#
# stdout: exactly one JSON object,
#   {"ok": bool, "protocol_major": n, "plutus_v3_params": n,
#    "plutus_v3_sha256": "...", "prices_match": bool, "max_tx_match": bool,
#    "ref_script_fee_match": bool}
# with exit 0 when everything matches the pin and exit 1 on any difference
# (mainnet changed: freeze ranking and re-pin, see SOURCE.md); or
#   {"ok": false, "detail": "..."} with exit 2 when the comparison cannot be
# made (Koios unreachable, no jq, or a response that is not exactly one JSON
# object with integer costModels.PlutusV3, protocolVersion.major,
# maxTxExecutionUnits.{steps,memory} and maxTxSize and numeric
# executionUnitPrices.{priceMemory,priceSteps} and minFeeRefScriptCostPerByte). The exit code is derived
# from the printed object.
#
# plutus_v3_sha256 is the canonical hash: sha256 of `jq -cj .costModels.PlutusV3`.
# prices_match: priceMemory and priceSteps equal the pinned fractions.
# max_tx_match: maxTxExecutionUnits (steps, memory) and maxTxSize equal the pin.
# ref_script_fee_match: minFeeRefScriptCostPerByte (lovelace per byte of
# reference script, Conway) equals the pin's min_fee_ref_script_cost_per_byte.
#
# CHECK_KOIOS_RESPONSE=<file> reads a saved response instead of fetching
# (used by the tests; no network).
#
# Needs curl and jq. Runs on macOS bash 3.2 / BSD tools and on ubuntu bash 5.
set -uo pipefail

exec 3>&1 1>&2 # fd 3 is the only way to stdout
tmp=""

json_str() { # a shell string as a JSON string literal
    printf '"%s"' "$(printf '%s' "$1" | tr '\n\r\t' '   ' | sed -e 's/\\/\\\\/g' -e 's/"/\\"/g')"
}
cannot() {
    printf '{"ok": false, "detail": %s}\n' "$(json_str "check-koios.sh: $1")" >&3
    exit 2
}
cleanup() { if [ -n "$tmp" ]; then rm -f "$tmp"; fi; }
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

command -v jq >/dev/null 2>&1 || cannot "jq is not on PATH"
here=$(cd "$(dirname "$0")" && pwd) || cannot "cannot find the script's directory"
pin=$here/mainnet.json
jq -e 'type == "object"' "$pin" >/dev/null 2>&1 || cannot "cannot read $pin"
url=$(jq -r '.source.url' "$pin") || cannot "no source.url in $pin"

if [ -n "${CHECK_KOIOS_RESPONSE:-}" ]; then
    resp=$CHECK_KOIOS_RESPONSE
    [ -f "$resp" ] && [ -r "$resp" ] || cannot "cannot read $resp"
else
    command -v curl >/dev/null 2>&1 || cannot "curl is not on PATH"
    tmp=$(mktemp "${TMPDIR:-/tmp}/check-koios.XXXXXX") || cannot "mktemp failed"
    resp=$tmp
    curl -fsS --max-time 60 -H 'accept: application/json' -o "$resp" "$url" ||
        cannot "Koios cannot be reached at $url"
fi

# Decide from exactly one parsed value: the response must be a single JSON
# object (not several concatenated values, not an array) whose fields have the
# expected types. Anything else cannot be compared: exit 2.
jq -se '
    def int: type == "number" and (tojson | test("^-?[0-9]+$"));
    def obj: type == "object";
    length == 1 and (.[0]
        | obj
        and (.costModels | obj)
        and (.costModels.PlutusV3 | type == "array" and all(.[]; int))
        and (.protocolVersion | obj) and (.protocolVersion.major | int)
        and (.executionUnitPrices | obj)
        and (.executionUnitPrices.priceMemory | type == "number")
        and (.executionUnitPrices.priceSteps | type == "number")
        and (.maxTxExecutionUnits | obj)
        and (.maxTxExecutionUnits.steps | int)
        and (.maxTxExecutionUnits.memory | int)
        and (.maxTxSize | int)
        and (.minFeeRefScriptCostPerByte | type == "number"))
' "$resp" >/dev/null 2>&1 ||
    cannot "the response is not one protocol-parameters object with the expected fields"

sha=$(jq -scj '.[0].costModels.PlutusV3' "$resp" | shasum -a 256 | cut -c1-64) ||
    cannot "cannot hash costModels.PlutusV3"
case "$sha" in
*[!0-9a-f]* | "") cannot "cannot hash costModels.PlutusV3" ;;
esac
[ ${#sha} -eq 64 ] || cannot "cannot hash costModels.PlutusV3"

out=$(jq -sc --slurpfile pin "$pin" --arg sha "$sha" '
    $pin[0] as $p
    | .[0]
    | {
        protocol_major: .protocolVersion.major,
        plutus_v3_params: (.costModels.PlutusV3 | length),
        plutus_v3_sha256: $sha,
        prices_match: (
            .executionUnitPrices.priceMemory == ($p.price_memory[0] / $p.price_memory[1])
            and .executionUnitPrices.priceSteps == ($p.price_steps[0] / $p.price_steps[1])),
        max_tx_match: (
            .maxTxExecutionUnits.steps == $p.max_tx_cpu
            and .maxTxExecutionUnits.memory == $p.max_tx_mem
            and .maxTxSize == $p.max_tx_size),
        ref_script_fee_match: (
            .minFeeRefScriptCostPerByte == $p.min_fee_ref_script_cost_per_byte)
      }
    | {ok: (.protocol_major == $p.protocol_major
            and .plutus_v3_params == $p.plutus_v3_params
            and .plutus_v3_sha256 == $p.plutus_v3_sha256
            and .prices_match and .max_tx_match and .ref_script_fee_match)} + .
' "$resp") || cannot "cannot compare the response with $pin"

# The exit code comes from the object that is printed, parsed again.
ok=$(printf '%s\n' "$out" | jq -sr 'if length == 1 and (.[0].ok | type == "boolean") then .[0].ok else "bad" end') ||
    cannot "the comparison did not produce one object"
case "$ok" in
true) printf '%s\n' "$out" >&3; exit 0 ;;
false) printf '%s\n' "$out" >&3; exit 1 ;;
*) cannot "the comparison did not produce one object" ;;
esac
