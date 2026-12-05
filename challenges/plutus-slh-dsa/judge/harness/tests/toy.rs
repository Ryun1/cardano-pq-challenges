//! The toy challenge (sum of two Data integers) through the generic harness.
//! Toy-specific: a challenge maker replaces this file with tests of their
//! adapter.

use harness::{bench, check_expect, iface, verify, wrapper_metric, Case, Expect};
use num_bigint::BigInt;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use uplc_kit::context::SpendContext;
use uplc_kit::costs::{mainnet, ExUnits};
use uplc_kit::data;
use uplc_kit::eval::{evaluate_cases, Outcome};
use uplc_kit::program::read_program;

const BASE: &str = "01010022337006eb4008cdc01bad00148001";
const FAST: &str = "01010022337006eb4008dd680081";
const OBO: &str = "01010022337006eb4008cdc01bad00148009";
const PARTIAL: &str = "01010022375a0041";
const CONSTANT: &str = "01010022480001";
const LUT: &str = "01010022337006eb4008cdc29bad0014820225e9";
/// [(lam x [x x]) (lam x [x x])]: loops until the cap stops it, whatever it is applied to.
const OMEGA: &str = "010100323001001230010011";

#[test]
fn the_baseline_passes_every_class() {
    let v = verify(
        BASE.as_bytes(),
        &iface::verify_cases(1),
        &mainnet().unwrap(),
    );
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(
        v["detail"],
        "38 cases passed: edge 5, salted 32, malformed 1"
    );
    assert_eq!(v["cases"], 38);
}

#[test]
fn each_broken_program_fails_on_the_first_edge_case() {
    let c = mainnet().unwrap();
    for (p, got) in [(OBO, "6"), (PARTIAL, "2"), (CONSTANT, "0")] {
        assert_eq!(
            verify(p.as_bytes(), &iface::verify_cases(1), &c)["detail"],
            format!("edge[0]: expected 5, got {got}")
        );
    }
}

#[test]
fn a_program_right_only_on_the_fixed_cases_fails_the_salted_ones() {
    let v = verify(LUT.as_bytes(), &iface::verify_cases(1), &mainnet().unwrap());
    assert_eq!(v["ok"], false);
    assert!(v["detail"].as_str().unwrap().starts_with("salted["), "{v}");
    assert_eq!(v["cases"], 38);
    assert!(v.get("infra").is_none(), "{v}");
}

// The score is the mainnet fee of a run. Every workload case costs what (I 2, I 3) costs: BASE 548,004
// cpu / 2,068 mem, FAST 382,796 / 1,666. In 1e-7 lovelace:
//   exec fee:  BASE 2,068·577,000 + 548,004·721 = 1,588,346,884
//              FAST 1,666·577,000 + 382,796·721 = 1,237,277,916
//   ref fee:   BASE (18 + 1) · 15 · 10^7 = 2,850,000,000
//              FAST (14 + 1) · 15 · 10^7 = 2,250,000,000
//   total:     BASE 4,438,346,884   FAST 3,487,277,916
// fee_ratio = 4,438,346,884 / 3,487,277,916 = 1109586721 / 871819479
//           = 1.2727253149616768 (64 equal cases: the sums' ratio is the same);
// exec_fee_ratio = 1,588,346,884 / 1,237,277,916 = 1.2837430163911534.
#[test]
fn the_ratio_is_reference_fee_over_candidate_fee() {
    let c = mainnet().unwrap();
    let v = bench(FAST.as_bytes(), BASE.as_bytes(), &iface::workload(1), &c).unwrap();
    let m = &v["metrics"];
    assert_eq!(m["fee_ratio"].as_f64(), Some(1.2727253149616768), "{m}");
    assert_eq!(
        m["fee_ratio"].as_f64(),
        Some(4_438_346_884.0 / 3_487_277_916.0)
    );
    assert_eq!(
        m["exec_fee_ratio"].as_f64(),
        Some(1.2837430163911534),
        "{m}"
    );
    assert_eq!(m["ref_script_fee_lovelace"], 225.0);
    assert_eq!(
        (
            m["cpu_mean"].as_f64(),
            m["mem_max"].as_i64(),
            m["script_bytes"].as_i64()
        ),
        (Some(382_796.0), Some(1_666), Some(14))
    );
    assert_eq!(
        (m["cpu_max"].as_i64(), m["mem_mean"].as_f64()),
        (Some(382_796), Some(1_666.0))
    );
    assert_eq!(m["fits_tx"], true);
    assert_eq!(v["n"], 64);
    let r = &v["reference"];
    assert_eq!(
        (r["cpu_mean"].as_f64(), r["script_bytes"].as_i64()),
        (Some(548_004.0), Some(18))
    );
    assert_eq!(r["ref_script_fee_lovelace"], 285.0);
    let same = bench(BASE.as_bytes(), BASE.as_bytes(), &iface::workload(1), &c).unwrap();
    assert_eq!(same["metrics"]["fee_ratio"], 1.0);
    assert_eq!(same["metrics"]["exec_fee_ratio"], 1.0);
}

#[test]
fn the_workload_is_a_function_of_the_seed() {
    assert_eq!(iface::workload(5).len(), 64);
    assert_eq!(iface::workload(5), iface::workload(5));
    assert_ne!(iface::workload(5), iface::workload(6));
    assert_eq!(iface::verify_cases(5), iface::verify_cases(5));
    assert_ne!(iface::verify_cases(5)[5..37], iface::verify_cases(6)[5..37]);
    // The salted cases are not the workload for the same seed.
    assert_ne!(iface::verify_cases(5)[5].args, iface::workload(5)[0].args);
    // Every value is in [−2^62, 2^62), so every sum is below 2^63.
    let bound = BigInt::from(1u8) << 63;
    for case in iface::workload(7)
        .iter()
        .chain(&iface::verify_cases(7)[5..37])
    {
        let Expect::Int(sum) = &case.expect else {
            panic!("{case:?}")
        };
        assert!(sum < &bound && sum >= &-bound.clone(), "{sum}");
        for a in &case.args {
            // A CBOR integer of at most 8 bytes after its head: no bignum.
            assert!(data::to_cbor_hex(a).len() <= 18, "{case:?}");
        }
    }
}

