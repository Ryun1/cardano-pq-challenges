"""Independent ML-DSA-44 verifier written from FIPS 204 (final, August 2024). Standard library only.

Interfaces (all return bool):
  verify(pk, msg, sig, ctx=b"")                       Alg 3  ML-DSA.Verify, pure mode
  hash_verify(pk, msg, sig, ctx=b"", ph="SHA2-512")    Alg 5  HashML-DSA.Verify
  verify_internal(pk, Mp, sig)                         Alg 8  ML-DSA.Verify_internal over M'
  verify_mu(pk, mu, sig)                               Alg 8 from line 7 with an external 64-byte mu
Each takes lax=... : a set of relaxations used only to show that a trap class isolates one check:
  "hint"  HintBitUnpack (Alg 21) with its three ⊥ checks removed (indices read from y itself)
  "norm"  no ‖z‖∞ < γ1−β check
  "prefix1" / "prefix2"  compare only the first 1 / 2 bytes of c~
usage:
  python3 -I mldsa_ref.py --check cases.jsonl|- [--lax hint,norm,prefix1,prefix2]
      cases.jsonl (or - for stdin): the kit's `cases --raw` document {"cases": [{"id", ...}]}, or one {"name", "pk", "msg", "sig", "expect"} per line (hex; pure mode, empty context). Prints one
      JSON line per case ({name, ref, expect}) and a summary ({summary, n, mismatches, lax}); exit 1 when a case
      disagrees with its "expect" (never with --lax: that shows which cases a broken verifier would accept).
  python3 -I mldsa_ref.py --acvp [acvp-sigver-ml-dsa-44.json]
      every ML-DSA-44 case of ACVP-Server's ML-DSA-sigVer-FIPS204 (default: ../../vectors/
      acvp-sigver-ml-dsa-44.json), each through its own interface: external/pure -> verify(ctx),
      external/preHash -> hash_verify, internal -> verify_internal(M'), internal externalMu -> verify_mu.
      Prints a summary with python_ref_agrees "60/60" and the cases that fit the raw pure, empty-context
      interface; exit 1 when any case disagrees."""
import hashlib, json, os, sys

Q, N, K, L, ETA, TAU = 8380417, 256, 4, 4, 2, 39
GAMMA1, GAMMA2, BETA, OMEGA, D, LAMBDA = 1 << 17, (8380417 - 1) // 88, 78, 80, 13, 128
CT_LEN = LAMBDA // 4                      # 32 bytes of c~
PK_LEN = 32 + 32 * K * 10                 # 1312
SIG_LEN = CT_LEN + L * 32 * 18 + OMEGA + K  # 2420

def H(data, n): return hashlib.shake_256(data).digest(n)

def mod_pm(r, m):  # r mod± m
    x = r % m
    return x - m if x > m // 2 else x

def bitrev8(k): return int(f"{k:08b}"[::-1], 2)
ZETAS = [pow(1753, bitrev8(k), Q) for k in range(256)]

def ntt(w):  # Alg 41
    a = [x % Q for x in w]; m = 0; ln = 128
    while ln >= 1:
        for start in range(0, 256, 2 * ln):
            m += 1; z = ZETAS[m]
            for j in range(start, start + ln):
                t = z * a[j + ln] % Q
                a[j + ln] = (a[j] - t) % Q; a[j] = (a[j] + t) % Q
        ln //= 2
    return a

def intt(w):  # Alg 42
    a = list(w); m = 256; ln = 1
    while ln < 256:
        for start in range(0, 256, 2 * ln):
            m -= 1; z = -ZETAS[m]
            for j in range(start, start + ln):
                t = a[j]; a[j] = (t + a[j + ln]) % Q
                a[j + ln] = z * (t - a[j + ln]) % Q
        ln *= 2
    return [x * 8347681 % Q for x in a]

# ---- sampling
def sample_in_ball(rho):  # Alg 29
    stream = hashlib.shake_256(rho).digest(8 + 1024)  # far more than ever needed (~2^-?? to run out; asserted)
    signs = int.from_bytes(stream[:8], "little"); pos = 8
    c = [0] * 256
    for i in range(256 - TAU, 256):
        while True:
            assert pos < len(stream), "SampleInBall stream exhausted"
            j = stream[pos]; pos += 1
            if j <= i: break
        c[i] = c[j]
        c[j] = Q - 1 if (signs >> (i + TAU - 256)) & 1 else 1
    return c

def rej_ntt_poly(seed):  # Alg 30, squeezing in 168-byte blocks as needed
    out, nbytes, buf, pos = [], 840, b"", 0
    while len(out) < 256:
        if pos + 3 > len(buf):
            buf = hashlib.shake_128(seed).digest(nbytes); nbytes += 168 * 4
        b0, b1, b2 = buf[pos], buf[pos + 1], buf[pos + 2] & 0x7F; pos += 3
        z = b0 | b1 << 8 | b2 << 16
        if z < Q: out.append(z)
    return out

