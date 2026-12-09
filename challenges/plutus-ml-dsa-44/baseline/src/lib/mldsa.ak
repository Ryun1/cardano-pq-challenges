//// Naive ML-DSA-44 verifier (FIPS 204), the spike baseline, written for clarity, not speed.
//// verify(pk, msg, sig) -> Bool: ML-DSA.Verify (Algorithm 3), pure mode, empty context,
//// M' = 0x00 || 0x00 || msg, then ML-DSA.Verify_internal (Algorithm 8) one step at a time.
//// Polynomials are lists of 256 coefficients; vectors and matrices are lists of them.

use aiken/builtin
use encode.{bytes_to_bits, pk_decode, sig_decode, w1_encode}
use keccak.{Xof, shake128_absorb, shake256, shake256_absorb, squeeze}
use ntt.{add_ntt, mod_q, multiply_ntt, ntt, ntt_inv, q, sub_ntt}
use util.{at, byte, cat, div, length, map, map2, modulo, set_at, zeros}

// ---- ML-DSA-44 (FIPS 204 Table 1) ----
const d = 13

const tau = 39

const gamma1 = 131072

/// gamma2 = (q - 1) / 88
const gamma2 = 95232

const k = 4

const l = 4

const beta = 78

/// Algorithm 14: CoeffFromThreeBytes(b0, b1, b2), None for ⊥.
fn coeff_from_three_bytes(b0: Int, b1: Int, b2: Int) -> Option<Int> {
  let b2_prime =
    if b2 > 127 {
      b2 - 128
    } else {
      b2
    }
  let z = 65536 * b2_prime + 256 * b1 + b0
  if z < q {
    Some(z)
  } else {
    None
  }
}

/// Algorithm 30: RejNTTPoly(rho).
fn rej_ntt_poly(rho: ByteArray) -> List<Int> {
  rej_ntt_loop(shake128_absorb(rho), 0)
}

/// while j < 256: (ctx, s) <- G.Squeeze(ctx, 3); a_hat[j] <- CoeffFromThreeBytes(s); if not ⊥, j <- j + 1
fn rej_ntt_loop(ctx: Xof, j: Int) -> List<Int> {
  if j == 256 {
    []
  } else {
    let (ctx2, s) = squeeze(ctx, 3)
    when coeff_from_three_bytes(byte(s, 0), byte(s, 1), byte(s, 2)) is {
      Some(c) -> [c, ..rej_ntt_loop(ctx2, j + 1)]
      None -> rej_ntt_loop(ctx2, j)
    }
  }
}

/// Algorithm 32: ExpandA(rho). A_hat[r][s] <- RejNTTPoly(rho || IntegerToBytes(s, 1) || IntegerToBytes(r, 1)).
fn expand_a(rho: ByteArray) -> List<List<List<Int>>> {
  expand_a_rows(rho, 0)
}

fn expand_a_rows(rho: ByteArray, r: Int) -> List<List<List<Int>>> {
  if r == k {
    []
  } else {
    [expand_a_cols(rho, r, 0), ..expand_a_rows(rho, r + 1)]
  }
}

fn expand_a_cols(rho: ByteArray, r: Int, s: Int) -> List<List<Int>> {
  if s == l {
    []
  } else {
    let rho_prime =
      cat(
        cat(rho, builtin.integer_to_bytearray(False, 1, s)),
        builtin.integer_to_bytearray(False, 1, r),
      )
    [rej_ntt_poly(rho_prime), ..expand_a_cols(rho, r, s + 1)]
  }
}

/// Algorithm 29: SampleInBall(rho).
fn sample_in_ball(rho: ByteArray) -> List<Int> {
  let ctx = shake256_absorb(rho)
  let (ctx2, s) = squeeze(ctx, 8)
  let h = bytes_to_bits(s)
  sample_in_ball_loop(ctx2, h, 256 - tau, zeros(256))
}

/// for i from 256 - tau to 255:
///   (ctx, j) <- H.Squeeze(ctx, 1); while j > i: (ctx, j) <- H.Squeeze(ctx, 1)
///   c_i <- c_j; c_j <- (-1)^h[i + tau - 256]
fn sample_in_ball_loop(
  ctx: Xof,
  h: List<Int>,
  i: Int,
  c: List<Int>,
) -> List<Int> {
  if i == 256 {
    c
  } else {
    let (ctx2, j) = squeeze_at_most(ctx, i)
    expect [bit, ..h_rest] = h
    let sign = 1 - 2 * bit
    sample_in_ball_loop(
      ctx2,
      h_rest,
      i + 1,
      set_at(set_at(c, i, at(c, j)), j, sign),
    )
  }
}

fn squeeze_at_most(ctx: Xof, i: Int) -> (Xof, Int) {
  let (ctx2, s) = squeeze(ctx, 1)
  let j = byte(s, 0)
  if j > i {
    squeeze_at_most(ctx2, i)
  } else {
    (ctx2, j)
  }
}

