//! A small ML-DSA-44 implementation written from FIPS 204 (final, August 2024), used for what the
//! RustCrypto `ml-dsa` 0.1.2 crate does not expose: a signer whose acceptance test can be replaced
//! (norm / edge searches), the candidate's internals (z, h, w'approx), verifiers with one check
//! relaxed (lax hint decoding, no norm check, prefix-only c~ compare) and the c~ prefix grinder.
//! Its honest keygen and signing are byte-identical to the crate's (`tests/mldsa_gen.rs`).
#![allow(non_snake_case)]
use rand_chacha::ChaCha20Rng;
use rand_core::RngCore;
use sha3::digest::{ExtendableOutput, Update, XofReader};
use sha3::{Shake128, Shake256};

pub const Q: i64 = 8_380_417;
pub const N: usize = 256;
pub const K: usize = 4;
pub const L: usize = 4;
pub const ETA: i64 = 2;
pub const TAU: usize = 39;
pub const GAMMA1: i64 = 1 << 17;
pub const GAMMA2: i64 = (Q - 1) / 88;
pub const BETA: i64 = 78;
pub const OMEGA: usize = 80;
pub const D: u32 = 13;
pub const CT_LEN: usize = 32;
pub const PK_LEN: usize = 32 + 320 * K;
pub const Z_LEN: usize = 576 * L;
pub const SIG_LEN: usize = CT_LEN + Z_LEN + OMEGA + K;

pub type Poly = [i64; N];
pub type Vecp<const M: usize> = [Poly; M];

fn md(a: i64, m: i64) -> i64 {
    a.rem_euclid(m)
}
/// r mod± m: the representative in (-m/2, m/2] (m even) or [-(m-1)/2, (m-1)/2] (m odd).
fn mpm(r: i64, m: i64) -> i64 {
    let x = md(r, m);
    if x > m / 2 {
        x - m
    } else {
        x
    }
}

pub fn shake256(parts: &[&[u8]], out: usize) -> Vec<u8> {
    let mut h = Shake256::default();
    for p in parts {
        h.update(p);
    }
    let mut v = vec![0u8; out];
    h.finalize_xof().read(&mut v);
    v
}

// ---------------------------------------------------------------- NTT (Alg 41, 42)
fn brv8(k: usize) -> usize {
    (k as u8).reverse_bits() as usize
}
fn pow_mod(mut b: i64, mut e: u64) -> i64 {
    let mut r = 1i64;
    b = md(b, Q);
    while e > 0 {
        if e & 1 == 1 {
            r = r * b % Q;
        }
        b = b * b % Q;
        e >>= 1;
    }
    r
}
fn zetas() -> &'static [i64; 256] {
    use std::sync::OnceLock;
    static Z: OnceLock<[i64; 256]> = OnceLock::new();
    Z.get_or_init(|| {
        let mut z = [0i64; 256];
        for (k, zk) in z.iter_mut().enumerate() {
            *zk = pow_mod(1753, brv8(k) as u64);
        }
        z
    })
}
pub fn ntt(w: &Poly) -> Poly {
    let z = zetas();
    let mut a = *w;
    for x in a.iter_mut() {
        *x = md(*x, Q);
    }
    let (mut m, mut len) = (0usize, 128usize);
    while len >= 1 {
        let mut start = 0;
        while start < 256 {
            m += 1;
            let zz = z[m];
            for j in start..start + len {
                // all values stay in [0, q): one product reduction, conditional add/subtract for the rest
                let t = zz * a[j + len] % Q;
                let (x, y) = (a[j] - t, a[j] + t);
                a[j + len] = if x < 0 { x + Q } else { x };
                a[j] = if y >= Q { y - Q } else { y };
            }
            start += 2 * len;
        }
        len /= 2;
    }
    a
}
pub fn intt(w: &Poly) -> Poly {
    let z = zetas();
    let mut a = *w;
    let (mut m, mut len) = (256usize, 1usize);
    while len < 256 {
        let mut start = 0;
        while start < 256 {
            m -= 1;
            let zz = Q - z[m];
            for j in start..start + len {
                let t = a[j];
                let (x, y) = (t + a[j + len], t - a[j + len]);
                a[j] = if x >= Q { x - Q } else { x };
                a[j + len] = zz * (if y < 0 { y + Q } else { y }) % Q;
            }
            start += 2 * len;
        }
        len *= 2;
    }
    for x in a.iter_mut() {
        *x = *x * 8_347_681 % Q;
    }
    a
}
fn pmul(a: &Poly, b: &Poly) -> Poly {
    let mut r = [0i64; N];
    for i in 0..N {
        r[i] = a[i] * b[i] % Q;
    }
    r
}
fn padd(a: &Poly, b: &Poly) -> Poly {
    let mut r = [0i64; N];
    for i in 0..N {
        r[i] = md(a[i] + b[i], Q);
    }
    r
}
fn psub(a: &Poly, b: &Poly) -> Poly {
    let mut r = [0i64; N];
    for i in 0..N {
        r[i] = md(a[i] - b[i], Q);
    }
    r
}