def expand_a(rho):  # Alg 32
    return [[rej_ntt_poly(rho + bytes([s, r])) for s in range(L)] for r in range(K)]

# ---- rounding
def decompose(r):  # Alg 36
    rp = r % Q; r0 = mod_pm(rp, 2 * GAMMA2)
    if rp - r0 == Q - 1: return 0, r0 - 1
    return (rp - r0) // (2 * GAMMA2), r0

def use_hint(h, r):  # Alg 40
    m = (Q - 1) // (2 * GAMMA2)
    r1, r0 = decompose(r)
    if h and r0 > 0: return (r1 + 1) % m
    if h: return (r1 - 1) % m
    return r1

# ---- encodings
def simple_bit_unpack(v, bits):  # Alg 18 (little-endian bit order)
    x = int.from_bytes(v, "little"); mask = (1 << bits) - 1
    return [(x >> (bits * i)) & mask for i in range(len(v) * 8 // bits)]

def simple_bit_pack(w, bits):  # Alg 16
    x = 0
    for i, c in enumerate(w): x |= c << (bits * i)
    return x.to_bytes(len(w) * bits // 8, "little")

def pk_decode(pk):  # Alg 23
    return pk[:32], [simple_bit_unpack(pk[32 + 320 * i: 32 + 320 * (i + 1)], 10) for i in range(K)]

def hint_bit_unpack(y, lax=False):  # Alg 21; None is ⊥
    h = [[0] * 256 for _ in range(K)]; index = 0
    for i in range(K):
        if not lax and (y[OMEGA + i] < index or y[OMEGA + i] > OMEGA): return None
        first = index
        while index < y[OMEGA + i]:
            if index >= len(y): return None
            if not lax and index > first and y[index - 1] >= y[index]: return None
            h[i][y[index]] = 1; index += 1
    if not lax:
        for i in range(index, OMEGA):
            if y[i] != 0: return None
    return h

def sig_decode(sig, lax=False):  # Alg 27
    ct = sig[:CT_LEN]
    z = []
    for i in range(L):
        w = simple_bit_unpack(sig[CT_LEN + 576 * i: CT_LEN + 576 * (i + 1)], 18)
        z.append([GAMMA1 - c for c in w])        # BitUnpack(·, γ1−1, γ1)
    return ct, z, hint_bit_unpack(sig[CT_LEN + 576 * L:], lax)

def w1_encode(w1): return b"".join(simple_bit_pack(p, 6) for p in w1)  # Alg 28

# ---- verify
def verify_mu(pk, mu, sig, lax=()):  # Alg 8 from line 7 on, with mu given
    if len(pk) != PK_LEN or len(sig) != SIG_LEN or len(mu) != 64: return False
    rho, t1 = pk_decode(pk)
    ct, z, h = sig_decode(sig, "hint" in lax)
    if h is None: return False
    A = expand_a(rho)
    c_hat = ntt(sample_in_ball(ct))
    z_hat = [ntt(p) for p in z]
    t1_hat = [ntt([c << D for c in p]) for p in t1]
    w1 = []
    for r in range(K):
        acc = [0] * 256
        for s in range(L):
            a = A[r][s]; zh = z_hat[s]
            for i in range(256): acc[i] += a[i] * zh[i]
        th = t1_hat[r]
        wa = intt([(acc[i] - c_hat[i] * th[i]) % Q for i in range(256)])
        w1.append([use_hint(h[r][i], wa[i]) for i in range(256)])
    ctp = H(mu + w1_encode(w1), CT_LEN)
    znorm = max(abs(c) for p in z for c in p)
    n = 1 if "prefix1" in lax else 2 if "prefix2" in lax else CT_LEN
    return ("norm" in lax or znorm < GAMMA1 - BETA) and ct[:n] == ctp[:n]

def verify_internal(pk, Mp, sig, lax=()):  # Alg 8
    if len(pk) != PK_LEN: return False
    return verify_mu(pk, H(H(pk, 64) + Mp, 64), sig, lax)

def verify(pk, msg, sig, ctx=b"", lax=()):  # Alg 3
    if len(ctx) > 255: return False
    return verify_internal(pk, bytes([0, len(ctx)]) + ctx + msg, sig, lax)

# OIDs (DER) and functions for HashML-DSA (FIPS 204 §5.4.1)
_PH = {
    "SHA2-224": ("608648016503040204", lambda m: hashlib.sha224(m).digest()),
    "SHA2-256": ("608648016503040201", lambda m: hashlib.sha256(m).digest()),
    "SHA2-384": ("608648016503040202", lambda m: hashlib.sha384(m).digest()),
    "SHA2-512": ("608648016503040203", lambda m: hashlib.sha512(m).digest()),
    "SHA2-512/224": ("608648016503040205", lambda m: hashlib.new("sha512_224", m).digest()),
    "SHA2-512/256": ("608648016503040206", lambda m: hashlib.new("sha512_256", m).digest()),
    "SHA3-224": ("608648016503040207", lambda m: hashlib.sha3_224(m).digest()),
    "SHA3-256": ("608648016503040208", lambda m: hashlib.sha3_256(m).digest()),
    "SHA3-384": ("608648016503040209", lambda m: hashlib.sha3_384(m).digest()),
    "SHA3-512": ("60864801650304020a", lambda m: hashlib.sha3_512(m).digest()),
    "SHAKE-128": ("60864801650304020b", lambda m: hashlib.shake_128(m).digest(32)),
    "SHAKE-256": ("60864801650304020c", lambda m: hashlib.shake_256(m).digest(64)),
}

def hash_mprime(msg, ctx, ph):
    oid, f = _PH[ph]
    return bytes([1, len(ctx)]) + ctx + bytes.fromhex("0609" + oid) + f(msg)

def hash_verify(pk, msg, sig, ctx=b"", ph="SHA2-512", lax=()):  # Alg 5
    if len(ctx) > 255: return False
    return verify_internal(pk, hash_mprime(msg, ctx, ph), sig, lax)

def _cases(path):
    """--check input, FILE or - for stdin: the kit's `cases --raw` document
    {"cases": [{"id", "pk", "msg", "sig", "expect"}, ...]}, or one {"name", ...} per line."""
    text = sys.stdin.read() if path == "-" else open(path).read()
    try:
        doc = json.loads(text)
    except ValueError:
        doc = None
    if isinstance(doc, dict) and "cases" in doc:
        return [dict(c, name=c.get("id", c.get("name"))) for c in doc["cases"]]
    return [json.loads(line) for line in text.splitlines() if line.strip()]

def check(path, lax):
    n = bad = 0
    for c in _cases(path):
        ok = verify(*(bytes.fromhex(c[k]) for k in ("pk", "msg", "sig")), lax=lax)
        exp = c.get("expect")
        # The kit writes "false|error" for cases a verifier may refuse either way; the reference
        # answers False there, which that allows.
        agrees = (("true" if ok else "false") in exp.split("|")) if isinstance(exp, str) else ok == exp
        n += 1; bad += exp is not None and not agrees
        print(json.dumps({"name": c["name"], "ref": ok, "expect": exp}))
    print(json.dumps({"summary": True, "n": n, "mismatches": bad, "lax": list(lax)}))
    return 1 if bad and not lax else 0

def acvp(path):
    proj = json.load(open(path))
    agree = total = 0
    fits = []
    for g in proj["testGroups"]:
        if g["parameterSet"] != "ML-DSA-44":
            continue
        for t in g["tests"]:
            exp = t["testPassed"]
            pk, sig = bytes.fromhex(t["pk"]), bytes.fromhex(t["signature"])
            ctx = bytes.fromhex(t.get("context", ""))
            if g["signatureInterface"] == "external" and g["preHash"] == "pure":
                msg = bytes.fromhex(t["message"]); ok = verify(pk, msg, sig, ctx)
                if not ctx: fits.append((f"acvp{t['tcId']}", exp))
            elif g["signatureInterface"] == "external":
                ok = hash_verify(pk, bytes.fromhex(t["message"]), sig, ctx, t["hashAlg"])
            elif g.get("externalMu"):
                ok = verify_mu(pk, bytes.fromhex(t["mu"]), sig)
            else:
                mp = bytes.fromhex(t["message"]); ok = verify_internal(pk, mp, sig)
                if mp[:2] == b"\0\0": fits.append((f"acvp{t['tcId']}", exp))
            total += 1; agree += ok == exp
            if ok != exp: print("ACVP disagrees:", g["tgId"], t["tcId"], exp, ok)
    print(json.dumps({"acvp_ml_dsa_44_cases": total, "python_ref_agrees": f"{agree}/{total}", "raw_interface_cases": fits}))
    return 0 if agree == total and total > 0 else 1

def main(argv):
    lax = ()
    if "--lax" in argv:
        i = argv.index("--lax")
        if i + 1 >= len(argv) or argv[i + 1].startswith("--"):
            sys.stderr.write("mldsa_ref.py: --lax needs a value (hint,norm,prefix1,prefix2)\n" + __doc__ + "\n")
            return 2
        lax = tuple(argv[i + 1].split(","))
        unknown = set(lax) - {"hint", "norm", "prefix1", "prefix2"}
        if unknown:
            sys.stderr.write("mldsa_ref.py: unknown --lax value %s\n" % ",".join(sorted(unknown)))
            return 2
    if "--acvp" in argv:
        i = argv.index("--acvp")
        default = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "vectors", "acvp-sigver-ml-dsa-44.json")
        path = argv[i + 1] if i + 1 < len(argv) and not argv[i + 1].startswith("--") else default
        return acvp(path)
    if "--check" in argv:
        return check(argv[argv.index("--check") + 1], lax)
    sys.stderr.write(__doc__ + "\n")
    return 2

if __name__ == "__main__":
    sys.exit(main(sys.argv))
