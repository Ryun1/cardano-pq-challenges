//! The stateless-lock wrapper (`judge/wrapper/`) and its cases
//! (`iface::wrapper_cases`): the baseline inside the wrapper accepts every
//! signed spend, the wrapper refuses a spend that breaks the signature's
//! cover, `bench` reports `fidelity_wrapper_fee`, and a wrong verifier gets
//! the reason instead of a fee.

use harness::iface::{self, lock_message, lock_spends};
use harness::mldsa::{self, Key};
use harness::{bench_then_wrapper, wrapper_metric};
use pallas_primitives::conway::PlutusData;
use rand_chacha::ChaCha20Rng;
use rand_core::{RngCore, SeedableRng};
use serde_json::Value;
use uplc_kit::context::{out_ref_data, tx_out_data, Credential, OutDatum, SpendContext};
use uplc_kit::costs::mainnet;
use uplc_kit::data;
use uplc_kit::eval::{evaluate_cases, Outcome, EVALUATION_ERROR_CODES};
use uplc_kit::program::read_program;

const BASE: &[u8] = include_bytes!("../../../baseline/program.flat.hex");
const WRAPPER_HEX: &[u8] = include_bytes!("../../wrapper/wrapper.flat.hex");
const WRAPPER_TEXT: &str = include_str!("../../wrapper/wrapper.uplc");
const WRAPPER_FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../wrapper/wrapper.flat.hex");

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn program(src: &str) -> String {
    let p = uplc::parser::program(src).unwrap().to_debruijn().unwrap();
    hex(&p.to_flat().unwrap())
}

fn bytes_of(d: &PlutusData) -> Vec<u8> {
    match d {
        PlutusData::BoundedBytes(b) => b.to_vec(),
        other => panic!("not bytes: {other:?}"),
    }
}

/// The message a spend's redeemer signs, as the wrapper computes it.
fn message_of(ctx: &SpendContext) -> [u8; 32] {
    let outputs: Vec<PlutusData> = ctx.outputs.iter().map(tx_out_data).collect();
    lock_message(&out_ref_data(&ctx.own_ref), &outputs)
}

/// The baseline inside the wrapper on each context, with its units.
fn wrapped_units(contexts: &[SpendContext]) -> Vec<(Outcome, i64, i64)> {
    let c = mainnet().unwrap();
    let base = read_program(BASE, &c).unwrap();
    let wrapper = read_program(WRAPPER_HEX, &c).unwrap();
    let args: Vec<_> = contexts.iter().map(|x| vec![x.to_data()]).collect();
    evaluate_cases(&base, Some(&wrapper), &args, &c, c.eval_cap())
        .unwrap()
        .into_iter()
        .map(|e| (e.outcome, e.used.cpu, e.used.mem))
        .collect()
}

fn wrapped(contexts: &[SpendContext]) -> Vec<Outcome> {
    wrapped_units(contexts)
        .into_iter()
        .map(|(o, _, _)| o)
        .collect()
}

fn refused(o: &Outcome) -> bool {
    matches!(
        o,
        Outcome::Error {
            budget_exceeded: false,
            code,
            ..
        } if EVALUATION_ERROR_CODES.contains(code)
    )
}

#[test]
fn the_wrapper_text_is_its_flat_hex() {
    let committed: String = String::from_utf8(WRAPPER_HEX.to_vec())
        .unwrap()
        .split_whitespace()
        .collect();
    assert_eq!(program(WRAPPER_TEXT), committed);
    assert!(!WRAPPER_TEXT.contains("KIT-TOY"));
}

