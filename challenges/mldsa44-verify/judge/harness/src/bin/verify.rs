//! `verifier/run`: the candidate's runners (built by `build.sh` into .bin/)
//! against the seed's 96 cases, after the frozen reference has given every
//! expected answer (two oracles: the generator checked each case against the
//! `ml-dsa` crate when it made it).
//!
//! Passes, in order, each on every case: the gcc build (the scored one), the
//! clang build, the ASan + UBSan build, memcheck on the gcc build, the
//! constant-time check (the ct build under memcheck, inputs undefined), the
//! stack limit. The first failure is the verdict.
use ckit::runner::{self, Checked, Fail};
use ckit::{policy, toolchain};
use harness::cases::{self, MlDsaCase};
use harness::judge::{self, verdict};

fn names(cases: &[MlDsaCase]) -> Vec<String> {
    let mut seen = std::collections::HashMap::new();
    cases
        .iter()
        .map(|c| {
            let k = seen.entry(c.class).or_insert(0usize);
            *k += 1;
            c.name(*k - 1)
        })
        .collect()
}

/// The first case whose answer is not its expected 1 or 0.
fn first_wrong(cases: &[MlDsaCase], names: &[String], got: &[i64]) -> Option<String> {
    cases.iter().zip(got).zip(names).find_map(|((c, &g), n)| {
        let want = c.expect as i64;
        (g != want).then(|| format!("{n}: returned {g}, expected {want}"))
    })
}

fn main() {
    judge::on_panic(judge::Shape::Verdict);
    let root = std::env::current_dir().expect("cwd");
    let seed = judge::seed().unwrap_or_else(|e| verdict(false, true, &e));
    let cases = cases::verify_cases(seed);
    let names = names(&cases);
    let inputs: Vec<_> = cases.iter().map(MlDsaCase::input).collect();
    let bytes = runner::encode(&inputs);
    let n = cases.len();

    // The reference must agree with every expectation: else the judge is wrong.
    let reference = root.join(judge::REFERENCE_BIN).join("gcc");
    match runner::check(&reference, &bytes, n, &root, judge::NATIVE_LIMIT) {
        Ok(c) => {
            if let Some(w) = first_wrong(&cases, &names, &c.answers) {
                verdict(
                    false,
                    true,
                    &format!("the reference disagrees with the generator: {w}"),
                );
            }
        }
        Err(e) => verdict(false, true, &format!("the reference failed: {}", e.text())),
    }

    let bin = root.join(judge::CANDIDATE_BIN);
    let run = |what: &str, r: Result<Checked, Fail>| -> Checked {
        match r {
            Ok(c) => {
                if let Some(w) = first_wrong(&cases, &names, &c.answers) {
                    verdict(false, false, &format!("{what}: {w}"));
                }
                c
            }
            Err(Fail::Candidate(e)) => verdict(false, false, &format!("{what}: {e}")),
            Err(Fail::Infra(e)) => verdict(false, true, &format!("{what}: {e}")),
        }
    };
    let exe = |r: &str| bin.join(r);
    let scored = run(
        "gcc build",
        runner::check(&exe("gcc"), &bytes, n, &root, judge::NATIVE_LIMIT),
    );
    run(
        "clang build",
        runner::check(&exe("clang"), &bytes, n, &root, judge::NATIVE_LIMIT),
    );
    run(
        "ASan + UBSan build",
        runner::check(&exe("asan"), &bytes, n, &root, judge::NATIVE_LIMIT),
    );
    run(
        "memcheck (gcc build)",
        runner::memcheck(&exe("gcc"), &bytes, n, &root, judge::VALGRIND_LIMIT),
    );
    run(
        "constant time (inputs undefined under memcheck; RULES.md option B)",
        runner::memcheck(&exe("ct"), &bytes, n, &root, judge::VALGRIND_LIMIT),
    );
    if scored.stack > judge::STACK_LIMIT {
        verdict(
            false,
            false,
            &format!(
                "stack: {} bytes used, at most {} (RULES.md)",
                scored.stack,
                judge::STACK_LIMIT
            ),
        );
    }

    // The exemptions, for review: where the constant-time build declassifies
    // (the preprocessed ct build, so a macro wrapping PQV_DECLASSIFY is seen).
    let src = root.join(judge::CANDIDATE_SRC);
    let (include, runner_c) = judge::kit(&root);
    let kit = toolchain::Kit {
        symbol: judge::SYMBOL,
        include: &include,
        runner_c: &runner_c,
        stack_limit: judge::STACK_LIMIT,
    };
    let declassify =
        match policy::scan_tree(&src).map(|r| toolchain::scan_units(&kit, "ct", &src, &r)) {
            Ok(Ok(sites)) => sites,
            Ok(Err(e)) | Err(e) => verdict(
                false,
                true,
                &format!("listing PQV_DECLASSIFY: {}", e.join("; ")),
            ),
        };
    let listed = if declassify.is_empty() {
        "none".to_string()
    } else {
        declassify.join(", ")
    };
    verdict(
        true,
        false,
        &format!(
            "{n} cases (seed {seed}) on the gcc, clang and sanitizer builds, memcheck and the \
             constant-time check; stack {} bytes; PQV_DECLASSIFY at: {listed}",
            scored.stack
        ),
    );
}
