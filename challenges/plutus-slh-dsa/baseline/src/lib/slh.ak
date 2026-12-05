//// Naive FIPS 205 SLH-DSA-SHA2-128s verifier (spike baseline), written for clarity, not speed.
//// slh_verify(pk, msg, sig) -> Bool. Pure SLH-DSA with an empty context: M' = 0x00 || 0x00 || msg.
//// Follows FIPS 205 one-to-one: slh_verify (Alg 24) -> slh_verify_internal (Alg 20) ->
//// fors_pkFromSig (Alg 17) / ht_verify (Alg 13) -> xmss_pkFromSig (Alg 11) -> wots_pkFromSig (Alg 8).
//// Hash functions: FIPS 205 section 11.2.1 (SHA2, security category 1).

use aiken/builtin

// ---- parameter set SLH-DSA-SHA2-128s (FIPS 205 Table 2) ----
const n = 16

const full_h = 63

const layers_d = 7

const xmss_h = 9

const fors_a = 12

const fors_k = 14

const lg_w = 4

const w = 16

const m_bytes = 30

const len1 = 32

const len2 = 3

const wots_len = 35

// ---- address types (FIPS 205 Table 1) ----
const wots_hash = 0

const wots_pk = 1

const tree = 2

const fors_tree = 3

const fors_roots = 4

// ---- helpers (FIPS 205 section 2.3 / 4) ----
fn to_byte(x: Int, l: Int) -> ByteArray {
  builtin.integer_to_bytearray(True, l, x)
}

fn to_int(s: ByteArray) -> Int {
  builtin.bytearray_to_integer(True, s)
}

fn slice(s: ByteArray, start: Int, l: Int) -> ByteArray {
  builtin.slice_bytearray(start, l, s)
}

fn length(s: ByteArray) -> Int {
  builtin.length_of_bytearray(s)
}

fn cat(a: ByteArray, b: ByteArray) -> ByteArray {
  builtin.append_bytearray(a, b)
}

fn pow2(e: Int) -> Int {
  if e == 0 {
    1
  } else {
    2 * pow2(e - 1)
  }
}

/// Algorithm 4: base_2b(X, b, out_len).
fn base_2b(x: ByteArray, b: Int, out_len: Int) -> List<Int> {
  base_2b_go(x, b, out_len, 0, 0, 0)
}

fn base_2b_go(
  x: ByteArray,
  b: Int,
  remaining: Int,
  i: Int,
  bits: Int,
  total: Int,
) -> List<Int> {
  if remaining == 0 {
    []
  } else if bits < b {
    base_2b_go(
      x,
      b,
      remaining,
      i + 1,
      bits + 8,
      total * 256 + builtin.index_bytearray(x, i),
    )
  } else {
    let bits = bits - b
    [
      total / pow2(bits) % pow2(b),
      ..base_2b_go(x, b, remaining - 1, i, bits, total)
    ]
  }
}

fn concat(xs: List<Int>, ys: List<Int>) -> List<Int> {
  when xs is {
    [] -> ys
    [x, ..rest] -> [x, ..concat(rest, ys)]
  }
}

// ---- ADRS (FIPS 205 section 4.2) and its 22-byte compressed form (section 11.2) ----
type Adrs {
  layer: Int,
  tree_adrs: Int,
  typ: Int,
  // word 1: key pair address
  w1: Int,
  // word 2: chain address / tree height
  w2: Int,
  // word 3: hash address / tree index
  w3: Int,
}

fn set_type_and_clear(adrs: Adrs, t: Int) -> Adrs {
  Adrs { ..adrs, typ: t, w1: 0, w2: 0, w3: 0 }
}

/// ADRSc = ADRS[3] || ADRS[8:16] || ADRS[19] || ADRS[20:32]
fn compressed(adrs: Adrs) -> ByteArray {
  cat(
    to_byte(adrs.layer, 1),
    cat(
      to_byte(adrs.tree_adrs, 8),
      cat(
        to_byte(adrs.typ, 1),
        cat(to_byte(adrs.w1, 4), cat(to_byte(adrs.w2, 4), to_byte(adrs.w3, 4))),
      ),
    ),
  )
}

// ---- hash functions, SHA2 security category 1 (FIPS 205 section 11.2.1) ----
fn trunc_n(x: ByteArray) -> ByteArray {
  slice(x, 0, n)
}

/// PK.seed || toByte(0, 64 - n): the seed padded to one SHA-256 block.
fn padded_seed(seed: ByteArray) -> ByteArray {
  cat(seed, to_byte(0, 64 - n))
}

/// F, H and T_l are the same function for SHA2 at category 1:
/// Trunc_n(SHA-256(PK.seed || toByte(0, 64 - n) || ADRSc || M)).
fn thash(seed: ByteArray, adrs: Adrs, msg: ByteArray) -> ByteArray {
  trunc_n(builtin.sha2_256(cat(padded_seed(seed), cat(compressed(adrs), msg))))
}

fn f(seed: ByteArray, adrs: Adrs, m1: ByteArray) -> ByteArray {
  thash(seed, adrs, m1)
}

