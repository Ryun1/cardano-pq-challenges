"""Independent FIPS 205 SLH-DSA-SHA2-128s verifier (pure mode, empty context) in Python, written straight
from the standard. Used as the second implementation for cross-checks.

It shares no code or tables with the Rust judge and uses only the standard library (it also counts
SHA-256 calls and compression-function blocks per verify, in STATS). Run it as `python3 -I slh_ref.py`:
  (no arguments)      check the six official vectors (../../vectors/official.json); prints the report below
  --check FILE        FILE (or - for stdin) is {"cases": [{"id"?, "pk", "msg", "sig", "expect"}, ...]} in hex;
                      "expect" is true, false or "false|error" (met by false). Prints
                      {"ok": bool, "n": N, "mismatches": [...], "malformed": K, "malformed_ids": [...]}
                      and exits 0 when every case's slh_verify result equals its "expect", 1 otherwise.
                      A case whose input does not have the expected shape (not an object, a missing
                      "pk"/"msg"/"sig" key, a value that is not a hex string) counts as false and is also
                      counted in "malformed" (its "id", if any, in "malformed_ids"); a byte string of any
                      length is a well-formed input, and slh_verify answers it (false if invalid). Any
                      exception while verifying is false.
  --digest FILE       the same input without "expect"; prints {"digests": [...]}: per case the 30-byte
                      H_msg output in hex, with R = sig[:16] and M' = 00 00 msg (null for a case that is
                      malformed or whose pk is not 32 bytes or whose sig is shorter than 16 bytes; exit 1
                      if any is null).
Exit 2 on usage."""
import hashlib, re

n, h, d, hp, a, k, lg_w, m = 16, 63, 7, 9, 12, 14, 4, 30
w = 16
len1, len2 = 32, 3
LEN = len1 + len2
WOTS_HASH, WOTS_PK, TREE, FORS_TREE, FORS_ROOTS = 0, 1, 2, 3, 4  # FIPS 205 Table 1

STATS = {"calls": 0, "blocks": 0, "F": 0, "H": 0, "T": 0, "Hmsg": 0, "chain_steps": 0}

def sha256(x):
    STATS["calls"] += 1
    STATS["blocks"] += (len(x) + 9 + 63) // 64
    return hashlib.sha256(x).digest()

class Adrs:
    def __init__(self): self.layer = self.tree = self.typ = self.w1 = self.w2 = self.w3 = 0
    def copy(self):
        c = Adrs(); c.__dict__.update(self.__dict__); return c
    def set_type_and_clear(self, t): self.typ = t; self.w1 = self.w2 = self.w3 = 0
    def compressed(self):  # FIPS 205 §11.2: ADRSc, 22 bytes
        return (self.layer.to_bytes(1, "big") + (self.tree % 2**64).to_bytes(8, "big") + self.typ.to_bytes(1, "big")
                + self.w1.to_bytes(4, "big") + self.w2.to_bytes(4, "big") + self.w3.to_bytes(4, "big"))

def Fh(seed, adrs, x, kind):
    STATS[kind] += 1
    return sha256(seed + bytes(64 - n) + adrs.compressed() + x)[:n]

def mgf1(seed, length):
    out, c = b"", 0
    while len(out) < length:
        out += sha256(seed + c.to_bytes(4, "big")); c += 1
    return out[:length]

def h_msg(R, seed, root, M):
    STATS["Hmsg"] += 1
    return mgf1(R + seed + sha256(R + seed + root + M), m)

def base_2b(X, b, out_len):
    i = bits = total = 0; out = []
    for _ in range(out_len):
        while bits < b:
            total = (total << 8) + X[i]; i += 1; bits += 8
        bits -= b
        out.append((total >> bits) % (1 << b))
    return out

def chain(X, i, s, seed, adrs):
    tmp = X
    for j in range(i, i + s):
        adrs.w3 = j
        STATS["chain_steps"] += 1
        tmp = Fh(seed, adrs, tmp, "F")
    return tmp