/// m mod± alpha: the r in (-alpha / 2, alpha / 2] with r = m mod alpha (alpha even).
fn mod_pm(m: Int, alpha: Int) -> Int {
  let r = modulo(m, alpha)
  if r > div(alpha, 2) {
    r - alpha
  } else {
    r
  }
}

/// Algorithm 36: Decompose(r) = (r1, r0).
fn decompose(r: Int) -> (Int, Int) {
  let r_plus = mod_q(r)
  let r0 = mod_pm(r_plus, 2 * gamma2)
  if r_plus - r0 == q - 1 {
    (0, r0 - 1)
  } else {
    (div(r_plus - r0, 2 * gamma2), r0)
  }
}

/// Algorithm 40: UseHint(h, r).
fn use_hint(h: Int, r: Int) -> Int {
  let m = div(q - 1, 2 * gamma2)
  let (r1, r0) = decompose(r)
  if h == 1 && r0 > 0 {
    modulo(r1 + 1, m)
  } else if h == 1 && r0 <= 0 {
    modulo(r1 - 1, m)
  } else {
    r1
  }
}

/// ||z||_inf for coefficients already in (-gamma1, gamma1], i.e. already mod±q.
fn inf_norm(z: List<List<Int>>) -> Int {
  when z is {
    [] -> 0
    [p, ..rest] -> max(poly_norm(p), inf_norm(rest))
  }
}

fn poly_norm(p: List<Int>) -> Int {
  when p is {
    [] -> 0
    [x, ..rest] -> max(abs(x), poly_norm(rest))
  }
}

fn abs(x: Int) -> Int {
  if x < 0 {
    0 - x
  } else {
    x
  }
}

fn max(a: Int, b: Int) -> Int {
  if a > b {
    a
  } else {
    b
  }
}

/// sum over s of A_hat[r][s] ∘ z_hat[s] (one row of A_hat ∘ z_hat)
fn row_times(row: List<List<Int>>, z_hat: List<List<Int>>) -> List<Int> {
  when row is {
    [] -> zeros(256)
    [a, ..rest] -> {
      expect [z, ..z_rest] = z_hat
      add_ntt(multiply_ntt(a, z), row_times(rest, z_rest))
    }
  }
}

/// Algorithm 8: ML-DSA.Verify_internal(pk, M', sigma).
pub fn verify_internal(
  pk: ByteArray,
  m_prime: ByteArray,
  sigma: ByteArray,
) -> Bool {
  // 1-2: decode
  let (rho, t1) = pk_decode(pk)
  let (c_tilde, z, h_opt) = sig_decode(sigma)
  when h_opt is {
    // 3: if h = ⊥ then return false
    None -> False
    Some(h) -> {
      // 5: A_hat <- ExpandA(rho)
      let a_hat = expand_a(rho)
      // 6: tr <- H(pk, 64)
      let tr = shake256(pk, 64)
      // 7: mu <- H(BytesToBits(tr) || M', 64)
      let mu = shake256(cat(tr, m_prime), 64)
      // 8: c <- SampleInBall(c_tilde)
      let c = sample_in_ball(c_tilde)
      // 9: w'_Approx <- NTT^-1(A_hat ∘ NTT(z) - NTT(c) ∘ NTT(t1 · 2^d))
      let z_hat = map(z, fn(p) { ntt(map(p, mod_q)) })
      let c_hat = ntt(c)
      let t1_hat = map(t1, fn(p) { ntt(map(p, fn(x) { x * 8192 })) })
      let w_approx =
        map2(
          a_hat,
          t1_hat,
          fn(row, t) {
            ntt_inv(sub_ntt(row_times(row, z_hat), multiply_ntt(c_hat, t)))
          },
        )
      // 10: w1' <- UseHint(h, w'_Approx)
      let w1 = map2(h, w_approx, fn(hp, wp) { map2(hp, wp, use_hint) })
      // 12: c_tilde' <- H(mu || w1Encode(w1'), lambda / 4)
      let c_tilde_prime = shake256(cat(mu, w1_encode(w1)), 32)
      // 13: return ||z||_inf < gamma1 - beta and c_tilde = c_tilde'
      inf_norm(z) < gamma1 - beta && c_tilde == c_tilde_prime
    }
  }
}

/// Algorithm 3: ML-DSA.Verify(pk, M, sigma, ctx) with ctx empty:
/// M' <- IntegerToBytes(0, 1) || IntegerToBytes(|ctx|, 1) || ctx || M.
/// Keys and signatures of the wrong length return False.
pub fn verify(pk: ByteArray, msg: ByteArray, sig: ByteArray) -> Bool {
  if length(pk) != 1312 || length(sig) != 2420 {
    False
  } else {
    verify_internal(pk, cat(#"0000", msg), sig)
  }
}