#[test]
fn the_cases_are_four_spends_drawn_as_documented() {
    let (key, spends) = lock_spends(1);
    let mut rng = ChaCha20Rng::seed_from_u64(1 ^ 0x5752_4150);
    let pk = Key::generate(&mut rng).pk;
    assert_eq!(key.pk, pk);
    assert_eq!(spends.len(), iface::WRAPPER_CASES);
    let mut draw = |n: usize| {
        let mut b = vec![0u8; n];
        rng.fill_bytes(&mut b);
        b
    };
    for ctx in &spends {
        assert_eq!(ctx.tx_id.to_vec(), draw(32));
        assert_eq!(ctx.own_ref.tx_id.to_vec(), draw(32));
        assert_eq!(ctx.own_ref.index, 0);
        let lock = draw(28);
        let payee = draw(28);
        assert_eq!(ctx.fee, 300_000);
        assert!(ctx.signatories.is_empty());
        assert_eq!(ctx.datum, Some(data::bytes(&pk)));
        assert_eq!(ctx.inputs.len(), 1);
        let (r, input) = &ctx.inputs[0];
        assert_eq!(r, &ctx.own_ref);
        assert_eq!(
            input.address.payment,
            Credential::Script(lock.try_into().unwrap())
        );
        assert_eq!(input.address.stake, None);
        assert_eq!(input.lovelace, 5_000_000);
        assert_eq!(input.datum, OutDatum::Inline(data::bytes(&pk)));
        assert_eq!(ctx.outputs.len(), 1);
        let out = &ctx.outputs[0];
        assert_eq!(
            out.address.payment,
            Credential::PubKey(payee.try_into().unwrap())
        );
        assert_eq!(out.address.stake, None);
        assert_eq!(out.lovelace, 4_700_000);
        assert_eq!(out.datum, OutDatum::None);
        let msg = message_of(ctx);
        let sig = bytes_of(&ctx.redeemer);
        assert_eq!(sig.len(), mldsa::SIG_LEN);
        assert_eq!(sig, key.sign(&msg));
        assert!(mldsa::verify(&key.pk, &msg, &sig));
    }
    // Deterministic, and what wrapper_cases returns.
    let (again_key, again) = lock_spends(1);
    assert_eq!(again_key.pk, key.pk);
    assert_eq!(again, spends);
    assert_eq!(
        iface::wrapper_cases(1),
        spends
            .iter()
            .map(|c| harness::WrapperCase {
                context: c.to_data()
            })
            .collect::<Vec<_>>()
    );
}

#[test]
fn the_wrapper_accepts_every_signed_spend() {
    let (_, spends) = lock_spends(1);
    assert_eq!(wrapped(&spends), vec![Outcome::Unit; 4]);
}

#[test]
fn the_wrapper_refuses_tampered_spends() {
    let (key, spends) = lock_spends(1);
    let s0 = &spends[0];
    let msg = message_of(s0);
    let other = Key::generate(&mut ChaCha20Rng::seed_from_u64(99));

    // (a) the payee's output changed after signing.
    let mut a = s0.clone();
    a.outputs[0].lovelace += 1;
    assert_ne!(message_of(&a), msg);

    // (b) a signature of the same message under another key.
    let mut b = s0.clone();
    b.redeemer = data::bytes(&other.sign(&msg));

    // (c) one bit of the signature flipped.
    let mut c = s0.clone();
    let mut sig = bytes_of(&s0.redeemer);
    sig[100] ^= 1;
    c.redeemer = data::bytes(&sig);

    // (d) the datum names another key.
    let mut d = s0.clone();
    d.datum = Some(data::bytes(&other.pk));
    d.inputs[0].1.datum = OutDatum::Inline(data::bytes(&other.pk));

    assert!(mldsa::verify(&key.pk, &msg, &bytes_of(&s0.redeemer)));
    let got = wrapped(&[a, b, c, d, s0.clone()]);
    for (name, o) in ["a", "b", "c", "d"].iter().zip(&got) {
        assert!(refused(o), "({name}) {o:?}");
    }
    assert_eq!(got[4], Outcome::Unit);
}

