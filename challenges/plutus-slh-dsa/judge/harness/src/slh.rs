//! SLH-DSA-SHA2-128s test material for the cases: deterministic keys and
//! signatures over RustCrypto `slh-dsa` 0.2.0 (FIPS 205, pure mode, empty
//! context unless a function says otherwise), the digest a signature will
//! use, and the six official vectors.
//!
//! Everything here is a function of its seed: a ChaCha20 stream drawn in a
//! fixed order, with no clock, no OS randomness and no hash-map iteration.
//! `spike_cases` reproduces the challenge spike's generator (`gen.rs`)
//! draw for draw, so its keys and signatures are the ones the spike's
//! measurements were made on.

use hmac::{Hmac, Mac};
use rand_chacha::ChaCha20Rng;
use rand_core::{RngCore, SeedableRng};
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use slh_dsa::{Sha2_128s, Signature, SigningKey, VerifyingKey};

/// The security parameter n: seeds, R and every hash node are 16 bytes.
pub const N: usize = 16;
/// A public key: PK.seed ‖ PK.root.
pub const PK_LEN: usize = 32;
/// A signature: R, 14 FORS trees, 7 hypertree layers.
pub const SIG_LEN: usize = 7856;
/// The H_msg output m, in bytes.
const M: usize = 30;

/// Signature offsets: R 0..16; FORS tree i at FORS + FORS_TREE·i (secret
/// value, then 12 path nodes); hypertree layer j at HT + HT_LAYER·j (35
/// WOTS+ chain values, then 9 path nodes at + XMSS_AUTH).
pub mod sig_off {
    pub const R: usize = 0;
    pub const FORS: usize = 16;
    pub const FORS_TREE: usize = 208;
    pub const HT: usize = 2928;
    pub const HT_LAYER: usize = 704;
    pub const XMSS_AUTH: usize = 560;
}

/// An SLH-DSA-SHA2-128s key pair from three seeds (FIPS 205
/// slh_keygen_internal).
pub struct Key {
    pub pk: [u8; PK_LEN],
    sk_seed: [u8; N],
    sk_prf: [u8; N],
    pk_seed: [u8; N],
    sk: SigningKey<Sha2_128s>,
}

impl Key {
    /// 48 bytes from `rng.fill_bytes`, split sk_seed, sk_prf, pk_seed (the spike's gen.rs `keygen`).
    pub fn generate(rng: &mut ChaCha20Rng) -> Key {
        let mut s = [0u8; 3 * N];
        rng.fill_bytes(&mut s);
        Key::from_seeds(
            s[0..N].try_into().unwrap(),
            s[N..2 * N].try_into().unwrap(),
            s[2 * N..].try_into().unwrap(),
        )
    }

    pub fn from_seeds(sk_seed: &[u8; N], sk_prf: &[u8; N], pk_seed: &[u8; N]) -> Key {
        let sk = SigningKey::<Sha2_128s>::slh_keygen_internal(sk_seed, sk_prf, pk_seed);
        let vk: &VerifyingKey<Sha2_128s> = sk.as_ref();
        let pk: [u8; PK_LEN] = vk.to_vec().try_into().expect("slh-dsa public key length");
        assert_eq!(&pk[..N], pk_seed, "slh-dsa public key starts with PK.seed");
        Key {
            pk,
            sk_seed: *sk_seed,
            sk_prf: *sk_prf,
            pk_seed: *pk_seed,
            sk,
        }
    }

    /// Pure mode, empty context, deterministic (opt_rand None). Asserts the length and self-verifies.
    pub fn sign(&self, msg: &[u8]) -> Vec<u8> {
        let sig = self.pure(&self.sk, msg, None);
        assert!(
            verify(&self.pk, msg, &sig),
            "slh-dsa verifies its signature"
        );
        sig
    }

    /// The same with opt_rand Some(r): what the spike's gen.rs does.
    pub fn sign_hedged(&self, msg: &[u8], opt_rand: &[u8; N]) -> Vec<u8> {
        let sig = self.pure(&self.sk, msg, Some(opt_rand));
        assert!(
            verify(&self.pk, msg, &sig),
            "slh-dsa verifies its signature"
        );
        sig
    }