#[test]
fn bench_refuses_a_wrong_answer_and_verify_flags_a_bad_argument_as_infra() {
    let c = mainnet().unwrap();
    assert!(
        bench(OBO.as_bytes(), BASE.as_bytes(), &iface::workload(1), &c)
            .unwrap_err()
            .contains("workload[0]")
    );
    let big = Case {
        class: "edge",
        args: vec![data::bytes(&vec![0; 65_537]), data::int(&1.into())],
        expect: Expect::Error,
    };
    let v = verify(BASE.as_bytes(), &[big], &c);
    assert_eq!(v["infra"], true, "{v}");
    assert!(
        v["detail"]
            .as_str()
            .unwrap()
            .starts_with("case edge[0]: argument 0 refused"),
        "{v}"
    );
}

#[test]
fn refusals_and_overruns_are_failures_with_fixed_text() {
    let c = mainnet().unwrap();
    let v = verify(b"zz", &iface::verify_cases(1), &c);
    assert_eq!(v["ok"], false);
    assert!(v.get("infra").is_none(), "{v}");
    assert!(
        v["detail"]
            .as_str()
            .unwrap()
            .starts_with("program refused (hex): "),
        "{v}"
    );
    // A loop runs out of budget: never a valid error, even for "malformed".
    let v = verify(OMEGA.as_bytes(), &iface::verify_cases(1), &c);
    assert_eq!(
        v["detail"], "edge[0]: expected 5, got budget exceeded",
        "{v}"
    );
    let malformed = &iface::verify_cases(1)[37..];
    let v = verify(OMEGA.as_bytes(), malformed, &c);
    assert_eq!(
        v["detail"],
        "malformed[0]: expected an error, got budget exceeded"
    );
    // The baseline's error on (B #00, I 1) is a valid error.
    assert_eq!(verify(BASE.as_bytes(), malformed, &c)["ok"], true);
    // bench: a refused reference is not the candidate's fault.
    let e =
        harness::bench_watched(BASE.as_bytes(), b"00", &iface::workload(1), &c, None).unwrap_err();
    assert!(
        matches!(e, harness::Failure::Infra(ref d) if d.starts_with("the reference: program refused")),
        "{e:?}"
    );
    let e =
        harness::bench_watched(b"00", BASE.as_bytes(), &iface::workload(1), &c, None).unwrap_err();
    assert!(matches!(e, harness::Failure::Candidate(_)), "{e:?}");
}

#[test]
fn expectations_compare_kinds_and_values_never_error_text() {
    let five = Expect::Int(5.into());
    let err = |b| Outcome::Error {
        code: if b { "out-of-budget" } else { "data-shape" },
        message: "data-shape: x".into(),
        budget_exceeded: b,
    };
    assert_eq!(check_expect(&five, &Outcome::Int(5.into())), Ok(()));
    assert_eq!(
        check_expect(&five, &Outcome::Int(6.into())),
        Err("expected 5, got 6".into())
    );
    assert_eq!(
        check_expect(&five, &err(true)),
        Err("expected 5, got budget exceeded".into())
    );
    assert_eq!(
        check_expect(&five, &err(false)),
        Err("expected 5, got error (data-shape: x)".into())
    );
    // Only genuine evaluation errors are expected errors: never an evaluator
    // panic, nor a code the judge does not know.
    let panic = Outcome::Error {
        code: "evaluator-panic",
        message: "evaluator-panic: the evaluator panicked".into(),
        budget_exceeded: false,
    };
    assert_eq!(
        check_expect(&Expect::Error, &panic),
        Err("expected an error, got an evaluator panic".into())
    );
    assert!(check_expect(&Expect::IntOrError(1.into()), &panic).is_err());
    assert!(check_expect(&Expect::BoolOrError(true), &panic).is_err());
    let unknown = Outcome::Error {
        code: "evaluation-error",
        message: "evaluation-error: evaluation failed".into(),
        budget_exceeded: false,
    };
    assert_eq!(
        check_expect(&Expect::Error, &unknown),
        Err("expected an error, got an error the judge does not accept (evaluation-error)".into())
    );
    assert_eq!(
        check_expect(&Expect::Error, &Outcome::Int(5.into())),
        Err("expected an error, got 5".into())
    );
    assert_eq!(check_expect(&Expect::Error, &err(false)), Ok(()));
    let either = Expect::IntOrError((-1).into());
    assert_eq!(
        check_expect(&either, &Outcome::Int(3.into())),
        Err("expected -1 or an error, got 3".into())
    );
    assert_eq!(check_expect(&either, &err(false)), Ok(()));
    assert_eq!(check_expect(&either, &Outcome::Int((-1).into())), Ok(()));
    assert!(check_expect(&either, &err(true)).is_err());
    let b = Expect::BoolOrError(true);
    assert_eq!(check_expect(&b, &Outcome::Bool(true)), Ok(()));
    assert_eq!(
        check_expect(&Expect::Bool(true), &Outcome::Bool(false)),
        Err("expected true, got false".into())
    );
    // Big or foreign results are described without their value.
    let digest = Outcome::Digest {
        kind: "bytes",
        len: 5000,
        sha256: [0; 32],
    };
    assert_eq!(
        check_expect(&five, &digest),
        Err("expected 5, got a 5000-byte bytes value".into())
    );
    let term = Outcome::Other("(con string \"SECRET\")".into());
    assert_eq!(
        check_expect(&five, &term),
        Err("expected 5, got a value of another type".into())
    );
    let bytes = Outcome::Bytes(b"SECRET".to_vec());
    assert_eq!(
        check_expect(&five, &bytes),
        Err("expected 5, got a 6-byte bytes value".into())
    );
    let huge: BigInt = BigInt::from(10u8).pow(150);
    assert_eq!(
        check_expect(&five, &Outcome::Int(huge)),
        Err("expected 5, got a 151-digit integer".into())
    );
}

// ---- the binaries ----

