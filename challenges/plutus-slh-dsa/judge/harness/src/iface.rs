//! The plutus-slh-dsa interface.
//!
//! **The contract** ([`CONTRACT`]). A program takes three Data byte
//! strings, a public key, a message and a signature, and returns a V3
//! `bool` constant.
//! - A valid FIPS 205 SLH-DSA-SHA2-128s signature of the message under the
//!   32-byte key, in pure mode with an empty context (M′ = 0x00 ‖ 0x00 ‖
//!   msg), a 7,856-byte signature: `True`.
//! - Anything else of the right lengths (a changed bit anywhere, another
//!   key, another message, a signature made in another mode or with a
//!   context): `False`.
//! - A key that is not 32 bytes or a signature that is not 7,856 bytes:
//!   `False` or an evaluation error (the `shape` class).
//!
//! Every case is a function of the seed: one ChaCha20 stream drawn in a
//! fixed order (see [`verify_slh_cases`]; drawing in another order changes
//! the cases), plus the workload's own stream for the mutation twins. Every
//! signature a case expects to be valid is verified by `slh-dsa` when it
//! is made (`slh::Key::sign`), and the tests check every expectation
//! against the independent Python reference (`crosscheck/slh_ref.py`).
//! `slh-dsa` only builds cases: a candidate's verdict is its result
//! compared with the case's expected value.

use crate::slh::{self, sig_off, Key, N, PK_LEN, SIG_LEN};
use crate::{Case, Expect, WrapperCase};
use pallas_primitives::conway::PlutusData;
use rand_chacha::ChaCha20Rng;
use rand_core::{RngCore, SeedableRng};
use sha2::{Digest as _, Sha256};
use std::time::Duration;
use uplc_kit::context::{
    out_ref_data, serialise_data, tx_out_data, Address, Credential, OutDatum, OutRef, SpendContext,
    TxOut,
};
use uplc_kit::data;
use uplc_kit::watchdog::TimeLimits;

/// The wall-clock limits of `verify` and `bench`: 90 s per case, and in
/// total 120 s + 4 s per case (`uplc_kit::watchdog`), for `verify`'s run and
/// for each of `bench`'s two phases (reference, then candidate).
///
/// For plutus-slh-dsa: verify (135 cases) has 120 + 135 × 4 = 660 s, each
/// bench phase (64 cases) 120 + 64 × 4 = 376 s, and the wrapper's phase (4
/// cases) 120 + 4 × 4 = 136 s: 660 s for verify and 888 s for bench, both
/// inside `cb`'s hour.
///
/// Measured on the maker's machine (Apple M2, the release binaries
/// `setup.sh` builds), the baseline as the candidate: `verifier/run` with
/// CB_SEED=1 took 39.5 s of wall time (limit 660 s) and `bench/run` with
/// CB_SEED=1000 took 35.0 s (each phase's limit 376 s, the wrapper's 136 s).
/// The heaviest honest program, by scaling: bench evaluates the 64 workload
/// cases twice (reference and candidate, here the same program), so one
/// valid case takes t = 35.0 / 128 = 0.273 s at 44,790,228,271 steps, and a
/// correct program at the evaluation cap (100e9 steps) t_cap = t × 100e9 /
/// 44,790,228,271 = 0.610 s a case: 135 × t_cap = 82.4 s against verify's
/// 660 s, and 64 × t_cap = 39.0 s against a bench phase's 376 s. A correct
/// program near the cap gets a verdict, not a time-limit kill.
pub const TIME_LIMITS: TimeLimits = TimeLimits {
    case: Duration::from_secs(90),
    base: Duration::from_secs(120),
    per_case: Duration::from_secs(4),
};

/// The contract in one sentence (see the module doc), for messages and the
/// docs.
pub const CONTRACT: &str = "a valid SLH-DSA-SHA2-128s signature (FIPS 205, pure, empty context: \
M' = 00 00 msg) of msg under the 32-byte pk returns True; anything else of the right lengths \
returns False; a pk that is not 32 bytes or a sig that is not 7,856 bytes returns False or fails \
with an evaluation error";

/// The verify classes, in order, with their counts (135 cases): the valid
/// classes, then the rejection classes.
pub const CLASSES: [(&str, usize); 7] = [
    ("salted", 16),
    ("length", 3),
    ("edge", 7),
    ("shape", 6),
    ("foreign", 4),
    ("mutation", 67),
    ("trap", 32),
];

/// The workload's one class.
pub const WORKLOAD_CLASS: &str = "workload";

/// The number of workload cases (the spike's `gen 1000 64`).
pub const WORKLOAD_CASES: usize = 64;

/// The number of wrapper cases ([`wrapper_cases`]).
pub const WRAPPER_CASES: usize = 4;

