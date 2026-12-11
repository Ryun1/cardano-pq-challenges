//! The mldsa44-verify cases: what `verify` checks and what `bench` measures.
//!
//! **The contract** ([`CONTRACT`]): `mldsa44_verify(pk, msg, msglen, sig)`
//! returns 1 for a valid FIPS 204 ML-DSA-44 signature of msg under pk (pure
//! mode, empty context: M′ = 0x00 ‖ 0x00 ‖ msg; pk = ρ ‖ t1, 1,312 bytes;
//! sig = c̃ ‖ z ‖ h, 2,420 bytes) and 0 for anything else: a changed bit
//! anywhere, another key, another message, a signature made in another mode
//! or with a context, a z over the norm bound, a hint encoded other than
//! FIPS 204 allows, a c̃ that only agrees in a prefix. Lengths are fixed by
//! the interface (the Haskell wrapper checks them), so there is no shape
//! class.
//!
//! The generator is plutus-ml-dsa-44's (`mldsa.rs`, `mldsa/fips.rs`, byte
//! copies): every case is a function of the seed, one ChaCha20 stream drawn
//! in a fixed order, and is checked against the RustCrypto `ml-dsa` crate
//! when it is made (a case the crate does not answer as expected panics).
//! At run time the frozen reference C must give every expected answer too:
//! two oracles on every run.
//!
//! **The order of draws** (verify, `ChaCha20Rng::seed_from_u64(seed ^
//! 0x5645_5249_4659)`):
//! 1. `official`: no draws (the five vectors);
//! 2. `salted`: four keys (`Key::generate`), then for i in 0..16: the
//!    message length (`next_u32() % 1025`, odd i only), the message, and for
//!    a hedged i its 32-byte rnd;
//! 3. `length`: the messages of 0, 1 and 4,096 bytes;
//! 4. `long`: for i in 0..8 the length (`1025 + next_u32() % 15360`), the
//!    message, the rnd (hedged, key i mod 4);
//! 5. `edge`: `search_edge` for ZMax, ZMin, HintHeaviest, HintLightest,
//!    DecomposeWrap, in that order;
//! 6. `foreign`: no draws;
//! 7. `norm`: `search_norm` for ExactPos, ExactNeg, FarPos, FarNeg;
//! 8. `hint`: the five mauls of the base draw nothing; then
//!    `search_count_over_omega_base`;
//! 9. `ctilde`: `grind_ctilde_prefix` for 1 byte, then for 2;
//! 10. `mutation`: per twin i: the region (`below(13)`, i ≥ 13 only), the
//!     byte in it, the bit; then the message flips;
//! 11. `trap`: the masks of ρ bytes and t1 bytes.
//!
//! The twins of `mutation` alter [`twin_sources`] (the seed's own stream).

use crate::mldsa::fips::{EdgeKind, NormShape};
use crate::mldsa::{self, grind_ctilde_prefix, maul_hint, sig_off, vectors, HintMaul, Key, OMEGA};
use ckit::runner::Input;
use rand_chacha::ChaCha20Rng;
use rand_core::{RngCore, SeedableRng};

pub const CONTRACT: &str = "mldsa44_verify returns 1 for a valid ML-DSA-44 signature (FIPS 204, \
pure, empty context: M' = 00 00 msg) of msg under the 1,312-byte pk, and 0 for anything else";

/// The verify classes, in order, with their counts (96 cases).
pub const CLASSES: [(&str, usize); 11] = [
    ("official", 5),
    ("salted", 16),
    ("length", 3),
    ("long", 8),
    ("edge", 5),
    ("foreign", 4),
    ("norm", 4),
    ("hint", 6),
    ("ctilde", 2),
    ("mutation", 36),
    ("trap", 7),
];

/// The scored workload: valid signatures of 32-byte messages (a transaction
/// hash's size) and their one-bit-flipped twins.
pub const WORKLOAD_VALID: usize = 384;
pub const WORKLOAD_INVALID: usize = 128;
pub const WORKLOAD_KEYS: usize = 8;
/// The message lengths of the slope measurement (reported, never ranked).
pub const SLOPE_SHORT: usize = 32;
pub const SLOPE_LONG: usize = 32 + 4096;
pub const SLOPE_CASES: usize = 16;

