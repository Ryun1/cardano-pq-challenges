"""Wrong verifiers, to prove the plutus-ml-dsa-44 verify classes refuse shortcuts.

A test-only model of the challenge's contract (FIPS 204 ML-DSA-44, pure
mode, empty context: True exactly for a valid signature of M' = 00 00 msg
under a 1,312-byte key, signature 2,420 bytes), written separately from
mldsa_ref.py (it imports nothing from it and shares no code with it), with
switches that each take one shortcut a cheaper verifier might take.
Standard library only.

    python3 -I -B mldsa_mutants.py [--workload WFILE]... FILE...

Each FILE is the output of `cases --set verify --raw` for one seed, and each
WFILE (optional) that seed's `cases --set workload --raw`, in the same order.
The first file's first valid case is what the `memorise` mutant remembers.
Prints one JSON object:
  {"model": {FILE: [ids of cases the unmutated model gets wrong]},
   "mutants": {NAME: {FILE: <id of the first case it gets wrong> | null}},
   "skipped": {NAME: {WFILE: [ids of workload cases it answers without verifying]}}}
"skipped" lists the skip_if_* mutants only. A case expecting "false|error" is
met by False (any exception counts as False); `error_not_false` answers an
error of its own, which meets "false|error" only.

The mutants (one switch each):
  skip_norm, norm_le, norm_pos_only       the ||z|| < gamma1 - beta check
  hint_lax, hint_no_order, hint_no_tail,  HintBitUnpack (Alg 21) with all,
  hint_no_count_max, hint_no_count_min    or one, of its checks removed
  ctilde_prefix1 .. ctilde_prefix4        c~ compared in its first 1-4 bytes
  tr_of_rho                               tr = H(rho) instead of H(pk)
  msg_first_32, msg_first_1024            mu over a prefix of msg
  no_prefix, also_internal,               M' without the 00 00 bytes, or
  also_context, also_prehash              another M' accepted as well
  expand_a_5_blocks                       RejNTTPoly squeezes 5 blocks only
  sample_in_ball_1_block                  SampleInBall squeezes 1 block only
  skip_wrap, wrap_r0_unshifted            Decompose's r+ - r0 = q - 1 case
  trailing_pk, trailing_sig               bytes past 1,312 / 2,420 ignored
  constant_true, error_not_false, memorise
  skip_if_*                               True without verifying on a byte test
"""
import hashlib, json, sys
from concurrent.futures import ProcessPoolExecutor

Q = 8380417
D, TAU, GAMMA1, GAMMA2, K, L, BETA, OMEGA = 13, 39, 1 << 17, (8380417 - 1) // 88, 4, 4, 78, 80
PK_LEN, SIG_LEN, CT_LEN = 1312, 2420, 32
Z_BYTES = 576                       # 256 coefficients of 18 bits
INV256 = pow(256, Q - 2, Q)
OID_SHA512 = bytes.fromhex("0609608648016503040203")
ERROR = "error"

SKIP_IF = {
    "skip_if_pk0_lt_64": lambda pk, msg, sig: len(pk) > 0 and pk[0] < 64,
    "skip_if_msglen_odd": lambda pk, msg, sig: len(msg) % 2 == 1,
    "skip_if_msg0_lt_64": lambda pk, msg, sig: len(msg) > 0 and msg[0] < 64,
    "skip_if_ctilde0_lt_64": lambda pk, msg, sig: len(sig) > 0 and sig[0] < 64,
}

MUTANTS = [
    "skip_norm", "norm_le", "norm_pos_only",
    "hint_lax", "hint_no_order", "hint_no_tail", "hint_no_count_max", "hint_no_count_min",
    "ctilde_prefix1", "ctilde_prefix2", "ctilde_prefix3", "ctilde_prefix4",
    "tr_of_rho", "msg_first_32", "msg_first_1024",
    "no_prefix", "also_internal", "also_context", "also_prehash",
    "expand_a_5_blocks", "sample_in_ball_1_block", "skip_wrap", "wrap_r0_unshifted",
    "trailing_pk", "trailing_sig", "constant_true", "error_not_false",
] + sorted(SKIP_IF) + ["memorise"]


def shake256(data, n):
    return hashlib.shake_256(data).digest(n)


# zeta^BitRev7(m) mod q for m = 0..255 (FIPS 204 Appendix B, zeta = 1753).
ZETAS = [pow(1753, int(format(m, "08b")[::-1], 2), Q) for m in range(256)]


def ntt(f):
    """Algorithm 41."""
    a = [x % Q for x in f]
    m, length = 0, 128
    while length >= 1:
        for start in range(0, 256, 2 * length):
            m += 1
            zeta = ZETAS[m]
            for j in range(start, start + length):
                t = zeta * a[j + length] % Q
                a[j + length] = (a[j] - t) % Q
                a[j] = (a[j] + t) % Q
        length >>= 1
    return a