def wots_pk_from_sig(sig, M, seed, adrs):
    msg = base_2b(M, lg_w, len1)
    csum = sum(w - 1 - x for x in msg)
    csum <<= (8 - ((len2 * lg_w) % 8)) % 8
    msg += base_2b(csum.to_bytes((len2 * lg_w + 7) // 8, "big"), lg_w, len2)
    tmp = b""
    for i in range(LEN):
        adrs.w2 = i
        tmp += chain(sig[i * n:(i + 1) * n], msg[i], w - 1 - msg[i], seed, adrs)
    pa = adrs.copy(); pa.set_type_and_clear(WOTS_PK); pa.w1 = adrs.w1
    return Fh(seed, pa, tmp, "T")

def xmss_pk_from_sig(idx, sig_x, M, seed, adrs):
    adrs.set_type_and_clear(WOTS_HASH); adrs.w1 = idx
    node = wots_pk_from_sig(sig_x[:LEN * n], M, seed, adrs)
    auth = sig_x[LEN * n:]
    adrs.set_type_and_clear(TREE); adrs.w3 = idx
    for j in range(hp):
        adrs.w2 = j + 1
        aj = auth[j * n:(j + 1) * n]
        if (idx >> j) % 2 == 0:
            adrs.w3 //= 2; node = Fh(seed, adrs, node + aj, "H")
        else:
            adrs.w3 = (adrs.w3 - 1) // 2; node = Fh(seed, adrs, aj + node, "H")
    return node

def ht_verify(M, sig_ht, seed, idx_tree, idx_leaf, root):
    adrs = Adrs(); adrs.tree = idx_tree
    xs = (LEN + hp) * n
    node = xmss_pk_from_sig(idx_leaf, sig_ht[:xs], M, seed, adrs)
    for j in range(1, d):
        idx_leaf = idx_tree % (1 << hp); idx_tree >>= hp
        adrs.layer = j; adrs.tree = idx_tree
        node = xmss_pk_from_sig(idx_leaf, sig_ht[j * xs:(j + 1) * xs], node, seed, adrs)
    return node == root

def fors_pk_from_sig(sig_f, md, seed, adrs):
    idx = base_2b(md, a, k); roots = b""
    for i in range(k):
        base = i * (a + 1) * n
        sk = sig_f[base:base + n]
        adrs.w2 = 0; adrs.w3 = i * 2**a + idx[i]
        node = Fh(seed, adrs, sk, "F")
        auth = sig_f[base + n:base + (a + 1) * n]
        for j in range(a):
            adrs.w2 = j + 1
            aj = auth[j * n:(j + 1) * n]
            if (idx[i] >> j) % 2 == 0:
                adrs.w3 //= 2; node = Fh(seed, adrs, node + aj, "H")
            else:
                adrs.w3 = (adrs.w3 - 1) // 2; node = Fh(seed, adrs, aj + node, "H")
        roots += node
    pa = adrs.copy(); pa.set_type_and_clear(FORS_ROOTS); pa.w1 = adrs.w1
    return Fh(seed, pa, roots, "T")

def slh_verify(M, sig, pk, ctx=b""):
    return slh_verify_internal_mp(bytes([0, len(ctx)]) + ctx + M, sig, pk)

def slh_verify_internal_mp(Mp, sig, pk):
    if len(sig) != n * (1 + k * (1 + a) + h + d * LEN) or len(pk) != 2 * n:
        return False
    seed, root = pk[:n], pk[n:]
    R = sig[:n]; sf = sig[n:n + k * (1 + a) * n]; sh = sig[n + k * (1 + a) * n:]
    dg = h_msg(R, seed, root, Mp)
    md = dg[:21]
    idx_tree = int.from_bytes(dg[21:28], "big") % 2**(h - h // d)
    idx_leaf = int.from_bytes(dg[28:30], "big") % 2**(h // d)
    adrs = Adrs(); adrs.tree = idx_tree; adrs.set_type_and_clear(FORS_TREE); adrs.w1 = idx_leaf
    pk_fors = fors_pk_from_sig(sf, md, seed, adrs)
    return ht_verify(pk_fors, sh, seed, idx_tree, idx_leaf, root)



# ---- command line ----
HEX_RE = re.compile(r"(?:[0-9a-fA-F]{2})*")

def unhex(s):
    if not isinstance(s, str) or not HEX_RE.fullmatch(s):
        raise ValueError("not hex")
    return bytes.fromhex(s)

def parse_case(c):
    """(pk, msg, sig) as bytes, or None when the case does not have the expected shape."""
    if not isinstance(c, dict):
        return None
    try:
        return tuple(unhex(c[k]) for k in ("pk", "msg", "sig"))
    except (KeyError, ValueError):
        return None

def check_case(c):
    """slh_verify on one case's hex pk, msg and sig; False for a malformed case or any exception."""
    parsed = parse_case(c)
    if parsed is None:
        return False
    pk, msg, sig = parsed
    try:
        return slh_verify(msg, sig, pk) is True
    except Exception:
        return False

def agrees(want, got):
    """`want` is true or false, or the string "false|error": invalid, whether by false or by an
    exception (both are false here)."""
    if want == "false|error":
        return got is False
    return isinstance(want, bool) and got == want

def check(doc):
    """{"cases": [{"pk", "msg", "sig", "expect"}, ...]} -> the report; other keys are ignored."""
    cases = doc.get("cases") if isinstance(doc, dict) else None
    if not isinstance(cases, list) or not cases:
        return {"ok": False, "n": 0, "mismatches": [], "error": "no cases: expected {\"cases\": [...]} with at least one case"}
    mismatches = []
    malformed_ids = []
    malformed = 0
    for i, c in enumerate(cases):
        want = c.get("expect") if isinstance(c, dict) else None
        if parse_case(c) is None:
            malformed += 1
            if isinstance(c, dict) and isinstance(c.get("id"), str):
                malformed_ids.append(c["id"])
        got = check_case(c)
        if not agrees(want, got):
            m = {"i": i, "expect": want, "got": got}
            if isinstance(c, dict) and isinstance(c.get("id"), str):
                m["id"] = c["id"]
            mismatches.append(m)
    return {"ok": not mismatches, "n": len(cases), "mismatches": mismatches,
            "malformed": malformed, "malformed_ids": malformed_ids}

def digest_case(c):
    """The 30-byte H_msg output of one case as hex (R = sig[:16], M' = 00 00 msg), or None."""
    parsed = parse_case(c)
    if parsed is None:
        return None
    pk, msg, sig = parsed
    if len(pk) != 2 * n or len(sig) < n:
        return None
    return h_msg(sig[:n], pk[:n], pk[n:], b"\x00\x00" + msg).hex()

def digests(doc):
    cases = doc.get("cases") if isinstance(doc, dict) else None
    if not isinstance(cases, list) or not cases:
        return {"digests": [], "error": "no cases: expected {\"cases\": [...]} with at least one case"}
    return {"digests": [digest_case(c) for c in cases]}

def official():
    """The six official vectors as --check cases."""
    import json, os
    here = os.path.dirname(os.path.abspath(__file__))
    with open(os.path.join(here, "..", "..", "vectors", "official.json"), encoding="ascii") as f:
        v = json.load(f)
    return {"cases": [{"id": e["name"], "pk": e["pk"], "msg": e["msg"], "sig": e["sig"], "expect": e["valid"]}
                      for e in v["vectors"]]}

def main(argv):
    import json, sys
    if len(argv) == 3 and argv[1] in ("--check", "--digest"):
        try:
            if argv[2] == "-":
                text = sys.stdin.read()
            else:
                with open(argv[2], encoding="ascii") as f:
                    text = f.read()
            doc = json.loads(text)
        except Exception as e:
            error = "cannot read %s: %s" % (argv[2], type(e).__name__)
            if argv[1] == "--check":
                print(json.dumps({"ok": False, "n": 0, "mismatches": [], "error": error}))
            else:
                print(json.dumps({"digests": [], "error": error}))
            return 1
        if argv[1] == "--check":
            report = check(doc)
            print(json.dumps(report))
            return 0 if report["ok"] else 1
        report = digests(doc)
        print(json.dumps(report))
        return 0 if report["digests"] and None not in report["digests"] else 1
    if len(argv) != 1:
        sys.stderr.write("usage: python3 -I slh_ref.py [--check FILE|- | --digest FILE|-]\n")
        return 2
    report = check(official())
    print(json.dumps(report))
    return 0 if report["ok"] else 1

if __name__ == "__main__":
    import sys
    sys.exit(main(sys.argv))
