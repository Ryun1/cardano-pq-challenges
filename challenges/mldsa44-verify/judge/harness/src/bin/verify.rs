//! `verifier/run`: the candidate's runners (built by `build.sh` into .bin/)
//! against the seed's verify cases (`cases::verify_cases`) and differential
//! set (`cases::differential`), after the frozen reference has given every
//! expected answer on both (two oracles: the generator checked each case
//! against the `ml-dsa` crate when it made it).
//!
//! The code paths: `portable` (`mldsa44_verify`) and, when the candidate's
//! object defines the host's native entry (`mldsa44_verify_<arch>`),
//! `native`; every build must agree on whether it does. Passes, in order,
//! the first failure the verdict: the gcc build (the scored one) on each
//! path; the differential set on each path of the gcc build, whose answers
//! must be identical between the paths and right; the clang build, the
//! ASan + UBSan build, memcheck on the gcc build and the constant-time check
//! (the ct build under memcheck, inputs undefined), each on each path; the
//! stack limit on each path.
use ckit::runner::{self, Checked, CodePath, Fail};
use ckit::{policy, toolchain};
use harness::cases::{self, MlDsaCase};
use harness::judge::{self, verdict};
use std::path::Path;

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

/// The first differential case where the two paths' answers differ from
/// each other or from the expectation, said precisely.
fn first_disagreement(
    cases: &[MlDsaCase],
    names: &[String],
    portable: &[i64],
    native: &[i64],
) -> Option<String> {
    (0..cases.len()).find_map(|i| {
        let (p, n, want) = (portable[i], native[i], cases[i].expect as i64);
        let at = format!("differential case {i}, {}", names[i]);
        if p != n {
            Some(format!(
                "{at}: the paths disagree: portable returned {p}, native returned {n} \
                 (expected {want})"
            ))
        } else if p != want {
            Some(format!("{at}: both paths returned {p}, expected {want}"))
        } else {
            None
        }
    })
}

fn run_or_die<T>(what: &str, r: Result<T, Fail>) -> T {
    match r {
        Ok(v) => v,
        Err(Fail::Candidate(e)) => verdict(false, false, &format!("{what}: {e}")),
        Err(Fail::Infra(e)) => verdict(false, true, &format!("{what}: {e}")),
    }
}

/// The reference's answers on `bytes` must be every expectation, on both
/// paths; anything else is the judge's failure.
fn reference_agrees(exe: &Path, cases: &[MlDsaCase], names: &[String], bytes: &[u8], root: &Path) {
    for path in CodePath::BOTH {
        match runner::check(exe, path, bytes, cases.len(), root, judge::NATIVE_LIMIT) {
            Ok(c) => {
                if let Some(w) = first_wrong(cases, names, &c.answers) {
                    verdict(
                        false,
                        true,
                        &format!("the reference ({path} path) disagrees with the generator: {w}"),
                    );
                }
            }
            Err(e) => verdict(
                false,
                true,
                &format!("the reference failed ({path} path): {}", e.text()),
            ),
        }
    }
}

