//! `uplc-judge`: the kit's command line. Every command prints exactly one
//! JSON object on stdout, in every outcome. Exit codes: 0 done; 1 the program
//! was refused; 2 a usage, I/O or judge-side error, printed as
//! `{"ok": false, "error": "…"}`. `eval` runs under the wall-clock limits of
//! `uplc_kit::watchdog`; past one it prints
//! `{"ok": false, "refusal": "time-limit", "detail": "time limit exceeded at case <id>"}`
//! and exits 1. Every command runs under the memory cap of
//! `uplc_kit::memory`; past it the process prints
//! `{"ok": false, "refusal": "memory-limit", "detail": "<text>"}` and exits 1.
//! A stack overflow (a result too deep for the crate to discharge) aborts
//! the process with Rust's own message and no JSON: this is a maker's tool,
//! and `verifier/run` and `bench/run` turn such a death into a failure.
//!
//! In `eval`'s summary, `cpu_mean`, `mem_mean`, `fee_mean_lovelace` (the
//! execution fee), `ref_script_fee_lovelace` (the reference-script fee each
//! run pays: 15 lovelace per byte of the program, and of the wrapper if one is
//! given, each wrapped as a CBOR bytestring; refused past the first tier,
//! 25,600 bytes in total) and `total_fee_mean_lovelace`
//! (their sum), and each case's `fee_lovelace` (execution only), are floats
//! for display. Anything that ranks or
//! takes a ratio works from the exact integers instead: each case's `cpu` and
//! `mem`, and `cpu_max` / `mem_max`; exact fees are `Costs::fee_e7` of those
//! plus `Costs::ref_script_fee_e7` of `script_bytes`.
//! Results larger than 4,096 bytes are digests (`uplc_kit::eval::MAX_RESULT_BYTES`).

use serde_json::{json, Map, Value};
use std::fs;
use std::io::{Read, Write};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use uplc_kit::costs::{self, Costs, ExUnits};
use uplc_kit::eval::{evaluate_cases_watched, outcome_json, Outcome};
use uplc_kit::memory::{self, CappedAlloc, MEMORY_CAP, MEMORY_LIMIT, MEMORY_LIMIT_TEXT};
use uplc_kit::program::{
    file_too_large, parse_hex, read_program, Checked, Refusal, JUDGE_FAULT, MAX_PROGRAM_FILE,
    TOO_LARGE,
};
use uplc_kit::{data, watchdog, UPLC_CRATE};

#[global_allocator]
static HEAP: CappedAlloc = CappedAlloc::new(MEMORY_CAP);

const USAGE: &str = "usage: uplc-judge version | check <hex-file> | \
    eval --program <hex-file> --cases <json-file> [--wrapper <hex-file>] | \
    import <in> --out <file> | \
    differential --program <hex-file> --cases <json-file> --uplc <exe> [--wrapper <hex-file>] [--raw]";

/// The largest cases file `eval` reads.
const MAX_CASES_FILE: u64 = 64 << 20;
/// The largest file `import` reads.
const MAX_IMPORT_FILE: u64 = 16 << 20;
/// The most opening brackets a textual program may hold, counted anywhere in
/// the file; an upper bound on the parser's recursion depth. The parser takes
/// about 3.3 KB of stack per level in a debug build (measured on its 1 GiB
/// thread: 200,000 levels pass, 400,000 overflow), and a program under the 16,384-byte flat cap holds far
/// fewer brackets.
const MAX_TEXT_NESTING: usize = 150_000;
/// The stack of the thread that parses and encodes a textual program.
const TEXT_STACK_BYTES: usize = 1 << 30;
/// Hex line width of the files `import` writes.
const LINE: usize = 80;

/// An exit code and the one JSON object to print.
type Out = (u8, Value);

/// The most panic lines one process writes to stderr.
const MAX_PANIC_LINES: usize = 20;