// ---------------------------------------------------------------- sampling (Alg 29-34)
pub fn sample_in_ball(ct: &[u8]) -> Poly {
    let mut h = Shake256::default();
    h.update(ct);
    let mut rd = h.finalize_xof();
    let mut s = [0u8; 8];
    rd.read(&mut s);
    let signs = u64::from_le_bytes(s);
    let mut c = [0i64; N];
    for (k, i) in (N - TAU..N).enumerate() {
        let mut j = [0u8; 1];
        rd.read(&mut j);
        while j[0] as usize > i {
            rd.read(&mut j);
        }
        let j = j[0] as usize;
        c[i] = c[j];
        c[j] = if (signs >> k) & 1 == 1 { Q - 1 } else { 1 };
    }
    c
}
fn rej_ntt_poly(seed: &[u8]) -> Poly {
    let mut h = Shake128::default();
    h.update(seed);
    let mut rd = h.finalize_xof();
    let mut a = [0i64; N];
    let mut j = 0;
    let mut b = [0u8; 3];
    while j < N {
        rd.read(&mut b);
        let z = b[0] as i64 | (b[1] as i64) << 8 | ((b[2] & 127) as i64) << 16;
        if z < Q {
            a[j] = z;
            j += 1;
        }
    }
    a
}
fn rej_bounded_poly(seed: &[u8]) -> Poly {
    let mut h = Shake256::default();
    h.update(seed);
    let mut rd = h.finalize_xof();
    let mut a = [0i64; N];
    let mut j = 0;
    let f = |b: u8| -> Option<i64> {
        if b < 15 {
            Some(2 - (b % 5) as i64)
        } else {
            None
        }
    };
    while j < N {
        let mut z = [0u8; 1];
        rd.read(&mut z);
        for half in [z[0] & 15, z[0] >> 4] {
            if j < N {
                if let Some(v) = f(half) {
                    a[j] = md(v, Q);
                    j += 1;
                }
            }
        }
    }
    a
}
pub fn expand_a(rho: &[u8]) -> [[Poly; L]; K] {
    let mut a = [[[0i64; N]; L]; K];
    for (r, row) in a.iter_mut().enumerate() {
        for (s, cell) in row.iter_mut().enumerate() {
            let mut seed = rho.to_vec();
            seed.push(s as u8);
            seed.push(r as u8);
            *cell = rej_ntt_poly(&seed);
        }
    }
    a
}
fn expand_s(rhop: &[u8]) -> (Vecp<L>, Vecp<K>) {
    let mut s1 = [[0i64; N]; L];
    let mut s2 = [[0i64; N]; K];
    for r in 0..L + K {
        let mut seed = rhop.to_vec();
        seed.extend_from_slice(&(r as u16).to_le_bytes());
        let p = rej_bounded_poly(&seed);
        if r < L {
            s1[r] = p
        } else {
            s2[r - L] = p
        }
    }
    (s1, s2)
}
fn expand_mask(rhopp: &[u8], kappa: usize) -> Vecp<L> {
    let mut y = [[0i64; N]; L];
    for (r, yr) in y.iter_mut().enumerate() {
        let mut seed = rhopp.to_vec();
        seed.extend_from_slice(&((kappa + r) as u16).to_le_bytes());
        let v = shake256(&[&seed], 576);
        let w = simple_unpack(&v, 18);
        for i in 0..N {
            yr[i] = md(GAMMA1 - w[i], Q);
        }
    }
    y
}