fn main() {
    judge::on_panic(judge::Shape::Verdict);
    let root = std::env::current_dir().expect("cwd");
    let seed = judge::seed().unwrap_or_else(|e| verdict(false, true, &e));
    let cases = cases::verify_cases(seed);
    let case_names = names(&cases);
    let bytes = runner::encode(&cases.iter().map(MlDsaCase::input).collect::<Vec<_>>());
    let n = cases.len();
    let diff = cases::differential(seed);
    let diff_names = names(&diff);
    let diff_bytes = runner::encode(&diff.iter().map(MlDsaCase::input).collect::<Vec<_>>());

    // The reference must agree with every expectation: else the judge is wrong.
    let reference = root.join(judge::REFERENCE_BIN).join("gcc");
    reference_agrees(&reference, &cases, &case_names, &bytes, &root);
    reference_agrees(&reference, &diff, &diff_names, &diff_bytes, &root);

    let bin = root.join(judge::CANDIDATE_BIN);
    let exe = |r: &str| bin.join(r);
    // The paths: native too when the scored build defines the native entry,
    // and every build must say the same.
    let entry = run_or_die(
        "gcc build",
        runner::native_entry(&exe("gcc"), &root, judge::NATIVE_LIMIT),
    );
    for r in ["clang", "asan", "ct"] {
        let e = run_or_die(
            &format!("{r} build"),
            runner::native_entry(&exe(r), &root, judge::NATIVE_LIMIT),
        );
        if e != entry {
            verdict(
                false,
                false,
                &format!(
                    "the {r} build's native entry is {e:?}, the gcc build's {entry:?}: every \
                     build must compile the same code"
                ),
            );
        }
    }
    let paths: Vec<CodePath> = if entry.is_some() {
        CodePath::BOTH.to_vec()
    } else {
        vec![CodePath::Portable]
    };

    let checked = |what: &str, path: CodePath, r: Result<Checked, Fail>| -> Checked {
        let what = format!("{what}, {path} path");
        let c = run_or_die(&what, r);
        if let Some(w) = first_wrong(&cases, &case_names, &c.answers) {
            verdict(false, false, &format!("{what}: {w}"));
        }
        c
    };
    let mut stacks = Vec::new();
    for &p in &paths {
        let c = checked(
            "gcc build",
            p,
            runner::check(&exe("gcc"), p, &bytes, n, &root, judge::NATIVE_LIMIT),
        );
        stacks.push((p, c.stack));
    }

    // The differential: every path of the gcc build on the same cases.
    let mut answers = Vec::new();
    for &p in &paths {
        let c = run_or_die(
            &format!("differential, gcc build, {p} path"),
            runner::check(
                &exe("gcc"),
                p,
                &diff_bytes,
                diff.len(),
                &root,
                judge::NATIVE_LIMIT,
            ),
        );
        answers.push(c.answers);
    }
    let other = answers.last().unwrap();
    if let Some(d) = first_disagreement(&diff, &diff_names, &answers[0], other) {
        verdict(false, false, &d);
    }

    for &p in &paths {
        checked(
            "clang build",
            p,
            runner::check(&exe("clang"), p, &bytes, n, &root, judge::NATIVE_LIMIT),
        );
    }
    for &p in &paths {
        checked(
            "ASan + UBSan build",
            p,
            runner::check(&exe("asan"), p, &bytes, n, &root, judge::NATIVE_LIMIT),
        );
    }
    for &p in &paths {
        checked(
            "memcheck (gcc build)",
            p,
            runner::memcheck(&exe("gcc"), p, &bytes, n, &root, judge::VALGRIND_LIMIT),
        );
    }
    for &p in &paths {
        checked(
            "constant time (inputs undefined under memcheck; RULES.md option B)",
            p,
            runner::memcheck(&exe("ct"), p, &bytes, n, &root, judge::VALGRIND_LIMIT),
        );
    }
    for &(p, s) in &stacks {
        if s > judge::STACK_LIMIT {
            verdict(
                false,
                false,
                &format!(
                    "stack, {p} path: {s} bytes used, at most {} (RULES.md)",
                    judge::STACK_LIMIT
                ),
            );
        }
    }

    // The other architecture's native path, emulated (x86_64 judges only).
    if let Some(exe) = ckit::emulate::runner(&bin) {
        let (sd, sn) = (
            ckit::emulate::slice(&diff),
            ckit::emulate::slice(&diff_names),
        );
        let sb = runner::encode(&sd.iter().map(MlDsaCase::input).collect::<Vec<_>>());
        for (what, cs, ns, b) in [
            ("verify cases", &cases, &case_names, &bytes),
            ("differential", &sd, &sn, &sb),
        ] {
            let what = format!("aarch64 native path, emulated, {what}");
            let got = run_or_die(
                &what,
                ckit::emulate::check(&exe, b, cs.len(), &root, judge::VALGRIND_LIMIT),
            );
            if let Some(w) = first_wrong(cs, ns, &got) {
                verdict(false, false, &format!("{what}: {w}"));
            }
        }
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
        layout_phases: &judge::LAYOUT_PHASES,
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
    let path_list = match &entry {
        Some(sym) => format!("the portable and native ({sym}) paths"),
        None => "the portable path (no native entry)".to_string(),
    };
    let stack_list: Vec<String> = stacks
        .iter()
        .map(|(p, s)| format!("{s} bytes ({p})"))
        .collect();
    verdict(
        true,
        false,
        &format!(
            "{n} cases (seed {seed}) on {path_list}: the gcc, clang and sanitizer builds, \
             memcheck and the constant-time check; {} differential cases, identical on every \
             path; stack {}; PQV_DECLASSIFY at: {listed}",
            diff.len(),
            stack_list.join(", ")
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(expect: bool) -> MlDsaCase {
        MlDsaCase {
            class: "differential",
            what: "x".into(),
            pk: vec![],
            msg: vec![],
            sig: vec![],
            expect,
        }
    }

    #[test]
    fn disagreements_are_reported_precisely() {
        let c = vec![case(true), case(false), case(false)];
        let n = names(&c);
        assert_eq!(first_disagreement(&c, &n, &[1, 0, 0], &[1, 0, 0]), None);
        let d = first_disagreement(&c, &n, &[1, 0, 0], &[1, 0, 1]).unwrap();
        assert!(
            d.starts_with(
                "differential case 2, differential[2] (x): the paths disagree: \
                           portable returned 0, native returned 1 (expected 0)"
            ),
            "{d}"
        );
        let d = first_disagreement(&c, &n, &[1, 1, 0], &[1, 1, 0]).unwrap();
        assert!(
            d.contains("case 1") && d.contains("both paths returned 1, expected 0"),
            "{d}"
        );
        // With one path, the same answers are compared with themselves.
        let a = [0, 0, 0];
        assert!(first_disagreement(&c, &n, &a, &a)
            .unwrap()
            .contains("case 0"));
    }
}