const VERIFY_SALT: u64 = 0x5645_5249_4659; // "VERIFY"
const WORKLOAD_SALT: u64 = 0x0042_454e_4348; // "BENCH"
const TWIN_CASES: usize = 32;

#[derive(Debug, Clone, PartialEq)]
pub struct MlDsaCase {
    pub class: &'static str,
    pub what: String,
    pub pk: Vec<u8>,
    pub msg: Vec<u8>,
    pub sig: Vec<u8>,
    pub expect: bool,
}

impl MlDsaCase {
    /// A case, checked against the crate's verifier: a case it does not
    /// answer as `expect` says is a bug in the generator, and panics.
    fn new(
        class: &'static str,
        what: impl Into<String>,
        pk: &[u8],
        msg: &[u8],
        sig: &[u8],
        expect: bool,
    ) -> Self {
        let what = what.into();
        assert_eq!(
            mldsa::verify(pk, msg, sig),
            expect,
            "{class} {what}: the crate disagrees"
        );
        assert_eq!(
            (pk.len(), sig.len()),
            (mldsa::PK_LEN, mldsa::SIG_LEN),
            "{class} {what}: lengths"
        );
        MlDsaCase {
            class,
            what,
            pk: pk.to_vec(),
            msg: msg.to_vec(),
            sig: sig.to_vec(),
            expect,
        }
    }

    fn valid(
        class: &'static str,
        what: impl Into<String>,
        pk: &[u8],
        msg: &[u8],
        sig: &[u8],
    ) -> Self {
        MlDsaCase::new(class, what, pk, msg, sig, true)
    }

    fn invalid(
        class: &'static str,
        what: impl Into<String>,
        pk: &[u8],
        msg: &[u8],
        sig: &[u8],
    ) -> Self {
        MlDsaCase::new(class, what, pk, msg, sig, false)
    }

    pub fn input(&self) -> Input {
        Input {
            pk: self.pk.clone(),
            msg: self.msg.clone(),
            sig: self.sig.clone(),
        }
    }

    pub fn name(&self, index_in_class: usize) -> String {
        format!("{}[{index_in_class}] ({})", self.class, self.what)
    }
}

fn below(rng: &mut ChaCha20Rng, n: usize) -> usize {
    (rng.next_u32() % n as u32) as usize
}

fn bit(rng: &mut ChaCha20Rng) -> u8 {
    1u8 << (rng.next_u32() % 8)
}

fn nonzero(rng: &mut ChaCha20Rng) -> u8 {
    1 + (rng.next_u32() % 255) as u8
}

fn drawn(rng: &mut ChaCha20Rng, len: usize) -> Vec<u8> {
    let mut b = vec![0u8; len];
    rng.fill_bytes(&mut b);
    b
}

fn drawn_array<const L: usize>(rng: &mut ChaCha20Rng) -> [u8; L] {
    let mut b = [0u8; L];
    rng.fill_bytes(&mut b);
    b
}

fn with_zero(b: &[u8]) -> Vec<u8> {
    [b, &[0x00]].concat()
}

fn xored(b: &[u8], at: usize, mask: u8) -> Vec<u8> {
    let mut v = b.to_vec();
    v[at] ^= mask;
    v
}

/// The cumulative hint counts of a signature (its last 4 bytes).
fn hint_counts(sig: &[u8]) -> [usize; 4] {
    std::array::from_fn(|i| sig[sig_off::H + OMEGA + i] as usize)
}

