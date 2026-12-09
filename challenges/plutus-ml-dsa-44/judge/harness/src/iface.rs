//! The plutus-ml-dsa-44 interface.
//!
//! **The contract** ([`CONTRACT`]). A program takes three Data byte
//! strings, a public key, a message and a signature, and returns a V3
//! `bool` constant.
//! - A valid FIPS 204 ML-DSA-44 signature of the message under the
//!   1,312-byte key (ρ ‖ t1), in pure mode with an empty context
//!   (M′ = 0x00 ‖ 0x00 ‖ msg), a 2,420-byte signature (c̃ ‖ z ‖ h): `True`.
//! - Anything else of the right lengths (a changed bit anywhere, another
//!   key, another message, a signature made in another mode or with a
//!   context, a z over the norm bound, a hint encoded other than FIPS 204
//!   allows, a c̃ that only agrees in a prefix): `False`.
//! - A key that is not 1,312 bytes or a signature that is not 2,420 bytes:
//!   `False` or an evaluation error (the `shape` class).
//!
//! Every case is a function of the seed: one ChaCha20 stream drawn in a
//! fixed order (see [`verify_mldsa_cases`]; drawing in another order changes
//! the cases), plus the workload's own stream ([`workload_mldsa_cases`]),
//! whose signatures the mutation twins alter. Every case is checked against
//! the `ml-dsa` crate's verifier when it is made (a case the crate does not
//! answer as expected panics), and the tests check every expectation
//! against the FIPS 204 module (`mldsa::fips`) and the independent Python
//! reference (`crosscheck/mldsa_ref.py`). `ml-dsa` only builds cases: a
//! candidate's verdict is its result compared with the case's expected
//! value.
//!
//! **The order of draws** (verify, from
//! `ChaCha20Rng::seed_from_u64(seed ^ 0x5645_5249_4659)`):
//! 1. `official`: no draws (the five vectors);
//! 2. `salted`: four keys (`Key::generate`), then for i in 0..16: the
//!    message length (`next_u32() % 1025`, odd i only), the message, and for
//!    a hedged i its 32-byte rnd;
//! 3. `length`: the messages of 0, 1 and 4,096 bytes;
//! 4. `edge`: `search_edge` for ZMax, ZMin, HintHeaviest, HintLightest,
//!    DecomposeWrap, in that order (each draws its message, then its rnds);
//! 5. `shape`, `foreign`: no draws;
//! 6. `norm`: `search_norm` for ExactPos, ExactNeg, FarPos, FarNeg;
//! 7. `hint`: the five mauls of the base draw nothing; then
//!    `search_count_over_omega_base`;
//! 8. `ctilde`: `grind_ctilde_prefix` for 1 byte, then for 2;
//! 9. `mutation`: per twin i: the region (`below(13)`, i ≥ 13 only), the
//!    byte in it, the bit; then the message flips: the bit of byte 0; the
//!    byte, then its bit; the bit of the last byte;
//! 10. `trap`: the mask of ρ byte 0, of ρ byte 31; the random ρ byte, then
//!     its mask; per t1 polynomial, its byte, then its mask.

use crate::mldsa::fips::{EdgeKind, NormShape};
use crate::mldsa::{
    self, grind_ctilde_prefix, maul_hint, sig_off, vectors, HintMaul, Key, OMEGA, PK_LEN, SIG_LEN,
};
use crate::{Case, Expect, WrapperCase};
use pallas_primitives::conway::PlutusData;
use rand_chacha::ChaCha20Rng;
use rand_core::{RngCore, SeedableRng};
use std::time::Duration;
use uplc_kit::context::{
    out_ref_data, serialise_data, tx_out_data, Address, Credential, OutDatum, OutRef, SpendContext,
    TxOut,
};
use uplc_kit::data;
use uplc_kit::watchdog::TimeLimits;

