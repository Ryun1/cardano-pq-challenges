//! How long the slowest legitimate case takes: loops that run until the
//! evaluation cap stops them, each doing a different kind of cheap work. The
//! harness's wall-clock limits (`uplc_kit::watchdog`) are chosen from these.
//! Run in release, by hand:
//! `cargo test --release --manifest-path kits/uplc/judge/Cargo.toml -p harness --test time_limits -- --ignored --nocapture`

use std::time::Instant;
use uplc_kit::costs::mainnet;
use uplc_kit::eval::evaluate;
use uplc_kit::program::read_program;

/// A loop that never stops by itself: `acc := step(acc)` forever.
fn forever(step: &str, init: &str) -> String {
    format!(
        "(program 1.1.0 [[(lam f [(lam x [f (lam v [[x x] v])]) (lam x [f (lam v [[x x] v])])]) \
         (lam rec (lam acc [rec {step}]))] {init}])"
    )
}

/// Loops whose cost grows faster than their charge: uplc copies the whole list on every `mkCons`, so
/// n conses take n² time while the model charges n. These are measured at 1/100 and 1/10 of the cap
/// only (a run to the cap takes hours); the per-case limit stops them.
const QUADRATIC: [&str; 2] = ["cons onto a list", "cons Data onto a Data list"];

#[test]
#[ignore]
fn measure_loops_that_run_to_the_cap() {
    let c = mainnet().unwrap();
    let programs = [
        ("omega", "(program 1.1.0 [(lam x [x x]) (lam x [x x])])".to_string()),
        (
            "count up (addInteger)",
            forever("[[(builtin addInteger) acc] (con integer 1)]", "(con integer 0)"),
        ),
        (
            "sha2_256 of 32 bytes",
            forever("[(builtin sha2_256) acc]", "(con bytestring #00)"),
        ),
        (
            "cons onto a list",
            forever(
                "[[(force (builtin mkCons)) (con integer 1)] acc]",
                "(con (list integer) [])",
            ),
        ),
        (
            "iData/unIData round trip",
            forever(
                "[(builtin unIData) [(builtin iData) acc]]",
                "(con integer 123456789)",
            ),
        ),
        (
            "equalsData on a small constr",
            forever(
                "[(lam b acc) [[(builtin equalsData) (con data (Constr 0 [I 1, B #00, List [I 2, I 3]]))] (con data (Constr 0 [I 1, B #00, List [I 2, I 3]]))]]",
                "(con unit ())",
            ),
        ),
        (
            "blake2b_224 of 28 bytes",
            forever("[(builtin blake2b_224) acc]", "(con bytestring #00)"),
        ),
        (
            "append a byte to a bytestring",
            forever("[[(builtin appendByteString) acc] (con bytestring #00)]", "(con bytestring #)"),
        ),
        (
            "cons Data onto a Data list",
            forever(
                "[[(force (builtin mkCons)) (con data (I 1))] acc]",
                "(con (list data) [])",
            ),
        ),
        (
            "multiplyInteger of 64-bit words",
            forever(
                "[(lam b acc) [[(builtin multiplyInteger) (con integer 9223372036854775807)] (con integer 9223372036854775807)]]",
                "(con unit ())",
            ),
        ),
    ];
    for (name, src) in programs {
        let p = uplc::parser::program(&src).unwrap().to_debruijn().unwrap();
        let hex: String = p
            .to_flat()
            .unwrap()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let checked = read_program(hex.as_bytes(), &c).unwrap();
        let full = c.eval_cap();
        let at = |k: i64| uplc_kit::costs::ExUnits {
            cpu: full.cpu / k,
            mem: full.mem / k,
        };
        let budgets = if QUADRATIC.contains(&name) {
            vec![("cap/100", at(100)), ("cap/30", at(30)), ("cap/10", at(10))]
        } else {
            vec![("cap/100", at(100)), ("cap", full)]
        };
        for (budget, cap) in budgets {
            let started = Instant::now();
            let e = evaluate(&checked, &[], &c, cap).unwrap();
            let took = started.elapsed();
            eprintln!(
                "{name} to {budget}: {took:?}, cpu {} mem {}, {}",
                e.used.cpu,
                e.used.mem,
                uplc_kit::eval::outcome_json(&e.outcome)
            );
        }
    }
}

/// The slowest honest case at the evaluation cap on the maker's laptop (Apple M2, release build), in
/// milliseconds: the baseline's valid-signature case scaled to the cap (see `iface::TIME_LIMITS`).
/// The loops above reach the cap in about 1.2 s at most, so real verification work is the slow kind.
const T_CAP_MS: u64 = 3_750;

/// The limits leave verify and each bench phase at least 2.5 times the laptop time of a run in which
/// every case sits at the cap (a 2-vCPU runner is taken to be 2 times slower, the rest is slack), and
/// one case at least 3 times a case's time at the cap.
#[test]
fn the_limits_cover_a_run_of_cap_cases() {
    use harness::iface::{self, CLASSES, WORKLOAD_CASES};
    use std::time::Duration;
    let t_cap = Duration::from_millis(T_CAP_MS);
    let cases: usize = CLASSES.iter().map(|(_, n)| n).sum();
    assert_eq!(cases, 94);
    for (what, n) in [("verify", cases), ("a bench phase", WORKLOAD_CASES)] {
        let l = iface::TIME_LIMITS.for_cases(n);
        assert!(
            t_cap.mul_f64(2.5 * n as f64) <= l.total,
            "{what}: {n} cases at the cap take {:?} here, the limit is {:?}",
            t_cap * n as u32,
            l.total
        );
        assert!(3 * t_cap <= l.case, "{what}: a case's limit {:?}", l.case);
    }
}