fn main() {
    memory::prepare(&json!({"ok": false, "refusal": MEMORY_LIMIT, "detail": MEMORY_LIMIT_TEXT}));
    // A panic's message can quote a submission: stderr gets only where it was.
    static PANICS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    panic::set_hook(Box::new(|info| {
        if PANICS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < MAX_PANIC_LINES {
            match info.location() {
                Some(l) => eprintln!("uplc-judge: panic at {}:{}", l.file(), l.line()),
                None => eprintln!("uplc-judge: panic"),
            }
        }
    }));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (code, out) = match panic::catch_unwind(AssertUnwindSafe(|| run(&args))) {
        Ok(out) => out,
        Err(_) => error("internal error: uplc-judge panicked (details on stderr)"),
    };
    // The one print path, shared with `eval`'s watchdog.
    watchdog::emit_and_exit(code, &sanitised(out))
}

/// The most characters of an `error` or `detail` string printed.
const MAX_MESSAGE_CHARS: usize = 1000;

/// `out` with its top-level `error` and `detail` strings through
/// `text::published`: the one place that prints, so no call site can forget
/// (an error may quote a cases file, e.g. the `hex` crate names a character).
fn sanitised(mut out: Value) -> Value {
    for key in ["error", "detail"] {
        if let Some(Value::String(s)) = out.get_mut(key) {
            *s = uplc_kit::text::published(s, MAX_MESSAGE_CHARS);
        }
    }
    out
}

fn run(args: &[String]) -> Out {
    let rest = args.get(1..).unwrap_or(&[]);
    match args.first().map(String::as_str) {
        Some("version") if rest.is_empty() => version(),
        Some("check") => check(rest),
        Some("eval") => eval(rest),
        Some("import") => import(rest),
        Some("differential") => differential(rest),
        _ => error(USAGE),
    }
}

fn error(message: impl Into<String>) -> Out {
    (2, json!({"ok": false, "error": message.into()}))
}

fn refused(r: &Refusal, which: Option<&str>) -> Out {
    let detail = match which {
        Some(w) => format!("{w}: {}", r.detail),
        None => r.detail.clone(),
    };
    (1, json!({"ok": false, "refusal": r.code, "detail": detail}))
}

fn mainnet() -> Result<Costs, Out> {
    costs::mainnet().map_err(|e| error(format!("cost model: {e}")))
}

fn version() -> Out {
    version_of(costs::mainnet())
}

/// `version`'s output for a cost model that loaded, or exit 2 with `error`
/// (an infrastructure failure, like every other) when it did not.
fn version_of(costs: Result<Costs, String>) -> Out {
    match costs {
        Ok(c) => (
            0,
            json!({
                "kit": "uplc",
                "uplc_crate": UPLC_CRATE,
                "protocol_major": c.protocol_major,
                "plutus_v3_params": c.plutus_v3.len(),
                "plutus_v3_sha256": costs::canonical_sha256(&c.plutus_v3),
            }),
        ),
        Err(e) => error(format!("cost model: {e}")),
    }
}

/// Splits `args` into positionals and `--flag value` pairs from `allowed`.
fn parse_args(args: &[String], allowed: &[&str]) -> Result<(Vec<String>, Map<String, Value>), Out> {
    let mut positional = Vec::new();
    let mut flags = Map::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if let Some(name) = a.strip_prefix("--") {
            if !allowed.contains(&name) {
                return Err(error(format!("unknown option --{name}; {USAGE}")));
            }
            let Some(value) = it.next() else {
                return Err(error(format!("--{name} needs a value; {USAGE}")));
            };
            if flags.insert(name.to_string(), json!(value)).is_some() {
                return Err(error(format!("--{name} given twice")));
            }
        } else {
            positional.push(a.clone());
        }
    }
    Ok((positional, flags))
}

/// Reads at most `max` bytes of `path`; `Ok(None)` if the file is larger.
fn read_capped(path: &str, max: u64) -> Result<Option<Vec<u8>>, Out> {
    let file = fs::File::open(path).map_err(|e| error(format!("cannot read {path}: {e}")))?;
    let mut bytes = Vec::new();
    file.take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| error(format!("cannot read {path}: {e}")))?;
    Ok((bytes.len() as u64 <= max).then_some(bytes))
}