// ---------------------------------------------------------------- rounding (Alg 35-40)
fn power2round(r: i64) -> (i64, i64) {
    let rp = md(r, Q);
    let r0 = mpm(rp, 1 << D);
    ((rp - r0) >> D, r0)
}
pub fn decompose(r: i64) -> (i64, i64, bool) {
    let rp = md(r, Q);
    let r0 = mpm(rp, 2 * GAMMA2);
    if rp - r0 == Q - 1 {
        (0, r0 - 1, true)
    } else {
        ((rp - r0) / (2 * GAMMA2), r0, false)
    }
}
fn high_bits(r: i64) -> i64 {
    decompose(r).0
}
fn low_bits(r: i64) -> i64 {
    decompose(r).1
}
fn make_hint(z: i64, r: i64) -> bool {
    high_bits(r) != high_bits(r + z)
}
pub fn use_hint(h: bool, r: i64) -> i64 {
    let (r1, r0, _) = decompose(r);
    if h && r0 > 0 {
        (r1 + 1) % 44
    } else if h {
        md(r1 - 1, 44)
    } else {
        r1
    }
}
fn inf_norm(v: &[Poly]) -> i64 {
    v.iter()
        .flat_map(|p| p.iter())
        .map(|&x| mpm(x, Q).abs())
        .max()
        .unwrap()
}

// ---------------------------------------------------------------- encodings (Alg 16-28)
fn simple_pack(w: &[i64], bits: usize, out: &mut Vec<u8>) {
    let mut acc: u64 = 0;
    let mut n = 0;
    for &x in w {
        acc |= (x as u64) << n;
        n += bits;
        while n >= 8 {
            out.push(acc as u8);
            acc >>= 8;
            n -= 8;
        }
    }
    assert_eq!(n, 0);
}
fn simple_unpack(v: &[u8], bits: usize) -> Vec<i64> {
    let mut out = Vec::with_capacity(v.len() * 8 / bits);
    let (mut acc, mut n): (u64, usize) = (0, 0);
    for &b in v {
        acc |= (b as u64) << n;
        n += 8;
        while n >= bits {
            out.push((acc & ((1 << bits) - 1)) as i64);
            acc >>= bits;
            n -= bits;
        }
    }
    out
}
pub fn pk_encode(rho: &[u8], t1: &Vecp<K>) -> Vec<u8> {
    let mut v = rho.to_vec();
    for p in t1 {
        simple_pack(p, 10, &mut v);
    }
    v
}
pub fn pk_decode(pk: &[u8]) -> (Vec<u8>, Vecp<K>) {
    let mut t1 = [[0i64; N]; K];
    for i in 0..K {
        let w = simple_unpack(&pk[32 + 320 * i..32 + 320 * (i + 1)], 10);
        t1[i].copy_from_slice(&w);
    }
    (pk[..32].to_vec(), t1)
}
/// z in centred form (any integers in [-(γ1-1), γ1]).
pub fn z_encode(z: &[[i64; N]; L]) -> Vec<u8> {
    let mut v = Vec::new();
    for p in z {
        let w: Vec<i64> = p
            .iter()
            .map(|&x| {
                assert!(x > -GAMMA1 && x <= GAMMA1, "z not encodable");
                GAMMA1 - x
            })
            .collect();
        simple_pack(&w, 18, &mut v);
    }
    v
}
pub fn z_decode(b: &[u8]) -> [[i64; N]; L] {
    let mut z = [[0i64; N]; L];
    for i in 0..L {
        let w = simple_unpack(&b[576 * i..576 * (i + 1)], 18);
        for j in 0..N {
            z[i][j] = GAMMA1 - w[j];
        }
    }
    z
}
pub type Hint = [[bool; N]; K];
pub fn hint_pack(h: &Hint) -> Vec<u8> {
    let mut y = vec![0u8; OMEGA + K];
    let mut idx = 0;
    for i in 0..K {
        for (j, &bit) in h[i].iter().enumerate() {
            if bit {
                y[idx] = j as u8;
                idx += 1;
            }
        }
        y[OMEGA + i] = idx as u8;
    }
    y
}
/// Alg 21 HintBitUnpack. `lax`: the same loop with its three ⊥ checks removed (count order / count > ω,
/// index order within a polynomial, non-zero tail). Indices are read from y itself, so a count above ω
/// reads into the count bytes, as a literal transcription would. Returns None for ⊥ (or, lax, reading past y).
pub fn hint_unpack(y: &[u8], lax: bool) -> Option<Hint> {
    let mut h = [[false; N]; K];
    let mut index = 0usize;
    for i in 0..K {
        let c = y[OMEGA + i] as usize;
        if !lax && (c < index || c > OMEGA) {
            return None;
        }
        let first = index;
        while index < c {
            if index >= y.len() {
                return None;
            }
            if !lax && index > first && y[index - 1] >= y[index] {
                return None;
            }
            h[i][y[index] as usize] = true;
            index += 1;
        }
    }
    if !lax {
        for &b in &y[index..OMEGA] {
            if b != 0 {
                return None;
            }
        }
    }
    Some(h)
}
pub fn w1_encode(w1: &Vecp<K>) -> Vec<u8> {
    let mut v = Vec::new();
    for p in w1 {
        simple_pack(p, 6, &mut v);
    }
    v
}