/// A fresh challenge-like directory with candidate/ and reference/.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str, candidate: Option<&str>, reference: Option<&str>) -> Dir {
        let p = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("toy-{name}"));
        let _ = std::fs::remove_dir_all(&p);
        for (sub, hex) in [("candidate", candidate), ("reference", reference)] {
            std::fs::create_dir_all(p.join(sub)).unwrap();
            if let Some(hex) = hex {
                std::fs::write(p.join(sub).join("program.flat.hex"), hex).unwrap();
            }
        }
        Dir(p)
    }
}

fn run(exe: &str, dir: &Dir, env: &[(&str, &str)]) -> (i32, Value) {
    let mut cmd = Command::new(exe);
    cmd.current_dir(&dir.0)
        .env_remove("CB_SEED")
        .env_remove("UPLC_KIT_TEST_LIMITS_MS");
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out: Output = cmd.output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(stdout.lines().count(), 1, "exactly one line: {stdout:?}");
    let v: Value = serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("{e}: {stdout}"));
    assert!(v.is_object(), "{stdout}");
    (out.status.code().unwrap(), v)
}

const VERIFY: &str = env!("CARGO_BIN_EXE_verify");
const BENCH: &str = env!("CARGO_BIN_EXE_bench");

#[test]
fn the_binaries_read_cb_seed_and_the_candidate() {
    let d = Dir::new("bins", Some(BASE), Some(BASE));
    let (code, v) = run(VERIFY, &d, &[("CB_SEED", "1")]);
    assert_eq!((code, &v["ok"]), (0, &Value::Bool(true)), "{v}");
    let (code, v) = run(VERIFY, &d, &[]);
    assert_eq!((code, &v["infra"]), (2, &Value::Bool(true)), "{v}");
    let (code, v) = run(VERIFY, &d, &[("CB_SEED", "one")]);
    assert_eq!((code, &v["infra"]), (2, &Value::Bool(true)), "{v}");
    let (code, v) = run(BENCH, &d, &[("CB_SEED", "1")]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["metrics"]["fee_ratio"], 1.0);
    let (code, v) = run(BENCH, &d, &[]);
    assert_eq!((code, &v["infra"]), (2, &Value::Bool(true)), "{v}");
    assert!(v["error"].is_string());
}

#[test]
fn the_binaries_tell_the_candidates_fault_from_the_judges() {
    // A wrong candidate: exit 1, not infra.
    let d = Dir::new("wrong", Some(OBO), Some(BASE));
    let (code, v) = run(VERIFY, &d, &[("CB_SEED", "1")]);
    assert_eq!(
        (code, v["detail"].as_str()),
        (1, Some("edge[0]: expected 5, got 6")),
        "{v}"
    );
    let (code, v) = run(BENCH, &d, &[("CB_SEED", "1")]);
    assert_eq!(code, 1, "{v}");
    assert!(
        v["error"]
            .as_str()
            .unwrap()
            .starts_with("workload[0]: expected "),
        "{v}"
    );
    assert!(v.get("infra").is_none());
    // A refused candidate: exit 1 with the refusal.
    let d = Dir::new("refused", Some("0101"), Some(BASE));
    let (code, v) = run(VERIFY, &d, &[("CB_SEED", "1")]);
    assert_eq!(code, 1, "{v}");
    assert!(
        v["detail"]
            .as_str()
            .unwrap()
            .starts_with("program refused ("),
        "{v}"
    );
    // A missing candidate is the candidate's failure, with fixed text.
    let d = Dir::new("missing", None, Some(BASE));
    let (code, v) = run(VERIFY, &d, &[("CB_SEED", "1")]);
    assert_eq!(code, 1, "{v}");
    assert_eq!(
        v,
        serde_json::json!({"ok": false, "detail": "cannot read candidate/program.flat.hex"})
    );
    let (code, v) = run(BENCH, &d, &[("CB_SEED", "1")]);
    assert_eq!(code, 1, "{v}");
    assert_eq!(
        v,
        serde_json::json!({"error": "cannot read candidate/program.flat.hex"})
    );
    // A missing reference is infra.
    let d = Dir::new("noref", Some(BASE), None);
    let (code, v) = run(BENCH, &d, &[("CB_SEED", "1")]);
    assert_eq!((code, &v["infra"]), (2, &Value::Bool(true)), "{v}");
    // A wrong reference is infra too.
    let d = Dir::new("badref", Some(BASE), Some(OBO));
    let (code, v) = run(BENCH, &d, &[("CB_SEED", "1")]);
    assert_eq!((code, &v["infra"]), (2, &Value::Bool(true)), "{v}");
    assert!(
        v["error"]
            .as_str()
            .unwrap()
            .starts_with("the reference: workload[0]"),
        "{v}"
    );
}

#[test]
fn past_a_time_limit_the_binaries_print_one_object() {
    // The limits can be lowered only in a debug build; release ignores them.
    // Every assertion holds at any machine speed: the slow program's single
    // case runs to the evaluation cap (19 s in a release build, longer in
    // debug), far past the 10 s limits used (2 s was too close for slow CI
    // runners), and the toy's other cases take milliseconds.
    if !cfg!(debug_assertions) {
        return;
    }
    let slow = cons_forever();
    let d = Dir::new("slow", Some(&slow), Some(BASE));
    for limits in ["10000,600000", "600000,10000"] {
        let env = [("CB_SEED", "1"), ("UPLC_KIT_TEST_LIMITS_MS", limits)];
        let (code, v) = run(VERIFY, &d, &env);
        assert_eq!(code, 1, "{limits}: {v}");
        assert_eq!(
            v,
            serde_json::json!({"ok": false, "detail": "time limit exceeded at edge[0]"})
        );
        // bench: the reference (BASE) finishes its phase; the candidate's
        // phase, with limits of its own, trips at its first case.
        let (code, v) = run(BENCH, &d, &env);
        assert_eq!(code, 1, "{limits}: {v}");
        assert_eq!(
            v,
            serde_json::json!({"error": "time limit exceeded at workload[0]"})
        );
    }
    // A reference past the limit is infra.
    let d = Dir::new("slowref", Some(BASE), Some(&slow));
    let env = [
        ("CB_SEED", "1"),
        ("UPLC_KIT_TEST_LIMITS_MS", "10000,600000"),
    ];
    let (code, v) = run(BENCH, &d, &env);
    assert_eq!(code, 2, "{v}");
    assert_eq!(
        v["error"],
        "the reference: time limit exceeded at workload[0]"
    );
}

