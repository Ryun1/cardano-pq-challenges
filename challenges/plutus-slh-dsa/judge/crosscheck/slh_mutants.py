"""Wrong verifiers, to prove the plutus-slh-dsa verify classes refuse shortcuts.

A test-only model of the challenge's contract (FIPS 205 SLH-DSA-SHA2-128s,
pure mode, empty context: True exactly for a valid signature of
M' = 00 00 msg under a 32-byte key, signature 7,856 bytes), written
separately from slh_ref.py (it imports nothing from it), with switches that
each take one shortcut a cheaper verifier might take. Standard library only.

    python3 -I -B slh_mutants.py [--workload WFILE]... FILE...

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
"""
import hashlib, json, sys
from concurrent.futures import ProcessPoolExecutor

N = 16
PK_LEN, SIG_LEN = 32, 7856
K, A = 14, 12                      # FORS: 14 trees of height 12
LAYERS, HP = 7, 9                  # hypertree: 7 XMSS layers of height 9
CHAINS = 35                        # WOTS+: 32 message chains, 3 checksum chains
O_FORS, FORS_STRIDE = 16, 16 * (1 + A)          # 208
O_HT, HT_STRIDE, O_AUTH = O_FORS + K * FORS_STRIDE, 16 * (CHAINS + HP), 16 * CHAINS  # 2928, 704, 560
WOTS_HASH, WOTS_PK, TREE, FORS_TREE, FORS_ROOTS = 0, 1, 2, 3, 4
OID_SHA256 = bytes.fromhex("0609608648016503040201")
ERROR = "error"

SKIP_IF = {
    "skip_if_pk0_lt_85": lambda pk, msg, sig: len(pk) > 0 and pk[0] < 85,
    "skip_if_msglen_odd": lambda pk, msg, sig: len(msg) % 2 == 1,
    "skip_if_msg0_lt_64": lambda pk, msg, sig: len(msg) > 0 and msg[0] < 64,
    "skip_if_r0_lt_64": lambda pk, msg, sig: len(sig) > 0 and sig[0] < 64,
}

MUTANTS = [
    "root_prefix8", "root_prefix15", "root_prefix1", "root_suffix8", "skip_root",
    "constant_true", "trailing_sig", "no_sig_len", "trailing_pk", "no_pk_len",
    "idx_tree_unmasked", "idx_leaf_unmasked", "top_leaf_8bit",
    "keypair_table_no_511", "keypair_table_no_0",
    "fors_table_no_4095", "fors_table_no_0", "fors_w3_no_57343", "fors_w3_no_0",
    "tree_address_32bit", "also_internal", "also_prehash", "no_prefix",
    "skip_checksum", "skip_fors_tree_13", "swap_merkle_level_4", "stop_one_layer_early",
    "fors_digits_lsb_first", "also_context", "bottom_leaf_8bit",
    "msg_first_1024", "msg_first_4096", "error_not_false", "csum_8bit", "leaf_1byte",
] + sorted(SKIP_IF) + ["memorise"]

def sha256(b): return hashlib.sha256(b).digest()

class Hasher:
    """F, H and T of FIPS 205 section 11.2 (SHA2, n = 16): SHA-256 over
    PK.seed, 48 zero bytes, the 22-byte compressed address and the input;
    the first 64-byte block is hashed once per key."""
    def __init__(self, seed, f):
        self.base = hashlib.sha256(seed + bytes(64 - N))
        self.tree32 = "tree_address_32bit" in f

    def __call__(self, layer, tree, typ, w1, w2, w3, x):
        tree = tree & 0xFFFFFFFF if self.tree32 else tree % 2 ** 64
        h = self.base.copy()
        h.update(bytes((layer,)) + tree.to_bytes(8, "big") + bytes((typ,))
                 + w1.to_bytes(4, "big") + w2.to_bytes(4, "big") + w3.to_bytes(4, "big") + x)
        return h.digest()[:N]