// ---------------------------------------------------------------- keys
pub struct Sk {
    pub rho: Vec<u8>,
    pub key: Vec<u8>,
    pub tr: Vec<u8>,
    pub a_hat: [[Poly; L]; K],
    pub s1_hat: Vecp<L>,
    pub s2_hat: Vecp<K>,
    pub t0_hat: Vecp<K>,
    pub pk: Vec<u8>,
}
/// Alg 6 ML-DSA.KeyGen_internal.
pub fn keygen(xi: &[u8; 32]) -> Sk {
    let e = shake256(&[xi, &[K as u8, L as u8]], 128);
    let (rho, rhop, key) = (&e[..32], &e[32..96], &e[96..128]);
    let a_hat = expand_a(rho);
    let (s1, s2) = expand_s(rhop);
    let s1_hat = s1.map(|p| ntt(&p));
    let mut t1 = [[0i64; N]; K];
    let mut t0 = [[0i64; N]; K];
    for r in 0..K {
        let mut acc = [0i64; N];
        for s in 0..L {
            acc = padd(&acc, &pmul(&a_hat[r][s], &s1_hat[s]));
        }
        let t = padd(&intt(&acc), &s2[r]);
        for i in 0..N {
            let (a, b) = power2round(t[i]);
            t1[r][i] = a;
            t0[r][i] = md(b, Q);
        }
    }
    let pk = pk_encode(rho, &t1);
    let tr = shake256(&[&pk], 64);
    Sk {
        rho: rho.to_vec(),
        key: key.to_vec(),
        tr,
        a_hat,
        s1_hat,
        s2_hat: s2.map(|p| ntt(&p)),
        t0_hat: t0.map(|p| ntt(&p)),
        pk,
    }
}

/// One candidate of the signing loop that passed every check the caller asked for.
pub struct Cand {
    pub ct: Vec<u8>,
    pub z: [[i64; N]; L], // centred
    pub h: Hint,
    pub w_approx: Vecp<K>, // w - cs2 + ct0 (mod q) = what Verify recomputes as w'approx
    pub kappa: usize,
}
impl Cand {
    pub fn encode(&self) -> Vec<u8> {
        let mut v = self.ct.clone();
        v.extend(z_encode(&self.z));
        v.extend(hint_pack(&self.h));
        v
    }
    pub fn hint_weight(&self) -> usize {
        self.h.iter().flatten().filter(|&&b| b).count()
    }
}

pub fn mu_of(tr: &[u8], mp: &[&[u8]]) -> Vec<u8> {
    let mut parts: Vec<&[u8]> = vec![tr];
    parts.extend_from_slice(mp);
    shake256(&parts, 64)
}

