//! The mldsa44-verify cases: what `verify` checks, what `bench` measures, and
//! the differential set two implementations must agree on.
//!
//! **The contract** ([`CONTRACT`]): `mldsa44_verify(pk[1312], msg[32],
//! sig[2420])` returns 1 for a valid FIPS 204 ML-DSA-44 signature of the
//! 32-byte msg under pk (pure mode, empty context: M′ = 0x00 ‖ 0x00 ‖ msg;
//! pk = ρ ‖ t1; sig = c̃ ‖ z ‖ h) and 0 for anything else: a changed bit
//! anywhere, another key, another message, a signature made in another mode,
//! with a context or over another M′ or μ, a z over the norm bound, a hint
//! encoded other than FIPS 204 allows, a c̃ that only agrees in a prefix. All
//! three lengths are fixed by the interface (the Haskell wrapper checks
//! them), so there is no shape class and no length class: every message is
//! 32 bytes.
//!
//! The generator is plutus-ml-dsa-44's (`mldsa.rs`, `mldsa/fips.rs`, byte
//! copies, plus `sign_mu` and `search_z_band`): every case is a function of
//! the seed, one ChaCha20 stream drawn in a fixed order, and is checked
//! against the RustCrypto `ml-dsa` crate when it is made (a case the crate
//! does not answer as expected panics). At run time the frozen reference C
//! must give every expected answer too: two oracles on every run.
//!
//! **The order of draws** (verify, `ChaCha20Rng::seed_from_u64(seed ^
//! 0x5645_5249_4659)`):
//! 1. `official`: no draws (the fifteen Wycheproof vectors);
//! 2. `salted`: four keys (`Key::generate`), then for i in 0..16: the
//!    32-byte message, and for a hedged i (i / 4 odd) its 32-byte rnd;
//! 3. `edge`: `search_edge` for ZMax, ZMin, HintHeaviest, HintLightest,
//!    DecomposeWrap, in that order;
//! 4. `foreign`: no draws;
//! 5. `norm`: `search_norm` for ExactPos, ExactNeg, FarPos, FarNeg;
//! 6. `hint`: the five mauls of the base draw nothing; then
//!    `search_count_over_omega_base`;
//! 7. `ctilde`: `grind_ctilde_prefix` for 1 byte, then for 2;
//! 8. `mutation`: per twin i: the region (`below(13)`, i ≥ 13 only), the
//!    byte in it, the bit; then for each message flip the byte (when drawn)
//!    and the bit, in [`MSG_FLIPS`]' order;
//! 9. `trap`: the masks of ρ bytes and t1 bytes.
//!
//! The twins of `mutation` alter [`twin_sources`] (the seed's own stream).
//! The differential set's draws are listed at [`differential`].

use crate::mldsa::fips::{self, EdgeKind, NormShape};
use crate::mldsa::{
    self, grind_ctilde_prefix, maul_hint, sig_off, vectors, HintMaul, Key, MSG_LEN, OMEGA,
};
use ckit::runner::Input;
use rand_chacha::ChaCha20Rng;
use rand_core::{RngCore, SeedableRng};
use std::ops::Range;

pub const CONTRACT: &str = "mldsa44_verify returns 1 for a valid ML-DSA-44 signature (FIPS 204, \
pure, empty context: M' = 00 00 msg) of the 32-byte msg under the 1,312-byte pk, and 0 for \
anything else";

/// The verify classes, in order, with their counts (102 cases).
pub const CLASSES: [(&str, usize); 9] = [
    ("official", 15),
    ("salted", 16),
    ("edge", 5),
    ("foreign", 9),
    ("norm", 4),
    ("hint", 6),
    ("ctilde", 2),
    ("mutation", 38),
    ("trap", 7),
];

/// The message bit flips of `mutation`, on `salted[0]`'s message, as (name,
/// bytes the flipped byte is drawn from). μ = H(tr ‖ 00 ‖ 00 ‖ msg) absorbs
/// the message from byte 66, so the Keccak lanes (8 bytes each) it touches
/// hold msg[0..6], [6..14], [14..22], [22..30] and [30..32]: one flip in each
/// lane, the first and last byte at the ends, and one anywhere.
pub const MSG_FLIPS: [(&str, Range<usize>); 6] = [
    ("msg_first", 0..1),
    ("msg_lane9", 6..14),
    ("msg_lane10", 14..22),
    ("msg_lane11", 22..30),
    ("msg_last", 31..32),
    ("msg", 0..32),
];