/// Reads and checks a program hex file.
fn read_checked(path: &str, costs: &Costs, which: Option<&str>) -> Result<Checked, Out> {
    let Some(text) = read_capped(path, MAX_PROGRAM_FILE)? else {
        return Err(refused(&file_too_large(costs.max_script_bytes), which));
    };
    read_program(&text, costs).map_err(|r| program_refused(&r, which))
}

/// A refusal, or exit 2 when the judge itself failed while reading.
fn program_refused(r: &Refusal, which: Option<&str>) -> Out {
    if r.code == JUDGE_FAULT {
        return error(r.detail.clone());
    }
    refused(r, which)
}

fn check(args: &[String]) -> Out {
    let (pos, _) = match parse_args(args, &[]) {
        Ok(p) => p,
        Err(out) => return out,
    };
    let [path] = pos.as_slice() else {
        return error(USAGE);
    };
    let c = match mainnet() {
        Ok(c) => c,
        Err(out) => return out,
    };
    match read_checked(path, &c, None) {
        Ok(p) => (
            0,
            json!({"ok": true, "script_bytes": p.script_bytes, "version": version_string(&p)}),
        ),
        Err(out) => out,
    }
}

fn version_string(p: &Checked) -> String {
    let (a, b, c) = p.version;
    format!("{a}.{b}.{c}")
}

/// One case of a cases file.
struct Case {
    id: String,
    args: Vec<uplc::PlutusData>,
}

/// `{"cases": [{"id": "…", "args": [<arg>, …]}, …]}`: at least one case,
/// unique ids, no other keys, every argument through `data::from_json`.
fn parse_cases(bytes: &[u8]) -> Result<Vec<Case>, String> {
    let v: Value =
        serde_json::from_slice(bytes).map_err(|e| format!("the cases file is not JSON: {e}"))?;
    let shape = r#"the cases file is {"cases": [{"id": "…", "args": [<arg>, …]}, …]}"#;
    let top = v.as_object().ok_or(shape)?;
    if top.len() != 1 {
        return Err(format!("{shape}, with no other keys"));
    }
    let cases = top.get("cases").and_then(Value::as_array).ok_or(shape)?;
    if cases.is_empty() {
        return Err("the cases file has no cases".into());
    }
    let mut out: Vec<Case> = Vec::with_capacity(cases.len());
    let mut seen = std::collections::HashSet::new();
    for (i, case) in cases.iter().enumerate() {
        let obj = case
            .as_object()
            .filter(|o| o.len() == 2)
            .ok_or_else(|| format!("case {i}: a case is {{\"id\": \"…\", \"args\": […]}}"))?;
        let id = obj
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("case {i}: \"id\" must be a string"))?;
        if !valid_id(id) {
            return Err(format!(
                "case {i}: an id is 1 to 64 characters from A-Z a-z 0-9 . _ -"
            ));
        }
        if !seen.insert(id) {
            return Err(format!("case {i}: the id is used twice"));
        }
        let args = obj
            .get("args")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("case {i}: \"args\" must be a list"))?;
        let args = args
            .iter()
            .enumerate()
            .map(|(j, a)| data::from_json(a).map_err(|e| format!("case {i}, argument {j}: {e}")))
            .collect::<Result<Vec<_>, _>>()?;
        out.push(Case {
            id: id.to_string(),
            args,
        });
    }
    Ok(out)
}

/// `[A-Za-z0-9._-]{1,64}`: ids are copied into published JSON.
fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// The mean of `n` values summing to `sum`, as the nearest f64 to the exact quotient's
/// integer part plus its fraction.
fn mean(sum: i128, n: i128) -> f64 {
    (sum / n) as f64 + (sum % n) as f64 / n as f64
}