#[test]
fn a_trip_before_the_first_case_is_infra() {
    if !cfg!(debug_assertions) {
        return;
    }
    // A zero total has tripped the moment the watchdog starts, before any
    // case can begin: deterministic.
    let d = Dir::new("zero", Some(BASE), Some(BASE));
    let env = [("CB_SEED", "1"), ("UPLC_KIT_TEST_LIMITS_MS", "600000,0")];
    let (code, v) = run(VERIFY, &d, &env);
    assert_eq!(code, 2, "{v}");
    assert_eq!(
        v,
        serde_json::json!({"ok": false, "infra": true,
            "detail": "time limit exceeded before the first case"})
    );
    // In bench this is the reference's phase.
    let (code, v) = run(BENCH, &d, &env);
    assert_eq!(code, 2, "{v}");
    assert_eq!(
        v,
        serde_json::json!({"error": "time limit exceeded before the first case", "infra": true})
    );
}

#[test]
fn the_limits_follow_the_number_of_cases() {
    let secs = |l: uplc_kit::watchdog::Limits| (l.case.as_secs_f64(), l.total.as_secs_f64());
    // verify: 38 cases, 60 + 38 × 0.8 s.
    assert_eq!(
        secs(harness::verify_limits(&iface::verify_cases(1))),
        (90.0, 90.4)
    );
    // bench: each phase of 64 cases, 60 + 64 × 0.8 s.
    assert_eq!(
        secs(harness::bench_phase_limits(&iface::workload(1))),
        (90.0, 111.2)
    );
    assert_eq!(secs(harness::verify_limits(&[])), (60.0, 60.0));
    // Both runs stay under cb's one-hour timeout, so the judge's message wins.
    assert!(secs(harness::verify_limits(&iface::verify_cases(1))).1 < 3_600.0);
    assert!(2.0 * secs(harness::bench_phase_limits(&iface::workload(1))).1 < 3_600.0);
}