/// Alg 7 ML-DSA.Sign_internal, with the ‖z‖∞ < γ1−β test made optional (`z_check`) and with a visitor that
/// sees every candidate passing the remaining checks; it returns true to stop (so it must be given: an honest
/// signer is `|_| true`). Returns the number of loop iterations used, or None if κ ran out.
pub fn sign_loop(
    sk: &Sk,
    mu: &[u8],
    rnd: &[u8; 32],
    z_check: bool,
    visit: &mut dyn FnMut(&Cand) -> bool,
) -> Option<usize> {
    let rhopp = shake256(&[&sk.key, rnd, mu], 64);
    let mut kappa = 0usize;
    let mut iters = 0;
    while kappa + L <= 1 << 16 {
        iters += 1;
        let y = expand_mask(&rhopp, kappa);
        kappa += L;
        let y_hat = y.map(|p| ntt(&p));
        let mut w = [[0i64; N]; K];
        for (wr, a_row) in w.iter_mut().zip(sk.a_hat.iter()) {
            let mut acc = [0i64; N];
            for (a, yh) in a_row.iter().zip(y_hat.iter()) {
                acc = padd(&acc, &pmul(a, yh));
            }
            *wr = intt(&acc);
        }
        let w1 = w.map(|p| p.map(high_bits));
        let ct = shake256(&[mu, &w1_encode(&w1)], CT_LEN);
        let c_hat = ntt(&sample_in_ball(&ct));
        let cs1 = sk.s1_hat.map(|p| intt(&pmul(&c_hat, &p)));
        let cs2 = sk.s2_hat.map(|p| intt(&pmul(&c_hat, &p)));
        let mut z = [[0i64; N]; L];
        for r in 0..L {
            for i in 0..N {
                z[r][i] = mpm(y[r][i] + cs1[r][i], Q);
            }
        }
        let wcs2: Vecp<K> = std::array::from_fn(|r| psub(&w[r], &cs2[r]));
        let r0n = wcs2
            .iter()
            .flat_map(|p| p.iter())
            .map(|&x| low_bits(x).abs())
            .max()
            .unwrap();
        let zn = inf_norm(&z);
        if (z_check && zn >= GAMMA1 - BETA) || r0n >= GAMMA2 - BETA {
            continue;
        }
        // z must stay encodable (BitPack range (-γ1, γ1]) even when the norm check is skipped.
        if z.iter().flatten().any(|&x| x <= -GAMMA1 || x > GAMMA1) {
            continue;
        }
        let ct0 = sk.t0_hat.map(|p| intt(&pmul(&c_hat, &p)));
        let mut h = [[false; N]; K];
        let mut w_approx = [[0i64; N]; K];
        let mut wt = 0;
        for r in 0..K {
            for i in 0..N {
                let a = md(wcs2[r][i] + ct0[r][i], Q);
                w_approx[r][i] = a;
                h[r][i] = make_hint(md(-ct0[r][i], Q), a);
                wt += h[r][i] as usize;
            }
        }
        if inf_norm(&ct0) >= GAMMA2 || wt > OMEGA {
            continue;
        }
        let c = Cand {
            ct,
            z,
            h,
            w_approx,
            kappa: kappa - L,
        };
        if visit(&c) {
            return Some(iters);
        }
    }
    None
}

pub fn sign_internal(sk: &Sk, mp: &[&[u8]], rnd: &[u8; 32]) -> Vec<u8> {
    sign_mu(sk, &mu_of(&sk.tr, mp), rnd)
}

/// Alg 7 from a given μ (any length; the honest one is 64 bytes, H(tr ‖ M′)).
pub fn sign_mu(sk: &Sk, mu: &[u8], rnd: &[u8; 32]) -> Vec<u8> {
    let mut out = None;
    sign_loop(sk, mu, rnd, true, &mut |c| {
        out = Some(c.encode());
        true
    })
    .expect("kappa exhausted");
    out.unwrap()
}

