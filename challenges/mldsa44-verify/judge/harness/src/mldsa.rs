//! ML-DSA-44 test material for the cases: deterministic keys and signatures over RustCrypto `ml-dsa`
//! 0.1.2 (FIPS 204, pure mode, empty context unless a function says otherwise), the patched signers,
//! malformed-hint and c̃-prefix generators that the crate cannot give, and the fifteen official vectors.
//!
//! The crate is the generator of record: every valid signature a case relies on is made by it. It
//! exposes no signer with a replaceable acceptance test and none of a candidate's internals, so the
//! cases that need them (`norm`, `edge`, `hint`, `ctilde`) come from [`fips`], an ML-DSA-44 written from
//! FIPS 204, which is byte-identical to the crate on keygen and honest signing (`tests/mldsa_gen.rs`
//! checks seeds 1..=8). Everything here is a function of its inputs: a ChaCha20 stream drawn in a fixed
//! order, no clock and no OS randomness.

pub mod fips;

use ml_dsa::{EncodedVerifyingKey, MlDsa44, Signature, SigningKey, VerifyingKey, B32};
use rand_chacha::ChaCha20Rng;
use rand_core::RngCore;
use serde_json::Value;
use sha2::{Digest as _, Sha512};

/// A public key: ρ ‖ t1 (32 + 4 × 320 B).
pub const PK_LEN: usize = 1312;
/// A message: the interface takes exactly 32 bytes (a transaction hash's size).
pub const MSG_LEN: usize = 32;
/// A signature: c̃ ‖ z ‖ h (32 + 4 × 576 + 80 + 4 B).
pub const SIG_LEN: usize = 2420;
/// ω, the most ones a hint holds.
pub const OMEGA: usize = 80;
/// γ1, the range of the mask y (and the bound on z before β is taken off).
pub const GAMMA1: i32 = 1 << 17;
/// β = τ·η, the slack taken off γ1 in the bound on z: ‖z‖∞ < γ1 − β = 130,994.
pub const BETA: i32 = 78;

/// Signature offsets: c̃ 0..32; z is 4 polynomials of 576 B (18 bits a coefficient, γ1 − z); h is ω = 80 index
/// bytes then 4 cumulative counts.
pub mod sig_off {
    pub const CTILDE: usize = 0;
    pub const Z: usize = 32;
    pub const Z_POLY: usize = 576;
    pub const H: usize = 2336;
}

/// The DER of id-sha512 (2.16.840.1.101.3.4.2.3) with its tag and length, as HashML-DSA puts it in M′.
const OID_SHA512: [u8; 11] = [
    0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x03,
];

/// An ML-DSA-44 key pair from ξ (FIPS 204 KeyGen_internal), with the crate's signer and the FIPS 204
/// module's, which agree on the key.
pub struct Key {
    pub pk: [u8; PK_LEN],
    /// The 32-byte seed ξ the key came from.
    pub xi: [u8; 32],
    sk: SigningKey<MlDsa44>,
    fsk: fips::Sk,
}

impl Key {
    /// The key whose ξ is the next 32 bytes of `rng`.
    pub fn generate(rng: &mut ChaCha20Rng) -> Key {
        let mut xi = [0u8; 32];
        rng.fill_bytes(&mut xi);
        Key::from_seed(xi)
    }

    /// The key with seed ξ.
    pub fn from_seed(xi: [u8; 32]) -> Key {
        use ml_dsa::signature::Keypair;
        let sk = SigningKey::<MlDsa44>::from_seed(&B32::from(xi));
        let pk: [u8; PK_LEN] = sk
            .verifying_key()
            .encode()
            .as_slice()
            .try_into()
            .expect("an ML-DSA-44 key is 1,312 bytes");
        let fsk = fips::keygen(&xi);
        assert_eq!(
            pk[..],
            fsk.pk[..],
            "the FIPS 204 module's key differs from the crate's"
        );
        Key { pk, xi, sk, fsk }
    }

    /// The FIPS 204 module's view of the key: the patched signers.
    pub fn fips(&self) -> &fips::Sk {
        &self.fsk
    }

