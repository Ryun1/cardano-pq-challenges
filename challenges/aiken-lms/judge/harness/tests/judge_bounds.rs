//! What bounds the judge and what happens past each bound, through the
//! binaries and the kit's `verifier/run` and `bench/run`: the memory cap
//! (`memory-limit`), a judge killed by a signal (`judge-died`), and a
//! candidate that does not fit in a transaction (`exceeds-tx-limits`).
//! Generic: nothing here depends on the toy beyond its workload calling the
//! program with two Data arguments, and `baseline/program.flat.hex` being a
//! correct reference.

use harness::{bench, bench_watched, Case, Expect, Failure};
use num_bigint::BigInt;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use uplc_kit::costs::mainnet;
use uplc_kit::data;

const VERIFY: &str = env!("CARGO_BIN_EXE_verify");
const BENCH: &str = env!("CARGO_BIN_EXE_bench");

/// Every test here that writes an executable or runs the judge takes this
/// lock: a file written for execution while another thread forks can fail
/// to exec (ETXTBSY on Linux), and the memory tests run one at a time.
fn serial() -> MutexGuard<'static, ()> {
    static SERIAL: Mutex<()> = Mutex::new(());
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

/// The kit's directory (`kits/uplc`).
fn kit() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A fresh challenge directory holding the kit's two run scripts, an empty
/// `judge/bin/` and its own `tmp/` (the scripts' TMPDIR). aiken-lms's
/// `verifier/run` first runs `verifier/source-check`; here it is a stub that
/// passes (`source_check` replaces it), since these tests are about the judge.
fn challenge(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("judge-bounds-{name}"));
    let _ = std::fs::remove_dir_all(&d);
    for sub in [
        "verifier",
        "bench",
        "judge/bin",
        "candidate",
        "reference",
        "tmp",
    ] {
        std::fs::create_dir_all(d.join(sub)).unwrap();
    }
    for script in ["verifier/run", "bench/run"] {
        std::fs::copy(kit().join(script), d.join(script)).unwrap();
    }
    source_check(&d, "exit 0");
    d
}

