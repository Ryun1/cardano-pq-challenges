//! `wrapper-cases --seed <n>`: the mock ScriptContexts `bench` applies the
//! wrapper to for that seed (`iface::wrapper_cases`), as a cases file for
//! `uplc-judge eval` or `differential --wrapper`:
//! `{"cases": [{"id": "w0", "args": [{"cbor": "<hex>"}]}, …]}`. Deterministic.
//!
//! Prints exactly one JSON object on one line: exit 0 with the cases, or
//! exit 2 with `{"error": "usage: …"}`.

use harness::{iface, quiet_panics};
use serde_json::{json, Value};
use std::panic::{self, AssertUnwindSafe};
use uplc_kit::data;
use uplc_kit::watchdog::emit_and_exit;

const USAGE: &str = "usage: wrapper-cases --seed <n> (an integer from 0 to 2^64 - 1)";

fn run() -> (u8, Value) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let seed = match args.as_slice() {
        [flag, n] if flag == "--seed" => match n.parse::<u64>() {
            Ok(s) => s,
            Err(_) => return (2, json!({ "error": USAGE })),
        },
        _ => return (2, json!({ "error": USAGE })),
    };
    let cases: Vec<Value> = iface::wrapper_cases(seed)
        .iter()
        .enumerate()
        .map(|(i, c)| json!({"id": format!("w{i}"), "args": [{"cbor": data::to_cbor_hex(&c.context)}]}))
        .collect();
    (0, json!({ "cases": cases }))
}

fn main() {
    quiet_panics("wrapper-cases");
    let (code, v) = panic::catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|_| {
        (
            2,
            json!({"error": "wrapper-cases panicked (details on stderr)"}),
        )
    });
    emit_and_exit(code, &v)
}