def keypair(leaf, f):
    """The keypair address word of a leaf (WOTS_HASH, WOTS_PK, FORS_TREE,
    FORS_ROOTS); the mutants read it from a table one entry short (the
    missing entry reads as its neighbour) or from the leaf's low byte."""
    if "keypair_table_no_511" in f and leaf == 511:
        return 510
    if "keypair_table_no_0" in f and leaf == 0:
        return 1
    if "leaf_1byte" in f:
        return leaf & 0xFF
    return leaf

def fors_leaf_word(i, idx, f):
    """The tree-index word of FORS tree i's leaf idx: i * 4096 + idx."""
    w3 = (i << A) + idx
    if ("fors_table_no_4095" in f and idx == 4095) or ("fors_table_no_0" in f and idx == 0):
        return w3 ^ 1
    if ("fors_w3_no_57343" in f and w3 == 57343) or ("fors_w3_no_0" in f and w3 == 0):
        return w3 ^ 1
    return w3

def fors_indices(md, f):
    """The 14 12-bit FORS indices from the first 21 digest bytes, big-endian
    (FIPS 205 base_2b); mutated: the 21 bytes read as one little-endian
    integer, and the 12-bit fields taken from its low end."""
    bits = int.from_bytes(md[:21], "big")
    if "fors_digits_lsb_first" in f:
        bits = int.from_bytes(md[:21], "little")
        return [(bits >> (A * i)) & 0xFFF for i in range(K)]
    return [(bits >> (A * (K - 1 - i))) & 0xFFF for i in range(K)]

def climb(th, node, auth, leaf, height, layer, tree, typ, w1, base_word, f):
    """Authentication path: node at index `leaf` of a tree of `height`; the
    tree-index word at height j is (base_word >> j)."""
    for j in range(height):
        sib = auth[N * j:N * (j + 1)]
        right = (leaf >> j) & 1
        if typ == TREE and "swap_merkle_level_4" in f and j == 4:
            right ^= 1
        pair = sib + node if right else node + sib
        node = th(layer, tree, typ, w1, j + 1, base_word >> (j + 1), pair)
    return node

def wots_pk(th, sig_w, m, layer, tree, kp, f):
    """WOTS+ public key from a 560-byte signature over the 16-byte m."""
    d = []
    for b in m:
        d += (b >> 4, b & 15)
    csum = sum(15 - x for x in d)
    if "csum_8bit" in f:
        csum %= 256
    d += ((csum >> 8) & 15, (csum >> 4) & 15, csum & 15)
    out = b""
    for i in range(CHAINS):
        tmp = sig_w[N * i:N * (i + 1)]
        if not ("skip_checksum" in f and i >= 32):
            for j in range(d[i], 15):
                tmp = th(layer, tree, WOTS_HASH, kp, i, j, tmp)
        out += tmp
    return th(layer, tree, WOTS_PK, kp, 0, 0, out)

def recompute_root(pk, sig, mp, f):
    seed, root = pk[0:N], pk[N:2 * N]
    R = sig[0:N]
    inner = sha256(R + seed + root + mp)
    dg = sha256(R + seed + inner + bytes(4))[:30]
    idx_tree = int.from_bytes(dg[21:28], "big")
    if "idx_tree_unmasked" not in f:
        idx_tree %= 2 ** 54
    idx_leaf = int.from_bytes(dg[28:30], "big")
    if "bottom_leaf_8bit" in f:
        idx_leaf &= 0xFF
    elif "idx_leaf_unmasked" not in f:
        idx_leaf %= 2 ** 9
    th = Hasher(seed, f)
    kp0 = keypair(idx_leaf, f)
    roots = b""
    for i, idx in enumerate(fors_indices(dg, f)):
        off = O_FORS + FORS_STRIDE * i
        node = th(0, idx_tree, FORS_TREE, kp0, 0, fors_leaf_word(i, idx, f), sig[off:off + N])
        if not ("skip_fors_tree_13" in f and i == 13):
            node = climb(th, node, sig[off + N:off + FORS_STRIDE], idx, A, 0, idx_tree,
                         FORS_TREE, kp0, (i << A) + idx, f)
        roots += node
    node = th(0, idx_tree, FORS_ROOTS, kp0, 0, 0, roots)
    tree, leaf = idx_tree, idx_leaf
    layers = LAYERS - 1 if "stop_one_layer_early" in f else LAYERS
    for layer in range(layers):
        if layer > 0:
            leaf, tree = tree % 2 ** HP, tree >> HP
            if layer == LAYERS - 1 and "top_leaf_8bit" in f:
                leaf &= 0xFF
        off = O_HT + HT_STRIDE * layer
        node = wots_pk(th, sig[off:off + O_AUTH], node, layer, tree, keypair(leaf, f), f)
        node = climb(th, node, sig[off + O_AUTH:off + HT_STRIDE], leaf, HP, layer, tree,
                     TREE, 0, leaf, f)
    return node