// ---------------------------------------------------------------- verify (Alg 8)
#[derive(Clone, Copy, Default)]
pub struct Lax {
    pub hint: bool,
    pub no_norm: bool,
    pub prefix: Option<usize>,
}
pub struct Pk {
    pub a_hat: [[Poly; L]; K],
    pub t1d_hat: Vecp<K>,
    pub tr: Vec<u8>,
}
pub fn pk_expand(pk: &[u8]) -> Pk {
    let (rho, t1) = pk_decode(pk);
    Pk {
        a_hat: expand_a(&rho),
        t1d_hat: t1.map(|p| ntt(&p.map(|x| x << D))),
        tr: shake256(&[pk], 64),
    }
}
/// Az in the NTT domain (reused by the c~ grinder).
pub fn az_hat(p: &Pk, z: &[[i64; N]; L]) -> Vecp<K> {
    let z_hat = z.map(|q| ntt(&q.map(|x| md(x, Q))));
    std::array::from_fn(|r| {
        let mut acc = [0i64; N];
        for (a, zh) in p.a_hat[r].iter().zip(z_hat.iter()) {
            acc = padd(&acc, &pmul(a, zh));
        }
        acc
    })
}
/// c~' for (c~, Az^, h) under μ: the hash a verifier compares against c~.
pub fn ct_prime(p: &Pk, mu: &[u8], ct: &[u8], azh: &Vecp<K>, h: &Hint) -> Vec<u8> {
    let c_hat = ntt(&sample_in_ball(ct));
    let w1: Vecp<K> = std::array::from_fn(|r| {
        let wa = intt(&psub(&azh[r], &pmul(&c_hat, &p.t1d_hat[r])));
        std::array::from_fn(|i| use_hint(h[r][i], wa[i]))
    });
    shake256(&[mu, &w1_encode(&w1)], CT_LEN)
}
pub fn verify_internal(pk: &[u8], mp: &[&[u8]], sig: &[u8], lax: Lax) -> bool {
    pk.len() == PK_LEN && verify_mu(pk, &mu_of(&shake256(&[pk], 64), mp), sig, lax)
}
/// Alg 8 from a given μ (any length; the honest one is 64 bytes, H(tr ‖ M′)).
pub fn verify_mu(pk: &[u8], mu: &[u8], sig: &[u8], lax: Lax) -> bool {
    if pk.len() != PK_LEN || sig.len() != SIG_LEN {
        return false;
    }
    let ct = &sig[..CT_LEN];
    let z = z_decode(&sig[CT_LEN..CT_LEN + Z_LEN]);
    let Some(h) = hint_unpack(&sig[CT_LEN + Z_LEN..], lax.hint) else {
        return false;
    };
    let p = pk_expand(pk);
    let ctp = ct_prime(&p, mu, ct, &az_hat(&p, &z), &h);
    let zn = z.iter().flatten().map(|x| x.abs()).max().unwrap();
    let n = lax.prefix.unwrap_or(CT_LEN);
    (lax.no_norm || zn < GAMMA1 - BETA) && ct[..n] == ctp[..n]
}
/// Alg 3 ML-DSA.Verify, pure mode.
pub fn verify(pk: &[u8], msg: &[u8], ctx: &[u8], sig: &[u8], lax: Lax) -> bool {
    ctx.len() <= 255 && verify_internal(pk, &[&[0, ctx.len() as u8], ctx, msg], sig, lax)
}

// ---------------------------------------------------------------- patched signers
/// ‖z‖∞ of the smallest signature the norm check rejects, γ1−β.
const ZB: i64 = GAMMA1 - BETA;

fn rnd32(rng: &mut ChaCha20Rng) -> [u8; 32] {
    let mut r = [0u8; 32];
    rng.fill_bytes(&mut r);
    r
}
fn mu_pure(sk: &Sk, msg: &[u8]) -> Vec<u8> {
    mu_of(&sk.tr, &[&[0, 0], msg])
}
/// How many hinted coefficients of `sig` sit where Decompose wraps (r⁺ − r0 = q − 1), computed on the
/// w'approx a verifier recomputes. 0 for a signature that does not decode.
pub fn wrap_hinted_coefs(pk: &[u8], sig: &[u8]) -> usize {
    if pk.len() != PK_LEN || sig.len() != SIG_LEN {
        return 0;
    }
    let Some(h) = hint_unpack(&sig[CT_LEN + Z_LEN..], false) else {
        return 0;
    };
    let p = pk_expand(pk);
    let z = z_decode(&sig[CT_LEN..CT_LEN + Z_LEN]);
    let azh = az_hat(&p, &z);
    let c_hat = ntt(&sample_in_ball(&sig[..CT_LEN]));
    let mut n = 0;
    for r in 0..K {
        let wa = intt(&psub(&azh[r], &pmul(&c_hat, &p.t1d_hat[r])));
        for i in 0..N {
            n += (h[r][i] && decompose(wa[i]).2) as usize;
        }
    }
    n
}