/// The toy's arguments ignored; conses onto a list until the evaluation cap
/// stops it (quadratic in the crate: about 19 s in release).
fn cons_forever() -> String {
    let src = "(program 1.1.0 (lam a (lam b \
        [[(lam f [(lam x [f (lam v [[x x] v])]) (lam x [f (lam v [[x x] v])])]) \
          (lam rec (lam acc [rec [[(force (builtin mkCons)) (con integer 1)] acc]]))] \
         (con (list integer) [])])))";
    let p = uplc::parser::program(src).unwrap().to_debruijn().unwrap();
    hex(&p.to_flat().unwrap())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The toy's arguments ignored; `sliceByteString` with a start of 2^64,
/// which panics inside the crate (the node returns an empty bytestring).
fn evaluator_panic() -> String {
    let src = "(program 1.1.0 (lam a (lam b [[[(builtin sliceByteString) \
               (con integer 18446744073709551616)] (con integer 1)] (con bytestring #0000)])))";
    let p = uplc::parser::program(src).unwrap().to_debruijn().unwrap();
    hex(&p.to_flat().unwrap())
}

#[test]
fn an_evaluator_panic_is_never_an_expected_error() {
    let c = mainnet().unwrap();
    let p = evaluator_panic();
    let v = verify(p.as_bytes(), &iface::verify_cases(1), &c);
    assert_eq!(
        v["detail"], "edge[0]: expected 5, got an evaluator panic",
        "{v}"
    );
    assert!(v.get("infra").is_none(), "{v}");
    let malformed = &iface::verify_cases(1)[37..];
    let v = verify(p.as_bytes(), malformed, &c);
    assert_eq!(
        v["detail"], "malformed[0]: expected an error, got an evaluator panic",
        "{v}"
    );
    // Through the binary: the candidate's failure, exit 1.
    let d = Dir::new("panic", Some(&p), Some(BASE));
    let (code, v) = run(VERIFY, &d, &[("CB_SEED", "1")]);
    assert_eq!(code, 1, "{v}");
    assert_eq!(v["detail"], "edge[0]: expected 5, got an evaluator panic");
}

#[test] // the crate's own limits are never an expected error
fn the_evaluators_own_overflow_is_never_an_expected_error() {
    // constrData with tag -1: the crate's "overflow" (a tag must fit a u64);
    // the node fails too (run 47484665294 of PR #125 of
    // Ryun1/auto-research-challenge-builder), with another error.
    let src = "(program 1.1.0 (lam a (lam b \
               [[(builtin constrData) (con integer -1)] (con (list data) [])])))";
    let p = uplc::parser::program(src).unwrap().to_debruijn().unwrap();
    let p = hex(&p.to_flat().unwrap());
    let malformed = &iface::verify_cases(1)[37..];
    let v = verify(p.as_bytes(), malformed, &mainnet().unwrap());
    assert_eq!(
        v["detail"],
        "malformed[0]: expected an error, got an error the judge does not accept (overflow)",
        "{v}"
    );
    let overflow = Outcome::Error {
        code: "overflow",
        message: "overflow: a builtin overflowed".into(),
        budget_exceeded: false,
    };
    for e in [
        Expect::Error,
        Expect::IntOrError(1.into()),
        Expect::BoolOrError(true),
    ] {
        assert!(check_expect(&e, &overflow).is_err(), "{e:?}");
    }
}

#[test] // node-rejects is never an expected error, end to end
fn a_call_the_node_rejects_is_never_an_expected_error() {
    // The program slices with a start of 2^63: the pinned evaluator returns a
    // bytestring, the node fails converting the start to an Int. The judge
    // reports node-rejects, and a case expecting an error still fails.
    let src = "(program 1.1.0 (lam a (lam b \
               [[[(builtin sliceByteString) (con integer 9223372036854775808)] \
               (con integer 1)] (con bytestring #00)])))";
    let p = uplc::parser::program(src).unwrap().to_debruijn().unwrap();
    let p = hex(&p.to_flat().unwrap());
    let malformed = &iface::verify_cases(1)[37..];
    let v = verify(p.as_bytes(), malformed, &mainnet().unwrap());
    assert_eq!(
        v["detail"],
        "malformed[0]: expected an error, got an error the judge does not accept (node-rejects)",
        "{v}"
    );
    let rejected = Outcome::Error {
        code: uplc_kit::eval::NODE_REJECTS,
        message: "node-rejects".into(),
        budget_exceeded: false,
    };
    for e in [
        Expect::Error,
        Expect::IntOrError(1.into()),
        Expect::BoolOrError(true),
    ] {
        assert!(check_expect(&e, &rejected).is_err(), "{e:?}");
    }
    assert!(!uplc_kit::eval::EVALUATION_ERROR_CODES.contains(&uplc_kit::eval::NODE_REJECTS));
}

#[test]
fn labels_count_within_each_class_in_one_pass() {
    let cases = iface::verify_cases(1);
    let all = harness::labels(&cases);
    assert_eq!(all.len(), 38);
    assert_eq!((all[0].as_str(), all[4].as_str()), ("edge[0]", "edge[4]"));
    assert_eq!(
        (all[5].as_str(), all[36].as_str()),
        ("salted[0]", "salted[31]")
    );
    assert_eq!(all[37], "malformed[0]");
    for (i, l) in all.iter().enumerate() {
        assert_eq!(l, &harness::label(&cases, i));
    }
}

// The template's toy files. The patches name the slug in
// challenge.toml: the slug token (SLUG between two at-signs) in the kit, the
// challenge's own once `cb new` has substituted it, so this test passes in
// both.
#[test]
fn the_shipped_files_are_the_toy() {
    let kit = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let read = |p: &str| std::fs::read_to_string(format!("{kit}/{p}")).unwrap();
    assert_eq!(read("baseline/program.flat.hex"), format!("{BASE}\n"));
    assert_eq!(read("reference/program.flat.hex"), format!("{BASE}\n"));
    // The baseline's source encodes to the baseline, as `uplc-judge import`
    // encodes text (parse, de Bruijn, flat).
    let src = read("baseline/src/toy.uplc");
    let p = uplc::parser::program(&src).unwrap().to_debruijn().unwrap();
    assert_eq!(hex(&p.to_flat().unwrap()), BASE);
    let spec = read("challenge.toml");
    let slug = spec
        .lines()
        .find_map(|l| l.trim_start().strip_prefix("slug"))
        .and_then(|rest| rest.split('"').nth(1))
        .expect("challenge.toml names a slug");
    // The slug token appears only where `cb new` must substitute it (none
    // remain once it has).
    let token = concat!("@", "SLUG", "@");
    let mut holders = Vec::new();
    let mut todo = vec![std::path::PathBuf::from(kit)];
    while let Some(dir) = todo.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let rel = path
                .strip_prefix(kit)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            if path.is_dir() {
                if !matches!(rel.as_str(), "judge/target" | "judge/bin") {
                    todo.push(path);
                }
            } else if std::fs::read(&path)
                .unwrap()
                .windows(token.len())
                .any(|w| w == token.as_bytes())
            {
                holders.push(rel);
            }
        }
    }
    let intended = [
        "challenge.toml",
        "PROMPT.md",
        "SUBMITTING.md",
        "preflight/broken/off-by-one.patch",
        "preflight/broken/partial.patch",
        "preflight/broken/constant.patch",
    ];
    for h in &holders {
        assert!(
            intended.contains(&h.as_str()),
            "{h} mentions the slug token"
        );
    }
    for (name, plus) in [
        ("off-by-one", OBO),
        ("partial", PARTIAL),
        ("constant", CONSTANT),
    ] {
        let p = read(&format!("preflight/broken/{name}.patch"));
        let head = format!("Challenge: {slug}\nBuilds-on: baseline\nSummary: broken: ");
        assert!(p.starts_with(&head), "{name}");
        assert!(p.contains(&format!("\n-{BASE}\n+{plus}\n")), "{name}");
    }
}

// ---- the wrapper: fidelity_wrapper_fee, reported, never ranked ----

/// The toy wrapper, located from this crate's directory (never the working
/// directory).
fn wrapper_hex() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../wrapper/wrapper.flat.hex"
    ))
    .unwrap()
}

/// A textual program as flat hex.
fn encode(src: &str) -> String {
    let p = uplc::parser::program(src).unwrap().to_debruijn().unwrap();
    hex(&p.to_flat().unwrap())
}

// Measured with the pinned evaluator; the fees in 1e-7 lovelace
// (mem × 577,000 + cpu × 721):
//   FAST wrapped: 9,116 × 577,000 + 2,783,127 × 721
//               = 5,259,932,000 + 2,006,634,567 = 7,266,566,567 (726.6566567)
// The brief's 726.6566567 is this execution fee alone.
#[test]
fn wrapper_fee_on_the_toy() {
    let c = mainnet().unwrap();
    let w = read_program(&wrapper_hex(), &c).unwrap();
    assert_eq!(w.flat.len(), 62);
    let ctx = SpendContext::minimal(Some(data::int(&2.into())), data::int(&3.into())).to_data();
    let run = |hex_prog: &str| {
        let p = read_program(hex_prog.as_bytes(), &c).unwrap();
        evaluate_cases(&p, Some(&w), &[vec![ctx.clone()]], &c, c.eval_cap())
            .unwrap()
            .remove(0)
    };
    let b = run(BASE);
    assert_eq!(
        (b.outcome, b.used),
        (
            Outcome::Unit,
            ExUnits {
                cpu: 2_948_335,
                mem: 9_518
            }
        )
    );
    let f = run(FAST);
    assert_eq!(f.outcome, Outcome::Unit);
    assert_eq!(
        f.used,
        ExUnits {
            cpu: 2_783_127,
            mem: 9_116
        }
    );
    assert_eq!(c.fee_e7(f.used), 7_266_566_567); // 726.6566567 lovelace
    let k = run(CONSTANT);
    assert!(matches!(
        k.outcome,
        Outcome::Error {
            budget_exceeded: false,
            ..
        }
    ));
    assert_eq!(
        k.used,
        ExUnits {
            cpu: 1_280_431,
            mem: 550
        }
    );
}

