#!/usr/bin/env bash
# Cross-checks the judge's SLH-DSA-SHA2-128s generator (harness::slh, over RustCrypto slh-dsa) against
# OpenSSL, a third implementation. Local only: it needs OpenSSL 3.5 or later, which CI does not have.
#
# usage: [OPENSSL=/path/to/openssl] crosscheck/openssl-check.sh
#
# 20 keys and deterministic signatures from the ignored harness test write_openssl_inputs (seed 7). For
# each: OpenSSL must accept the signature, must reject it with one byte, (i*389) % 7856, xored by 1, and,
# signing the message deterministically with the same secret key, must produce the same bytes.
# Prints one JSON line: {"openssl": "<version>", "accepted": "a/20", "rejected": "r/20", "identical": "d/20"}.
# Exit 0 when all three are 20/20, 1 otherwise, 2 on usage or a failed step, 3 when $OPENSSL has no
# SLH-DSA-SHA2-128s (OpenSSL 3.4 or earlier, or LibreSSL, which macOS installs as /usr/bin/openssl).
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
    *SLH-DSA-SHA2-128s*) ;;
    *)
        echo "openssl-check.sh: $version has no SLH-DSA-SHA2-128s (needs OpenSSL 3.5 or later)" >&2
        exit 3
        ;;
esac

dir=$(mktemp -d "${TMPDIR:-/tmp}/openssl-check.XXXXXX")
trap 'rm -r "$dir"' EXIT

# The judge's rust-toolchain.toml applies from inside $J.
if ! (cd "$J" && SLH_OPENSSL_OUT="$dir/cases.json" cargo test --locked --release \
        --manifest-path "$J/Cargo.toml" -p harness --test slh_gen -- --ignored --exact write_openssl_inputs) \
        >"$dir/cargo.log" 2>&1; then
    cat "$dir/cargo.log" >&2
    echo "openssl-check.sh: the harness test write_openssl_inputs failed" >&2
    exit 2
fi

if ! python3 -I - "$dir/cases.json" "$dir" "$N" <<'PY'
import json, sys
spki = bytes.fromhex("3030300b0609608648016503040314032100")         # SubjectPublicKeyInfo, id-slh-dsa-sha2-128s
pkcs8 = bytes.fromhex("3052020100300b06096086480165030403140440")    # PKCS#8 OneAsymmetricKey, the same OID
with open(sys.argv[1], encoding="ascii") as f:
    cases = json.load(f)["cases"]
d, n = sys.argv[2], int(sys.argv[3])
assert len(cases) == n, "expected %d cases, got %d" % (n, len(cases))
def put(name, b):
    with open("%s/%s" % (d, name), "wb") as f:
        f.write(b)
for i, c in enumerate(cases):
    pk, sk, msg, sig = (bytes.fromhex(c[k]) for k in ("pk", "sk", "msg", "sig"))
    assert len(pk) == 32 and len(sk) == 64 and len(sig) == 7856 and sk[32:] == pk, i
    put("pk%d.der" % i, spki + pk)
    put("sk%d.der" % i, pkcs8 + sk)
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