def ntt_inverse(a_hat):
    """Algorithm 42."""
    a = list(a_hat)
    m, length = 256, 1
    while length < 256:
        for start in range(0, 256, 2 * length):
            m -= 1
            zeta = Q - ZETAS[m]
            for j in range(start, start + length):
                t = a[j]
                a[j] = (t + a[j + length]) % Q
                a[j + length] = zeta * (t - a[j + length]) % Q
        length <<= 1
    return [x * INV256 % Q for x in a]


def unpack(chunk, bits):
    """256 little-endian fields of `bits` bits each (SimpleBitUnpack)."""
    x = int.from_bytes(chunk, "little")
    mask = (1 << bits) - 1
    return [(x >> (bits * i)) & mask for i in range(256)]


def rej_ntt_poly(seed, f):
    """Algorithm 30; mutated: only five 168-byte blocks squeezed, the
    missing coefficients left 0."""
    out = []
    if "expand_a_5_blocks" in f:
        stream = hashlib.shake_128(seed).digest(5 * 168)
        for p in range(0, len(stream), 3):
            v = stream[p] | stream[p + 1] << 8 | (stream[p + 2] & 0x7F) << 16
            if v < Q and len(out) < 256:
                out.append(v)
        return out + [0] * (256 - len(out))
    size = 840
    while True:
        stream = hashlib.shake_128(seed).digest(size)
        out = []
        for p in range(0, size, 3):
            v = stream[p] | stream[p + 1] << 8 | (stream[p + 2] & 0x7F) << 16
            if v < Q:
                out.append(v)
                if len(out) == 256:
                    return out
        size += 168 * 3


_A_HAT = {}


def a_hat_row(rho, r, f):
    """Row r of ExpandA (Alg 32): RejNTTPoly(rho || s || r) for s < 4,
    kept per (rho, r, squeeze mutant)."""
    key = (rho, r, "expand_a_5_blocks" in f)
    if key not in _A_HAT:
        if len(_A_HAT) > 4096:
            _A_HAT.clear()
        _A_HAT[key] = [rej_ntt_poly(rho + bytes((s, r)), f) for s in range(L)]
    return _A_HAT[key]


def sample_in_ball(ct, f):
    """Algorithm 29; mutated: one 136-byte block squeezed, and the loop stops
    where the bytes run out."""
    size = 136 if "sample_in_ball_1_block" in f else 136 * 4
    while True:
        stream = hashlib.shake_256(ct).digest(size)
        signs = int.from_bytes(stream[:8], "little")
        c = [0] * 256
        pos = 8
        done = True
        for i in range(256 - TAU, 256):
            while pos < size and stream[pos] > i:
                pos += 1
            if pos == size:
                done = "sample_in_ball_1_block" in f
                break
            j = stream[pos]
            pos += 1
            c[i] = c[j]
            c[j] = -1 if (signs >> (i + TAU - 256)) & 1 else 1
        if done:
            return c
        size *= 2


def decode_hint(y, f):
    """Algorithm 21, returning None for bottom; the mutants drop checks."""
    lax = "hint_lax" in f
    h = [[0] * 256 for _ in range(K)]
    idx = 0
    for i in range(K):
        count = y[OMEGA + i]
        if count < idx and not (lax or "hint_no_count_min" in f):
            return None
        if count > OMEGA and not (lax or "hint_no_count_max" in f):
            return None
        first = idx
        while idx < count:
            if idx > first and y[idx - 1] >= y[idx] and not (lax or "hint_no_order" in f):
                return None
            h[i][y[idx]] = 1
            idx += 1
    if not (lax or "hint_no_tail" in f):
        if any(y[idx:OMEGA]):
            return None
    return h


def high_bits_with_hint(hint, r, f):
    """UseHint(h, r) (Alg 40) over Decompose (Alg 36), m = 44."""
    rp = r % Q
    r0 = rp % (2 * GAMMA2)
    if r0 > GAMMA2:
        r0 -= 2 * GAMMA2
    if rp - r0 == Q - 1 and "skip_wrap" not in f:
        r1 = 0
        if "wrap_r0_unshifted" not in f:
            r0 -= 1
    else:
        r1 = (rp - r0) // (2 * GAMMA2)
    if not hint:
        return r1
    return (r1 + 1) % 44 if r0 > 0 else (r1 - 1) % 44


def z_ok(z, f):
    if "skip_norm" in f:
        return True
    bound = GAMMA1 - BETA
    for poly in z:
        for x in poly:
            if "norm_pos_only" in f:
                if x >= bound:
                    return False
            elif "norm_le" in f:
                if abs(x) > bound:
                    return False
            elif abs(x) >= bound:
                return False
    return True


def m_primes(msg, f):
    """The M' values the verifier accepts a signature of."""
    if "msg_first_32" in f:
        msg = msg[:32]
    if "msg_first_1024" in f:
        msg = msg[:1024]
    if "no_prefix" in f:
        return [msg]
    out = [b"\x00\x00" + msg]
    if "also_internal" in f:
        out.append(msg)
    if "also_context" in f:
        out.append(b"\x00\x01\x01" + msg)
    if "also_prehash" in f:
        out.append(b"\x01\x00" + OID_SHA512 + hashlib.sha512(msg).digest())
    return out