// The fee of a wrapped run is its execution fee plus the
// reference-script fee of the candidate's bytes and the wrapper's, each
// wrapped once as a CBOR bytestring (as `uplc-judge eval --wrapper` charges):
//   FAST:    14 + 1 = 15 bytes × 15 = 225 lovelace
//   wrapper: 62 + 2 = 64 bytes × 15 = 960 lovelace
//   fidelity_wrapper_fee = 726.6566567 + 225 + 960 = 1,911.6566567
//   (19,116,566,567 in 1e-7 lovelace); every toy case costs the same.
#[test]
fn wrapper_reports_an_error_not_a_fee_when_the_candidate_is_wrong() {
    // bench on CONSTANT is already an Err (wrong workload answers), so test the helper bench calls.
    let c = mainnet().unwrap();
    let w = wrapper_hex();
    let m = wrapper_metric(CONSTANT.as_bytes(), &w, &iface::wrapper_cases(1), &c);
    assert_eq!(m["fidelity_wrapper_fee"], Value::Null);
    assert_eq!(m["fidelity_wrapper_exec_fee"], Value::Null);
    assert!(
        m["fidelity_wrapper_error"]
            .as_str()
            .unwrap()
            .starts_with("case 0:"),
        "{m:?}"
    );
    let m = wrapper_metric(FAST.as_bytes(), &w, &iface::wrapper_cases(1), &c);
    assert!(
        (m["fidelity_wrapper_exec_fee"].as_f64().unwrap() - 726.6566567).abs() < 1e-9,
        "{m:?}"
    );
    assert!(
        (m["fidelity_wrapper_fee"].as_f64().unwrap() - 1_911.6566567).abs() < 1e-9,
        "{m:?}"
    );
    assert_eq!(
        m["fidelity_wrapper_fee"].as_f64(),
        Some(19_116_566_567.0 / 1e7)
    );
    assert!(m.get("fidelity_wrapper_error").is_none(), "{m:?}");
    // Every wrapper failure is a null fee and a reason, never a panic.
    let bad = [
        (
            FAST.as_bytes(),
            &b"0101"[..],
            "the wrapper: program refused (",
        ),
        (&b"zz"[..], &w[..], "the candidate: program refused ("),
    ];
    for (cand, wrap, want) in bad {
        let m = wrapper_metric(cand, wrap, &iface::wrapper_cases(1), &c);
        assert_eq!(m["fidelity_wrapper_fee"], Value::Null);
        assert!(
            m["fidelity_wrapper_error"]
                .as_str()
                .unwrap()
                .starts_with(want),
            "{m:?}"
        );
    }
    let m = wrapper_metric(FAST.as_bytes(), &w, &[], &c);
    assert_eq!(
        m["fidelity_wrapper_error"],
        "the challenge has no wrapper cases"
    );
}

#[test]
fn the_wrapper_cases_are_a_function_of_the_seed() {
    let cases = iface::wrapper_cases(1);
    assert_eq!(cases.len(), 4);
    assert_eq!(cases, iface::wrapper_cases(1));
    assert_ne!(cases, iface::wrapper_cases(2));
    // SpendContext::minimal(Some(I a), I b) with a, b in [1, 2^62).
    let bound = BigInt::from(1u8) << 62;
    for seed in 0..50 {
        for case in iface::wrapper_cases(seed) {
            let in_range = |d: &uplc::PlutusData| match d {
                uplc::PlutusData::BigInt(uplc::BigInt::Int(i)) => {
                    let v = BigInt::from(i128::from(*i));
                    v >= BigInt::from(1u8) && v < bound
                }
                other => panic!("{other:?}"),
            };
            let uplc::PlutusData::Constr(ctx) = &case.context else {
                panic!("{case:?}")
            };
            let fields = ctx.fields.iter().cloned().collect::<Vec<_>>();
            assert!(in_range(&fields[1]), "{case:?}");
            let uplc::PlutusData::Constr(info) = &fields[2] else {
                panic!("{case:?}")
            };
            let uplc::PlutusData::Constr(datum) = &info.fields[1] else {
                panic!("{case:?}")
            };
            assert!(in_range(&datum.fields[0]), "{case:?}");
            assert_eq!(
                case.context,
                SpendContext::minimal(Some(datum.fields[0].clone()), fields[1].clone()).to_data()
            );
        }
    }
}

const WRAPPER_CASES: &str = env!("CARGO_BIN_EXE_wrapper-cases");

#[test]
fn wrapper_cases_prints_the_contexts_for_the_differential() {
    let out = |args: &[&str]| {
        let o = Command::new(WRAPPER_CASES).args(args).output().unwrap();
        let s = String::from_utf8(o.stdout).unwrap();
        assert_eq!(s.lines().count(), 1, "{s:?}");
        (
            o.status.code().unwrap(),
            serde_json::from_str::<Value>(&s).unwrap(),
        )
    };
    let (code, v) = out(&["--seed", "1"]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(out(&["--seed", "1"]).1, v);
    assert_ne!(out(&["--seed", "2"]).1, v);
    let cases = v["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 4);
    for (i, (case, want)) in cases.iter().zip(iface::wrapper_cases(1)).enumerate() {
        assert_eq!(case["id"], format!("w{i}"));
        let args = case["args"].as_array().unwrap();
        assert_eq!(args.len(), 1);
        assert_eq!(args[0]["cbor"], data::to_cbor_hex(&want.context));
        assert_eq!(data::from_json(&args[0]).unwrap(), want.context);
    }
    for bad in [
        &[][..],
        &["--seed"],
        &["--seed", "x"],
        &["--seed", "1", "2"],
    ] {
        let (code, v) = out(bad);
        assert_eq!(code, 2, "{bad:?}: {v}");
        assert!(v["error"].as_str().unwrap().starts_with("usage"), "{v}");
    }
}

#[test]
fn the_wrapper_text_encodes_to_the_wrapper() {
    let src = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../wrapper/wrapper.uplc"
    ))
    .unwrap();
    assert_eq!(
        format!("{}\n", encode(&src)),
        String::from_utf8(wrapper_hex()).unwrap()
    );
    assert_eq!(iface::WRAPPER, "judge/wrapper/wrapper.flat.hex");
}

