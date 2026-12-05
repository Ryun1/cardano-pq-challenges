//! `verify`: checks `candidate/program.flat.hex` (relative to the working
//! directory) on the challenge's verify cases for the seed in `CB_SEED`.
//!
//! Prints exactly one JSON object on one line, on every path:
//! - exit 0: `{"ok": true, "detail": "38 cases passed: …", "cases": 38}`;
//! - exit 1, the candidate failed: `{"ok": false, "detail": "<class>[i]: …", "cases": n}`,
//!   `{"ok": false, "detail": "program refused (<code>): <detail>"}`,
//!   `{"ok": false, "detail": "cannot read candidate/program.flat.hex"}` (missing
//!   or unreadable), `{"ok": false, "detail": "time limit exceeded at <class>[i]"}`,
//!   or, past the judge's memory cap (`uplc_kit::memory`),
//!   `{"ok": false, "detail": "memory-limit: <text>"}`;
//! - exit 2, not the candidate's fault: `{"ok": false, "infra": true, "detail": "…"}`
//!   (no or a bad `CB_SEED`, a cost-model error, a case argument past a
//!   node limit, a time limit before the first case, a judge fault).

use harness::{
    iface, labels, quiet_panics, read_program_file, seed_from_env, verify_limits, FileError,
    CANDIDATE,
};
use serde_json::{json, Value};
use std::panic::{self, AssertUnwindSafe};
use uplc_kit::costs;
use uplc_kit::memory::{self, CappedAlloc, MEMORY_CAP, MEMORY_LIMIT, MEMORY_LIMIT_TEXT};
use uplc_kit::watchdog::{self, Progress};

#[global_allocator]
static HEAP: CappedAlloc = CappedAlloc::new(MEMORY_CAP);

fn infra(detail: impl Into<String>) -> (u8, Value) {
    (
        2,
        json!({"ok": false, "infra": true, "detail": detail.into()}),
    )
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
    let hex = match read_program_file(CANDIDATE, &costs) {
        Ok(h) => h,
        // A missing or unreadable candidate is the candidate's failure; the
        // OS error text is not published.
        Err(FileError::Unreadable(_)) => {
            let detail = format!("cannot read {CANDIDATE}");
            return (1, json!({"ok": false, "detail": detail}));
        }
        Err(FileError::TooLarge(r)) => {
            let detail = format!("program refused ({}): {}", r.code, r.detail);
            return (1, json!({"ok": false, "detail": detail}));
        }
    };
    let cases = iface::verify_cases(seed);
    let labels = labels(&cases);
    let progress = Progress::new();
    let limits = watchdog::limits_for_this_build(verify_limits(&cases));
    let watched = watchdog::watch(progress.clone(), limits, move |trip| {
        match trip.case.and_then(|i| labels.get(i)) {
            Some(l) => (
                1,
                json!({"ok": false, "detail": format!("time limit exceeded at {l}")}),
            ),
            // No case had begun: not the candidate's doing.
            None => infra("time limit exceeded before the first case"),
        }
    });
    if let Err(e) = watched {
        return infra(e);
    }
    let v = harness::verify_watched(&hex, &cases, &costs, Some(progress));
    let code = if v["ok"] == true {
        0
    } else if v["infra"] == true {
        2
    } else {
        1
    };
    (code, v)
}

fn main() {
    let detail = format!("{MEMORY_LIMIT}: {MEMORY_LIMIT_TEXT}");
    memory::prepare(&json!({"ok": false, "detail": detail}));
    quiet_panics("verify");
    let (code, v) = panic::catch_unwind(AssertUnwindSafe(run))
        .unwrap_or_else(|_| infra("the judge panicked (details on stderr)"));
    watchdog::emit_and_exit(code, &v)
}