/// Mixed into the seed of the verify cases ("VERIFY").
const VERIFY_SALT: u64 = 0x5645_5249_4659;

/// The DER encoding of the SHA-256 OID (HashSLH-DSA's prefix, FIPS 205
/// section 10.2.2).
const OID_SHA256: [u8; 11] = [
    0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01,
];

/// How many messages an `edge` case draws before giving up (the rarest
/// shapes need about 4,096 on average).
const EDGE_TRIES: usize = 1_000_000;

/// One case as byte strings: what `verify_cases`/`workload` turn into Data
/// arguments, and what the `cases` binary prints. `what` names the case
/// inside its class (`len=603`, `leaf0=511`, `fors_sk3 byte 9 ^ 0x10`,
/// `root8 ^ 0x5a`) for messages only.
#[derive(Debug, Clone, PartialEq)]
pub struct SlhCase {
    pub class: &'static str,
    pub what: String,
    pub pk: Vec<u8>,
    pub msg: Vec<u8>,
    pub sig: Vec<u8>,
    pub expect: Expect,
}

impl SlhCase {
    fn new(
        class: &'static str,
        what: impl Into<String>,
        pk: &[u8],
        msg: &[u8],
        sig: &[u8],
        expect: Expect,
    ) -> Self {
        SlhCase {
            class,
            what: what.into(),
            pk: pk.to_vec(),
            msg: msg.to_vec(),
            sig: sig.to_vec(),
            expect,
        }
    }

    /// A case expecting `True`, named by its message length.
    fn valid(class: &'static str, pk: &[u8], msg: &[u8], sig: &[u8]) -> Self {
        let what = format!("len={}", msg.len());
        SlhCase::new(class, what, pk, msg, sig, Expect::Bool(true))
    }