/// The scored workload: signatures of 32-byte messages (a transaction
/// hash's size), every case under its own key, a quarter of them, at
/// positions drawn from the seed, one-bit-flipped twins of valid signatures
/// that are not themselves in the workload. No input repeats, so nothing a
/// verify remembers from one call can answer another, and a case's position
/// says nothing about its answer.
pub const WORKLOAD_CASES: usize = 1024;
pub const WORKLOAD_INVALID: usize = WORKLOAD_CASES / 4;
pub const WORKLOAD_VALID: usize = WORKLOAD_CASES - WORKLOAD_INVALID;

/// The differential classes, in order, with their counts (10,031 cases).
pub const DIFFERENTIAL: [(&str, usize); 10] = [
    ("official", 15),
    ("valid", DIFF_SIGS),
    ("sig_flip", DIFF_SIGS * DIFF_SIG_FLIPS),
    ("pk_flip", DIFF_SIGS),
    ("msg_flip", DIFF_SIGS),
    ("hint", DIFF_SIGS),
    ("foreign", DIFF_FOREIGN * FOREIGN_KINDS),
    ("norm", DIFF_NORM * 3),
    ("edge", DIFF_EDGE),
    ("ctilde", DIFF_CTILDE),
];
pub const DIFF_KEYS: usize = 8;
pub const DIFF_SIGS: usize = 1024;
pub const DIFF_SIG_FLIPS: usize = 5;
const DIFF_FOREIGN: usize = 32;
const FOREIGN_KINDS: usize = 9;
const DIFF_NORM: usize = 128;
const DIFF_EDGE: usize = 64;
const DIFF_CTILDE: usize = 64;