/// The wall-clock limits of `verify` and `bench`: 90 s per case, and in
/// total 120 s + 9 s per case (`uplc_kit::watchdog`), for `verify`'s run and
/// for each of `bench`'s phases (reference, candidate, then the wrapper's).
///
/// For plutus-ml-dsa-44: verify (94 cases) has 120 + 94 x 9 = 966 s, each
/// bench scoring phase (32 cases) 120 + 32 x 9 = 408 s, and the wrapper's
/// phase (4 cases) 156 s: 966 s for verify and 972 s for bench. The binding
/// limit is the 45-minute Submission score job (Accept's score job has 75
/// minutes; worst case about 1,938 s of limits plus the build), not `cb`'s hour.
///
/// Measured on the maker's laptop (Apple M2, the release binaries `setup.sh`
/// builds), the baseline as the candidate. A valid case takes t = 3.16 s on
/// an idle machine. The evaluation cap is 100 x a transaction's (1e12 steps,
/// 1.65e9 memory). Per case, the largest over the 94 verify cases of seed 1
/// is 5.255e11 steps (52.6% of the cap) and 1.579e9 memory (95.7%, the
/// `official.0` case: acvp2, an 8,192-byte message, expected `False`, the
/// same for every seed). The seed-dependent maxima are lower: `length.2` at
/// most 90.7% (memory 1.4844e9 to 1.4976e9 over seeds 1 to 21), `edge` at
/// most 85.4% (1.3848e9 to 1.4083e9 over seeds 2 to 16); `official.1`, a
/// 6,142-byte message, is 93.25%. Over the 32 workload cases of seeds 1 and
/// 1000 it is 4.69e11 steps (46.9%) and 1.428e9 memory (86.5%), the mean
/// 1.402e9 (85%). Memory binds for the baseline, so a correct program of its
/// kind at the cap takes t_cap = 3.16 x 1.65 / 1.402 = 3.72 s a case (3.75 s;
/// `tests/time_limits.rs`
/// pins it). That scaling assumes a candidate spends its budget the way the
/// baseline does: scaling by cpu instead gives 6.8 s a case, which the
/// 45-minute job cannot accommodate, so a correct candidate that uses mostly
/// cpu near the cpu cap is not covered. The loops that run to the cap (`tests/time_limits.rs`) take at
/// most 1.2 s: verification work is the slow kind. The exception is a loop
/// consing onto a list, which uplc copies on every cons, so n conses take
/// n^2 time: 17.5 s at a tenth of the cap, about 29 minutes at the cap. Only
/// the per-case limit stops it, and a verifier that conses a million-element
/// list is not an honest one.
///
/// The rule: the total is at least 2.5 x (cases x t_cap) on this laptop, a
/// 2-vCPU GitHub runner being taken as 2 x slower with the rest as slack:
/// verify 2.5 x 94 x 3.75 = 881 s <= 966 s, a bench phase 2.5 x 32 x 3.75
/// = 300 s <= 408 s, and the per-case limit is at least 3 x t_cap and is 90 s.
/// On a runner a run of 94 cases at the cap takes about 2 x 94 x 3.75 = 705 s
/// (73% of 966 s), 32 about 240 s (59% of 408 s). A correct program near the
/// cap gets a verdict, not a time-limit kill.
///
/// Runs of the baseline: `verifier/run` with CB_SEED=1 took 319.7 s of wall
/// time, `bench/run` with CB_SEED=1000 461.7 s (368 s of cpu), both while
/// other jobs kept the laptop's load average near 10 (an idle machine: about
/// 300 s for 94 verify cases and 3.16 s x 68 evaluations for bench).
pub const TIME_LIMITS: TimeLimits = TimeLimits {
    case: Duration::from_secs(90),
    base: Duration::from_secs(120),
    per_case: Duration::from_secs(9),
};

/// The contract in one sentence (see the module doc), for messages and the
/// docs.
pub const CONTRACT: &str = "a valid ML-DSA-44 signature (FIPS 204, pure, empty context: \
M' = 00 00 msg) of msg under the 1,312-byte pk returns True; anything else of the right lengths \
returns False; a pk that is not 1,312 bytes or a sig that is not 2,420 bytes returns False or \
fails with an evaluation error";

/// The verify classes, in order, with their counts (94 cases).
pub const CLASSES: [(&str, usize); 11] = [
    ("official", 5),
    ("salted", 16),
    ("length", 3),
    ("edge", 5),
    ("shape", 6),
    ("foreign", 4),
    ("norm", 4),
    ("hint", 6),
    ("ctilde", 2),
    ("mutation", 36),
    ("trap", 7),
];

/// The workload's one class.
pub const WORKLOAD_CLASS: &str = "workload";

/// The number of workload cases (the spike's `gen <seed> 32`).
pub const WORKLOAD_CASES: usize = 32;

