//! The `uplc-judge` commands, run as a stranger runs them: every run prints
//! exactly one JSON value on stdout.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use uplc_kit::costs::Costs;

const BASE: &str = "01010022337006eb4008cdc01bad00148001";
const BASE_TEXT: &str = "(program 1.1.0 (lam a (lam b [(builtin addInteger) [(builtin unIData) a] [(builtin addInteger) [(builtin unIData) b] (con integer 0)]])))";
const WRAPPER: &str = "010100223232325333573466e212000001149858cc010d5d09aab9e37546ae84d5d11aab9e37540026ae84d5d10011aba1357446ae88004d55cf1baa0011";

/// A fresh directory under the system temp dir, removed on drop.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let p = std::env::temp_dir().join(format!("uplc-judge-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Dir(p)
    }
    fn file(&self, name: &str, content: impl AsRef<[u8]>) -> String {
        let p = self.0.join(name);
        std::fs::write(&p, content).unwrap();
        p.to_str().unwrap().to_string()
    }
    fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().to_string()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs uplc-judge; (exit code, the single JSON value on stdout).
fn judge(args: &[&str]) -> (i32, Value) {
    let out = Command::new(env!("CARGO_BIN_EXE_uplc-judge"))
        .args(args)
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    let mut values = serde_json::Deserializer::from_str(&stdout).into_iter::<Value>();
    let first = values
        .next()
        .unwrap_or_else(|| panic!("no JSON on stdout for {args:?}"))
        .unwrap();
    assert!(
        values.next().is_none(),
        "more than one JSON value: {stdout}"
    );
    assert!(first.is_object(), "{stdout}");
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
    (out.status.code().unwrap(), first)
}

fn files_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn eval_check_and_import_print_one_json_object() {
    let d = Dir::new("main");
    let base = d.file("base.flat.hex", BASE);
    let cases = d.file(
        "cases.json",
        json!({"cases": [{"id": "a", "args": [{"int": "2"}, {"int": "3"}]}]}).to_string(),
    );

    // eval
    let (code, v) = judge(&["eval", "--program", &base, "--cases", &cases]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["ok"], true);
    assert_eq!(v["script_bytes"], 18);
    assert_eq!(v["version"], "1.1.0");
    assert_eq!(
        v["cap"],
        json!({"cpu": 1_000_000_000_000u64, "mem": 1_650_000_000u64})
    );
    assert_eq!(v["cases"][0]["id"], "a");
    assert_eq!(v["cases"][0]["result"], json!({"int": "5"}));
    assert_eq!(v["cases"][0]["cpu"], 548_004);
    assert_eq!(v["cases"][0]["mem"], 2_068);
    assert_eq!(v["cases"][0]["fee_lovelace"], 158.8346884);
    let s = &v["summary"];
    assert_eq!(s["n"], 1);
    assert_eq!(s["errors"], 0);
    assert_eq!(s["cpu_max"], 548_004);
    assert_eq!(s["mem_max"], 2_068);
    assert_eq!(s["cpu_mean"], 548_004.0);
    assert_eq!(s["fits_tx"], true);
    assert_eq!(s["fee_mean_lovelace"], 158.8346884);
    // 18 bytes of flat are 19 bytes charged at 15 lovelace.
    assert_eq!(s["ref_script_fee_lovelace"], 285.0);
    assert_eq!(s["total_fee_mean_lovelace"], 443.8346884);

    // check
    let bad = d.file("bad.flat.hex", format!("{BASE}00"));
    let (code, v) = judge(&["check", &bad]);
    assert_eq!(code, 1, "{v}");
    assert_eq!(v["ok"], false);
    assert_eq!(v["refusal"], "trailing-bytes");
    let (code, v) = judge(&["check", &base]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(
        v,
        json!({"ok": true, "script_bytes": 18, "version": "1.1.0"})
    );

    // import: textual, CBOR-wrapped, aiken export JSON
    let want = format!("{BASE}\n");
    let text = d.file("base.uplc", BASE_TEXT);
    let cbor = d.file("base.cbor.hex", "5201010022337006eb4008cdc01bad00148001");
    let export = d.file(
        "base.export.json",
        json!({"name": "toy", "compiledCode": "5201010022337006eb4008cdc01bad00148001", "hash": "x"})
            .to_string(),
    );
    for input in [&text, &cbor, &export] {
        let out = d.path("imported.flat.hex");
        let _ = std::fs::remove_file(&out);
        let (code, v) = judge(&["import", input, "--out", &out]);
        assert_eq!(code, 0, "{input}: {v}");
        assert_eq!(v, json!({"ok": true, "out": out, "script_bytes": 18}));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), want, "{input}");
    }

    // import: the 62-byte wrapper wraps at 80 characters
    let w = d.file("wrapper.hex", WRAPPER);
    let out = d.path("wrapper.flat.hex");
    let (code, v) = judge(&["import", &w, "--out", &out]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["script_bytes"], 62);
    let written = std::fs::read_to_string(&out).unwrap();
    let lines: Vec<usize> = written.lines().map(str::len).collect();
    assert_eq!(lines, vec![80, 44]);
    assert!(written.ends_with('\n'));
    assert_eq!(written.replace('\n', ""), WRAPPER);
}