fn eval(args: &[String]) -> Out {
    let (pos, flags) = match parse_args(args, &["program", "cases", "wrapper"]) {
        Ok(p) => p,
        Err(out) => return out,
    };
    let flag = |k: &str| flags.get(k).and_then(Value::as_str);
    let (Some(program), Some(cases_path), true) = (flag("program"), flag("cases"), pos.is_empty())
    else {
        return error(USAGE);
    };
    let c = match mainnet() {
        Ok(c) => c,
        Err(out) => return out,
    };
    let program = match read_checked(program, &c, None) {
        Ok(p) => p,
        Err(out) => return out,
    };
    let wrapper = match flag("wrapper").map(|w| read_checked(w, &c, Some("the wrapper"))) {
        None => None,
        Some(Ok(w)) => Some(w),
        Some(Err(out)) => return out,
    };
    let cases = match read_capped(cases_path, MAX_CASES_FILE) {
        Err(out) => return out,
        Ok(None) => return error(format!("the cases file is over {MAX_CASES_FILE} bytes")),
        Ok(Some(bytes)) => match parse_cases(&bytes) {
            Ok(cases) => cases,
            Err(e) => return error(e),
        },
    };
    let cap = c.eval_cap();
    let all_args: Vec<_> = cases.iter().map(|k| k.args.clone()).collect();
    // Evaluation time is not bounded by the budget: a watchdog bounds it.
    let progress = watchdog::Progress::new();
    let ids: Vec<String> = cases.iter().map(|k| k.id.clone()).collect();
    let limits =
        watchdog::limits_for_this_build(watchdog::TimeLimits::DEFAULT.for_cases(ids.len()));
    if let Err(e) = watchdog::watch(progress.clone(), limits, move |trip| {
        let at = match trip.case.and_then(|i| ids.get(i)) {
            Some(id) => format!("time limit exceeded at case {id}"),
            None => "time limit exceeded before the first case".into(),
        };
        let out = json!({"ok": false, "refusal": "time-limit", "detail": at});
        (1, sanitised(out))
    }) {
        return error(e);
    }
    let evaluated = evaluate_cases_watched(
        &program,
        wrapper.as_ref(),
        &all_args,
        &c,
        cap,
        Some(progress),
        |_, _| true,
    );
    let evaluations = match evaluated {
        Ok(e) => e,
        // A fault's text may quote the submission: it goes to stderr only.
        Err(uplc_kit::program::Fault::TooManyCases { n, max }) => {
            return error(format!("the cases file has {n} cases; the most is {max}"));
        }
        Err(fault) => {
            eprintln!("judge fault: {fault:?}");
            return error("a failure of the judge, not of the submission (details on stderr)");
        }
    };

    let n = evaluations.len() as i128;
    let (mut cpu_sum, mut mem_sum, mut fee_sum) = (0i128, 0i128, 0u128);
    let (mut cpu_max, mut mem_max, mut errors) = (0i64, 0i64, 0usize);
    let mut out_cases = Vec::with_capacity(evaluations.len());
    for (case, e) in cases.iter().zip(&evaluations) {
        let fee = c.fee_e7(e.used);
        let sums = (
            cpu_sum.checked_add(e.used.cpu.into()),
            mem_sum.checked_add(e.used.mem.into()),
            fee_sum.checked_add(fee),
        );
        let (Some(cpu), Some(mem), Some(fees)) = sums else {
            return error("the sums over cases overflowed");
        };
        (cpu_sum, mem_sum, fee_sum) = (cpu, mem, fees);
        cpu_max = cpu_max.max(e.used.cpu);
        mem_max = mem_max.max(e.used.mem);
        errors += usize::from(matches!(e.outcome, Outcome::Error { .. }));
        out_cases.push(json!({
            "id": case.id,
            "result": outcome_json(&e.outcome),
            "cpu": e.used.cpu,
            "mem": e.used.mem,
            "fee_lovelace": c.fee_lovelace(e.used),
        }));
    }
    // Every run pays the reference-script fee of every script it runs, the
    // tier applying to their total size, as the ledger prices it.
    let mut scripts = vec![program.flat.len()];
    scripts.extend(wrapper.as_ref().map(|w| w.flat.len()));
    let ref_fee_e7 = c.ref_scripts_fee_e7(&scripts);
    if ref_fee_e7 == u128::MAX {
        return error("the scripts together are past the reference-script fee's first tier");
    }
    // The means are exact quotients (`Costs::mean_lovelace`), as `bench`'s
    // wrapper metric prints them.
    let n_fees = n as u128;
    let Some(total_sum) = ref_fee_e7
        .checked_mul(n_fees)
        .and_then(|r| r.checked_add(fee_sum))
    else {
        return error("the sums over cases overflowed");
    };
    (
        0,
        json!({
            "ok": true,
            "script_bytes": program.script_bytes,
            "version": version_string(&program),
            "cap": {"cpu": cap.cpu, "mem": cap.mem},
            "cases": out_cases,
            "summary": {
                "n": evaluations.len(),
                "errors": errors,
                "cpu_mean": mean(cpu_sum, n),
                "cpu_max": cpu_max,
                "mem_mean": mean(mem_sum, n),
                "mem_max": mem_max,
                "fee_mean_lovelace": Costs::mean_lovelace(fee_sum, n_fees),
                "ref_script_fee_lovelace": Costs::e7_to_lovelace(ref_fee_e7),
                "total_fee_mean_lovelace": Costs::mean_lovelace(total_sum, n_fees),
                "fits_tx": c.fits_tx(ExUnits { cpu: cpu_max, mem: mem_max }),
            },
        }),
    )
}

