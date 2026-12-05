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
        for (budget, cap) in [("cap", c.eval_cap()), ("max_tx", c.max_tx)] {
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