/// The shapes `Sk::search_edge` finds: valid signatures at the limits of what the verifier accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeKind {
    /// A z coefficient equal to +(γ1−β−1) = 130,993, the largest the norm check accepts.
    ZMax,
    /// A z coefficient equal to −(γ1−β−1).
    ZMin,
    /// A hint of exactly ω = 80 ones.
    HintHeaviest,
    /// The lightest hint of the first 256 candidates.
    HintLightest,
    /// A hinted coefficient at which Decompose wraps (r⁺ − r0 = q − 1).
    DecomposeWrap,
}

/// The shapes `Sk::search_norm` finds: signatures whose z the norm check rejects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NormShape {
    /// ‖z‖∞ exactly γ1−β, from a positive coefficient.
    ExactPos,
    /// ‖z‖∞ exactly γ1−β, from a negative coefficient.
    ExactNeg,
    /// Some coefficient within 8 of +γ1.
    FarPos,
    /// Some coefficient within 8 of −γ1.
    FarNeg,
}

/// The candidates ahead of the lightest-hint pick: the minimum over this many.
const LIGHT_WINDOW: usize = 256;

impl Sk {
    /// The signing loop of Alg 7 over `msg` (pure mode, empty context) with only the ‖z‖∞ < γ1−β
    /// rejection removed, until a candidate has ‖z‖∞ ≥ γ1−β (so a verifier must reject it). z stays in
    /// BitPack's range, and the r0, ct0 and ω checks are kept. Fresh hedging randomness from `rng`.
    pub fn sign_no_norm_check(&self, msg: &[u8], rng: &mut ChaCha20Rng) -> Vec<u8> {
        let mu = mu_pure(self, msg);
        loop {
            let mut out = None;
            let it = sign_loop(self, &mu, &rnd32(rng), false, &mut |c: &Cand| {
                let hit = c.z.iter().flatten().any(|x| x.abs() >= ZB);
                if hit {
                    out = Some(c.encode());
                }
                hit
            });
            if it.is_some() {
                return out.unwrap();
            }
        }
    }

    /// Like `sign_no_norm_check`, for one of the four shapes. Draws the 32-byte message first. Returns (msg, sig).
    pub fn search_norm(&self, shape: NormShape, rng: &mut ChaCha20Rng) -> (Vec<u8>, Vec<u8>) {
        let mut msg = vec![0u8; 32];
        rng.fill_bytes(&mut msg);
        let mu = mu_pure(self, &msg);
        let pred = |x: i64| match shape {
            NormShape::ExactPos => x == ZB,
            NormShape::ExactNeg => x == -ZB,
            NormShape::FarPos => x >= GAMMA1 - 8,
            NormShape::FarNeg => x <= -(GAMMA1 - 8),
        };
        let exact = matches!(shape, NormShape::ExactPos | NormShape::ExactNeg);
        loop {
            let mut out = None;
            sign_loop(self, &mu, &rnd32(rng), false, &mut |c: &Cand| {
                let zmax = c.z.iter().flatten().map(|x| x.abs()).max().unwrap();
                let hit = c.z.iter().flatten().any(|&x| pred(x)) && (!exact || zmax == ZB);
                if hit {
                    out = Some(c.encode());
                }
                hit
            });
            if let Some(s) = out {
                return (msg, s);
            }
        }
    }