    /// Deterministic, with a non-empty context (for the `foreign` class).
    pub fn sign_ctx(&self, msg: &[u8], ctx: &[u8]) -> Vec<u8> {
        let sig = self
            .sk
            .try_sign_with_context(msg, ctx, None)
            .expect("a context of at most 255 bytes")
            .to_vec();
        assert_eq!(sig.len(), SIG_LEN, "slh-dsa signature length");
        sig
    }

    /// The internal interface over the given M′ parts, deterministic (for the `foreign` class).
    pub fn sign_internal(&self, m_prime: &[&[u8]]) -> Vec<u8> {
        let sig = self.sk.slh_sign_internal(m_prime, None).to_vec();
        assert_eq!(sig.len(), SIG_LEN, "slh-dsa signature length");
        sig
    }

    /// Deterministic pure signing by a key whose stored root is `pk_root` (SigningKey::try_from on
    /// sk_seed ‖ sk_prf ‖ pk_seed ‖ pk_root; the crate checks only the length): H_msg binds `pk_root`
    /// while the tree still reaches the real root. Asserts that `verify` under pk_seed ‖ pk_root is false.
    pub fn sign_with_root(&self, msg: &[u8], pk_root: &[u8; N]) -> Vec<u8> {
        let bytes = [&self.sk_seed[..], &self.sk_prf, &self.pk_seed, pk_root].concat();
        let sk = SigningKey::<Sha2_128s>::try_from(bytes.as_slice())
            .expect("a 64-byte signing key is accepted");
        let sig = self.pure(&sk, msg, None);
        let pk = [&self.pk_seed[..], pk_root].concat();
        assert!(
            !verify(&pk, msg, &sig),
            "a signature under a stored root the tree does not reach verifies"
        );
        sig
    }

    /// The digest `sign(msg)` will use, computed without signing:
    /// R = HMAC-SHA-256(SK.prf, PK.seed ‖ M′)[..16] and
    /// H_msg = SHA-256(R ‖ PK.seed ‖ SHA-256(R ‖ PK.seed ‖ PK.root ‖ M′) ‖ 0x00000000)[..30],
    /// with M′ = 0x00 ‖ 0x00 ‖ msg.
    pub fn digest(&self, msg: &[u8]) -> Digest {
        let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(&self.sk_prf).expect("any key length");
        mac.update(&self.pk_seed);
        mac.update(&[0, 0]);
        mac.update(msg);
        let r: [u8; N] = mac.finalize().into_bytes()[..N].try_into().unwrap();
        let inner = Sha256::new()
            .chain_update(r)
            .chain_update(self.pk)
            .chain_update([0, 0])
            .chain_update(msg)
            .finalize();
        let outer = Sha256::new()
            .chain_update(r)
            .chain_update(self.pk_seed)
            .chain_update(inner)
            .chain_update([0, 0, 0, 0])
            .finalize();
        Digest {
            r,
            raw: outer[..M].try_into().unwrap(),
        }
    }

    /// Pure mode, empty context, by `sk`; asserts the length.
    fn pure(&self, sk: &SigningKey<Sha2_128s>, msg: &[u8], opt_rand: Option<&[u8; N]>) -> Vec<u8> {
        let sig = sk
            .try_sign_with_context(msg, &[], opt_rand.map(|r| &r[..]))
            .expect("the empty context is accepted")
            .to_vec();
        assert_eq!(sig.len(), SIG_LEN, "slh-dsa signature length");
        sig
    }
}

/// A signature's randomizer R and its 30-byte H_msg output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Digest {
    pub r: [u8; N],
    pub raw: [u8; M],
}

impl Digest {
    /// The 14 FORS leaf indices: the first 168 bits, 12 bits each, big-endian.
    pub fn fors_indices(&self) -> [u16; 14] {
        let mut out = [0u16; 14];
        for j in 0..7 {
            let b = &self.raw[3 * j..3 * j + 3];
            out[2 * j] = (u16::from(b[0]) << 4) | (u16::from(b[1]) >> 4);
            out[2 * j + 1] = (u16::from(b[1] & 0x0f) << 8) | u16::from(b[2]);
        }
        out
    }