    /// ML-DSA.Sign, pure mode, empty context, hedged with `rnd` (M′ = 00 ‖ 00 ‖ msg).
    pub fn sign_hedged(&self, msg: &[u8], rnd: &[u8; 32]) -> Vec<u8> {
        self.sign_with(&[&[0, 0], msg], rnd)
    }

    /// The deterministic variant (rnd = 0³²), pure mode, empty context.
    pub fn sign(&self, msg: &[u8]) -> Vec<u8> {
        self.sign_hedged(msg, &[0u8; 32])
    }

    /// Deterministic, pure mode, with context `ctx` (M′ = 00 ‖ |ctx| ‖ ctx ‖ msg). Panics over 255 bytes.
    pub fn sign_ctx(&self, msg: &[u8], ctx: &[u8]) -> Vec<u8> {
        let len = u8::try_from(ctx.len()).expect("a context is at most 255 bytes");
        self.sign_with(&[&[0, len], ctx, msg], &[0u8; 32])
    }

    /// Deterministic HashML-DSA with SHA-512 and an empty context
    /// (M′ = 01 ‖ 00 ‖ OID(SHA-512) ‖ SHA-512(msg)). The crate has no HashML-DSA API; M′ is built here.
    pub fn sign_prehash_sha512(&self, msg: &[u8]) -> Vec<u8> {
        self.sign_with(&[&prehash_sha512_m_prime(msg)], &[0u8; 32])
    }

    /// Deterministic ML-DSA.Sign_internal over M′ given as parts (concatenated).
    pub fn sign_internal(&self, m_prime: &[&[u8]]) -> Vec<u8> {
        self.sign_with(m_prime, &[0u8; 32])
    }

    /// Deterministic Sign_internal from a given μ of any length, by the FIPS 204 module (the crate
    /// takes only M′): c̃ = H(μ ‖ w1Encode(w1), 32). With the true μ = H(tr ‖ M′, 64) this is the honest
    /// signature; with another μ it is a signature a verifier that computes μ that way accepts.
    pub fn sign_mu(&self, mu: &[u8]) -> Vec<u8> {
        fips::sign_mu(&self.fsk, mu, &[0u8; 32])
    }

    fn sign_with(&self, m_prime: &[&[u8]], rnd: &[u8; 32]) -> Vec<u8> {
        let sig = self
            .sk
            .expanded_key()
            .sign_internal(m_prime, &B32::from(*rnd))
            .encode()
            .to_vec();
        assert_eq!(sig.len(), SIG_LEN);
        sig
    }
}

/// M′ of HashML-DSA with SHA-512 and an empty context.
pub fn prehash_sha512_m_prime(msg: &[u8]) -> Vec<u8> {
    let mut m = vec![1u8, 0];
    m.extend_from_slice(&OID_SHA512);
    m.extend_from_slice(&Sha512::digest(msg));
    m
}

fn vk(pk: &[u8]) -> Option<VerifyingKey<MlDsa44>> {
    let e = EncodedVerifyingKey::<MlDsa44>::try_from(pk).ok()?;
    Some(VerifyingKey::<MlDsa44>::decode(&e))
}

/// ML-DSA.Verify of the crate, pure mode, empty context. False for a wrong-length key or signature, and
/// for a signature whose norm or hint encoding the crate's decoder rejects (it does both while decoding).
pub fn verify(pk: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    verify_ctx(pk, msg, &[], sig)
}

/// ML-DSA.Verify of the crate, pure mode, with context `ctx`.
pub fn verify_ctx(pk: &[u8], msg: &[u8], ctx: &[u8], sig: &[u8]) -> bool {
    match (vk(pk), Signature::<MlDsa44>::try_from(sig)) {
        (Some(v), Ok(s)) => v.verify_with_context(msg, ctx, &s),
        _ => false,
    }
}

/// ML-DSA.Verify_internal of the crate over M′.
pub fn verify_internal(pk: &[u8], m_prime: &[u8], sig: &[u8]) -> bool {
    match (vk(pk), Signature::<MlDsa44>::try_from(sig)) {
        (Some(v), Ok(s)) => v.verify_internal(m_prime, &s),
        _ => false,
    }
}