/// Writes `judge/wrapper/wrapper.flat.hex` into a test challenge directory.
fn put_wrapper(d: &Dir, hex: &[u8]) {
    let w = d.0.join("judge/wrapper");
    std::fs::create_dir_all(&w).unwrap();
    std::fs::write(w.join("wrapper.flat.hex"), hex).unwrap();
}

#[test]
fn bench_reports_the_wrapper_fee_and_never_fails_on_the_wrapper() {
    // With the toy wrapper: the fee of the wrapped runs (see above).
    let d = Dir::new("wrapped", Some(FAST), Some(BASE));
    put_wrapper(&d, &wrapper_hex());
    let (code, v) = run(BENCH, &d, &[("CB_SEED", "1")]);
    assert_eq!(code, 0, "{v}");
    let m = &v["metrics"];
    assert_eq!(m["fee_ratio"].as_f64(), Some(1.2727253149616768), "{m}");
    assert_eq!(
        m["fidelity_wrapper_fee"].as_f64(),
        Some(19_116_566_567.0 / 1e7)
    );
    assert_eq!(
        m["fidelity_wrapper_exec_fee"].as_f64(),
        Some(7_266_566_567.0 / 1e7)
    );
    assert!(m.get("fidelity_wrapper_error").is_none(), "{m}");

    // No judge/wrapper/: the same score, a null fee and the missing file named.
    let d = Dir::new("unwrapped", Some(FAST), Some(BASE));
    let (code, v) = run(BENCH, &d, &[("CB_SEED", "1")]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["metrics"]["fee_ratio"].as_f64(), Some(1.2727253149616768));
    assert_eq!(v["metrics"]["fidelity_wrapper_fee"], Value::Null);
    assert_eq!(
        v["metrics"]["fidelity_wrapper_error"],
        "cannot read judge/wrapper/wrapper.flat.hex"
    );

    // A candidate right on the whole workload that fails inside the wrapper
    // (this wrapper hands it the context itself, which is not an integer):
    // it still scores, with a null fee and the reason.
    let d = Dir::new("fails-wrapped", Some(FAST), Some(BASE));
    put_wrapper(
        &d,
        encode("(program 1.1.0 (lam f (lam ctx [f ctx ctx])))").as_bytes(),
    );
    let (code, v) = run(BENCH, &d, &[("CB_SEED", "1")]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["metrics"]["fee_ratio"].as_f64(), Some(1.2727253149616768));
    assert_eq!(v["metrics"]["fidelity_wrapper_fee"], Value::Null);
    let e = v["metrics"]["fidelity_wrapper_error"].as_str().unwrap();
    assert!(e.starts_with("case 0: expected unit, got error ("), "{e}");
    // A refused wrapper: the same.
    put_wrapper(&d, b"zz");
    let (code, v) = run(BENCH, &d, &[("CB_SEED", "1")]);
    assert_eq!(code, 0, "{v}");
    assert!(v["metrics"]["fidelity_wrapper_error"]
        .as_str()
        .unwrap()
        .starts_with("the wrapper: program refused ("));
}

#[test]
fn a_wrapper_past_its_time_limit_is_a_null_fee_not_a_failure() {
    // Debug builds only (the limits cannot be lowered in release). The
    // wrapper conses until the evaluation cap stops it (19 s in release,
    // longer in debug); the reference and the candidate take milliseconds.
    if !cfg!(debug_assertions) {
        return;
    }
    let slow = encode(
        "(program 1.1.0 (lam g (lam ctx \
        [[(lam f [(lam x [f (lam v [[x x] v])]) (lam x [f (lam v [[x x] v])])]) \
          (lam rec (lam acc [rec [[(force (builtin mkCons)) (con integer 1)] acc]]))] \
         (con (list integer) [])])))",
    );
    let d = Dir::new("slow-wrapper", Some(FAST), Some(BASE));
    put_wrapper(&d, slow.as_bytes());
    for limits in ["10000,600000", "600000,10000"] {
        let env = [("CB_SEED", "1"), ("UPLC_KIT_TEST_LIMITS_MS", limits)];
        let (code, v) = run(BENCH, &d, &env);
        assert_eq!(code, 0, "{limits}: {v}");
        assert_eq!(v["metrics"]["fee_ratio"].as_f64(), Some(1.2727253149616768));
        assert_eq!(v["metrics"]["fidelity_wrapper_fee"], Value::Null);
        assert_eq!(
            v["metrics"]["fidelity_wrapper_error"],
            "time limit exceeded at wrapper case 0"
        );
        assert_eq!(v["n"], 64);
    }
}

#[test]
fn the_wrapper_has_its_own_time_limit_within_cbs_hour() {
    let secs = |l: uplc_kit::watchdog::Limits| (l.case.as_secs_f64(), l.total.as_secs_f64());
    // The toy's 4 wrapper cases: 60 + 4 × 0.8 s, after the two 111.2 s phases.
    let w = harness::wrapper_phase_limits(&iface::wrapper_cases(1));
    assert_eq!(secs(w), (63.2, 63.2));
    let bench_total = 2.0 * secs(harness::bench_phase_limits(&iface::workload(1))).1 + secs(w).1;
    assert!(bench_total < 3_600.0, "{bench_total}");
    // With 4 wrapper cases the judge's own messages win over cb's 3,600 s up
    // to a workload of 2,135: 2 × (60 + 0.8 n) + 63.2 ≤ 3,600.
    let all = |n: usize| {
        2.0 * iface::TIME_LIMITS.for_cases(n).total.as_secs_f64()
            + iface::TIME_LIMITS.for_cases(4).total.as_secs_f64()
    };
    assert!(all(2_135) <= 3_600.0 && all(2_136) > 3_600.0);
}