/// The 13 regions of a signature, as (name, byte range): `ctilde`;
/// `z0`…`z3`; `h0.idx`…`h3.idx`, the index bytes of each hint polynomial (its
/// count byte if it has none); `h0.cnt`…`h3.cnt`.
fn regions(sig: &[u8]) -> Vec<(String, std::ops::Range<usize>)> {
    let c = hint_counts(sig);
    let h = sig_off::H;
    let z = |p: usize| sig_off::Z + sig_off::Z_POLY * p;
    let cnt = |p: usize| (format!("h{p}.cnt"), h + OMEGA + p..h + OMEGA + p + 1);
    let mut r = vec![("ctilde".to_string(), sig_off::CTILDE..sig_off::Z)];
    r.extend((0..4).map(|p| (format!("z{p}"), z(p)..z(p + 1))));
    for p in 0..4 {
        let a = if p == 0 { 0 } else { c[p - 1] };
        r.push(if c[p] > a {
            (format!("h{p}.idx"), h + a..h + c[p])
        } else {
            cnt(p)
        });
    }
    r.extend((0..4).map(cnt));
    r
}

/// A twin of `w` with one bit flipped in region `r` (a byte and a bit drawn).
fn twin(rng: &mut ChaCha20Rng, class: &'static str, w: &MlDsaCase, r: usize) -> MlDsaCase {
    let regions = regions(&w.sig);
    let (name, range) = &regions[r];
    let at = range.start + below(rng, range.len());
    let mask = bit(rng);
    let what = format!("{name} byte {at} ^ 0x{mask:02x}");
    MlDsaCase::invalid(class, what, &w.pk, &w.msg, &xored(&w.sig, at, mask))
}

/// The signatures the `mutation` twins alter: `ChaCha20Rng::seed_from_u64(seed)`;
/// one key; for i in 0..32 the length (32 if i is even, else
/// `next_u32() % 1025`), the message, a rnd; hedged.
pub fn twin_sources(seed: u64) -> Vec<MlDsaCase> {
    let mut rng = ChaCha20Rng::seed_from_u64(seed);
    let key = Key::generate(&mut rng);
    (0..TWIN_CASES)
        .map(|i| {
            let len = if i % 2 == 0 {
                32
            } else {
                below(&mut rng, 1025)
            };
            let msg = drawn(&mut rng, len);
            let rnd: [u8; 32] = drawn_array(&mut rng);
            MlDsaCase::valid(
                "twin",
                format!("len={len}"),
                &key.pk,
                &msg,
                &key.sign_hedged(&msg, &rnd),
            )
        })
        .collect()
}

