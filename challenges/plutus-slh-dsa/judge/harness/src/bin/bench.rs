//! `bench`: scores `candidate/program.flat.hex` against
//! `reference/program.flat.hex` (relative to the working directory) on the
//! workload for the seed in `CB_SEED`.
//!
//! Prints exactly one JSON object on one line, on every path:
//! - exit 0: `{"metrics": {…}, "n": n, "reference": {…}}` (see `harness::bench`),
//!   with `fidelity_wrapper_fee` and `fidelity_wrapper_exec_fee` in `metrics`
//!   (see `harness::wrapper_metric`): the candidate run inside
//!   `judge/wrapper/wrapper.flat.hex` on `iface::wrapper_cases`, after the
//!   score is known, in a third time-limit phase of its own. A wrapper that is
//!   missing, refused, fails or trips its limit gives both `null` and
//!   `fidelity_wrapper_error`, still exit 0: its fee never changes the score.
//!   The judge's memory cap, or the judge's death (which `bench/run` reports),
//!   in that phase is still the candidate's failure: exit 1, below;
//! - exit 1, the candidate's fault: `{"error": "…"}` (refused, missing or
//!   unreadable — `"cannot read candidate/program.flat.hex"` —, a wrong
//!   workload result, `"time limit exceeded at workload[i]"`, a candidate
//!   that does not fit in a transaction when the reference does
//!   (`"exceeds-tx-limits: …"`), or `"memory-limit: …"` past the judge's
//!   memory cap (`uplc_kit::memory`) in any phase, the wrapper's included);
//! - exit 2, not the candidate's fault: `{"error": "…", "infra": true}` (no or
//!   a bad `CB_SEED`, a cost-model error, the reference missing,
//!   refused, wrong or past a time limit, a judge fault).

use harness::{
    bench_phase_limits, bench_then_wrapper, bench_trip, iface, labels, quiet_panics,
    read_program_file, seed_from_env, Failure, FileError, CANDIDATE, REFERENCE,
};
use serde_json::{json, Value};
use std::panic::{self, AssertUnwindSafe};
use std::sync::{Arc, Mutex};
use uplc_kit::costs;
use uplc_kit::memory::{self, CappedAlloc, MEMORY_CAP, MEMORY_LIMIT, MEMORY_LIMIT_TEXT};
use uplc_kit::watchdog::{self, Progress};

#[global_allocator]
static HEAP: CappedAlloc = CappedAlloc::new(MEMORY_CAP);

fn infra(error: impl Into<String>) -> (u8, Value) {
    (2, json!({"error": error.into(), "infra": true}))
}

fn run() -> (u8, Value) {
    let seed = match seed_from_env() {
        Ok(s) => s,
        Err(e) => return infra(e),
    };
    let costs = match costs::mainnet() {
        Ok(c) => c,
        Err(e) => return infra(format!("cost model: {e}")),
    };
    let candidate = match read_program_file(CANDIDATE, &costs) {
        Ok(h) => h,
        // A missing or unreadable candidate is the candidate's failure; the
        // OS error text is not published.
        Err(FileError::Unreadable(_)) => {
            return (1, json!({"error": format!("cannot read {CANDIDATE}")}))
        }
        Err(FileError::TooLarge(r)) => {
            let error = format!("program refused ({}): {}", r.code, r.detail);
            return (1, json!({"error": error}));
        }
    };
    let reference = match read_program_file(REFERENCE, &costs) {
        Ok(h) => h,
        Err(FileError::Unreadable(e)) => return infra(e),
        Err(FileError::TooLarge(r)) => return infra(format!("the reference: {}", r.detail)),
    };
    let workload = iface::workload(seed);
    let n = workload.len();
    let labels = labels(&workload);
    let progress = Progress::new();
    let limits = watchdog::limits_for_this_build(bench_phase_limits(&workload));
    // The score, once known: from then on a trip only loses the wrapper fee.
    let scored: Arc<Mutex<Option<Value>>> = Arc::new(Mutex::new(None));
    let stash = scored.clone();
    // The reference runs cases 0..n in the first phase, then the candidate
    // n..2n in a second phase with its own limits (see `bench_watched`), then
    // the wrapper's cases 2n.. in a third.
    let watched = watchdog::watch(progress.clone(), limits, move |trip| {
        let score = stash.lock().unwrap_or_else(|e| e.into_inner()).take();
        bench_trip(trip, n, &labels, score)
    });
    if let Err(e) = watched {
        return infra(e);
    }
    // The wrapper's cases are built only after the score is stashed, inside
    // `wrapper_phase`: a panic in the challenge's wrapper_cases cannot touch
    // the score.
    match bench_then_wrapper(
        &candidate,
        &reference,
        &workload,
        &costs,
        Some(progress),
        |v| *scored.lock().unwrap_or_else(|e| e.into_inner()) = Some(v.clone()),
        iface::WRAPPER,
        || iface::wrapper_cases(seed),
    ) {
        Ok(v) => (0, v),
        Err(Failure::Candidate(e)) => (1, json!({ "error": e })),
        Err(Failure::Infra(e)) => infra(e),
    }
}

fn main() {
    let error = format!("{MEMORY_LIMIT}: {MEMORY_LIMIT_TEXT}");
    memory::prepare(&json!({ "error": error }));
    quiet_panics("bench");
    let (code, v) = panic::catch_unwind(AssertUnwindSafe(run))
        .unwrap_or_else(|_| infra("the judge panicked (details on stderr)"));
    watchdog::emit_and_exit(code, &v)
}