    /// A case expecting `False`.
    fn invalid(
        class: &'static str,
        what: impl Into<String>,
        pk: &[u8],
        msg: &[u8],
        sig: &[u8],
    ) -> Self {
        SlhCase::new(class, what, pk, msg, sig, Expect::Bool(false))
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

/// `b ‖ 0x00`.
fn with_zero(b: &[u8]) -> Vec<u8> {
    [b, &[0x00]].concat()
}

/// A signature region a mutation twin flips a bit in: `units` blocks of
/// `N` bytes from `start`.
struct Region {
    name: String,
    start: usize,
    units: usize,
}

/// The 50 signature regions, in the order twins 0 to 49 take them: `R`;
/// `fors_sk0`…`fors_sk13`; `fors_auth0`…`fors_auth13` (the tree's 12
/// path nodes); then per hypertree layer l in 0..7: `wots_msg{l}` (chains
/// 0..32), `wots_csum{l}` (chains 32..35), `xmss_auth{l}` (9 path nodes).
fn regions() -> Vec<Region> {
    let region = |name: String, start: usize, units: usize| Region { name, start, units };
    let fors = |i: usize| sig_off::FORS + sig_off::FORS_TREE * i;
    let mut r = vec![region("R".into(), sig_off::R, 1)];
    r.extend((0..14).map(|i| region(format!("fors_sk{i}"), fors(i), 1)));
    r.extend((0..14).map(|i| region(format!("fors_auth{i}"), fors(i) + N, 12)));
    for l in 0..7 {
        let at = sig_off::HT + sig_off::HT_LAYER * l;
        r.push(region(format!("wots_msg{l}"), at, 32));
        r.push(region(format!("wots_csum{l}"), at + 32 * N, 3));
        r.push(region(format!("xmss_auth{l}"), at + sig_off::XMSS_AUTH, 9));
    }
    assert_eq!(r.len(), 50);
    r
}

/// `sig` with one bit flipped in `region`: a random block (`below(units)`),
/// a random byte of it (`below(16)`), a random bit ([`bit`]). Returns the
/// signature and the case's name, `<region> byte <offset in region> ^ 0x<mask>`.
fn flip(rng: &mut ChaCha20Rng, sig: &[u8], region: &Region) -> (Vec<u8>, String) {
    let unit = below(rng, region.units);
    let byte = below(rng, N);
    let mask = bit(rng);
    let off = unit * N + byte;
    let mut s = sig.to_vec();
    s[region.start + off] ^= mask;
    (s, format!("{} byte {off} ^ 0x{mask:02x}", region.name))
}

/// `msg` with `mask` xored into byte `at`.
fn msg_flipped(msg: &[u8], at: usize, mask: u8) -> Vec<u8> {
    let mut m = msg.to_vec();
    m[at] ^= mask;
    m
}

/// A digest shape an `edge` case's signature has.
type Shape = fn(&slh::Digest) -> bool;

/// The seven `edge` shapes, in order, by name.
const EDGE_SHAPES: [(&str, Shape); 7] = [
    ("leaf0=0", |d| d.ht_leaves()[0] == 0),
    ("leaf0=511", |d| d.ht_leaves()[0] == 511),
    ("leaf6=0", |d| d.ht_leaves()[6] == 0),
    ("leaf6=511", |d| d.ht_leaves()[6] == 511),
    ("fors0=0", |d| d.fors_indices()[0] == 0),
    ("fors13=4095", |d| d.fors_indices()[13] == 4095),
    ("unused_bits_set", |d| d.unused_bits_all_set()),
];

/// The verify cases as byte strings, 135 in the classes' order.
///
/// RNG: `ChaCha20Rng::seed_from_u64(seed ^ 0x5645_5249_4659)`, drawn in
/// this order:
/// 1. four keys (`Key::generate`); `salted[i]`, i in 0..16: key i mod 4, a
///    message of 32 bytes if i is even, else of `next_u32() % 1025` bytes,
///    filled from the stream; `sign` (deterministic);
/// 2. `length`: key 0, messages of 0, 1 and 4,096 bytes, filled from the
///    stream;
/// 3. `edge`: key 0; for each of the seven [`EDGE_SHAPES`] (the layer-0
///    leaf 0, then 511; the layer-6 leaf 0, then 511; FORS index 0 equal to
///    0; FORS index 13 equal to 4,095; every unused digest bit set), 32-byte
///    messages from the stream until `digest(msg)` has the shape;
/// 4. `shape` (no draws), from `salted[0]`: sig[..7855]; sig ‖ 0x00; an
///    empty sig; pk[..31]; pk ‖ 0x00; an empty pk;
/// 5. `foreign` (no draws), `salted[0]`'s key and message: `context` (a
///    context of 0x01), `prehash` (HashSLH-DSA with SHA-256), `internal`
///    (the internal interface on msg alone), `wrong_key` (`salted[1]`'s
///    message and signature);
/// 6. `mutation`: twin i of `workload_slh_cases(seed)[i]` (key and message
///    unchanged) with one bit flipped ([`flip`]) in region i for i < 50
///    ([`regions`]), in region `below(50)` for i in 50..64; then
///    `salted[0]` with a bit of byte `below(len)` of the message flipped
///    (`msg`) and a bit of its last byte (`msg_last`); then `msg_extend`,
///    `length[2]` with 0x00 appended to its message;
/// 7. `trap`, from `salted[0]`'s key and message: `root{i}`, i in 0..16, the
///    key's byte 16 + i xored with [`nonzero`] and the signature
///    `sign_with_root` that root (the tree reaches the real root, which
///    differs from the key's in byte i); `seed{i}`, the key's byte i xored
///    with [`nonzero`], `salted[0]`'s signature unchanged.
pub fn verify_slh_cases(seed: u64) -> Vec<SlhCase> {
    let mut rng = ChaCha20Rng::seed_from_u64(seed ^ VERIFY_SALT);
    let keys: Vec<Key> = (0..4).map(|_| Key::generate(&mut rng)).collect();
    let key0 = &keys[0];
    let mut out = Vec::with_capacity(135);

    // 1. salted
    for i in 0..16 {
        let len = if i % 2 == 0 {
            32
        } else {
            below(&mut rng, 1025)
        };
        let msg = drawn(&mut rng, len);
        let key = &keys[i % 4];
        out.push(SlhCase::valid("salted", &key.pk, &msg, &key.sign(&msg)));
    }
    let (s0, s1) = (out[0].clone(), out[1].clone());

    // 2. length
    for len in [0, 1, 4096] {
        let msg = drawn(&mut rng, len);
        out.push(SlhCase::valid("length", &key0.pk, &msg, &key0.sign(&msg)));
    }
    let long = out[out.len() - 1].clone();

    // 3. edge
    for (name, has) in EDGE_SHAPES {
        let msg = (0..EDGE_TRIES)
            .map(|_| drawn(&mut rng, 32))
            .find(|m| has(&key0.digest(m)))
            .unwrap_or_else(|| panic!("no message with {name} in {EDGE_TRIES} tries"));
        let sig = key0.sign(&msg);
        out.push(SlhCase::new(
            "edge",
            name,
            &key0.pk,
            &msg,
            &sig,
            Expect::Bool(true),
        ));
    }

    // 4. shape
    let shape = |what: &str, pk: &[u8], sig: &[u8]| {
        SlhCase::new("shape", what, pk, &s0.msg, sig, Expect::BoolOrError(false))
    };
    out.extend([
        shape("sig_len=7855", &s0.pk, &s0.sig[..SIG_LEN - 1]),
        shape("sig_len=7857", &s0.pk, &with_zero(&s0.sig)),
        shape("sig_len=0", &s0.pk, &[]),
        shape("pk_len=31", &s0.pk[..PK_LEN - 1], &s0.sig),
        shape("pk_len=33", &with_zero(&s0.pk), &s0.sig),
        shape("pk_len=0", &[], &s0.sig),
    ]);

    // 5. foreign
    let digest = Sha256::digest(&s0.msg);
    let foreign = [
        ("context", key0.sign_ctx(&s0.msg, &[0x01])),
        (
            "prehash",
            key0.sign_internal(&[&[0x01, 0x00], &OID_SHA256, &digest]),
        ),
        ("internal", key0.sign_internal(&[&s0.msg])),
    ];
    for (what, sig) in foreign {
        out.push(SlhCase::invalid("foreign", what, &s0.pk, &s0.msg, &sig));
    }
    out.push(SlhCase::invalid(
        "foreign",
        "wrong_key",
        &s0.pk,
        &s1.msg,
        &s1.sig,
    ));

    // 6. mutation
    let regions = regions();
    for (i, w) in workload_slh_cases(seed).iter().enumerate() {
        let r = if i < regions.len() {
            i
        } else {
            below(&mut rng, regions.len())
        };
        let (sig, what) = flip(&mut rng, &w.sig, &regions[r]);
        out.push(SlhCase::invalid("mutation", what, &w.pk, &w.msg, &sig));
    }
    let at = below(&mut rng, s0.msg.len());
    let mask = bit(&mut rng);
    out.push(SlhCase::invalid(
        "mutation",
        format!("msg byte {at} ^ 0x{mask:02x}"),
        &s0.pk,
        &msg_flipped(&s0.msg, at, mask),
        &s0.sig,
    ));
    let at = s0.msg.len() - 1;
    let mask = bit(&mut rng);
    out.push(SlhCase::invalid(
        "mutation",
        format!("msg_last byte {at} ^ 0x{mask:02x}"),
        &s0.pk,
        &msg_flipped(&s0.msg, at, mask),
        &s0.sig,
    ));
    out.push(SlhCase::invalid(
        "mutation",
        "msg_extend",
        &long.pk,
        &with_zero(&long.msg),
        &long.sig,
    ));

    // 7. trap
    for i in 0..16 {
        let x = nonzero(&mut rng);
        let mut pk = s0.pk.clone();
        pk[N + i] ^= x;
        let root: [u8; N] = pk[N..].try_into().expect("a 16-byte root");
        let sig = key0.sign_with_root(&s0.msg, &root);
        out.push(SlhCase::invalid(
            "trap",
            format!("root{i} ^ 0x{x:02x}"),
            &pk,
            &s0.msg,
            &sig,
        ));
    }
    for i in 0..16 {
        let x = nonzero(&mut rng);
        let mut pk = s0.pk.clone();
        pk[i] ^= x;
        out.push(SlhCase::invalid(
            "trap",
            format!("seed{i} ^ 0x{x:02x}"),
            &pk,
            &s0.msg,
            &s0.sig,
        ));
    }

    assert_eq!(out.len(), CLASSES.iter().map(|(_, n)| n).sum::<usize>());
    out
}

/// The workload as byte strings: `slh::spike_cases(seed, 64)` (the spike's
/// `gen.rs`, draw for draw), class "workload", each expecting `True`.
pub fn workload_slh_cases(seed: u64) -> Vec<SlhCase> {
    let (pk, signed) = slh::spike_cases(seed, WORKLOAD_CASES);
    signed
        .iter()
        .map(|s| SlhCase::valid(WORKLOAD_CLASS, &pk, &s.msg, &s.sig))
        .collect()
}

/// Class order and counts: salted 16, length 3, edge 7, shape 6, foreign 4,
/// mutation 67, trap 32 (135), args [B pk, B msg, B sig]. RNG:
/// ChaCha20Rng::seed_from_u64(seed ^ 0x5645_5249_4659), drawn as
/// [`verify_slh_cases`] says.
pub fn verify_cases(seed: u64) -> Vec<Case> {
    verify_slh_cases(seed)
        .iter()
        .map(SlhCase::to_case)
        .collect()
}

/// spike_cases(seed, 64) as cases of class "workload", args [B pk, B msg,
/// B sig], expect Bool(true).
pub fn workload(seed: u64) -> Vec<Case> {
    workload_slh_cases(seed)
        .iter()
        .map(SlhCase::to_case)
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

fn drawn_array<const L: usize>(rng: &mut ChaCha20Rng) -> [u8; L] {
    let mut b = [0u8; L];
    rng.fill_bytes(&mut b);
    b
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