/// Verify_internal of the crate from an external μ (64 bytes).
pub fn verify_mu(pk: &[u8], mu: &[u8], sig: &[u8]) -> bool {
    let Ok(mu) = hybrid_array::Array::<u8, hybrid_array::sizes::U64>::try_from(mu) else {
        return false;
    };
    match (vk(pk), Signature::<MlDsa44>::try_from(sig)) {
        (Some(v), Ok(s)) => v.verify_mu(&mu, &s),
        _ => false,
    }
}

/// ML-DSA.Verify of the FIPS 204 module (independent of the crate), pure mode, empty context.
pub fn verify_fips(pk: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    fips::verify(pk, msg, &[], sig, fips::Lax::default())
}

// ---------------------------------------------------------------- hint mauls
/// A hint encoding the strict decoder (FIPS 204 Alg 21) rejects, that a decoder with the named check
/// removed reads as the same hint vector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HintMaul {
    /// Two indices swapped in the first polynomial that has two or more.
    UnorderedA,
    /// Two indices swapped in the last polynomial that has two or more.
    UnorderedB,
    /// The first index of the first non-empty polynomial repeated; later counts +1. Needs weight < ω.
    Repeat,
    /// A non-zero byte at y[W] (the first unused index slot). Needs W < ω.
    TailA,
    /// A non-zero byte at y[ω−1], the last index slot. Needs W < ω−1.
    TailB,
    /// The last count set to ω+1, so a decoder that reads indices from y itself also reads the zero tail and
    /// y[80] = count₀. Needs a base from `Sk::search_count_over_omega_base`.
    CountAboveOmega,
}

fn counts(sig: &[u8]) -> [usize; 4] {
    std::array::from_fn(|i| sig[sig_off::H + OMEGA + i] as usize)
}

/// The signature `sig` with its hint encoding malformed as `kind` says, the hint vector unchanged under
/// the lax decoder. Deterministic (the byte a tail maul writes is 0x01). Panics when `sig` has no room for
/// that maul (see the variants' needs; the shape of a signature, not an input error).
pub fn maul_hint(sig: &[u8], kind: HintMaul) -> Vec<u8> {
    assert_eq!(sig.len(), SIG_LEN);
    let h = sig_off::H;
    let c = counts(sig);
    let pw: [usize; 4] = std::array::from_fn(|i| c[i] - if i == 0 { 0 } else { c[i - 1] });
    let start = |p: usize| if p == 0 { 0 } else { c[p - 1] };
    let w = c[3];
    let mut s = sig.to_vec();
    match kind {
        HintMaul::UnorderedA | HintMaul::UnorderedB => {
            let p = if kind == HintMaul::UnorderedA {
                (0..4).find(|&p| pw[p] >= 2)
            } else {
                (0..4).rev().find(|&p| pw[p] >= 2)
            }
            .expect("a polynomial with two hints");
            s.swap(h + start(p), h + start(p) + 1);
        }
        HintMaul::Repeat => {
            assert!(w < OMEGA, "repeat needs weight < omega");
            let p = (0..4).find(|&p| pw[p] >= 1).expect("a hint");
            let a = start(p);
            let mut y = sig[h..].to_vec();
            y.insert(a, y[a]);
            y.remove(OMEGA); // one zero of the (non-empty) tail
            for i in p..4 {
                y[OMEGA + i] += 1;
            }
            s.truncate(h);
            s.extend(y);
        }
        HintMaul::TailA => {
            assert!(w < OMEGA, "tail needs weight < omega");
            s[h + w] = 1;
        }
        HintMaul::TailB => {
            assert!(w < OMEGA - 1, "tail needs weight < omega - 1");
            s[h + OMEGA - 1] = 1;
        }
        HintMaul::CountAboveOmega => s[h + OMEGA + 3] = (OMEGA + 1) as u8,
    }
    s
}

