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

#![allow(unused_imports, dead_code)] // stubbed until Task 3
use crate::mldsa::{Key, PK_LEN, SIG_LEN};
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


/// STUB (Task 3 replaces): the ML-DSA-44 verify cases.
pub fn verify_slh_cases(_seed: u64) -> Vec<SlhCase> {
    todo!("Task 3: ML-DSA-44 verify cases")
}

/// STUB (Task 3 replaces): the ML-DSA-44 workload cases.
pub fn workload_slh_cases(_seed: u64) -> Vec<SlhCase> {
    todo!("Task 3: ML-DSA-44 workload cases")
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
    todo!("Task 3: lock spends signed with ML-DSA-44")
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