def recompute_ctilde(pk, sig, h, mp, f):
    rho = pk[:32]
    t1 = [unpack(pk[32 + 320 * i:32 + 320 * (i + 1)], 10) for i in range(K)]
    z = [[GAMMA1 - v for v in unpack(sig[CT_LEN + Z_BYTES * i:CT_LEN + Z_BYTES * (i + 1)], 18)]
         for i in range(L)]
    tr = shake256(rho if "tr_of_rho" in f else pk, 64)
    mu = shake256(tr + mp, 64)
    c_hat = ntt(sample_in_ball(sig[:CT_LEN], f))
    z_hat = [ntt(p) for p in z]
    w1 = []
    for r in range(K):
        acc = [0] * 256
        for s, a in enumerate(a_hat_row(rho, r, f)):
            zs = z_hat[s]
            acc = [(acc[n] + a[n] * zs[n]) % Q for n in range(256)]
        t_hat = ntt([x << D for x in t1[r]])
        diff = [(acc[n] - c_hat[n] * t_hat[n]) % Q for n in range(256)]
        w = ntt_inverse(diff)
        w1.append([high_bits_with_hint(h[r][n], w[n], f) for n in range(256)])
    packed = b"".join(
        sum(v << (6 * n) for n, v in enumerate(poly)).to_bytes(192, "little") for poly in w1)
    return z, shake256(mu + packed, 32)


def ctilde_match(ct, ctp, f):
    for n in (1, 2, 3, 4):
        if "ctilde_prefix%d" % n in f:
            return ct[:n] == ctp[:n]
    return ct == ctp


def verify(pk, msg, sig, f, memo):
    if "memorise" in f:
        return memo.get((pk, msg, sig), False)
    if "constant_true" in f:
        return True
    for name, test in SKIP_IF.items():
        if name in f and test(pk, msg, sig):
            return True
    if len(pk) < PK_LEN or (len(pk) != PK_LEN and "trailing_pk" not in f):
        return False
    if len(sig) < SIG_LEN or (len(sig) != SIG_LEN and "trailing_sig" not in f):
        return False
    pk, sig = pk[:PK_LEN], sig[:SIG_LEN]
    h = decode_hint(sig[SIG_LEN - OMEGA - K:], f)
    if h is None:
        return False
    for mp in m_primes(msg, f):
        z, ctp = recompute_ctilde(pk, sig, h, mp, f)
        if z_ok(z, f) and ctilde_match(sig[:CT_LEN], ctp, f):
            return True
    return False


def answer(c, f, memo):
    try:
        got = verify(bytes.fromhex(c["pk"]), bytes.fromhex(c["msg"]), bytes.fromhex(c["sig"]), f, memo)
    except Exception:
        got = False
    if got is False and "error_not_false" in f:
        return ERROR
    return got


def wrong(c, got):
    want = c["expect"]
    if want == "false|error":
        return got is not False and got != ERROR
    return got != want


def load(path):
    with open(path, encoding="ascii") as fh:
        return json.load(fh)["cases"]


def first_wrong(job):
    """One mutant's first wrong id on one file (or the model's wrong ids)."""
    path, name, memo = job
    cases = load(path)
    if name is None:
        return path, None, [c["id"] for c in cases if wrong(c, answer(c, set(), memo))]
    return path, name, next((c["id"] for c in cases if wrong(c, answer(c, {name}, memo))), None)


def main(argv):
    files, wfiles = [], []
    it = iter(argv)
    for a in it:
        if a == "--workload":
            wfiles.append(next(it))
        else:
            files.append(a)
    if not files:
        sys.stderr.write("usage: python3 -I -B mldsa_mutants.py [--workload WFILE]... FILE...\n")
        return 2
    first = next(c for c in load(files[0]) if c["expect"] is True)
    memo = {(bytes.fromhex(first["pk"]), bytes.fromhex(first["msg"]), bytes.fromhex(first["sig"])): True}
    report = {"model": {}, "mutants": {name: {} for name in MUTANTS}, "skipped": {}}
    jobs = [(p, name, memo) for p in files for name in [None] + MUTANTS]
    with ProcessPoolExecutor() as pool:
        for path, name, res in pool.map(first_wrong, jobs):
            if name is None:
                report["model"][path] = res
            else:
                report["mutants"][name][path] = res
    for name, test in SKIP_IF.items():
        report["skipped"][name] = {}
        for w in wfiles:
            report["skipped"][name][w] = [
                c["id"] for c in load(w)
                if test(bytes.fromhex(c["pk"]), bytes.fromhex(c["msg"]), bytes.fromhex(c["sig"]))]
    print(json.dumps(report))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