// The ledger prices a transaction's reference
// scripts by their total size, so the first tier (25,600 bytes) applies to
// the candidate's and the wrapper's bytes together, each counted with its
// CBOR header (3 bytes from 256 bytes of flat on).
#[test]
fn the_wrapper_fee_tier_counts_both_scripts_together() {
    let c = mainnet().unwrap();
    // 16,384 + 3 + 9,210 + 3 = 25,600: still linear; one byte more is not.
    assert_eq!(
        c.ref_scripts_fee_e7(&[16_384, 9_210]),
        25_600 * 15 * 10_000_000
    );
    assert_eq!(c.ref_scripts_fee_e7(&[16_384, 9_211]), u128::MAX);
    assert_eq!(c.ref_scripts_fee_e7(&[9_211, 16_384]), u128::MAX);
    // Each alone is far below the tier.
    assert_ne!(c.ref_script_fee_e7(16_384), u128::MAX);
    assert_ne!(c.ref_script_fee_e7(9_211), u128::MAX);
    // The toy: (14 + 1) + (62 + 2) bytes.
    assert_eq!(c.ref_scripts_fee_e7(&[14, 62]), 79 * 15 * 10_000_000);
    // End to end: two programs each under the 16,384-byte cap, together past
    // the tier, give a null fee with the reason (checked before evaluating).
    let padded = |head: &str, pad: usize| {
        encode(&format!(
            "(program 1.1.0 {head} [(lam p x) (con bytestring #{})])))",
            "00".repeat(pad)
        ))
    };
    let candidate = padded("(lam x (lam b", 16_000);
    let wrapper = padded("(lam f (lam x", 9_600);
    let (cl, wl) = (candidate.len() / 2, wrapper.len() / 2);
    assert!(cl <= 16_384 && wl <= 16_384, "{cl} {wl}");
    assert!(cl + 3 + wl + 3 > 25_600, "{cl} {wl}");
    let m = wrapper_metric(
        candidate.as_bytes(),
        wrapper.as_bytes(),
        &iface::wrapper_cases(1),
        &c,
    );
    assert_eq!(m["fidelity_wrapper_fee"], Value::Null);
    assert_eq!(
        m["fidelity_wrapper_error"],
        "the candidate and the wrapper together are past the reference-script fee's first tier"
    );
    // The ranked fee counts the candidate alone: unchanged by any wrapper.
    let v = bench(FAST.as_bytes(), BASE.as_bytes(), &iface::workload(1), &c).unwrap();
    assert_eq!(v["metrics"]["fee_ratio"].as_f64(), Some(1.2727253149616768));
}

// The wrapper's cases are built inside the
// third phase; a panic in the challenge's wrapper_cases is a null fee.
#[test]
fn a_panicking_wrapper_cases_is_a_null_fee_not_a_failure() {
    let c = mainnet().unwrap();
    let wrapper = concat!(env!("CARGO_MANIFEST_DIR"), "/../wrapper/wrapper.flat.hex");
    let m = harness::wrapper_phase(
        FAST.as_bytes(),
        wrapper,
        || panic!("a maker's bug"),
        &c,
        None,
    );
    assert_eq!(m["fidelity_wrapper_fee"], Value::Null);
    assert_eq!(
        m["fidelity_wrapper_error"],
        "the challenge's wrapper_cases panicked"
    );
    let m = harness::wrapper_phase(
        FAST.as_bytes(),
        wrapper,
        || iface::wrapper_cases(1),
        &c,
        None,
    );
    assert_eq!(
        m["fidelity_wrapper_fee"].as_f64(),
        Some(19_116_566_567.0 / 1e7)
    );
    let m = harness::wrapper_phase(
        FAST.as_bytes(),
        "no/such/wrapper.flat.hex",
        || iface::wrapper_cases(1),
        &c,
        None,
    );
    assert_eq!(
        m["fidelity_wrapper_error"],
        "cannot read no/such/wrapper.flat.hex"
    );
}

// What the differential and a maker do by hand,
// through the binaries: wrapper-cases --seed 1 into uplc-judge eval
// --wrapper, BASE inside the toy wrapper.
#[test]
fn wrapper_cases_output_is_a_cases_file_for_eval_wrapper() {
    let judge = Path::new(WRAPPER_CASES).with_file_name("uplc-judge");
    assert!(
        judge.exists(),
        "{} is built by `cargo test` in judge/ (the whole workspace)",
        judge.display()
    );
    let d = Dir::new("wrapper-cases-eval", Some(BASE), None);
    let o = Command::new(WRAPPER_CASES)
        .args(["--seed", "1"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0));
    let cases = d.0.join("wc.json");
    std::fs::write(&cases, &o.stdout).unwrap();
    let wrapper = d.0.join("wrapper.flat.hex");
    std::fs::write(&wrapper, wrapper_hex()).unwrap();
    let o = Command::new(&judge)
        .args(["eval", "--program"])
        .arg(d.0.join("candidate/program.flat.hex"))
        .arg("--cases")
        .arg(&cases)
        .arg("--wrapper")
        .arg(&wrapper)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(o.status.code(), Some(0), "{v}");
    for c in v["cases"].as_array().unwrap() {
        assert_eq!(c["result"], serde_json::json!({"unit": true}), "{c}");
        assert_eq!(
            (&c["cpu"], &c["mem"]),
            (&serde_json::json!(2_948_335), &serde_json::json!(9_518))
        );
    }
    let s = &v["summary"];
    assert_eq!(s["n"], 4);
    assert_eq!(s["fee_mean_lovelace"].as_f64(), Some(761.7635535));
    // (18 + 1) + (62 + 2) bytes at 15 lovelace.
    assert_eq!(s["ref_script_fee_lovelace"].as_f64(), Some(1_245.0));
    assert_eq!(s["total_fee_mean_lovelace"].as_f64(), Some(2_006.7635535));
    // bench's wrapper metric on the same cases prints the same digits (one
    // mean, `Costs::mean_lovelace`).
    let m = wrapper_metric(
        BASE.as_bytes(),
        &wrapper_hex(),
        &iface::wrapper_cases(1),
        &mainnet().unwrap(),
    );
    assert_eq!(m["fidelity_wrapper_fee"], s["total_fee_mean_lovelace"]);
    assert_eq!(m["fidelity_wrapper_exec_fee"], s["fee_mean_lovelace"]);
}