#[test]
fn import_handles_double_wrapping_and_refuses_what_verify_refuses() {
    let d = Dir::new("import");
    // Double CBOR wrapping, uppercase, CRLF.
    let double = d.file("double.hex", "535201010022337006EB4008CDC01BAD00148001\r\n");
    let out = d.path("out.flat.hex");
    let (code, v) = judge(&["import", &double, "--out", &out]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(std::fs::read_to_string(&out).unwrap(), format!("{BASE}\n"));

    // A refused program leaves no output file behind, and no temp file.
    let before = files_in(&d.0);
    let trailing = d.file("trailing.hex", format!("{BASE}00"));
    let fresh = d.path("never.flat.hex");
    let (code, v) = judge(&["import", &trailing, "--out", &fresh]);
    assert_eq!(
        (code, v["refusal"].as_str()),
        (1, Some("trailing-bytes")),
        "{v}"
    );
    assert!(!Path::new(&fresh).exists());
    let mut expected = before.clone();
    expected.push("trailing.hex".into());
    expected.sort();
    assert_eq!(files_in(&d.0), expected);

    // An existing output is left as it was when the import is refused.
    let keep = d.file("keep.flat.hex", "unchanged");
    let (code, _) = judge(&["import", &trailing, "--out", &keep]);
    assert_eq!(code, 1);
    assert_eq!(std::fs::read_to_string(&keep).unwrap(), "unchanged");

    for (name, content, code_want) in [
        ("garbage.uplc", "(program 1.1.0 (lam x", "parse"),
        ("free.uplc", "(program 1.1.0 y)", "parse"),
        ("badwrap.hex", "5301010022", "cbor"),
        ("bom.hex", "\u{feff}01010022", "bom"),
        (
            "constr.uplc",
            "(program 1.0.0 (constr 0))",
            "constr-case-in-1.0.0",
        ),
    ] {
        let input = d.file(name, content);
        let (code, v) = judge(&["import", &input, "--out", &fresh]);
        assert_eq!(
            (code, v["refusal"].as_str()),
            (1, Some(code_want)),
            "{name}: {v}"
        );
        assert!(!Path::new(&fresh).exists(), "{name}");
    }

    // Deep text nesting is refused before the recursive parser sees it, even
    // when a comment or a string would hide brackets from a scan that knew
    // the syntax. Every bracket counts.
    let n = 150_001;
    for (name, text) in [
        (
            "deep.uplc",
            format!(
                "(program 1.1.0 {}(con integer 1){})",
                "(delay ".repeat(n),
                ")".repeat(n)
            ),
        ),
        (
            "comment.uplc",
            format!(
                "(program 1.1.0 -- \"\n{}(con integer 1){}\n-- \"\n)",
                "(delay ".repeat(n),
                ")".repeat(n)
            ),
        ),
        (
            "string.uplc",
            format!("(program 1.1.0 (con string \"{}\"))", "(".repeat(n)),
        ),
    ] {
        let input = d.file(name, text);
        let (code, v) = judge(&["import", &input, "--out", &fresh]);
        assert_eq!(
            (code, v["refusal"].as_str()),
            (1, Some("too-large")),
            "{name}: {v}"
        );
        assert!(!Path::new(&fresh).exists());
    }

    // Never overwrites its own input, by name or through a link.
    let src = d.file("self.flat.hex", BASE);
    let (code, v) = judge(&["import", &src, "--out", &src]);
    assert_eq!(code, 2, "{v}");
    assert!(v["error"].as_str().unwrap().contains("input"));
    #[cfg(unix)]
    {
        let link = d.path("link.flat.hex");
        std::os::unix::fs::symlink(&src, &link).unwrap();
        let (code, _) = judge(&["import", &src, "--out", &link]);
        assert_eq!(code, 2);
    }
    assert_eq!(std::fs::read_to_string(&src).unwrap(), BASE);

    // Usage and I/O errors.
    let missing = d.path("missing.hex");
    for args in [
        vec!["import", &src],
        vec!["import", &src, "--out"],
        vec!["import", &missing, "--out", &fresh],
    ] {
        let (code, v) = judge(&args);
        assert_eq!(code, 2, "{args:?}: {v}");
        assert_eq!(v["ok"], false);
        assert!(v["error"].is_string());
    }
}

#[test]
fn eval_reports_errors_summaries_and_bad_inputs_as_json() {
    let d = Dir::new("eval");
    let base = d.file("base.flat.hex", BASE);
    let cases = d.file(
        "cases.json",
        json!({"cases": [
            {"id": "ok", "args": [{"int": "2"}, {"int": "3"}]},
            {"id": "bad", "args": [{"bytes": "00"}, {"int": "1"}]},
            {"id": "big", "args": [{"int": "123456789012345678901234567890"}, {"cbor": "01"}]},
        ]})
        .to_string(),
    );
    let (code, v) = judge(&["eval", "--program", &base, "--cases", &cases]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["cases"][1]["result"]["budget_exceeded"], false);
    assert!(v["cases"][1]["result"]["error"].is_string());
    assert_eq!(v["cases"][1]["cpu"], 20_844);
    assert_eq!(
        v["cases"][2]["result"],
        json!({"int": "123456789012345678901234567891"})
    );
    let s = &v["summary"];
    assert_eq!((s["n"].clone(), s["errors"].clone()), (json!(3), json!(1)));
    assert_eq!(s["cpu_max"], 548_424);
    // (548004 + 20844 + 548424) / 3 = 372424
    assert_eq!(s["cpu_mean"], 372_424.0);
    // (2068 + 132 + 2069) / 3 = 1423
    assert_eq!(s["mem_mean"], 1_423.0);
    // Fees in 1e-7 lovelace: 1588346884 + 91192524 + 1589226704, / 3, as
    // the exact quotient (`Costs::mean_lovelace`, as bench's wrapper metric).
    let fees: u128 = [(548_004u128, 2_068u128), (20_844, 132), (548_424, 2_069)]
        .iter()
        .map(|(cpu, mem)| cpu * 721 + mem * 577_000)
        .sum();
    assert_eq!(fees, 3_268_766_112);
    assert_eq!(s["fee_mean_lovelace"], Costs::mean_lovelace(fees, 3));
    assert_eq!(s["fee_mean_lovelace"], 108.958_870_4);
    assert_eq!(s["ref_script_fee_lovelace"], 285.0);
    assert_eq!(
        s["total_fee_mean_lovelace"],
        Costs::mean_lovelace(fees + 3 * 2_850_000_000, 3)
    );

    // A wrapper: the toy's arguments come from the wrapper's own constants.
    let wrapper_text = "(program 1.1.0 (lam f [f (con data (I 2)) (con data (I 3))]))";
    let wt = d.file("w.uplc", wrapper_text);
    let wout = d.path("w.flat.hex");
    let (code, imported) = judge(&["import", &wt, "--out", &wout]);
    assert_eq!(code, 0, "{imported}");
    let wrapper_bytes = imported["script_bytes"].as_u64().unwrap();
    assert!(wrapper_bytes < 24, "{imported}");
    let none = d.file(
        "none.json",
        json!({"cases": [{"id": "w", "args": []}]}).to_string(),
    );
    let (code, v) = judge(&[
        "eval",
        "--program",
        &base,
        "--cases",
        &none,
        "--wrapper",
        &wout,
    ]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["cases"][0]["result"], json!({"int": "5"}));
    // Each run pays for both scripts, each wrapped in a 1-byte header.
    assert_eq!(
        v["summary"]["ref_script_fee_lovelace"],
        (285 + 15 * (wrapper_bytes + 1)) as f64
    );

    // A refused wrapper is exit 1 and says it was the wrapper.
    let bad = d.file("bad.hex", format!("{BASE}00"));
    let (code, v) = judge(&[
        "eval",
        "--program",
        &base,
        "--cases",
        &none,
        "--wrapper",
        &bad,
    ]);
    assert_eq!(
        (code, v["refusal"].as_str()),
        (1, Some("trailing-bytes")),
        "{v}"
    );
    assert!(v["detail"].as_str().unwrap().starts_with("the wrapper"));

    // The reference-script tier is on the two scripts' total size, as the
    // ledger prices a transaction's reference scripts: each program below
    // the 16,384-byte cap, together past 25,600 bytes, is exit 2.
    let padded = |name: &str, head: &str, pad: usize| {
        let t = d.file(
            &format!("{name}.uplc"),
            format!(
                "(program 1.1.0 {head} [(lam p x) (con bytestring #{})])))",
                "00".repeat(pad)
            ),
        );
        let out = d.path(&format!("{name}.flat.hex"));
        let (code, v) = judge(&["import", &t, "--out", &out]);
        assert_eq!(code, 0, "{v}");
        (out, v["script_bytes"].as_u64().unwrap())
    };
    let (big, big_bytes) = padded("big", "(lam x (lam b", 16_000);
    let (bigw, bigw_bytes) = padded("bigw", "(lam f (lam x", 9_600);
    assert!(big_bytes + 3 + bigw_bytes + 3 > 25_600);
    let (code, v) = judge(&["eval", "--program", &big, "--cases", &none]);
    assert_eq!(code, 0, "{v}");
    let (code, v) = judge(&[
        "eval",
        "--program",
        &big,
        "--cases",
        &none,
        "--wrapper",
        &bigw,
    ]);
    assert_eq!(code, 2, "{v}");
    assert_eq!(
        v["error"],
        "the scripts together are past the reference-script fee's first tier"
    );

    // Bad cases files are exit 2 with one JSON object, never a panic.
    let deep = format!("{}00", "81".repeat(100_000));
    for (name, content) in [
        ("notjson", "{".to_string()),
        ("empty", json!({"cases": []}).to_string()),
        ("list", json!([]).to_string()),
        (
            "extra",
            json!({"cases": [{"id": "a", "args": []}], "x": 1}).to_string(),
        ),
        ("noid", json!({"cases": [{"args": []}]}).to_string()),
        (
            "dup",
            json!({"cases": [{"id": "a", "args": []}, {"id": "a", "args": []}]}).to_string(),
        ),
        (
            "argtype",
            json!({"cases": [{"id": "a", "args": [{"string": "x"}]}]}).to_string(),
        ),
        (
            "huge",
            json!({"cases": [{"id": "a", "args": [{"int": "9".repeat(100_000)}]}]}).to_string(),
        ),
        (
            "nested",
            json!({"cases": [{"id": "a", "args": [{"cbor": deep}]}]}).to_string(),
        ),
        (
            "deepjson",
            format!("{}{}", "[".repeat(100_000), "]".repeat(100_000)),
        ),
    ] {
        let f = d.file(&format!("{name}.json"), content);
        let (code, v) = judge(&["eval", "--program", &base, "--cases", &f]);
        assert_eq!(code, 2, "{name}: {v}");
        assert_eq!(v["ok"], false, "{name}");
        assert!(v["error"].is_string(), "{name}: {v}");
    }

    // Usage errors.
    for args in [
        vec!["eval"],
        vec!["eval", "--program", &base],
        vec![
            "eval",
            "--program",
            &base,
            "--cases",
            &cases,
            "--bogus",
            "x",
        ],
        vec![
            "eval",
            "--program",
            &base,
            "--program",
            &base,
            "--cases",
            &cases,
        ],
        vec!["check"],
        vec!["nonsense"],
        vec![],
    ] {
        let (code, v) = judge(&args);
        assert_eq!(code, 2, "{args:?}: {v}");
        assert!(v["error"].is_string(), "{args:?}: {v}");
    }
    let missing = d.path("missing.hex");
    let (code, v) = judge(&["check", &missing]);
    assert_eq!((code, v["ok"].clone()), (2, json!(false)), "{v}");
}

#[test]
fn eval_stops_an_infinite_loop_at_the_cap() {
    let d = Dir::new("loop");
    // [(lam x [x x]) (lam x [x x])]
    let omega = d.file(
        "omega.uplc",
        "(program 1.1.0 [(lam x [x x]) (lam x [x x])])",
    );
    let flat = d.path("omega.flat.hex");
    assert_eq!(judge(&["import", &omega, "--out", &flat]).0, 0);
    let cases = d.file(
        "c.json",
        json!({"cases": [{"id": "l", "args": []}]}).to_string(),
    );
    let started = std::time::Instant::now();
    let (code, v) = judge(&["eval", "--program", &flat, "--cases", &cases]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["cases"][0]["result"]["budget_exceeded"], true, "{v}");
    assert_eq!(v["summary"]["errors"], 1);
    assert_eq!(v["summary"]["fits_tx"], false);
    assert!(started.elapsed().as_secs() < 60);
}

#[test] // Large results are digests, and the output stays small
fn large_results_are_digests_and_the_output_stays_small() {
    let d = Dir::new("big");
    let dbl = "(lam x [[(builtin appendByteString) x] x])";
    let big = format!(
        "(program 1.1.0 {}(con bytestring #00){})",
        format!("[{dbl} ").repeat(20),
        "]".repeat(20)
    );
    let src = d.file("big.uplc", big);
    let flat = d.path("big.flat.hex");
    assert_eq!(judge(&["import", &src, "--out", &flat]).0, 0);
    let ids: Vec<Value> = (0..64)
        .map(|i| json!({"id": format!("c{i}"), "args": []}))
        .collect();
    let cases = d.file("c.json", json!({ "cases": ids }).to_string());
    let out = Command::new(env!("CARGO_BIN_EXE_uplc-judge"))
        .args(["eval", "--program", &flat, "--cases", &cases])
        .output()
        .unwrap();
    assert!(out.stdout.len() < 64 * 1024, "{} bytes", out.stdout.len());
    let (code, v) = judge(&["eval", "--program", &flat, "--cases", &cases]);
    assert_eq!(code, 0, "{v}");
    let r = &v["cases"][63]["result"]["digest"];
    assert_eq!(r["kind"], "bytes");
    assert_eq!(r["len"], 1 << 20);
    assert_eq!(r["sha256"].as_str().unwrap().len(), 64);
}

#[test] // Evaluator errors are fixed text, with the same budget in every build
fn evaluator_errors_are_fixed_text_through_the_binary() {
    let d = Dir::new("errors");
    let src = d.file(
        "idx.uplc",
        "(program 1.1.0 [[(builtin indexByteString) (con bytestring #)] (con integer 0)])",
    );
    let flat = d.path("idx.flat.hex");
    assert_eq!(judge(&["import", &src, "--out", &flat]).0, 0);
    let cases = d.file(
        "c.json",
        json!({"cases": [{"id": "e", "args": []}]}).to_string(),
    );
    let (code, v) = judge(&["eval", "--program", &flat, "--cases", &cases]);
    assert_eq!(code, 0, "{v}");
    let c = &v["cases"][0];
    assert_eq!(
        c["result"],
        json!({"error": "bytestring-out-of-bounds: an index outside the bytestring", "code": "bytestring-out-of-bounds", "budget_exceeded": false})
    );
    assert_eq!(
        (c["cpu"].clone(), c["mem"].clone()),
        (json!(13_269), json!(104))
    );
}

#[test] // eval reports the guarded verdict
fn eval_reports_node_rejects_for_a_slice_the_node_would_reject() {
    let d = Dir::new("node-rejects");
    let cases = d.file(
        "c.json",
        json!({"cases": [{"id": "s", "args": []}]}).to_string(),
    );
    let mut outcomes = Vec::new();
    for start in ["9223372036854775807", "9223372036854775808"] {
        let src = d.file(
            &format!("s{start}.uplc"),
            format!(
                "(program 1.1.0 [[[(builtin sliceByteString) (con integer {start})] \
                 (con integer 1)] (con bytestring #0000)])"
            ),
        );
        let flat = d.path(&format!("s{start}.flat.hex"));
        assert_eq!(judge(&["import", &src, "--out", &flat]).0, 0);
        let (code, v) = judge(&["eval", "--program", &flat, "--cases", &cases]);
        assert_eq!(code, 0, "{v}");
        outcomes.push(v["cases"][0].clone());
    }
    assert_eq!(outcomes[0]["result"], json!({"bytes": ""}));
    assert_eq!(outcomes[1]["result"]["code"], "node-rejects");
    // The cost is the unguarded run's: the same at both starts.
    assert_eq!(
        (&outcomes[0]["cpu"], &outcomes[0]["mem"]),
        (&outcomes[1]["cpu"], &outcomes[1]["mem"])
    );
}

#[test] // indexArray cannot be a divergence probe
fn indexarray_cannot_be_probed_the_judge_refuses_it() {
    // The text form does not parse (the crate's parser has no array
    // builtins), and the flat form is refused by tag (89-91, program.rs).
    let d = Dir::new("indexarray");
    let src = d.file(
        "a.uplc",
        "(program 1.1.0 [[(builtin indexArray) [(builtin listToArray) \
         (con (list integer) [1])]] (con integer 0)])",
    );
    let out = d.path("a.flat.hex");
    let (code, v) = judge(&["import", &src, "--out", &out]);
    assert_eq!((code, v["refusal"].as_str()), (1, Some("parse")), "{v}");
    assert!(!Path::new(&out).exists());
}

/// [(lam x [x x]) (lam x [x x])]: loops until the cap stops it.
const OMEGA: &str = "(program 1.1.0 [(lam x [x x]) (lam x [x x])])";

#[test]
fn eval_past_a_wall_clock_limit_prints_one_object_and_exits_1() {
    // The limits can be lowered only in a debug build (the test binaries'
    // default); a release build ignores UPLC_KIT_TEST_LIMITS_MS.
    if !cfg!(debug_assertions) {
        return;
    }
    let d = Dir::new("watchdog");
    let src = d.file("omega.uplc", OMEGA);
    let hex = d.path("omega.flat.hex");
    assert_eq!(judge(&["import", &src, "--out", &hex]).0, 0);
    let cases = d.file(
        "cases.json",
        json!({"cases": [{"id": "first", "args": []}, {"id": "loop-2", "args": []}]}).to_string(),
    );
    for (limits, want) in [
        // The case limit trips during the first case.
        ("30,600000", "time limit exceeded at case first"),
        // The total limit trips too, naming the case running.
        ("600000,30", "time limit exceeded at case first"),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_uplc-judge"))
            .args(["eval", "--program", &hex, "--cases", &cases])
            .env("UPLC_KIT_TEST_LIMITS_MS", limits)
            .output()
            .unwrap();
        let stdout = String::from_utf8(out.stdout).unwrap();
        assert_eq!(stdout.lines().count(), 1, "{stdout}");
        let v: Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(out.status.code(), Some(1), "{v}");
        assert_eq!(
            v,
            json!({"ok": false, "refusal": "time-limit", "detail": want})
        );
    }
}