fn import(args: &[String]) -> Out {
    let (pos, flags) = match parse_args(args, &["out"]) {
        Ok(p) => p,
        Err(out) => return out,
    };
    let ([input], Some(out)) = (pos.as_slice(), flags.get("out").and_then(Value::as_str)) else {
        return error(USAGE);
    };
    let c = match mainnet() {
        Ok(c) => c,
        Err(out) => return out,
    };
    if same_file(Path::new(input), Path::new(out)) {
        return error("--out names the input file; import never overwrites its input");
    }
    let bytes = match read_capped(input, MAX_IMPORT_FILE) {
        Err(out) => return out,
        Ok(None) => return error(format!("{input} is over {MAX_IMPORT_FILE} bytes")),
        Ok(Some(b)) => b,
    };
    let flat = match to_flat(input, &bytes) {
        Ok(f) => f,
        Err(out) => return out,
    };
    let mut text = String::with_capacity(flat.len() * 2 + flat.len() / 40 + 1);
    for chunk in hex::encode(&flat).as_bytes().chunks(LINE) {
        text.push_str(std::str::from_utf8(chunk).unwrap_or_default());
        text.push('\n');
    }
    write_checked(out, &text, &c)
}

/// Whether `a` and `b` name the same existing file (through links too).
fn same_file(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(x), Ok(y)) if x == y => return true,
        _ => {}
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(x), Ok(y)) = (fs::metadata(a), fs::metadata(b)) {
            return x.dev() == y.dev() && x.ino() == y.ino();
        }
    }
    false
}

/// Writes `text` to a temporary file beside `out`, runs `read_program` on
/// what was written, and only then renames it to `out`.
fn write_checked(out: &str, text: &str, c: &Costs) -> Out {
    let out_path = Path::new(out);
    let Some(name) = out_path.file_name() else {
        return error(format!("--out {out} does not name a file"));
    };
    let dir = match out_path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let tmp = dir.join(format!(
        ".{}.import-{}.tmp",
        name.to_string_lossy(),
        std::process::id()
    ));
    let written = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .and_then(|mut f| {
            f.write_all(text.as_bytes())?;
            f.sync_all()
        });
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return error(format!("cannot write {}: {e}", tmp.display()));
    }
    let result = match fs::read(&tmp) {
        Err(e) => error(format!("cannot read back {}: {e}", tmp.display())),
        Ok(back) => match read_program(&back, c) {
            Err(r) => program_refused(&r, None),
            Ok(p) => match fs::rename(&tmp, out_path) {
                Err(e) => error(format!("cannot rename {} to {out}: {e}", tmp.display())),
                Ok(()) => {
                    return (
                        0,
                        json!({"ok": true, "out": out, "script_bytes": p.script_bytes}),
                    )
                }
            },
        },
    };
    let _ = fs::remove_file(&tmp);
    result
}