    /// Candidates of the signing loop over one fresh 32-byte message (drawn first; new hedging randomness
    /// whenever the loop runs out) until one has ‖z‖∞ in `lo..=hi`. `z_check` keeps the ‖z‖∞ < γ1−β
    /// rejection (so `hi` must be below γ1−β and the signature is valid); without it the band may sit at or
    /// over γ1−β (a signature only the norm check rejects). The r0, ct0 and ω checks are always kept, and z
    /// stays in BitPack's range. Bands 16 wide next to γ1−β hit about one candidate in eight. Returns (msg, sig).
    pub fn search_z_band(
        &self,
        lo: i64,
        hi: i64,
        z_check: bool,
        rng: &mut ChaCha20Rng,
    ) -> (Vec<u8>, Vec<u8>) {
        assert!(lo <= hi && hi <= GAMMA1 && (!z_check || hi < ZB));
        let mut msg = vec![0u8; 32];
        rng.fill_bytes(&mut msg);
        let mu = mu_pure(self, &msg);
        loop {
            let mut out = None;
            sign_loop(self, &mu, &rnd32(rng), z_check, &mut |c: &Cand| {
                let zmax = c.z.iter().flatten().map(|x| x.abs()).max().unwrap();
                let hit = (lo..=hi).contains(&zmax);
                if hit {
                    out = Some(c.encode());
                }
                hit
            });
            if let Some(s) = out {
                return (msg, s);
            }
        }
    }

    /// Honest signing candidates over one fresh 32-byte message (new hedging randomness whenever the
    /// loop runs out, κ continuing within one), until one has the shape `kind`. Returns (msg, sig), a
    /// signature every verifier accepts. Frequencies per signature: ZMax about 0.4%, ZMin about 0.4%,
    /// DecomposeWrap about 50%, HintHeaviest about 0.3-0.5% (key dependent); HintLightest is the lightest
    /// of the first 256 candidates.
    pub fn search_edge(&self, kind: EdgeKind, rng: &mut ChaCha20Rng) -> (Vec<u8>, Vec<u8>) {
        let mut msg = vec![0u8; 32];
        rng.fill_bytes(&mut msg);
        let mu = mu_pure(self, &msg);
        let mut seen = 0usize;
        let mut light: Option<(usize, Vec<u8>)> = None;
        loop {
            let mut found = None;
            sign_loop(self, &mu, &rnd32(rng), true, &mut |c: &Cand| {
                seen += 1;
                let hit = match kind {
                    EdgeKind::ZMax => c.z.iter().flatten().any(|&x| x == ZB - 1),
                    EdgeKind::ZMin => c.z.iter().flatten().any(|&x| x == -(ZB - 1)),
                    EdgeKind::HintHeaviest => c.hint_weight() == OMEGA,
                    EdgeKind::HintLightest => {
                        let w = c.hint_weight();
                        if light.as_ref().is_none_or(|(lw, _)| w < *lw) {
                            light = Some((w, c.encode()));
                        }
                        seen >= LIGHT_WINDOW
                    }
                    EdgeKind::DecomposeWrap => {
                        (0..K).any(|r| (0..N).any(|i| c.h[r][i] && decompose(c.w_approx[r][i]).2))
                    }
                };
                if hit {
                    found = Some(c.encode());
                }
                hit
            });
            if kind == EdgeKind::HintLightest && seen >= LIGHT_WINDOW {
                return (msg, light.unwrap().1);
            }
            if let Some(s) = found {
                return (msg, s);
            }
        }
    }

    /// Honest candidates over one fresh message until one is a base for `HintMaul::CountAboveOmega`:
    /// a hint whose lax decoding survives the last count being ω+1 (polynomial 3 already holds index 0 or the
    /// hint has weight ω, and holds index count₀). About 0.4% of signatures. Returns (msg, sig).
    pub fn search_count_over_omega_base(&self, rng: &mut ChaCha20Rng) -> (Vec<u8>, Vec<u8>) {
        let mut msg = vec![0u8; 32];
        rng.fill_bytes(&mut msg);
        let mu = mu_pure(self, &msg);
        loop {
            let mut found = None;
            sign_loop(self, &mu, &rnd32(rng), true, &mut |c: &Cand| {
                let pw: Vec<usize> =
                    c.h.iter()
                        .map(|p| p.iter().filter(|&&b| b).count())
                        .collect();
                let hit = (c.hint_weight() == OMEGA || c.h[3][0]) && c.h[3][pw[0]];
                if hit {
                    found = Some(c.encode());
                }
                hit
            });
            if let Some(s) = found {
                return (msg, s);
            }
        }
    }
}