/// The number of wrapper cases ([`wrapper_cases`]).
pub const WRAPPER_CASES: usize = 4;

/// Mixed into the seed of the verify cases ("VERIFY").
const VERIFY_SALT: u64 = 0x5645_5249_4659;

/// One case as byte strings: what `verify_cases`/`workload` turn into Data
/// arguments, and what the `cases` binary prints. `what` names the case
/// inside its class (`len=603 hedged`, `z_max`, `repeat poly0`,
/// `z2 byte 1201 ^ 0x10`) for messages only.
#[derive(Debug, Clone, PartialEq)]
pub struct MlDsaCase {
    pub class: &'static str,
    pub what: String,
    pub pk: Vec<u8>,
    pub msg: Vec<u8>,
    pub sig: Vec<u8>,
    pub expect: Expect,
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
        expect: Expect,
    ) -> Self {
        let what = what.into();
        let want = match expect {
            Expect::Bool(b) | Expect::BoolOrError(b) => b,
            ref e => panic!("{class} {what}: no ML-DSA case expects {e:?}"),
        };
        assert_eq!(
            mldsa::verify(pk, msg, sig),
            want,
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

    /// A case expecting `True`.
    fn valid(
        class: &'static str,
        what: impl Into<String>,
        pk: &[u8],
        msg: &[u8],
        sig: &[u8],
    ) -> Self {
        MlDsaCase::new(class, what, pk, msg, sig, Expect::Bool(true))
    }

    /// A case expecting `False`.
    fn invalid(
        class: &'static str,
        what: impl Into<String>,
        pk: &[u8],
        msg: &[u8],
        sig: &[u8],
    ) -> Self {
        MlDsaCase::new(class, what, pk, msg, sig, Expect::Bool(false))
    }

    /// The kit case: arguments `[B pk, B msg, B sig]` (Data byte strings).
    pub fn to_case(&self) -> Case {
        let args: Vec<PlutusData> = [&self.pk, &self.msg, &self.sig]
            .into_iter()
            .map(|b| data::bytes(b))
            .collect();
        Case {
            class: self.class,
            args,
            expect: self.expect.clone(),
        }
    }
}

/// `rng.next_u32() % n`.
fn below(rng: &mut ChaCha20Rng, n: usize) -> usize {
    (rng.next_u32() % n as u32) as usize
}

/// A one-bit mask: `1 << (rng.next_u32() % 8)`.
fn bit(rng: &mut ChaCha20Rng) -> u8 {
    1u8 << (rng.next_u32() % 8)
}

/// A non-zero byte: `1 + rng.next_u32() % 255`.
fn nonzero(rng: &mut ChaCha20Rng) -> u8 {
    1 + (rng.next_u32() % 255) as u8
}

/// `len` bytes from `rng.fill_bytes`.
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

/// `b ‖ 0x00`.
fn with_zero(b: &[u8]) -> Vec<u8> {
    [b, &[0x00]].concat()
}

/// `b` with `mask` xored into byte `at`.
fn xored(b: &[u8], at: usize, mask: u8) -> Vec<u8> {
    let mut v = b.to_vec();
    v[at] ^= mask;
    v
}

/// The cumulative hint counts of a signature (its last 4 bytes).
fn hint_counts(sig: &[u8]) -> [usize; 4] {
    std::array::from_fn(|i| sig[sig_off::H + OMEGA + i] as usize)
}

/// The 13 regions of a signature the first 13 mutation twins take in turn,
/// as (name, byte range): `ctilde`; `z0`…`z3` (576 bytes each);
/// `h0.idx`…`h3.idx`, the index bytes of each hint polynomial (the
/// polynomial's count byte, `h{p}.cnt`, if it has no hints, which no honest
/// signature has been seen to have); `h0.cnt`…`h3.cnt`, the count bytes.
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

/// The verify cases as byte strings, 94 in the classes' order. The order of
/// draws is the module doc's; per class:
/// 1. `official`: [`vectors`] in order (acvp2, acvp6, cip0206.v0, v1, v2).
/// 2. `salted[i]`, i in 0..16: key i mod 4 of four fresh keys, a 32-byte
///    message if i is even, else of `next_u32() % 1025` bytes; signed
///    deterministically (`Key::sign`) for i in 0..4 and 8..12, hedged with a
///    drawn rnd (`Key::sign_hedged`) for i in 4..8 and 12..16, so each key
///    has two of each.
/// 3. `length`: key 0, messages of 0, 1 and 4,096 bytes, `Key::sign`.
/// 4. `edge` (True): key 0's `search_edge`: `z_max` (a z coefficient of
///    γ1−β−1), `z_min` (−(γ1−β−1)), `hint_heaviest` (ω ones),
///    `hint_lightest` (lightest of 256 candidates), `decompose_wrap` (a hinted
///    coefficient where Decompose wraps).
/// 5. `shape`, from `salted[0]`: sig[..2419]; sig ‖ 0x00; an empty sig;
///    pk[..1311]; pk ‖ 0x00; an empty pk.
/// 6. `foreign`, `salted[0]`'s key and message: `context` (context 0x01),
///    `prehash` (HashML-DSA with SHA-512), `internal` (Sign_internal over the
///    raw message), `wrong_key` (`salted[1]`'s message and signature, made
///    by key 1).
/// 7. `norm`: key 0's `search_norm`: `exact_pos`, `exact_neg` (‖z‖∞ exactly
///    γ1−β), `far_pos`, `far_neg` (a z within 8 of ±γ1).
/// 8. `hint`, malformed encodings of the same hint vector: from the first
///    salted case whose hint weight is below ω − 1 (`salted[0]` for nearly
///    every seed), `unordered_first`, `unordered_last`, `repeat`,
///    `tail_first`, `tail_last` ([`maul_hint`]); then `count_over_omega`, on
///    a base key 0's `search_count_over_omega_base` finds.
/// 9. `ctilde`: `prefix1`, `prefix2` ([`grind_ctilde_prefix`], key 0).
/// 10. `mutation`: twin i of `workload_mldsa_cases(seed)[i]` (key and
///     message unchanged) with one bit flipped in region i of [`regions`]
///     for i < 13, in region `below(13)` for i in 13..32 (a byte
///     `below(len)` of the region, a bit [`bit`]); then `salted[0]` with a bit
///     of its message's byte 0 flipped (`msg_first`), of a byte `below(32)`
///     (`msg`), of its last byte (`msg_last`); then `msg_extend`, `length[2]`
///     with 0x00 appended to its 4,096-byte message.
/// 11. `trap`, `salted[0]`'s message and signature under a key with one
///     byte xored with [`nonzero`]: ρ byte 0, byte 31, byte `1 + below(30)`;
///     then t1 polynomial p's byte `32 + 320p + below(320)` for p in 0..4.
pub fn verify_mldsa_cases(seed: u64) -> Vec<MlDsaCase> {
    let mut rng = ChaCha20Rng::seed_from_u64(seed ^ VERIFY_SALT);
    let mut out: Vec<MlDsaCase> = Vec::with_capacity(94);

    // 1. official
    for v in vectors() {
        let expect = Expect::Bool(v.valid);
        out.push(MlDsaCase::new(
            "official", v.name, &v.pk, &v.msg, &v.sig, expect,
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
        let what = format!("len={len} {mode}");
        out.push(MlDsaCase::valid("salted", what, &key.pk, &msg, &sig));
    }
    let salted: Vec<MlDsaCase> = out[salted_at..].to_vec();
    let (s0, s1) = (&salted[0], &salted[1]);

    // 3. length
    for len in [0, 1, 4096] {
        let msg = drawn(&mut rng, len);
        let what = format!("len={len}");
        out.push(MlDsaCase::valid(
            "length",
            what,
            &key0.pk,
            &msg,
            &key0.sign(&msg),
        ));
    }
    let long = out[out.len() - 1].clone();

    // 4. edge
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

    // 5. shape
    let shape = |what: &str, pk: &[u8], sig: &[u8]| {
        MlDsaCase::new("shape", what, pk, &s0.msg, sig, Expect::BoolOrError(false))
    };
    out.extend([
        shape("sig_len=2419", &s0.pk, &s0.sig[..SIG_LEN - 1]),
        shape("sig_len=2421", &s0.pk, &with_zero(&s0.sig)),
        shape("sig_len=0", &s0.pk, &[]),
        shape("pk_len=1311", &s0.pk[..PK_LEN - 1], &s0.sig),
        shape("pk_len=1313", &with_zero(&s0.pk), &s0.sig),
        shape("pk_len=0", &[], &s0.sig),
    ]);

    // 6. foreign
    let foreign = [
        ("context", key0.sign_ctx(&s0.msg, &[0x01])),
        ("prehash", key0.sign_prehash_sha512(&s0.msg)),
        ("internal", key0.sign_internal(&[&s0.msg])),
    ];
    for (what, sig) in foreign {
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
        let what = format!("{what} salted[{bi}]");
        out.push(MlDsaCase::invalid("hint", what, &base.pk, &base.msg, &sig));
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
    for (i, w) in workload_mldsa_cases(seed).iter().enumerate() {
        let regions = regions(&w.sig);
        let r = if i < regions.len() {
            i
        } else {
            below(&mut rng, regions.len())
        };
        let (name, range) = &regions[r];
        let at = range.start + below(&mut rng, range.len());
        let mask = bit(&mut rng);
        let what = format!("{name} byte {at} ^ 0x{mask:02x}");
        out.push(MlDsaCase::invalid(
            "mutation",
            what,
            &w.pk,
            &w.msg,
            &xored(&w.sig, at, mask),
        ));
    }
    let mask = bit(&mut rng);
    let what = format!("msg_first byte 0 ^ 0x{mask:02x}");
    out.push(MlDsaCase::invalid(
        "mutation",
        what,
        &s0.pk,
        &xored(&s0.msg, 0, mask),
        &s0.sig,
    ));
    let at = below(&mut rng, s0.msg.len());
    let mask = bit(&mut rng);
    let what = format!("msg byte {at} ^ 0x{mask:02x}");
    out.push(MlDsaCase::invalid(
        "mutation",
        what,
        &s0.pk,
        &xored(&s0.msg, at, mask),
        &s0.sig,
    ));
    let at = s0.msg.len() - 1;
    let mask = bit(&mut rng);
    let what = format!("msg_last byte {at} ^ 0x{mask:02x}");
    out.push(MlDsaCase::invalid(
        "mutation",
        what,
        &s0.pk,
        &xored(&s0.msg, at, mask),
        &s0.sig,
    ));
    out.push(MlDsaCase::invalid(
        "mutation",
        "msg_extend",
        &long.pk,
        &with_zero(&long.msg),
        &long.sig,
    ));

    // 11. trap
    let mut trap = |what: String, at: usize, x: u8| {
        let what = format!("{what} byte {at} ^ 0x{x:02x}");
        out.push(MlDsaCase::invalid(
            "trap",
            what,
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

/// The workload as byte strings: the spike's `gen <seed> 32`, draw for
/// draw. RNG: `ChaCha20Rng::seed_from_u64(seed)`; one key
/// (`Key::generate`); then for case i in 0..32: the message length (32 if i
/// is even, else `next_u32() % 1025`), the message, a 32-byte rnd; signed
/// hedged (`Key::sign_hedged`). Class "workload", each expecting `True`.
pub fn workload_mldsa_cases(seed: u64) -> Vec<MlDsaCase> {
    let mut rng = ChaCha20Rng::seed_from_u64(seed);
    let key = Key::generate(&mut rng);
    (0..WORKLOAD_CASES)
        .map(|i| {
            let len = if i % 2 == 0 {
                32
            } else {
                below(&mut rng, 1025)
            };
            let msg = drawn(&mut rng, len);
            let rnd: [u8; 32] = drawn_array(&mut rng);
            let sig = key.sign_hedged(&msg, &rnd);
            MlDsaCase::valid(WORKLOAD_CLASS, format!("len={len}"), &key.pk, &msg, &sig)
        })
        .collect()
}

/// Class order and counts: official 5, salted 16, length 3, edge 5, shape 6,
/// foreign 4, norm 4, hint 6, ctilde 2, mutation 36, trap 7 (94), args
/// [B pk, B msg, B sig]. RNG: ChaCha20Rng::seed_from_u64(seed ^
/// 0x5645_5249_4659), drawn as [`verify_mldsa_cases`] says.
pub fn verify_cases(seed: u64) -> Vec<Case> {
    verify_mldsa_cases(seed)
        .iter()
        .map(MlDsaCase::to_case)
        .collect()
}

/// [`workload_mldsa_cases`] as cases of class "workload", args [B pk, B msg,
/// B sig], expect Bool(true).
pub fn workload(seed: u64) -> Vec<Case> {
    workload_mldsa_cases(seed)
        .iter()
        .map(MlDsaCase::to_case)
        .collect()
}

/// The wrapper `bench` applies the candidate to, relative to the challenge
/// directory: the stateless lock (`judge/wrapper/wrapper.uplc`, see
/// [`wrapper_cases`]). Missing or unreadable, `bench` still scores and
/// reports `fidelity_wrapper_fee: null` with the reason.
pub const WRAPPER: &str = "judge/wrapper/wrapper.flat.hex";

/// Mixed into the seed of the wrapper cases ("WRAP").
const WRAPPER_SALT: u64 = 0x5752_4150;

/// The lock's ada, in each case's spent input.
const LOCKED_LOVELACE: u64 = 5_000_000;

/// Each case's fee, and so the payee's output (the lock's ada less it).
const SPEND_FEE: u64 = 300_000;

/// What the lock's spender signs, as the wrapper computes it (its step 3):
/// blake2b-256 of `serialiseData (List [ownRef, List outputs])`, where the
/// caller passes `out_ref_data(own_ref)` and each output's `tx_out_data`.
pub fn lock_message(own_ref: &PlutusData, outputs: &[PlutusData]) -> [u8; 32] {
    use blake2::digest::consts::U32;
    use blake2::{Blake2b, Digest as _};
    let signed = data::list(vec![own_ref.clone(), data::list(outputs.to_vec())]);
    Blake2b::<U32>::digest(serialise_data(&signed)).into()
}

/// The spends [`wrapper_cases`] is made of, with the key that signed them.
///
/// RNG: `ChaCha20Rng::seed_from_u64(seed ^ 0x5752_4150)`, then
/// `Key::generate`; then for case k in 0..4, in this order: the transaction
/// id (32 bytes), `own_ref`'s transaction id (32), the lock's script hash
/// (28) and the payee's key hash (28). Each case spends one input, the lock
/// (5 ada, inline datum `B pk`), at `own_ref` index 0, to one output, the
/// payee's 4.7 ada with no datum; fee 0.3 ada; no signatories; the
/// redeemer is `B sig`, `Key::sign` over [`lock_message`].
pub fn lock_spends(seed: u64) -> (Key, Vec<SpendContext>) {
    let mut rng = ChaCha20Rng::seed_from_u64(seed ^ WRAPPER_SALT);
    let key = Key::generate(&mut rng);
    let spends = (0..WRAPPER_CASES)
        .map(|_| {
            let tx_id = drawn_array::<32>(&mut rng);
            let own_ref = OutRef {
                tx_id: drawn_array::<32>(&mut rng),
                index: 0,
            };
            let lock = Address {
                payment: Credential::Script(drawn_array::<28>(&mut rng)),
                stake: None,
            };
            let payee = Address {
                payment: Credential::PubKey(drawn_array::<28>(&mut rng)),
                stake: None,
            };
            let datum = data::bytes(&key.pk);
            let input = TxOut {
                address: lock,
                lovelace: LOCKED_LOVELACE,
                datum: OutDatum::Inline(datum.clone()),
            };
            let outputs = vec![TxOut {
                address: payee,
                lovelace: LOCKED_LOVELACE - SPEND_FEE,
                datum: OutDatum::None,
            }];
            let msg = lock_message(
                &out_ref_data(&own_ref),
                &outputs.iter().map(tx_out_data).collect::<Vec<_>>(),
            );
            let sig = key.sign(&msg);
            SpendContext {
                tx_id,
                inputs: vec![(own_ref.clone(), input)],
                outputs,
                fee: SPEND_FEE,
                signatories: vec![],
                own_ref,
                datum: Some(datum),
                redeemer: data::bytes(&sig),
            }
        })
        .collect();
    (key, spends)
}

/// The mock ScriptContexts `bench` runs `[[wrapper candidate] context]` on
/// (`fidelity_wrapper_fee`, reported, never ranked): four spends of the
/// stateless lock ([`lock_spends`]). The wrapper reads the lock's datum
/// `B pk`, computes the message with [`lock_message`], calls the candidate
/// on `(B pk, B message, redeemer)`, and accepts only if it returns `True`.
pub fn wrapper_cases(seed: u64) -> Vec<WrapperCase> {
    lock_spends(seed)
        .1
        .iter()
        .map(|c| WrapperCase {
            context: c.to_data(),
        })
        .collect()
}