fn refusal(code: &'static str, detail: impl Into<String>) -> Refusal {
    Refusal {
        code,
        detail: uplc_kit::text::published(&detail.into(), 200),
    }
}

/// The bare flat bytes an import input holds.
fn to_flat(input: &str, bytes: &[u8]) -> Result<Vec<u8>, Out> {
    if input.ends_with(".uplc") {
        let text = std::str::from_utf8(bytes).map_err(|e| {
            refused(
                &refusal("parse", format!("the textual program is not UTF-8: {e}")),
                None,
            )
        })?;
        return text_to_flat(text);
    }
    let compiled: Option<String> = serde_json::from_slice::<Value>(bytes)
        .ok()
        .and_then(|v| v.get("compiledCode")?.as_str().map(str::to_string));
    let hex_bytes = parse_hex(compiled.as_deref().map_or(bytes, str::as_bytes))
        .map_err(|r| refused(&r, None))?;
    unwrap_cbor(hex_bytes).map_err(|r| refused(&r, None))
}

/// Removes up to two CBOR bytestring wrappers. A flat program starts with its
/// major version (1), never with a bytestring header (0x40..=0x5f).
fn unwrap_cbor(mut bytes: Vec<u8>) -> Result<Vec<u8>, Refusal> {
    for _ in 0..2 {
        if !matches!(bytes.first(), Some(0x40..=0x5f)) {
            break;
        }
        let mut d = pallas_codec::minicbor::Decoder::new(&bytes);
        let inner = d
            .bytes()
            .map_err(|e| {
                refusal(
                    "cbor",
                    format!("the CBOR bytestring wrapper is malformed: {e}"),
                )
            })?
            .to_vec();
        if d.position() != bytes.len() {
            return Err(refusal(
                "cbor",
                format!(
                    "{} byte(s) follow the CBOR bytestring wrapper",
                    bytes.len() - d.position()
                ),
            ));
        }
        bytes = inner;
    }
    Ok(bytes)
}

/// An upper bound on the nesting of a textual program: every `(` and `[` in
/// the file counts, wherever it is (strings and comments included), so no
/// syntax the parser knows can hide brackets from it. Over-counting only
/// refuses odd text.
fn text_nesting(text: &str) -> usize {
    text.bytes().filter(|b| matches!(b, b'(' | b'[')).count()
}

/// Parses textual UPLC and encodes it as flat, on a big stack: the parser,
/// the conversion and the encoder all recurse once per nested term.
fn text_to_flat(text: &str) -> Result<Vec<u8>, Out> {
    let depth = text_nesting(text);
    if depth > MAX_TEXT_NESTING {
        let r = refusal(
            TOO_LARGE,
            format!(
                "the program has {depth} opening brackets; no program under the size cap \
                 nests that deep"
            ),
        );
        return Err(refused(&r, None));
    }
    let text = text.to_string();
    let parse = move || -> Result<Vec<u8>, String> {
        let p = uplc::parser::program(&text).map_err(|e| format!("not textual UPLC: {e}"))?;
        let p = p
            .to_debruijn()
            .map_err(|e| format!("the program has an unbound variable: {e}"))?;
        p.to_flat()
            .map_err(|e| format!("flat encoding failed: {e}"))
    };
    let joined = std::thread::Builder::new()
        .name("uplc-import".into())
        .stack_size(TEXT_STACK_BYTES)
        .spawn(move || panic::catch_unwind(AssertUnwindSafe(parse)))
        .map_err(|e| error(format!("could not start the parser thread: {e}")))?
        .join();
    match joined {
        Ok(Ok(Ok(flat))) => Ok(flat),
        Ok(Ok(Err(e))) => Err(refused(&refusal("parse", e), None)),
        _ => Err(refused(
            &refusal("parse", "the UPLC parser panicked on this text"),
            None,
        )),
    }
}