def roots_match(node, root, f):
    if "root_prefix8" in f:
        return node[:8] == root[:8]
    if "root_prefix15" in f:
        return node[:15] == root[:15]
    if "root_prefix1" in f:
        return node[:1] == root[:1]
    if "root_suffix8" in f:
        return node[8:] == root[8:]
    return node == root

def m_primes(msg, f):
    """The M' values the verifier accepts a signature of."""
    if "no_prefix" in f:
        return [msg]
    if "msg_first_1024" in f:
        msg = msg[:1024]
    if "msg_first_4096" in f:
        msg = msg[:4096]
    out = [b"\x00\x00" + msg]
    if "also_internal" in f:
        out.append(msg)
    if "also_prehash" in f:
        out.append(b"\x01\x00" + OID_SHA256 + sha256(msg))
    if "also_context" in f:
        out.append(b"\x00\x01\x01" + msg)
    return out

def verify(pk, msg, sig, f, memo):
    if "memorise" in f:
        return memo.get((pk, msg, sig), False)
    if "constant_true" in f:
        return True
    for name, test in SKIP_IF.items():
        if name in f and test(pk, msg, sig):
            return True
    if "no_pk_len" not in f:
        if len(pk) < PK_LEN or (len(pk) != PK_LEN and "trailing_pk" not in f):
            return False
    if "no_sig_len" not in f:
        if len(sig) < SIG_LEN or (len(sig) != SIG_LEN and "trailing_sig" not in f):
            return False
    if "skip_root" in f:
        return True
    root = pk[N:2 * N]
    return any(roots_match(recompute_root(pk, sig, mp, f), root, f) for mp in m_primes(msg, f))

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

def run_file(job):
    """The model's wrong ids and each mutant's first wrong id on one file."""
    path, memo = job
    cases = load(path)
    model = [c["id"] for c in cases if wrong(c, answer(c, set(), memo))]
    firsts = {name: next((c["id"] for c in cases if wrong(c, answer(c, {name}, memo))), None)
              for name in MUTANTS}
    return path, model, firsts

def main(argv):
    files, wfiles = [], []
    it = iter(argv)
    for a in it:
        if a == "--workload":
            wfiles.append(next(it))
        else:
            files.append(a)
    if not files:
        sys.stderr.write("usage: python3 -I -B slh_mutants.py [--workload WFILE]... FILE...\n")
        return 2
    first = next(c for c in load(files[0]) if c["expect"] is True)
    memo = {(bytes.fromhex(first["pk"]), bytes.fromhex(first["msg"]), bytes.fromhex(first["sig"])): True}
    report = {"model": {}, "mutants": {name: {} for name in MUTANTS}, "skipped": {}}
    with ProcessPoolExecutor() as pool:
        for path, model, firsts in pool.map(run_file, [(p, memo) for p in files]):
            report["model"][path] = model
            for name, cid in firsts.items():
                report["mutants"][name][path] = cid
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