/// The verify cases, 96, in the classes' order (module doc).
pub fn verify_cases(seed: u64) -> Vec<MlDsaCase> {
    let mut rng = ChaCha20Rng::seed_from_u64(seed ^ VERIFY_SALT);
    let mut out: Vec<MlDsaCase> = Vec::with_capacity(96);

    // 1. official
    for v in vectors() {
        out.push(MlDsaCase::new(
            "official", v.name, &v.pk, &v.msg, &v.sig, v.valid,
        ));
    }

    // 2. salted
    let keys: Vec<Key> = (0..4).map(|_| Key::generate(&mut rng)).collect();
    let key0 = &keys[0];
    let salted_at = out.len();
    for i in 0..16 {
        let len = if i % 2 == 0 {
            32
        } else {
            below(&mut rng, 1025)
        };
        let msg = drawn(&mut rng, len);
        let key = &keys[i % 4];
        let (sig, mode) = if (i / 4) % 2 == 1 {
            let rnd: [u8; 32] = drawn_array(&mut rng);
            (key.sign_hedged(&msg, &rnd), "hedged")
        } else {
            (key.sign(&msg), "deterministic")
        };
        out.push(MlDsaCase::valid(
            "salted",
            format!("len={len} {mode}"),
            &key.pk,
            &msg,
            &sig,
        ));
    }
    let salted: Vec<MlDsaCase> = out[salted_at..].to_vec();
    let (s0, s1) = (&salted[0], &salted[1]);

    // 3. length
    for len in [0, 1, 4096] {
        let msg = drawn(&mut rng, len);
        out.push(MlDsaCase::valid(
            "length",
            format!("len={len}"),
            &key0.pk,
            &msg,
            &key0.sign(&msg),
        ));
    }
    let long4k = out[out.len() - 1].clone();

    // 4. long
    for i in 0..8 {
        let len = 1025 + below(&mut rng, 15360);
        let msg = drawn(&mut rng, len);
        let rnd: [u8; 32] = drawn_array(&mut rng);
        let key = &keys[i % 4];
        out.push(MlDsaCase::valid(
            "long",
            format!("len={len}"),
            &key.pk,
            &msg,
            &key.sign_hedged(&msg, &rnd),
        ));
    }

    // 5. edge
    for (what, kind) in [
        ("z_max", EdgeKind::ZMax),
        ("z_min", EdgeKind::ZMin),
        ("hint_heaviest", EdgeKind::HintHeaviest),
        ("hint_lightest", EdgeKind::HintLightest),
        ("decompose_wrap", EdgeKind::DecomposeWrap),
    ] {
        let (msg, sig) = key0.fips().search_edge(kind, &mut rng);
        out.push(MlDsaCase::valid("edge", what, &key0.pk, &msg, &sig));
    }

    // 6. foreign
    for (what, sig) in [
        ("context", key0.sign_ctx(&s0.msg, &[0x01])),
        ("prehash", key0.sign_prehash_sha512(&s0.msg)),
        ("internal", key0.sign_internal(&[&s0.msg])),
    ] {
        out.push(MlDsaCase::invalid("foreign", what, &s0.pk, &s0.msg, &sig));
    }
    out.push(MlDsaCase::invalid(
        "foreign",
        "wrong_key",
        &s0.pk,
        &s1.msg,
        &s1.sig,
    ));

    // 7. norm
    for (what, shape) in [
        ("exact_pos", NormShape::ExactPos),
        ("exact_neg", NormShape::ExactNeg),
        ("far_pos", NormShape::FarPos),
        ("far_neg", NormShape::FarNeg),
    ] {
        let (msg, sig) = key0.fips().search_norm(shape, &mut rng);
        out.push(MlDsaCase::invalid("norm", what, &key0.pk, &msg, &sig));
    }

    // 8. hint
    let (bi, base) = salted
        .iter()
        .enumerate()
        .find(|(_, c)| hint_counts(&c.sig)[3] < OMEGA - 1)
        .expect("a salted signature with a hint weight below omega - 1");
    for (what, kind) in [
        ("unordered_first", HintMaul::UnorderedA),
        ("unordered_last", HintMaul::UnorderedB),
        ("repeat", HintMaul::Repeat),
        ("tail_first", HintMaul::TailA),
        ("tail_last", HintMaul::TailB),
    ] {
        let sig = maul_hint(&base.sig, kind);
        out.push(MlDsaCase::invalid(
            "hint",
            format!("{what} salted[{bi}]"),
            &base.pk,
            &base.msg,
            &sig,
        ));
    }
    let (msg, sig) = key0.fips().search_count_over_omega_base(&mut rng);
    let sig = maul_hint(&sig, HintMaul::CountAboveOmega);
    out.push(MlDsaCase::invalid(
        "hint",
        "count_over_omega",
        &key0.pk,
        &msg,
        &sig,
    ));

    // 9. ctilde
    for k in [1, 2] {
        let (msg, sig) = grind_ctilde_prefix(key0, k, &mut rng);
        out.push(MlDsaCase::invalid(
            "ctilde",
            format!("prefix{k}"),
            &key0.pk,
            &msg,
            &sig,
        ));
    }

    // 10. mutation
    for (i, w) in twin_sources(seed).iter().enumerate() {
        let r = if i < 13 { i } else { below(&mut rng, 13) };
        out.push(twin(&mut rng, "mutation", w, r));
    }
    let mask = bit(&mut rng);
    out.push(MlDsaCase::invalid(
        "mutation",
        format!("msg_first byte 0 ^ 0x{mask:02x}"),
        &s0.pk,
        &xored(&s0.msg, 0, mask),
        &s0.sig,
    ));
    let at = below(&mut rng, s0.msg.len());
    let mask = bit(&mut rng);
    out.push(MlDsaCase::invalid(
        "mutation",
        format!("msg byte {at} ^ 0x{mask:02x}"),
        &s0.pk,
        &xored(&s0.msg, at, mask),
        &s0.sig,
    ));
    let at = s0.msg.len() - 1;
    let mask = bit(&mut rng);
    out.push(MlDsaCase::invalid(
        "mutation",
        format!("msg_last byte {at} ^ 0x{mask:02x}"),
        &s0.pk,
        &xored(&s0.msg, at, mask),
        &s0.sig,
    ));
    out.push(MlDsaCase::invalid(
        "mutation",
        "msg_extend",
        &long4k.pk,
        &with_zero(&long4k.msg),
        &long4k.sig,
    ));

    // 11. trap
    let mut trap = |what: String, at: usize, x: u8| {
        out.push(MlDsaCase::invalid(
            "trap",
            format!("{what} byte {at} ^ 0x{x:02x}"),
            &xored(&s0.pk, at, x),
            &s0.msg,
            &s0.sig,
        ));
    };
    let x = nonzero(&mut rng);
    trap("rho".into(), 0, x);
    let x = nonzero(&mut rng);
    trap("rho".into(), 31, x);
    let at = 1 + below(&mut rng, 30);
    let x = nonzero(&mut rng);
    trap("rho".into(), at, x);
    for p in 0..4 {
        let at = 32 + 320 * p + below(&mut rng, 320);
        let x = nonzero(&mut rng);
        trap(format!("t1_{p}"), at, x);
    }

    assert_eq!(out.len(), CLASSES.iter().map(|(_, n)| n).sum::<usize>());
    out
}