/// The script info must be `SpendingScript` (`Constr 1`) with a datum; a
/// spend without one, or under another purpose's tag, is an error.
#[test]
fn the_wrapper_refuses_another_script_purpose_or_no_datum() {
    let (_, spends) = lock_spends(1);
    let mut none = spends[0].clone();
    none.datum = None;
    let ctx = spends[0].to_data();
    let with_purpose = |tag: u64| {
        let mut f = fields(&ctx);
        f[2] = data::constr(tag, fields(&f[2]));
        data::constr(0, f)
    };
    let c = mainnet().unwrap();
    let base = read_program(BASE, &c).unwrap();
    let wrapper = read_program(WRAPPER_HEX, &c).unwrap();
    let args = [
        none.to_data(),
        with_purpose(1),
        with_purpose(0),
        with_purpose(3),
    ]
    .map(|d| vec![d]);
    let got: Vec<Outcome> = evaluate_cases(&base, Some(&wrapper), &args, &c, c.eval_cap())
        .unwrap()
        .into_iter()
        .map(|e| e.outcome)
        .collect();
    assert!(refused(&got[0]), "{:?}", got[0]);
    assert_eq!(got[1], Outcome::Unit);
    assert!(refused(&got[2]) && refused(&got[3]), "{got:?}");
}

fn fields(d: &PlutusData) -> Vec<PlutusData> {
    match d {
        PlutusData::Constr(c) => c.fields.iter().cloned().collect(),
        other => panic!("not a constr: {other:?}"),
    }
}

/// The baseline in the wrapper on `wrapper_cases(1)`, and the wrapper's
/// size: the numbers the README's "Fidelity" section quotes.
#[test]
fn baseline_in_wrapper() {
    let (_, spends) = lock_spends(1);
    let units: Vec<(i64, i64)> = wrapped_units(&spends)
        .into_iter()
        .map(|(o, cpu, mem)| {
            assert_eq!(o, Outcome::Unit);
            (cpu, mem)
        })
        .collect();
    assert_eq!(
        units,
        [
            (459_674_284_061, 1_401_091_003),
            (459_261_221_849, 1_399_742_722),
            (458_570_535_845, 1_397_480_412),
            (460_274_171_621, 1_403_068_571)
        ]
    );
    let c = mainnet().unwrap();
    assert_eq!(read_program(WRAPPER_HEX, &c).unwrap().flat.len(), 130);
    let m = wrapper_metric(BASE, WRAPPER_HEX, &iface::wrapper_cases(1), &c);
    let fee = m["fidelity_wrapper_fee"].as_f64().unwrap();
    let exec = m["fidelity_wrapper_exec_fee"].as_f64().unwrap();
    assert!((fee - 114_075_318.909_002_4).abs() < 1e-6, "{m:?}");
    assert!((exec - 113_925_933.909_002_4).abs() < 1e-6, "{m:?}");
    // The reference-script part: 15 lovelace per byte of each script with
    // its CBOR header, 9,824 + 3 and 130 + 2 bytes.
    assert!((fee - exec - 149_385.0).abs() < 1e-6, "{m:?}");
}

#[test]
fn bench_reports_the_wrapper_fee() {
    let c = mainnet().unwrap();
    let v = bench_then_wrapper(
        BASE,
        BASE,
        &iface::workload(1000),
        &c,
        None,
        |_| {},
        WRAPPER_FILE,
        || iface::wrapper_cases(1000),
    )
    .unwrap();
    let m = &v["metrics"];
    assert_eq!(m["fee_ratio"], 1.0);
    assert_eq!(m["script_bytes"], 9824);
    assert_eq!(m.get("fidelity_wrapper_error"), None, "{m}");
    let fee = m["fidelity_wrapper_fee"].as_f64().unwrap();
    let exec = m["fidelity_wrapper_exec_fee"].as_f64().unwrap();
    // Seed 1000, the same as `bench/run`'s wrapper phase on the baseline (113.6 ada).
    assert!((fee - 113_591_092.406_439_78).abs() < 1e-6, "{m}");
    assert!((exec - 113_441_707.406_439_78).abs() < 1e-6, "{m}");
}

#[test]
fn a_wrong_verifier_gets_an_error_not_a_fee() {
    let c = mainnet().unwrap();
    let no = program("(program 1.1.0 (lam a (lam b (lam c (con bool False)))))");
    let m = wrapper_metric(no.as_bytes(), WRAPPER_HEX, &iface::wrapper_cases(1), &c);
    assert_eq!(m["fidelity_wrapper_fee"], Value::Null);
    assert_eq!(m["fidelity_wrapper_exec_fee"], Value::Null);
    let e = m["fidelity_wrapper_error"].as_str().unwrap();
    assert!(e.starts_with("case 0:"), "{e}");
}