/// `verifier/source-check` as a shell script with `body`.
fn source_check(d: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let p = d.join("verifier/source-check");
    std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// aiken-lms: a source check that fails decides verify. Its JSON and status
/// pass through `verifier/run` unchanged and the judge never runs; one that
/// prints nothing, or exits with any other status, is infra.
#[test]
fn a_failed_source_check_is_the_verdict_and_the_judge_never_runs() {
    let _g = serial();
    let d = challenge("source-check");
    let marker = d.join("judge-ran");
    stub(
        &d,
        "verify",
        &format!("touch '{}'; echo '{{\"ok\": true}}'", marker.display()),
    );
    let rejection = json!({"ok": false, "detail": "source-mismatch: x"});
    for (body, want) in [
        (
            format!("echo '{rejection}'; exit 1"),
            (1, rejection.clone()),
        ),
        (
            "echo '{\"ok\": false, \"infra\": true, \"detail\": \"y\"}'; exit 2".to_string(),
            (2, json!({"ok": false, "infra": true, "detail": "y"})),
        ),
        (
            "exit 1".to_string(),
            (
                2,
                json!({"ok": false, "infra": true, "detail": "verifier/run: verifier/source-check exited 1 and printed nothing"}),
            ),
        ),
        (
            "exit 3".to_string(),
            (
                2,
                json!({"ok": false, "infra": true, "detail": "verifier/run: verifier/source-check exited 3"}),
            ),
        ),
    ] {
        source_check(&d, &body);
        assert_eq!(run(&d, "verifier/run"), want, "source-check: {body}");
        assert!(!marker.exists(), "the judge ran after: {body}");
    }
}

/// `judge/bin/<bin>` as a shell script with `body`.
fn stub(d: &Path, bin: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let p = d.join("judge/bin").join(bin);
    std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// `judge/bin/verify` and `judge/bin/bench` as links to the built binaries.
fn real_judge(d: &Path) {
    std::os::unix::fs::symlink(VERIFY, d.join("judge/bin/verify")).unwrap();
    std::os::unix::fs::symlink(BENCH, d.join("judge/bin/bench")).unwrap();
}

/// Runs `script` (`verifier/run` or `bench/run`) in `d` with CB_SEED=1:
/// its exit code and its one JSON object. Panics unless stdout is exactly
/// one line holding one object, and unless the script left no temporary
/// file behind.
fn run(d: &Path, script: &str) -> (i32, Value) {
    let o = Command::new(d.join(script))
        .env("CB_SEED", "1")
        .env("TMPDIR", d.join("tmp"))
        .current_dir(d)
        .output()
        .unwrap();
    let stdout = String::from_utf8(o.stdout).unwrap();
    assert_eq!(stdout.lines().count(), 1, "{script}: {stdout:?}");
    let v: Value = serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("{e}: {stdout:?}"));
    assert!(v.is_object(), "{v}");
    let left: Vec<_> = std::fs::read_dir(d.join("tmp")).unwrap().collect();
    assert!(left.is_empty(), "{script} left {left:?}");
    (o.status.code().unwrap_or(-1), v)
}

fn died(script: &str, signal: i32) -> Value {
    let text =
        format!("judge-died: the judge was killed by signal {signal} while running the program");
    match script {
        "verifier/run" => json!({"ok": false, "detail": text}),
        _ => json!({ "error": text }),
    }
}

#[test]
fn a_judge_killed_by_a_signal_is_the_candidates_failure() {
    let _serial = serial();
    for (signal, name, n) in [(6, "ABRT", "abrt"), (9, "KILL", "kill")] {
        let d = challenge(&format!("died-{n}"));
        // Half an object first: whatever the judge wrote is dropped.
        for bin in ["verify", "bench"] {
            stub(
                &d,
                bin,
                &format!("printf '{{\"ok\": tr'\nkill -s {name} $$"),
            );
        }
        for script in ["verifier/run", "bench/run"] {
            assert_eq!(
                run(&d, script),
                (1, died(script, signal)),
                "{script} {name}"
            );
        }
    }
}

#[test]
fn otherwise_the_scripts_pass_the_judges_output_and_status_through() {
    let _serial = serial();
    let d = challenge("pass-through");
    for (code, line) in [
        (
            0,
            r#"{"ok": true, "detail": "38 cases passed", "cases": 38}"#,
        ),
        (
            1,
            r#"{"ok": false, "detail": "edge[0]: expected 5, got 6"}"#,
        ),
        (
            2,
            r#"{"ok": false, "infra": true, "detail": "CB_SEED is not set"}"#,
        ),
    ] {
        for bin in ["verify", "bench"] {
            stub(&d, bin, &format!("printf '%s\\n' '{line}'\nexit {code}"));
        }
        let want: Value = serde_json::from_str(line).unwrap();
        for script in ["verifier/run", "bench/run"] {
            assert_eq!(run(&d, script), (code, want.clone()), "{script}");
        }
    }
    // A judge that is not there is still infra.
    let d = challenge("missing");
    let (code, v) = run(&d, "verifier/run");
    assert_eq!((code, v["infra"].clone()), (2, json!(true)), "{v}");
    let (code, v) = run(&d, "bench/run");
    assert_eq!((code, v["infra"].clone()), (2, json!(true)), "{v}");
}

#[test]
fn a_judge_that_exits_0_and_prints_nothing_is_infra() {
    let _serial = serial();
    let d = challenge("silent");
    for bin in ["verify", "bench"] {
        stub(&d, bin, "exit 0");
    }
    for (script, want) in [
        (
            "verifier/run",
            json!({"ok": false, "infra": true, "detail": "verifier/run: the judge printed nothing"}),
        ),
        (
            "bench/run",
            json!({"error": "bench/run: the judge printed nothing", "infra": true}),
        ),
    ] {
        assert_eq!(run(&d, script), (2, want), "{script}");
    }
}

/// `cb`'s timeout kills the run script: the kill reaches the judge, which
/// must not run on, and the script waits for it and leaves no temporary
/// file.
#[test]
fn a_kill_sent_to_the_script_reaches_the_judge() {
    let _serial = serial();
    let alive = |pid: &str| {
        Command::new("kill")
            .args(["-0", pid])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    };
    for script in ["verifier/run", "bench/run"] {
        let d = challenge("term");
        let pidfile = d.join("judge.pid");
        for bin in ["verify", "bench"] {
            // `exec`: the judge's pid is the shell's, and nothing is left
            // behind it.
            stub(
                &d,
                bin,
                &format!("echo $$ > '{}'\nexec sleep 5", pidfile.display()),
            );
        }
        let mut child = Command::new(d.join(script))
            .env("CB_SEED", "1")
            .env("TMPDIR", d.join("tmp"))
            .current_dir(&d)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let start = Instant::now();
        let judge = loop {
            match std::fs::read_to_string(&pidfile) {
                Ok(s) if s.ends_with('\n') => break s.trim().to_string(),
                _ => {}
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "{script}: the judge never started"
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        // The script records the judge's pid right after starting it.
        std::thread::sleep(Duration::from_millis(200));
        assert!(alive(&judge), "{script}");
        let sent = Instant::now();
        let kill = Command::new("kill")
            .args(["-TERM", &child.id().to_string()])
            .status()
            .unwrap();
        assert!(kill.success());
        let status = child.wait().unwrap();
        let took = sent.elapsed();
        assert_eq!(status.code(), Some(143), "{script}");
        assert!(!alive(&judge), "{script}: the judge outlived the script");
        assert!(took < Duration::from_secs(1), "{script}: took {took:?}");
        let left: Vec<_> = std::fs::read_dir(d.join("tmp")).unwrap().collect();
        assert!(left.is_empty(), "{script} left {left:?}");
    }
}

/// `(program 1.1.0 (lam a (lam b <body>)))` as a flat hex file, through
/// `uplc-judge import` (the parser needs its big stack for deep text).
fn program_hex(d: &Path, name: &str, body: &str) -> String {
    let judge = Path::new(VERIFY).with_file_name("uplc-judge");
    let text = d.join(format!("{name}.uplc"));
    std::fs::write(&text, format!("(program 1.1.0 (lam a (lam b {body})))")).unwrap();
    let out = d.join(format!("{name}.hex"));
    let o = Command::new(&judge)
        .arg("import")
        .arg(&text)
        .arg("--out")
        .arg(&out)
        .output()
        .unwrap();
    assert_eq!(
        o.status.code(),
        Some(0),
        "{:?}",
        String::from_utf8_lossy(&o.stdout)
    );
    std::fs::read_to_string(out).unwrap()
}

/// A constructor doubled `k` times: about 240 bytes of flat for k = 30, a
/// cheap budget, and 2^k values in the pinned crate, which copies a
/// constructor at every variable lookup (the node shares it).
fn doubling(k: usize) -> String {
    let mut p = "(con unit ())".to_string();
    for _ in 0..k {
        p = format!("[(lam x (constr 0 x x)) {p}]");
    }
    p
}

/// A result whose discharge recurses about `l × d` frames deep: past the
/// guarded thread's 1 GiB stack for d = 16,000 and l = 3,000 (about 14 KB
/// of flat, nesting about 19,000 terms, about 12,000 steps).
fn deep_discharge(d: usize, l: usize) -> String {
    let body = format!("{}x{}", "(delay ".repeat(d), ")".repeat(d));
    let mut c = "(lam z z)".to_string();
    for _ in 0..l {
        c = format!("[mk {c}]");
    }
    format!("[(lam mk {c}) (lam x (lam y {body}))]")
}

/// The largest resident set of any child this process has waited for, in
/// bytes (`getrusage(RUSAGE_CHILDREN)`; macOS counts bytes, Linux KiB).
fn children_max_rss() -> u64 {
    #[repr(C)]
    struct Rusage {
        utime: [i64; 2],
        stime: [i64; 2],
        maxrss: i64,
        rest: [i64; 13],
    }
    extern "C" {
        fn getrusage(who: i32, usage: *mut Rusage) -> i32;
    }
    let mut r = Rusage {
        utime: [0; 2],
        stime: [0; 2],
        maxrss: 0,
        rest: [0; 13],
    };
    // SAFETY: `r` is a writable struct of the C layout on 64-bit Unix.
    assert_eq!(unsafe { getrusage(-1, &mut r) }, 0);
    let unit = if cfg!(target_os = "macos") { 1 } else { 1024 };
    r.maxrss as u64 * unit
}

/// Past the memory cap, `verify` and `bench` (through the run scripts)
/// print the candidate's failure, code `memory-limit`, within a bounded
/// time and memory. A release-build test: a debug build evaluates several
/// times slower.
#[test]
fn a_program_that_doubles_a_constructor_30_times_hits_the_memory_cap() {
    if cfg!(debug_assertions) {
        eprintln!("skipped: run with --release");
        return;
    }
    let _serial = serial();
    let d = challenge("memory-cap");
    real_judge(&d);
    let hex = program_hex(&d, "doubling", &doubling(30));
    std::fs::write(d.join("candidate/program.flat.hex"), hex).unwrap();
    std::fs::copy(
        kit().join("baseline/program.flat.hex"),
        d.join("reference/program.flat.hex"),
    )
    .unwrap();
    let text =
        "memory-limit: the judge went over its memory cap (4 GiB of live heap) running the program";
    for (script, want) in [
        ("verifier/run", json!({"ok": false, "detail": text})),
        ("bench/run", json!({ "error": text })),
    ] {
        let t = Instant::now();
        assert_eq!(run(&d, script), (1, want), "{script}");
        let took = t.elapsed();
        eprintln!(
            "{script}: {took:?}, largest child so far {} bytes",
            children_max_rss()
        );
        assert!(took < Duration::from_secs(60), "{script}: {took:?}");
    }
    // 4 GiB of live heap plus the allocator's overhead and the stacks.
    assert!(children_max_rss() < 5 << 30, "{}", children_max_rss());
}

/// A result too deep for the crate to discharge overflows the guarded
/// thread's stack: the process aborts, and the run scripts make that the
/// candidate's failure.
#[test]
fn a_result_too_deep_to_discharge_is_the_candidates_failure_through_the_scripts() {
    let _serial = serial();
    let d = challenge("deep-discharge");
    real_judge(&d);
    let hex = program_hex(&d, "deep", &deep_discharge(16_000, 3_000));
    std::fs::write(d.join("candidate/program.flat.hex"), hex).unwrap();
    std::fs::copy(
        kit().join("baseline/program.flat.hex"),
        d.join("reference/program.flat.hex"),
    )
    .unwrap();
    for script in ["verifier/run", "bench/run"] {
        let (code, v) = run(&d, script);
        let text = v
            .get(if script == "verifier/run" {
                "detail"
            } else {
                "error"
            })
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert_eq!(code, 1, "{script}: {v}");
        assert!(
            text.starts_with("judge-died: the judge was killed by signal "),
            "{v}"
        );
        assert!(v.get("infra").is_none(), "{v}");
        assert_eq!(
            v.as_object().unwrap().len(),
            1 + usize::from(script == "verifier/run"),
            "{v}"
        );
    }
}

/// `(lam a (lam b [(lam u (a + b)) (count n down to 0)]))`, unIData on both:
/// n = 0 fits in a transaction; n = 20,000 spends cpu 11,782,782,682 and
/// mem 46,084,168 per case, past the transaction's limits and within the
/// judge's cap.
const FITS: &str =
    "0101002232337006eb400cdd68011991800800912999ab9a3371200290000a4c26600400466e04005200248001";
const TOO_BIG: &str = "0101002232337006eb400cdd68011991800800912999ab9a3371200290000a4c26600400466e04005200248302e009";

fn sums() -> Vec<Case> {
    let int = |n: i64| data::from_json(&json!({ "int": n.to_string() })).unwrap();
    vec![
        Case {
            class: "sum",
            args: vec![int(2), int(3)],
            expect: Expect::Int(BigInt::from(5)),
        };
        1
    ]
}

#[test]
fn bench_refuses_a_candidate_that_does_not_fit_in_a_transaction_when_the_reference_does() {
    let c = mainnet().unwrap();
    let w = sums();
    match bench_watched(TOO_BIG.as_bytes(), FITS.as_bytes(), &w, &c, None) {
        Err(Failure::Candidate(e)) => assert_eq!(
            e,
            "exceeds-tx-limits: the candidate's largest workload case (cpu 11782782682, mem \
             46084168) does not fit in one mainnet transaction (cpu 10000000000, mem 16500000); \
             the reference's does"
        ),
        other => panic!("{other:?}"),
    }
    // The reference does not fit either: scored, and `fits_tx` says so.
    let v = bench(TOO_BIG.as_bytes(), TOO_BIG.as_bytes(), &w, &c).unwrap();
    assert_eq!(v["metrics"]["fits_tx"], false, "{v}");
    assert_eq!(v["metrics"]["fee_ratio"], 1.0, "{v}");
    // A candidate that fits where the reference does not: scored.
    let v = bench(FITS.as_bytes(), TOO_BIG.as_bytes(), &w, &c).unwrap();
    assert_eq!(v["metrics"]["fits_tx"], true, "{v}");
}

/// bench's wrapper phase starts only once the score is known: the wrapper's
/// cases are built after `scored` has the score, and never when the
/// candidate failed.
#[test]
fn bench_builds_the_wrapper_cases_only_after_scoring() {
    use std::cell::Cell;
    let c = mainnet().unwrap();
    let w = sums();
    let score_kept = Cell::new(false);
    let built = Cell::new(false);
    let v = harness::bench_then_wrapper(
        FITS.as_bytes(),
        FITS.as_bytes(),
        &w,
        &c,
        None,
        |v| {
            assert_eq!(v["metrics"]["fee_ratio"], 1.0, "{v}");
            assert!(
                !built.get(),
                "the wrapper cases were built before the score"
            );
            score_kept.set(true);
        },
        "no/such/wrapper.flat.hex",
        || {
            assert!(
                score_kept.get(),
                "the wrapper cases are built before the score is kept"
            );
            built.set(true);
            vec![]
        },
    )
    .unwrap();
    assert!(built.get());
    assert_eq!(
        v["metrics"]["fidelity_wrapper_error"],
        "cannot read no/such/wrapper.flat.hex"
    );
    // A candidate that fails: no score, no wrapper cases.
    let r = harness::bench_then_wrapper(
        TOO_BIG.as_bytes(),
        FITS.as_bytes(),
        &w,
        &c,
        None,
        |_| panic!("no score to keep"),
        "no/such/wrapper.flat.hex",
        || panic!("no wrapper cases to build"),
    );
    assert!(matches!(r, Err(Failure::Candidate(_))), "{r:?}");
}

/// A `wrapper_cases` that never returns trips the wrapper phase's limits for
/// a run of no cases, before any wrapper case: bench then prints the score
/// with a null wrapper fee and says so.
#[test]
fn a_looping_wrapper_cases_trips_before_the_first_wrapper_case() {
    use harness::{bench_trip, iface, wrapper_phase};
    use uplc_kit::watchdog::{Progress, Trip};
    let c = mainnet().unwrap();
    let p = Progress::new();
    let none = iface::TIME_LIMITS.for_cases(0).total;
    let probe = p.clone();
    wrapper_phase(
        FITS.as_bytes(),
        "no/such/wrapper.flat.hex",
        move || {
            // While the cases are built: the phase's total is a run of no
            // cases, and a trip names no case.
            let now = Instant::now();
            assert_eq!(probe.tripped(now), None);
            assert_eq!(
                probe.tripped(now + none + Duration::from_secs(1)),
                Some(Trip { case: None })
            );
            vec![]
        },
        &c,
        Some((p, 128)),
    );
    let labels = vec!["sum[0]".to_string(), "sum[1]".to_string()];
    let score = json!({"metrics": {"fee_ratio": 1.0}, "n": 2});
    let (code, v) = bench_trip(Trip { case: None }, 2, &labels, Some(score.clone()));
    assert_eq!(code, 0);
    assert_eq!(
        v["metrics"],
        json!({
            "fee_ratio": 1.0,
            "fidelity_wrapper_fee": null,
            "fidelity_wrapper_exec_fee": null,
            "fidelity_wrapper_error": "time limit exceeded before the first wrapper case",
        })
    );
    let (_, v) = bench_trip(Trip { case: Some(5) }, 2, &labels, Some(score.clone()));
    assert_eq!(
        v["metrics"]["fidelity_wrapper_error"],
        "time limit exceeded at wrapper case 1"
    );
    let (_, v) = bench_trip(Trip { case: Some(3) }, 2, &labels, Some(score));
    assert_eq!(
        v["metrics"]["fidelity_wrapper_error"],
        "time limit exceeded at the end of the candidate's run"
    );
    // Before the score: the candidate's case is its failure, the
    // reference's or none is infra.
    assert_eq!(
        bench_trip(Trip { case: Some(3) }, 2, &labels, None),
        (1, json!({"error": "time limit exceeded at sum[1]"}))
    );
    assert_eq!(
        bench_trip(Trip { case: Some(0) }, 2, &labels, None),
        (
            2,
            json!({"error": "the reference: time limit exceeded at sum[0]", "infra": true})
        )
    );
    assert_eq!(
        bench_trip(Trip { case: None }, 2, &labels, None),
        (
            2,
            json!({"error": "time limit exceeded before the first case", "infra": true})
        )
    );
}