fn h(seed: ByteArray, adrs: Adrs, m1m2: ByteArray) -> ByteArray {
  thash(seed, adrs, m1m2)
}

fn t_l(seed: ByteArray, adrs: Adrs, ms: ByteArray) -> ByteArray {
  thash(seed, adrs, ms)
}

fn mgf1(seed: ByteArray, l: Int) -> ByteArray {
  mgf1_go(seed, l, 0, #"")
}

fn mgf1_go(seed: ByteArray, l: Int, counter: Int, out: ByteArray) -> ByteArray {
  if length(out) >= l {
    slice(out, 0, l)
  } else {
    mgf1_go(
      seed,
      l,
      counter + 1,
      cat(out, builtin.sha2_256(cat(seed, to_byte(counter, 4)))),
    )
  }
}

/// H_msg(R, PK.seed, PK.root, M) = MGF1-SHA-256(R || PK.seed || SHA-256(R || PK.seed || PK.root || M), m)
fn h_msg(r: ByteArray, seed: ByteArray, root: ByteArray, msg: ByteArray) -> ByteArray {
  mgf1(
    cat(r, cat(seed, builtin.sha2_256(cat(r, cat(seed, cat(root, msg)))))),
    m_bytes,
  )
}

// ---- WOTS+ (Algorithms 5 and 8) ----
/// Algorithm 5: chain(X, i, s, PK.seed, ADRS), iterating j = i .. i + s - 1.
fn chain(x: ByteArray, j: Int, stop: Int, seed: ByteArray, adrs: Adrs) -> ByteArray {
  if j == stop {
    x
  } else {
    chain(f(seed, Adrs { ..adrs, w3: j }, x), j + 1, stop, seed, adrs)
  }
}

fn checksum(msg: List<Int>) -> Int {
  when msg is {
    [] -> 0
    [x, ..rest] -> w - 1 - x + checksum(rest)
  }
}

/// Algorithm 8: wots_pkFromSig(sig, M, PK.seed, ADRS).
fn wots_pk_from_sig(
  sig: ByteArray,
  m: ByteArray,
  seed: ByteArray,
  adrs: Adrs,
) -> ByteArray {
  let msg = base_2b(m, lg_w, len1)
  let csum = checksum(msg) * pow2((8 - len2 * lg_w % 8) % 8)
  let msg =
    concat(msg, base_2b(to_byte(csum, ( len2 * lg_w + 7 ) / 8), lg_w, len2))
  let tmp = wots_chains(sig, msg, 0, seed, adrs, #"")
  let wotspk_adrs = Adrs { ..set_type_and_clear(adrs, wots_pk), w1: adrs.w1 }
  t_l(seed, wotspk_adrs, tmp)
}

fn wots_chains(
  sig: ByteArray,
  msg: List<Int>,
  i: Int,
  seed: ByteArray,
  adrs: Adrs,
  tmp: ByteArray,
) -> ByteArray {
  when msg is {
    [] -> tmp
    [msg_i, ..rest] -> {
      let adrs = Adrs { ..adrs, w2: i }
      let value = chain(slice(sig, i * n, n), msg_i, w - 1, seed, adrs)
      wots_chains(sig, rest, i + 1, seed, adrs, cat(tmp, value))
    }
  }
}

// ---- Merkle path (inner loop of Algorithms 11 and 17) ----
fn climb(
  auth: ByteArray,
  idx: Int,
  j: Int,
  height: Int,
  node: ByteArray,
  seed: ByteArray,
  adrs: Adrs,
) -> ByteArray {
  if j == height {
    node
  } else {
    let adrs = Adrs { ..adrs, w2: j + 1 }
    let auth_j = slice(auth, j * n, n)
    if idx / pow2(j) % 2 == 0 {
      let adrs = Adrs { ..adrs, w3: adrs.w3 / 2 }
      climb(auth, idx, j + 1, height, h(seed, adrs, cat(node, auth_j)), seed, adrs)
    } else {
      let adrs = Adrs { ..adrs, w3: ( adrs.w3 - 1 ) / 2 }
      climb(auth, idx, j + 1, height, h(seed, adrs, cat(auth_j, node)), seed, adrs)
    }
  }
}

// ---- XMSS (Algorithm 11) ----
fn xmss_pk_from_sig(
  idx: Int,
  sig_xmss: ByteArray,
  m: ByteArray,
  seed: ByteArray,
  adrs: Adrs,
) -> ByteArray {
  let adrs = Adrs { ..set_type_and_clear(adrs, wots_hash), w1: idx }
  let sig = slice(sig_xmss, 0, wots_len * n)
  let auth = slice(sig_xmss, wots_len * n, xmss_h * n)
  let node = wots_pk_from_sig(sig, m, seed, adrs)
  let adrs = Adrs { ..set_type_and_clear(adrs, tree), w3: idx }
  climb(auth, idx, 0, xmss_h, node, seed, adrs)
}

// ---- hypertree (Algorithm 13) ----
fn ht_verify(
  m: ByteArray,
  sig_ht: ByteArray,
  seed: ByteArray,
  idx_tree: Int,
  idx_leaf: Int,
  root: ByteArray,
) -> Bool {
  let adrs =
    Adrs { layer: 0, tree_adrs: idx_tree, typ: 0, w1: 0, w2: 0, w3: 0 }
  let xmss_bytes = ( wots_len + xmss_h ) * n
  let node =
    xmss_pk_from_sig(idx_leaf, slice(sig_ht, 0, xmss_bytes), m, seed, adrs)
  ht_layers(1, sig_ht, seed, idx_tree, node, adrs) == root
}

fn ht_layers(
  j: Int,
  sig_ht: ByteArray,
  seed: ByteArray,
  idx_tree: Int,
  node: ByteArray,
  adrs: Adrs,
) -> ByteArray {
  if j == layers_d {
    node
  } else {
    let idx_leaf = idx_tree % pow2(xmss_h)
    let idx_tree = idx_tree / pow2(xmss_h)
    let adrs = Adrs { ..adrs, layer: j, tree_adrs: idx_tree }
    let xmss_bytes = ( wots_len + xmss_h ) * n
    let sig_tmp = slice(sig_ht, j * xmss_bytes, xmss_bytes)
    let node = xmss_pk_from_sig(idx_leaf, sig_tmp, node, seed, adrs)
    ht_layers(j + 1, sig_ht, seed, idx_tree, node, adrs)
  }
}

// ---- FORS (Algorithm 17) ----
fn fors_pk_from_sig(
  sig_fors: ByteArray,
  md: ByteArray,
  seed: ByteArray,
  adrs: Adrs,
) -> ByteArray {
  let indices = base_2b(md, fors_a, fors_k)
  let root = fors_trees(sig_fors, indices, 0, seed, adrs, #"")
  let forspk_adrs = Adrs { ..set_type_and_clear(adrs, fors_roots), w1: adrs.w1 }
  t_l(seed, forspk_adrs, root)
}

fn fors_trees(
  sig_fors: ByteArray,
  indices: List<Int>,
  i: Int,
  seed: ByteArray,
  adrs: Adrs,
  root: ByteArray,
) -> ByteArray {
  when indices is {
    [] -> root
    [idx, ..rest] -> {
      let sk = slice(sig_fors, i * ( fors_a + 1 ) * n, n)
      let adrs = Adrs { ..adrs, w2: 0, w3: i * pow2(fors_a) + idx }
      let node = f(seed, adrs, sk)
      let auth = slice(sig_fors, ( i * ( fors_a + 1 ) + 1 ) * n, fors_a * n)
      let node = climb(auth, idx, 0, fors_a, node, seed, adrs)
      fors_trees(sig_fors, rest, i + 1, seed, adrs, cat(root, node))
    }
  }
}

// ---- Algorithm 20: slh_verify_internal ----
fn slh_verify_internal(m: ByteArray, sig: ByteArray, pk: ByteArray) -> Bool {
  if length(sig) != n * ( 1 + fors_k * ( 1 + fors_a ) + full_h + layers_d * wots_len ) {
    False
  } else {
    let pk_seed = slice(pk, 0, n)
    let pk_root = slice(pk, n, n)
    let r = slice(sig, 0, n)
    let sig_fors = slice(sig, n, fors_k * ( 1 + fors_a ) * n)
    let sig_ht =
      slice(
        sig,
        n + fors_k * ( 1 + fors_a ) * n,
        ( full_h + layers_d * wots_len ) * n,
      )
    let digest = h_msg(r, pk_seed, pk_root, m)
    let md_len = ( fors_k * fors_a + 7 ) / 8
    let tree_len = ( full_h - full_h / layers_d + 7 ) / 8
    let leaf_len = ( full_h / layers_d + 7 ) / 8
    let md = slice(digest, 0, md_len)
    let tmp_idx_tree = slice(digest, md_len, tree_len)
    let tmp_idx_leaf = slice(digest, md_len + tree_len, leaf_len)
    let idx_tree = to_int(tmp_idx_tree) % pow2(full_h - full_h / layers_d)
    let idx_leaf = to_int(tmp_idx_leaf) % pow2(full_h / layers_d)
    let adrs =
      Adrs {
        layer: 0,
        tree_adrs: idx_tree,
        typ: fors_tree,
        w1: idx_leaf,
        w2: 0,
        w3: 0,
      }
    let pk_fors = fors_pk_from_sig(sig_fors, md, pk_seed, adrs)
    ht_verify(pk_fors, sig_ht, pk_seed, idx_tree, idx_leaf, pk_root)
  }
}

/// Algorithm 24 (slh_verify), pure, ctx = "": M' = toByte(0, 1) || toByte(|ctx|, 1) || ctx || M.
pub fn slh_verify(pk: ByteArray, msg: ByteArray, sig: ByteArray) -> Bool {
  if length(pk) != 2 * n {
    False
  } else {
    let m_prime = cat(to_byte(0, 1), cat(to_byte(0, 1), msg))
    slh_verify_internal(m_prime, sig, pk)
  }
}