const VERIFY_SALT: u64 = 0x5645_5249_4659; // "VERIFY"
const WORKLOAD_SALT: u64 = 0x0042_454e_4348; // "BENCH"
const DIFFERENTIAL_SALT: u64 = 0x4449_4646_4552; // "DIFFER"
const TWIN_CASES: usize = 32;
/// γ1 − β: the smallest ‖z‖∞ the norm check rejects.
const ZB: i64 = fips::GAMMA1 - fips::BETA;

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
    /// answer as `expect` says, or of the wrong lengths, is a bug in the
    /// generator, and panics.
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
            (pk.len(), msg.len(), sig.len()),
            (mldsa::PK_LEN, MSG_LEN, mldsa::SIG_LEN),
            "{class} {what}: lengths"
        );
        assert_eq!(
            mldsa::verify(pk, msg, sig),
            expect,
            "{class} {what}: the crate disagrees"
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
pub fn regions(sig: &[u8]) -> Vec<(String, Range<usize>)> {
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

/// The 5 regions of a public key, as (name, byte range): `rho` (32 B), then
/// `t1_0`…`t1_3` (320 B each).
pub fn pk_regions() -> Vec<(String, Range<usize>)> {
    let mut r = vec![("rho".to_string(), 0..32)];
    r.extend((0..4).map(|p| (format!("t1_{p}"), 32 + 320 * p..32 + 320 * (p + 1))));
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
/// one key; for i in 0..32 a 32-byte message and a rnd; hedged.
pub fn twin_sources(seed: u64) -> Vec<MlDsaCase> {
    let mut rng = ChaCha20Rng::seed_from_u64(seed);
    let key = Key::generate(&mut rng);
    (0..TWIN_CASES)
        .map(|_| {
            let msg = drawn(&mut rng, MSG_LEN);
            let rnd: [u8; 32] = drawn_array(&mut rng);
            MlDsaCase::valid(
                "twin",
                "hedged",
                &key.pk,
                &msg,
                &key.sign_hedged(&msg, &rnd),
            )
        })
        .collect()
}

/// The `foreign` signatures of `msg` under `key`, in order: `context` (pure,
/// context `ctx`), `prehash` (HashML-DSA, SHA-512), `internal` (M′ = msg),
/// `m_prime_00` (M′ = 00 ‖ msg), `m_prime_after` (M′ = msg ‖ 00 ‖ 00),
/// `tr_32` (μ over the first 32 bytes of tr, as a Dilithium round-3 port
/// might), `mu_no_tr` (μ = H(00 ‖ 00 ‖ msg)), `mu_32` (c̃ hashed over the
/// first 32 bytes of μ). Each is valid for a verifier that builds M′ or μ
/// that way, and invalid under the contract.
fn foreign_sigs(key: &Key, msg: &[u8], ctx: &[u8]) -> Vec<(&'static str, Vec<u8>)> {
    let tr = &key.fips().tr;
    let mu = fips::mu_of(tr, &[&[0, 0], msg]);
    vec![
        ("context", key.sign_ctx(msg, ctx)),
        ("prehash", key.sign_prehash_sha512(msg)),
        ("internal", key.sign_internal(&[msg])),
        ("m_prime_00", key.sign_internal(&[&[0], msg])),
        ("m_prime_after", key.sign_internal(&[msg, &[0, 0]])),
        (
            "tr_32",
            key.sign_mu(&fips::mu_of(&tr[..32], &[&[0, 0], msg])),
        ),
        (
            "mu_no_tr",
            key.sign_mu(&fips::shake256(&[&[0, 0], msg], 64)),
        ),
        ("mu_32", key.sign_mu(&mu[..32])),
    ]
}

/// The verify cases, 102, in the classes' order (module doc).
pub fn verify_cases(seed: u64) -> Vec<MlDsaCase> {
    let mut rng = ChaCha20Rng::seed_from_u64(seed ^ VERIFY_SALT);
    let mut out: Vec<MlDsaCase> = Vec::with_capacity(102);

    // 1. official
    for v in vectors() {
        out.push(official_case(&v));
    }

    // 2. salted
    let keys: Vec<Key> = (0..4).map(|_| Key::generate(&mut rng)).collect();
    let key0 = &keys[0];
    let salted_at = out.len();
    for i in 0..16 {
        let msg = drawn(&mut rng, MSG_LEN);
        let key = &keys[i % 4];
        let (sig, mode) = if (i / 4) % 2 == 1 {
            let rnd: [u8; 32] = drawn_array(&mut rng);
            (key.sign_hedged(&msg, &rnd), "hedged")
        } else {
            (key.sign(&msg), "deterministic")
        };
        out.push(MlDsaCase::valid(
            "salted",
            format!("key{} {mode}", i % 4),
            &key.pk,
            &msg,
            &sig,
        ));
    }
    let salted: Vec<MlDsaCase> = out[salted_at..].to_vec();
    let (s0, s1) = (&salted[0], &salted[1]);

    // 3. edge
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

    // 4. foreign
    for (what, sig) in foreign_sigs(key0, &s0.msg, &[0x01]) {
        out.push(MlDsaCase::invalid("foreign", what, &s0.pk, &s0.msg, &sig));
    }
    out.push(MlDsaCase::invalid(
        "foreign",
        "wrong_key",
        &s0.pk,
        &s1.msg,
        &s1.sig,
    ));

    // 5. norm
    for (what, shape) in [
        ("exact_pos", NormShape::ExactPos),
        ("exact_neg", NormShape::ExactNeg),
        ("far_pos", NormShape::FarPos),
        ("far_neg", NormShape::FarNeg),
    ] {
        let (msg, sig) = key0.fips().search_norm(shape, &mut rng);
        out.push(MlDsaCase::invalid("norm", what, &key0.pk, &msg, &sig));
    }

    // 6. hint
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

    // 7. ctilde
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

    // 8. mutation
    for (i, w) in twin_sources(seed).iter().enumerate() {
        let r = if i < 13 { i } else { below(&mut rng, 13) };
        out.push(twin(&mut rng, "mutation", w, r));
    }
    for (what, range) in MSG_FLIPS {
        let at = if range.len() == 1 {
            range.start
        } else {
            range.start + below(&mut rng, range.len())
        };
        let mask = bit(&mut rng);
        out.push(MlDsaCase::invalid(
            "mutation",
            format!("{what} byte {at} ^ 0x{mask:02x}"),
            &s0.pk,
            &xored(&s0.msg, at, mask),
            &s0.sig,
        ));
    }

    // 9. trap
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

fn official_case(v: &mldsa::Vector) -> MlDsaCase {
    MlDsaCase::new(
        "official",
        format!("{}: {}", v.name, v.comment),
        &v.pk,
        &v.msg,
        &v.sig,
        v.valid,
    )
}

/// The scored workload, [`WORKLOAD_CASES`] cases (`ChaCha20Rng::seed_from_u64(seed ^
/// 0x42454e4348)` draws one 32-byte sub-seed per case, in order, then the
/// twins' positions: a Fisher-Yates shuffle of the indices, j = `below(i +
/// 1)` for i from the last down to 1, whose first [`WORKLOAD_INVALID`] are
/// the twins. Case i is then made from `ChaCha20Rng::from_seed(sub-seed i)`
/// alone, so the cases are generated in parallel): a fresh key, a 32-byte
/// message and a rnd, signed hedged (valid); at a twin's position, a twin of
/// that signature instead, one bit flipped in region `below(13)` (invalid).
pub fn workload(seed: u64) -> Vec<MlDsaCase> {
    workload_pairs(seed)
        .into_iter()
        .map(|(v, t)| t.unwrap_or(v))
        .collect()
}

/// [`workload`] with each case's valid signature: (that signature, its twin
/// when the case is one).
pub fn workload_pairs(seed: u64) -> Vec<(MlDsaCase, Option<MlDsaCase>)> {
    let mut rng = ChaCha20Rng::seed_from_u64(seed ^ WORKLOAD_SALT);
    let seeds: Vec<[u8; 32]> = (0..WORKLOAD_CASES).map(|_| drawn_array(&mut rng)).collect();
    let mut order: Vec<usize> = (0..WORKLOAD_CASES).collect();
    for i in (1..WORKLOAD_CASES).rev() {
        let j = below(&mut rng, i + 1);
        order.swap(i, j);
    }
    let mut is_twin = vec![false; WORKLOAD_CASES];
    for &i in &order[..WORKLOAD_INVALID] {
        is_twin[i] = true;
    }
    let is_twin = &is_twin;
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let chunk = WORKLOAD_CASES.div_ceil(threads);
    std::thread::scope(|s| {
        let parts: Vec<_> = seeds
            .chunks(chunk)
            .enumerate()
            .map(|(c, part)| {
                s.spawn(move || {
                    part.iter()
                        .enumerate()
                        .map(|(k, sub)| workload_case(*sub, is_twin[c * chunk + k]))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        parts
            .into_iter()
            .flat_map(|h| h.join().expect("a workload thread panicked"))
            .collect()
    })
}

fn workload_case(sub: [u8; 32], is_twin: bool) -> (MlDsaCase, Option<MlDsaCase>) {
    let mut rng = ChaCha20Rng::from_seed(sub);
    let key = Key::generate(&mut rng);
    let msg = drawn(&mut rng, MSG_LEN);
    let rnd: [u8; 32] = drawn_array(&mut rng);
    let valid = MlDsaCase::valid(
        "workload",
        "len=32",
        &key.pk,
        &msg,
        &key.sign_hedged(&msg, &rnd),
    );
    let twin = is_twin.then(|| {
        let r = below(&mut rng, 13);
        twin(&mut rng, "workload", &valid, r)
    });
    (valid, twin)
}

/// The hint malformations of the differential set, applied to valid
/// signatures in turn: the five of [`HintMaul`] that need no searched base,
/// then `count_backwards` (count p set one below count p−1, the check
/// HintBitUnpack's `y[ω+i] < Index` makes) and `count_over_omega` (count p set
/// to 81..=255).
const DIFF_HINTS: [&str; 7] = [
    "unordered_first",
    "unordered_last",
    "repeat",
    "tail_first",
    "tail_last",
    "count_backwards",
    "count_over_omega",
];

/// Hint malformation `kind` (an index into [`DIFF_HINTS`]) of `sig`, or None
/// when the signature has no room for it (`count_over_omega` always has).
/// Draws only for the two count kinds.
fn hint_malformed(sig: &[u8], kind: usize, rng: &mut ChaCha20Rng) -> Option<Vec<u8>> {
    let c = hint_counts(sig);
    let w = c[3];
    let pw: [usize; 4] = std::array::from_fn(|i| c[i] - if i == 0 { 0 } else { c[i - 1] });
    let cnt = sig_off::H + OMEGA;
    let maul = |k| Some(maul_hint(sig, k));
    match kind {
        0 | 1 if pw.iter().any(|&n| n >= 2) => maul(if kind == 0 {
            HintMaul::UnorderedA
        } else {
            HintMaul::UnorderedB
        }),
        2 if (1..OMEGA).contains(&w) => maul(HintMaul::Repeat),
        3 if w < OMEGA => maul(HintMaul::TailA),
        4 if w < OMEGA - 1 => maul(HintMaul::TailB),
        5 => {
            let ps: Vec<usize> = (1..4).filter(|&p| c[p - 1] > 0).collect();
            if ps.is_empty() {
                return None;
            }
            let p = ps[below(rng, ps.len())];
            let mut s = sig.to_vec();
            s[cnt + p] = (c[p - 1] - 1) as u8;
            Some(s)
        }
        6 => {
            let p = below(rng, 4);
            let mut s = sig.to_vec();
            s[cnt + p] = (OMEGA + 1 + below(rng, 255 - OMEGA)) as u8;
            Some(s)
        }
        _ => None,
    }
}

/// The differential set, 10,031 cases (counts in [`DIFFERENTIAL`]), for a
/// native check that two implementations (or two paths of one) give the same
/// answer on every case, and the expected one. Draws
/// (`ChaCha20Rng::seed_from_u64(seed ^ 0x444946464552)`), in order:
/// 1. `official`: none (the fifteen vectors);
/// 2. `valid`: 8 keys; for j in 0..1,024 a 32-byte message and, for odd j, a
///    rnd (hedged; deterministic for even j), signed by key j mod 8;
/// 3. `sig_flip`: for each valid j, 5 twins, in regions (5j + t) mod 13 for t
///    in 0..5 (every region of [`regions`] about 394 times): the byte, the bit;
/// 4. `pk_flip`: for each valid j, one bit of the key in region j mod 5 of
///    [`pk_regions`] (ρ, t1_0…t1_3): the byte, the bit;
/// 5. `msg_flip`: for each valid j, one bit of message byte j mod 32: the bit;
/// 6. `hint`: for each valid j, malformation j mod 7 of `DIFF_HINTS` (the
///    next one that fits when it does not, ending at `count_over_omega`);
/// 7. `foreign`: for i in 0..32 a message and a context (1 + `below(8)`
///    bytes), key i mod 8: the 8 signatures of `foreign_sigs`, then
///    `wrong_key` (valid j = i under key (i + 1) mod 8);
/// 8. `norm`: for i in 0..128, key i mod 8, `search_z_band` for ‖z‖∞ in
///    γ1−β−16..=γ1−β−1 (valid), γ1−β..=γ1−β+15 (invalid) and γ1−8..=γ1
///    (invalid);
/// 9. `edge`: for i in 0..64, `search_edge(DecomposeWrap)` with key i mod 8;
/// 10. `ctilde`: for i in 0..64, `grind_ctilde_prefix` for 1 byte, key i mod 8.
pub fn differential(seed: u64) -> Vec<MlDsaCase> {
    let mut rng = ChaCha20Rng::seed_from_u64(seed ^ DIFFERENTIAL_SALT);
    let total: usize = DIFFERENTIAL.iter().map(|(_, n)| n).sum();
    let mut out: Vec<MlDsaCase> = Vec::with_capacity(total);

    // 1. official
    for v in vectors() {
        out.push(official_case(&v));
    }

    // 2. valid
    let keys: Vec<Key> = (0..DIFF_KEYS).map(|_| Key::generate(&mut rng)).collect();
    let valid_at = out.len();
    for j in 0..DIFF_SIGS {
        let msg = drawn(&mut rng, MSG_LEN);
        let key = &keys[j % DIFF_KEYS];
        let (sig, mode) = if j % 2 == 1 {
            let rnd: [u8; 32] = drawn_array(&mut rng);
            (key.sign_hedged(&msg, &rnd), "hedged")
        } else {
            (key.sign(&msg), "deterministic")
        };
        out.push(MlDsaCase::valid(
            "valid",
            format!("key{} {mode}", j % DIFF_KEYS),
            &key.pk,
            &msg,
            &sig,
        ));
    }
    let valid: Vec<MlDsaCase> = out[valid_at..].to_vec();

    // 3. sig_flip
    for (j, w) in valid.iter().enumerate() {
        for t in 0..DIFF_SIG_FLIPS {
            let mut c = twin(&mut rng, "sig_flip", w, (DIFF_SIG_FLIPS * j + t) % 13);
            c.what = format!("valid[{j}] {}", c.what);
            out.push(c);
        }
    }

    // 4. pk_flip
    let pkr = pk_regions();
    for (j, w) in valid.iter().enumerate() {
        let (name, range) = &pkr[j % pkr.len()];
        let at = range.start + below(&mut rng, range.len());
        let mask = bit(&mut rng);
        out.push(MlDsaCase::invalid(
            "pk_flip",
            format!("valid[{j}] {name} byte {at} ^ 0x{mask:02x}"),
            &xored(&w.pk, at, mask),
            &w.msg,
            &w.sig,
        ));
    }

    // 5. msg_flip
    for (j, w) in valid.iter().enumerate() {
        let at = j % MSG_LEN;
        let mask = bit(&mut rng);
        out.push(MlDsaCase::invalid(
            "msg_flip",
            format!("valid[{j}] msg byte {at} ^ 0x{mask:02x}"),
            &w.pk,
            &xored(&w.msg, at, mask),
            &w.sig,
        ));
    }

    // 6. hint
    for (j, w) in valid.iter().enumerate() {
        let (kind, sig) = (j % DIFF_HINTS.len()..DIFF_HINTS.len())
            .find_map(|k| hint_malformed(&w.sig, k, &mut rng).map(|s| (k, s)))
            .expect("count_over_omega always fits");
        out.push(MlDsaCase::invalid(
            "hint",
            format!("valid[{j}] {}", DIFF_HINTS[kind]),
            &w.pk,
            &w.msg,
            &sig,
        ));
    }

    // 7. foreign
    for i in 0..DIFF_FOREIGN {
        let msg = drawn(&mut rng, MSG_LEN);
        let ctx_len = 1 + below(&mut rng, 8);
        let ctx = drawn(&mut rng, ctx_len);
        let key = &keys[i % DIFF_KEYS];
        for (what, sig) in foreign_sigs(key, &msg, &ctx) {
            out.push(MlDsaCase::invalid(
                "foreign",
                format!("key{} {what}", i % DIFF_KEYS),
                &key.pk,
                &msg,
                &sig,
            ));
        }
        let w = &valid[i];
        let other = &keys[(i + 1) % DIFF_KEYS];
        out.push(MlDsaCase::invalid(
            "foreign",
            format!("valid[{i}] under key{} wrong_key", (i + 1) % DIFF_KEYS),
            &other.pk,
            &w.msg,
            &w.sig,
        ));
    }

    // 8. norm
    for i in 0..DIFF_NORM {
        let key = &keys[i % DIFF_KEYS];
        for (what, lo, hi, z_check) in [
            ("near", ZB - 16, ZB - 1, true),
            ("over", ZB, ZB + 15, false),
            ("far", fips::GAMMA1 - 8, fips::GAMMA1, false),
        ] {
            let (msg, sig) = key.fips().search_z_band(lo, hi, z_check, &mut rng);
            out.push(MlDsaCase::new(
                "norm",
                format!("key{} {what}", i % DIFF_KEYS),
                &key.pk,
                &msg,
                &sig,
                z_check,
            ));
        }
    }

    // 9. edge
    for i in 0..DIFF_EDGE {
        let key = &keys[i % DIFF_KEYS];
        let (msg, sig) = key.fips().search_edge(EdgeKind::DecomposeWrap, &mut rng);
        out.push(MlDsaCase::valid(
            "edge",
            format!("key{} decompose_wrap", i % DIFF_KEYS),
            &key.pk,
            &msg,
            &sig,
        ));
    }

    // 10. ctilde
    for i in 0..DIFF_CTILDE {
        let key = &keys[i % DIFF_KEYS];
        let (msg, sig) = grind_ctilde_prefix(key, 1, &mut rng);
        out.push(MlDsaCase::invalid(
            "ctilde",
            format!("key{} prefix1", i % DIFF_KEYS),
            &key.pk,
            &msg,
            &sig,
        ));
    }

    assert_eq!(out.len(), total);
    out
}