// ---------------------------------------------------------------- c̃ prefix grinder
/// A signature whose c̃ and c̃′ (the hash a verifier recomputes) agree in exactly the first `prefix_bytes`
/// bytes (1 or 2; anything else panics). The 2-byte grind takes about 65,536 tries of 16 µs on average, with a
/// long geometric tail: about 1.4 s on average and about 4.6 s at the worst of 20 runs measured. So a verifier that compares
/// only a prefix of c̃ accepts it and a correct one rejects it. A random 32-byte message, a random z with
/// ‖z‖∞ ≤ γ1−β−1 and a random valid hint of 8 ones a polynomial are fixed; c̃ is redrawn.
/// Returns (msg, sig).
pub fn grind_ctilde_prefix(
    key: &Key,
    prefix_bytes: usize,
    rng: &mut ChaCha20Rng,
) -> (Vec<u8>, Vec<u8>) {
    assert!(
        (1..=2).contains(&prefix_bytes),
        "grind_ctilde_prefix grinds 1 or 2 prefix bytes, not {prefix_bytes}"
    );
    const ZB: i64 = (GAMMA1 - BETA) as i64;
    let below = |rng: &mut ChaCha20Rng, n: usize| (rng.next_u64() % n as u64) as usize;
    let mut msg = vec![0u8; 32];
    rng.fill_bytes(&mut msg);
    let p = fips::pk_expand(&key.pk);
    let mu = fips::mu_of(&p.tr, &[&[0, 0], &msg]);
    let mut z = [[0i64; fips::N]; 4];
    for x in z.iter_mut().flatten() {
        *x = below(rng, (2 * (ZB - 1) + 1) as usize) as i64 - (ZB - 1);
    }
    let mut h = [[false; fips::N]; fips::K];
    for poly in h.iter_mut() {
        let mut k = 0;
        while k < 8 {
            let j = below(rng, fips::N);
            if !poly[j] {
                poly[j] = true;
                k += 1;
            }
        }
    }
    let azh = fips::az_hat(&p, &z);
    let mut tail = fips::z_encode(&z);
    tail.extend(fips::hint_pack(&h));
    loop {
        let mut ct = [0u8; 32];
        rng.fill_bytes(&mut ct);
        let ctp = fips::ct_prime(&p, &mu, &ct, &azh, &h);
        if ct
            .iter()
            .zip(ctp.iter())
            .take_while(|(a, b)| a == b)
            .count()
            == prefix_bytes
        {
            let mut sig = ct.to_vec();
            sig.extend_from_slice(&tail);
            return (msg, sig);
        }
    }
}

// ---------------------------------------------------------------- official vectors
/// One official vector.
#[derive(Debug, Clone, PartialEq)]
pub struct Vector {
    pub name: &'static str,
    /// Upstream's comment on the case.
    pub comment: &'static str,
    pub pk: Vec<u8>,
    pub msg: Vec<u8>,
    pub sig: Vec<u8>,
    pub valid: bool,
}

/// The fifteen official cases, from include_str!("../../../vectors/official.json") (Wycheproof's
/// `mldsa_44_verify_test.json`, `vectors/SOURCE.md`): `wycheproof.15` to `.19` (invalid hint encodings,
/// expecting false), then `.56` to `.63`, `.79`, `.80` (valid signatures at signing-side boundaries,
/// expecting true). Every message is 32 bytes.
pub fn vectors() -> Vec<Vector> {
    let v: Value = serde_json::from_str(include_str!("../../../vectors/official.json"))
        .expect("the vectors file is JSON");
    let list = v["vectors"].as_array().expect("a vectors array");
    list.iter()
        .map(|e| {
            let field = |key: &str| -> Vec<u8> {
                from_hex(
                    e[key]
                        .as_str()
                        .unwrap_or_else(|| panic!("{key} is missing")),
                )
            };
            let text = |key: &str| -> &'static str {
                let s = e[key]
                    .as_str()
                    .unwrap_or_else(|| panic!("{key} is missing"));
                Box::leak(s.to_owned().into_boxed_str())
            };
            Vector {
                name: text("name"),
                comment: text("comment"),
                pk: field("pk"),
                msg: field("msg"),
                sig: field("sig"),
                valid: e["valid"].as_bool().expect("valid is a bool"),
            }
        })
        .collect()
}

fn from_hex(s: &str) -> Vec<u8> {
    hex::decode(s).expect("hex")
}