/// The scored workload, 512 cases (`ChaCha20Rng::seed_from_u64(seed ^
/// 0x42454e4348)`): 8 keys; for i in 0..384 a 32-byte message and a rnd,
/// signed hedged by key i mod 8 (valid); then for i in 0..128 a twin of
/// valid case i with one bit flipped in region `below(13)` (invalid).
pub fn workload(seed: u64) -> Vec<MlDsaCase> {
    let mut rng = ChaCha20Rng::seed_from_u64(seed ^ WORKLOAD_SALT);
    let keys: Vec<Key> = (0..WORKLOAD_KEYS)
        .map(|_| Key::generate(&mut rng))
        .collect();
    let mut out: Vec<MlDsaCase> = (0..WORKLOAD_VALID)
        .map(|i| {
            let msg = drawn(&mut rng, 32);
            let rnd: [u8; 32] = drawn_array(&mut rng);
            let key = &keys[i % WORKLOAD_KEYS];
            MlDsaCase::valid(
                "workload",
                "len=32",
                &key.pk,
                &msg,
                &key.sign_hedged(&msg, &rnd),
            )
        })
        .collect();
    for i in 0..WORKLOAD_INVALID {
        let r = below(&mut rng, 13);
        let t = twin(&mut rng, "workload", &out[i].clone(), r);
        out.push(t);
    }
    out
}

/// The slope measurement (`seed ^ WORKLOAD_SALT ^ 1`): one key, 16 valid
/// signatures of 32-byte messages, then 16 of 4,128-byte messages.
pub fn slope_cases(seed: u64) -> Vec<MlDsaCase> {
    let mut rng = ChaCha20Rng::seed_from_u64(seed ^ WORKLOAD_SALT ^ 1);
    let key = Key::generate(&mut rng);
    [SLOPE_SHORT, SLOPE_LONG]
        .iter()
        .flat_map(|&len| std::iter::repeat_n(len, SLOPE_CASES))
        .map(|len| {
            let msg = drawn(&mut rng, len);
            let rnd: [u8; 32] = drawn_array(&mut rng);
            MlDsaCase::valid(
                "slope",
                format!("len={len}"),
                &key.pk,
                &msg,
                &key.sign_hedged(&msg, &rnd),
            )
        })
        .collect()
}