/// `differential --program P --cases C --uplc EXE [--wrapper W] [--raw]`:
/// exit 0 every case agrees with the Haskell uplc; 1 a case disagrees, or
/// the program was refused; 2 usage, I/O, a judge fault, a case that could
/// not be compared, or an executable that is not the pinned one; 3 not run
/// (no pinned executable exists for this platform).
fn differential(args: &[String]) -> Out {
    use uplc_kit::differential as d;
    if !d::platform_supported_for_this_run() {
        return (3, d::not_run_report());
    }
    let raw = args.iter().any(|a| a == "--raw");
    let args: Vec<String> = args.iter().filter(|a| *a != "--raw").cloned().collect();
    let (pos, flags) = match parse_args(&args, &["program", "cases", "uplc", "wrapper"]) {
        Ok(p) => p,
        Err(out) => return out,
    };
    let flag = |k: &str| flags.get(k).and_then(Value::as_str);
    let (Some(program), Some(cases_path), Some(uplc), true) =
        (flag("program"), flag("cases"), flag("uplc"), pos.is_empty())
    else {
        return error(USAGE);
    };
    let c = match mainnet() {
        Ok(c) => c,
        Err(out) => return out,
    };
    let program = match read_checked(program, &c, None) {
        Ok(p) => p,
        Err(out) => return out,
    };
    let wrapper = match flag("wrapper").map(|w| read_checked(w, &c, Some("the wrapper"))) {
        None => None,
        Some(Ok(w)) => Some(w),
        Some(Err(out)) => return out,
    };
    let cases = match read_capped(cases_path, MAX_CASES_FILE) {
        Err(out) => return out,
        Ok(None) => return error(format!("the cases file is over {MAX_CASES_FILE} bytes")),
        Ok(Some(bytes)) => match parse_cases(&bytes) {
            Ok(cases) => cases,
            Err(e) => return error(e),
        },
    };
    let cases: Vec<_> = cases.into_iter().map(|k| (k.id, k.args)).collect();
    let pin = d::pinned();
    match d::run(
        &program,
        wrapper.as_ref(),
        &cases,
        Path::new(uplc),
        &pin,
        &c,
        d::CASE_TIMEOUT,
    ) {
        Ok(mut report) => {
            if !raw {
                d::strip_raw(&mut report);
            }
            (d::exit_code(&report), report)
        }
        Err(e) => error(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cost_model_failure_in_version_is_exit_2_with_error() {
        let (code, v) = version_of(Err("PlutusV3 cost model has 349 parameters".into()));
        assert_eq!(code, 2);
        assert_eq!(
            v,
            json!({"ok": false, "error": "cost model: PlutusV3 cost model has 349 parameters"})
        );
        assert_eq!(version_of(costs::mainnet()).0, 0);
    }

    #[test]
    fn printed_errors_and_details_are_published_text() {
        let v = sanitised(json!({"ok": false, "error": "bad \u{1b}[31m\u{e9}", "detail": "x\ny"}));
        assert_eq!(
            v,
            json!({"ok": false, "error": "bad ?[31m?", "detail": "x?y"})
        );
        let long = sanitised(json!({"error": "e".repeat(5_000)}));
        assert_eq!(long["error"].as_str().unwrap().len(), MAX_MESSAGE_CHARS);
        // Other fields are left alone.
        let other = json!({"ok": true, "cases": [{"result": {"term": "\u{e9}"}}]});
        assert_eq!(sanitised(other.clone()), other);
    }
}