    /// BE(raw[21..28]) mod 2^54.
    pub fn idx_tree(&self) -> u64 {
        let mut b = [0u8; 8];
        b[1..].copy_from_slice(&self.raw[21..28]);
        u64::from_be_bytes(b) & ((1 << 54) - 1)
    }

    /// BE(raw[28..30]) mod 2^9.
    pub fn idx_leaf(&self) -> u16 {
        u16::from_be_bytes([self.raw[28], self.raw[29]]) & 511
    }

    /// The leaf signed at each hypertree layer, layer 0 first: idx_leaf,
    /// then (idx_tree >> 9·(j−1)) & 511 at layer j ≥ 1.
    pub fn ht_leaves(&self) -> [u16; 7] {
        let mut out = [0u16; 7];
        out[0] = self.idx_leaf();
        let t = self.idx_tree();
        for (j, leaf) in out.iter_mut().enumerate().skip(1) {
            *leaf = ((t >> (9 * (j - 1))) & 511) as u16;
        }
        out
    }

    /// Whether every digest bit the indices drop is set: the top 2 bits of
    /// raw[21] and the top 7 bits of raw[28].
    pub fn unused_bits_all_set(&self) -> bool {
        self.raw[21] & 0xC0 == 0xC0 && self.raw[28] & 0xFE == 0xFE
    }
}

/// RustCrypto's verifier, pure mode, empty context; false on any wrong length.
pub fn verify(pk: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    let Ok(vk) = VerifyingKey::<Sha2_128s>::try_from(pk) else {
        return false;
    };
    let Ok(s) = Signature::<Sha2_128s>::try_from(sig) else {
        return false;
    };
    vk.try_verify_with_context(msg, &[], &s).is_ok()
}

/// A message and its signature.
#[derive(Debug, Clone, PartialEq)]
pub struct Signed {
    pub msg: Vec<u8>,
    pub sig: Vec<u8>,
}

/// Exactly the spike's gen.rs: seed_from_u64(seed); Key::generate; for i in 0..n: len = 32 if i is even else next_u32() % 1025; fill_bytes(msg); fill_bytes(16 B opt_rand); sign_hedged.
pub fn spike_cases(seed: u64, n: usize) -> ([u8; PK_LEN], Vec<Signed>) {
    let mut rng = ChaCha20Rng::seed_from_u64(seed);
    let key = Key::generate(&mut rng);
    let cases = (0..n)
        .map(|i| {
            let len = if i % 2 == 0 {
                32
            } else {
                (rng.next_u32() % 1025) as usize
            };
            let mut msg = vec![0u8; len];
            rng.fill_bytes(&mut msg);
            let mut r = [0u8; N];
            rng.fill_bytes(&mut r);
            let sig = key.sign_hedged(&msg, &r);
            Signed { msg, sig }
        })
        .collect();
    (key.pk, cases)
}

/// One official vector. `sk` is the 64-byte FIPS 205 secret key
/// (sk_seed ‖ sk_prf ‖ pk_seed ‖ pk_root) where the source publishes it.
#[derive(Debug, Clone, PartialEq)]
pub struct Vector {
    pub name: &'static str,
    pub pk: Vec<u8>,
    pub sk: Option<Vec<u8>>,
    pub msg: Vec<u8>,
    pub sig: Vec<u8>,
    pub valid: bool,
}

/// The six official cases, from include_str!("../../../vectors/official.json"): acvp-siggen-159, acvp-siggen-471, acvp-sigver-266, cip0206-0, cip0206-1, cip0206-2.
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
            let name = e["name"].as_str().expect("a name").to_owned();
            Vector {
                name: Box::leak(name.into_boxed_str()),
                pk: field("pk"),
                sk: e["sk"].as_str().map(from_hex),
                msg: field("msg"),
                sig: field("sig"),
                valid: e["valid"].as_bool().expect("valid is a bool"),
            }
        })
        .collect()
}

fn from_hex(s: &str) -> Vec<u8> {
    assert!(s.len().is_multiple_of(2), "odd-length hex");
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex"))
        .collect()
}
