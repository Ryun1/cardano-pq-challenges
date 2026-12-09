#!/usr/bin/env bash
# Cross-checks the judge's ML-DSA-44 generator (harness::mldsa, over RustCrypto ml-dsa) against
# OpenSSL, a third implementation. Local only: it needs OpenSSL 3.5 or later, which CI does not have.
#
# usage: [OPENSSL=/path/to/openssl] crosscheck/openssl-check.sh
#
# 20 keys and deterministic signatures from the ignored harness test write_openssl_inputs (seed 7). For
# each: OpenSSL must accept the signature, must reject it with one byte, (i*389) % 2420, xored by 1, and,
# signing the message deterministically with the same key (loaded from its 32-byte seed xi), must produce
# the same bytes. Pure mode, empty context: `pkeyutl -rawin` with ML-DSA's defaults.
# Prints one JSON line: {"openssl": "<version>", "accepted": "a/20", "rejected": "r/20", "identical": "d/20"}.
# Exit 0 when all three are 20/20, 1 otherwise, 2 on usage or a failed step, 3 when $OPENSSL has no
# ML-DSA-44 (OpenSSL 3.4 or earlier, or LibreSSL, which macOS installs as /usr/bin/openssl).
set -euo pipefail

if [ "$#" -ne 0 ]; then
    echo "usage: [OPENSSL=/path/to/openssl] $0" >&2
    exit 2
fi

OPENSSL=${OPENSSL:-openssl}
here=$(cd "$(dirname "$0")" && pwd)
J=$(cd "$here/.." && pwd)
N=20

version=$("$OPENSSL" version 2>/dev/null || true)
version=${version:-$OPENSSL}
algs=$("$OPENSSL" list -signature-algorithms 2>/dev/null || true)
case "$algs" in
    *ML-DSA-44*) ;;
    *)
        echo "openssl-check.sh: $version has no ML-DSA-44 (needs OpenSSL 3.5 or later)" >&2
        exit 3
        ;;
esac

dir=$(mktemp -d "${TMPDIR:-/tmp}/openssl-check.XXXXXX")
trap 'rm -r "$dir"' EXIT

# The judge's rust-toolchain.toml applies from inside $J.
if ! (cd "$J" && MLDSA_OPENSSL_OUT="$dir/cases.json" cargo test --locked --release \
        --manifest-path "$J/Cargo.toml" -p harness --test mldsa_gen -- --ignored --exact write_openssl_inputs) \
        >"$dir/cargo.log" 2>&1; then
    cat "$dir/cargo.log" >&2
    echo "openssl-check.sh: the harness test write_openssl_inputs failed" >&2
    exit 2
fi

if ! python3 -I - "$dir/cases.json" "$dir" "$N" <<'PY'
import json, sys
spki = bytes.fromhex("30820532300b060960864801650304031103820521" "00")  # SubjectPublicKeyInfo, id-ml-dsa-44
pkcs8 = bytes.fromhex("3034020100300b0609608648016503040311" "0422" "8020")  # PKCS#8, id-ml-dsa-44, seed-only [0] xi
with open(sys.argv[1], encoding="ascii") as f:
    cases = json.load(f)["cases"]
d, n = sys.argv[2], int(sys.argv[3])
assert len(cases) == n, "expected %d cases, got %d" % (n, len(cases))
def put(name, b):
    with open("%s/%s" % (d, name), "wb") as f:
        f.write(b)
for i, c in enumerate(cases):
    pk, xi, msg, sig = (bytes.fromhex(c[k]) for k in ("pk", "xi", "msg", "sig"))
    assert len(pk) == 1312 and len(xi) == 32 and len(sig) == 2420, i
    put("pk%d.der" % i, spki + pk)
    put("sk%d.der" % i, pkcs8 + xi)
    put("m%d" % i, msg)
    put("s%d" % i, sig)
    bad = bytearray(sig)
    bad[(i * 389) % len(bad)] ^= 0x01
    put("bad%d" % i, bytes(bad))
PY
then
    echo "openssl-check.sh: splitting the cases failed" >&2
    exit 2
fi

accepted=0
rejected=0
identical=0
i=0
while [ "$i" -lt "$N" ]; do
    if "$OPENSSL" pkeyutl -verify -rawin -pubin -keyform DER -inkey "$dir/pk$i.der" \
            -in "$dir/m$i" -sigfile "$dir/s$i" >/dev/null 2>&1; then
        accepted=$((accepted + 1))
    fi
    if ! "$OPENSSL" pkeyutl -verify -rawin -pubin -keyform DER -inkey "$dir/pk$i.der" \
            -in "$dir/m$i" -sigfile "$dir/bad$i" >/dev/null 2>&1; then
        rejected=$((rejected + 1))
    fi
    if "$OPENSSL" pkeyutl -sign -rawin -keyform DER -inkey "$dir/sk$i.der" -in "$dir/m$i" \
            -out "$dir/o$i" -pkeyopt deterministic:1 >/dev/null 2>&1 \
            && cmp -s "$dir/o$i" "$dir/s$i"; then
        identical=$((identical + 1))
    fi
    i=$((i + 1))
done

echo "{\"openssl\": \"$version\", \"accepted\": \"$accepted/$N\", \"rejected\": \"$rejected/$N\", \"identical\": \"$identical/$N\"}"
if [ "$accepted" -eq "$N" ] && [ "$rejected" -eq "$N" ] && [ "$identical" -eq "$N" ]; then
    exit 0
fi
exit 1
