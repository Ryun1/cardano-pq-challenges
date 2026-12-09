//! `cost-model/check-koios.sh` against a Koios `cli_protocol_params` response
//! built from the pin itself (`cost-model/plutusv3-costs.json` and
//! `cost-model/mainnet.json`), and edited copies of it. Re-pinning therefore
//! needs no fixture update. No network.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

const SCRIPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../cost-model/check-koios.sh");
const COSTS: &str = include_str!("../../cost-model/plutusv3-costs.json");
const PIN: &str = include_str!("../../cost-model/mainnet.json");

fn pin() -> Value {
    serde_json::from_str(PIN).unwrap()
}

/// The response Koios gives when mainnet matches the pin, with the field names
/// of the real response (`protocolVersion.major`, `costModels.PlutusV3`,
/// `executionUnitPrices.{priceMemory,priceSteps}` as decimals,
/// `maxTxExecutionUnits.{steps,memory}`, `maxTxSize`,
/// `minFeeRefScriptCostPerByte`) and a few of its other
/// fields, which the script must ignore.
fn matching_response() -> Value {
    let p = pin();
    let costs: Value = serde_json::from_str(COSTS).unwrap();
    let price = |k: &str| p[k][0].as_u64().unwrap() as f64 / p[k][1].as_u64().unwrap() as f64;
    json!({
        "collateralPercentage": 150,
        "costModels": {"PlutusV1": [100788, 420], "PlutusV3": costs},
        "executionUnitPrices": {
            "priceMemory": price("price_memory"),
            "priceSteps": price("price_steps"),
        },
        "maxBlockExecutionUnits": {"memory": 72000000, "steps": 20000000000_u64},
        "maxTxExecutionUnits": {"memory": p["max_tx_mem"], "steps": p["max_tx_cpu"]},
        "maxTxSize": p["max_tx_size"],
        "minFeeRefScriptCostPerByte": p["min_fee_ref_script_cost_per_byte"],
        "protocolVersion": {"major": p["protocol_major"], "minor": 0},
        "txFeeFixed": 155381,
    })
}

/// Runs the script on `response`: (exit code, the one JSON object on stdout).
/// Fails unless stdout is exactly one JSON object.
fn check(response: &Path) -> (i32, Value) {
    let out = Command::new(SCRIPT)
        .env("CHECK_KOIOS_RESPONSE", response)
        .output()
        .unwrap();
    (out.status.code().unwrap(), one_object(&out.stdout))
}

fn one_object(stdout: &[u8]) -> Value {
    let text = String::from_utf8(stdout.to_vec()).unwrap();
    let values: Vec<Value> = serde_json::Deserializer::from_str(&text)
        .into_iter::<Value>()
        .collect::<Result<_, _>>()
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {text:?}"));
    assert_eq!(
        values.len(),
        1,
        "stdout must hold exactly one JSON value: {text:?}"
    );
    assert!(values[0].is_object(), "{text}");
    values.into_iter().next().unwrap()
}

/// Writes `contents` to a file under cargo's per-test scratch directory.
fn scratch(name: &str, contents: &[u8]) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("check_koios");
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, contents).unwrap();
    p
}

/// The matching response with `edit` applied, written out.
fn edited(name: &str, edit: impl FnOnce(&mut Value)) -> PathBuf {
    let mut v = matching_response();
    edit(&mut v);
    scratch(name, serde_json::to_string_pretty(&v).unwrap().as_bytes())
}

fn assert_differs(v: &Value, code: i32, field: &str) {
    assert_eq!(code, 1, "{v}");
    assert_eq!(v["ok"], false, "{v}");
    for (k, want_ok) in [
        ("prices_match", field != "prices_match"),
        ("max_tx_match", field != "max_tx_match"),
        ("ref_script_fee_match", field != "ref_script_fee_match"),
    ] {
        assert_eq!(v[k], want_ok, "{k} in {v}");
    }
}

fn assert_cannot_check(what: &str, path: &Path) {
    let (code, v) = check(path);
    assert_eq!(code, 2, "{what}: {v}");
    assert_eq!(v["ok"], false, "{what}: {v}");
    assert!(v["detail"].is_string(), "{what}: {v}");
}

#[test]
fn a_response_matching_the_pin_is_ok() {
    let _serial = serial();
    let expected = json!({
        "ok": true, "protocol_major": 11, "plutus_v3_params": 350,
        "plutus_v3_sha256": pin()["plutus_v3_sha256"], "prices_match": true, "max_tx_match": true,
        "ref_script_fee_match": true,
    });
    assert_eq!(
        expected["plutus_v3_sha256"],
        "6b74a19b00bcca178a4c723c0ce871d41fc5c5a417d738798faea60930961b4e"
    );
    let (code, v) = check(&edited("same.json", |_| {}));
    assert_eq!((code, &v), (0, &expected));
    // Layout does not matter: compact, and prices as the decimals Koios prints.
    let compact = serde_json::to_string(&matching_response())
        .unwrap()
        .replace("5.77e-2", "0.0577")
        .replace("7.21e-5", "0.0000721");
    let (code, v) = check(&scratch("compact.json", compact.as_bytes()));
    assert_eq!((code, &v), (0, &expected));
}

#[test]
fn one_parameter_changed_is_a_difference() {
    let _serial = serial();
    let (code, v) = check(&edited("param.json", |v| {
        let p = &mut v["costModels"]["PlutusV3"][57];
        *p = (p.as_i64().unwrap() + 1).into();
    }));
    assert_differs(&v, code, "plutus_v3_sha256");
    assert_eq!(v["plutus_v3_params"], 350);
    assert_ne!(v["plutus_v3_sha256"], pin()["plutus_v3_sha256"]);
}

#[test]
fn the_count_changed_is_a_difference() {
    let _serial = serial();
    let (code, v) = check(&edited("count.json", |v| {
        v["costModels"]["PlutusV3"]
            .as_array_mut()
            .unwrap()
            .push(0.into());
    }));
    assert_differs(&v, code, "plutus_v3_params");
    assert_eq!(v["plutus_v3_params"], 351);
    let (code, v) = check(&edited("short.json", |v| {
        v["costModels"]["PlutusV3"].as_array_mut().unwrap().pop();
    }));
    assert_differs(&v, code, "plutus_v3_params");
    assert_eq!(v["plutus_v3_params"], 349);
}

#[test]
fn the_protocol_changed_is_a_difference() {
    let _serial = serial();
    let (code, v) = check(&edited("protocol.json", |v| {
        v["protocolVersion"]["major"] = 12.into();
    }));
    assert_differs(&v, code, "protocol_major");
    assert_eq!(v["protocol_major"], 12);
    assert_eq!(v["plutus_v3_sha256"], pin()["plutus_v3_sha256"]);
}

#[test]
fn a_price_changed_is_a_difference() {
    let _serial = serial();
    let (code, v) = check(&edited("steps.json", |v| {
        v["executionUnitPrices"]["priceSteps"] = 0.0000722.into();
    }));
    assert_differs(&v, code, "prices_match");
    let (code, v) = check(&edited("memory.json", |v| {
        v["executionUnitPrices"]["priceMemory"] = 0.0578.into();
    }));
    assert_differs(&v, code, "prices_match");
}

#[test]
fn the_reference_script_price_changed_is_a_difference() {
    let _serial = serial();
    assert_eq!(pin()["min_fee_ref_script_cost_per_byte"], 15);
    for price in [json!(16), json!(15.5), json!(0)] {
        let (code, v) = check(&edited("refscript.json", |v| {
            v["minFeeRefScriptCostPerByte"] = price.clone()
        }));
        assert_differs(&v, code, "ref_script_fee_match");
    }
    // Written as Koios might write a rational, 15.0 is the same price.
    let same = serde_json::to_string(&matching_response())
        .unwrap()
        .replace(
            "\"minFeeRefScriptCostPerByte\":15",
            "\"minFeeRefScriptCostPerByte\":15.0",
        );
    assert!(same.contains(":15.0"));
    let (code, v) = check(&scratch("refscript-float.json", same.as_bytes()));
    assert_eq!((code, &v["ok"]), (0, &json!(true)), "{v}");
}

#[test]
fn a_limit_changed_is_a_difference() {
    let _serial = serial();
    for (name, path, value) in [
        (
            "mem.json",
            ["maxTxExecutionUnits", "memory"],
            16_500_001_i64,
        ),
        ("cpu.json", ["maxTxExecutionUnits", "steps"], 14_000_000_000),
    ] {
        let (code, v) = check(&edited(name, |v| v[path[0]][path[1]] = value.into()));
        assert_differs(&v, code, "max_tx_match");
    }
    let (code, v) = check(&edited("size.json", |v| v["maxTxSize"] = 16_385.into()));
    assert_differs(&v, code, "max_tx_match");
}

#[test]
fn an_unreadable_or_foreign_response_cannot_be_checked() {
    let _serial = serial();
    let good = serde_json::to_string(&matching_response()).unwrap();
    let missing = Path::new(env!("CARGO_TARGET_TMPDIR")).join("check_koios/does-not-exist.json");
    assert_cannot_check("missing", &missing);
    for (what, body) in [
        ("html", "<html>502 Bad Gateway</html>".to_string()),
        ("empty", String::new()),
        ("whitespace", " \n".to_string()),
        (
            "truncated",
            "{\"costModels\": {\"PlutusV3\": [1,".to_string(),
        ),
        (
            "no model",
            "{\"protocolVersion\": {\"major\": 11}}".to_string(),
        ),
        ("empty array", "[]".to_string()),
        ("array of the response", format!("[{good}]")),
        ("a number", "11".to_string()),
        // Several values: the reviewer's case (a first value whose empty
        // string adds nothing to the hash), the other order, and twice.
        (
            "decoy then response",
            format!("{{\"costModels\":{{\"PlutusV3\":\"\"}}}}\n{good}"),
        ),
        (
            "response then decoy",
            format!("{good}\n{{\"costModels\":{{\"PlutusV3\":\"\"}}}}"),
        ),
        ("response twice", format!("{good}\n{good}")),
        ("response then junk", format!("{good} x")),
        ("nested one level deeper", format!("{{\"data\": {good}}}")),
    ] {
        assert_cannot_check(what, &scratch(&format!("{what}.json"), body.as_bytes()));
    }
}

#[test]
fn a_malformed_field_cannot_be_checked() {
    let _serial = serial();
    type Edit = fn(&mut Value);
    let cases: [(&str, Edit); 13] = [
        ("cost string", |v| {
            v["costModels"]["PlutusV3"][3] = "1".into()
        }),
        ("cost float", |v| {
            v["costModels"]["PlutusV3"][3] = 1.5.into()
        }),
        ("cost whole float", |v| {
            v["costModels"]["PlutusV3"][3] = 1.0.into()
        }),
        ("cost null", |v| {
            v["costModels"]["PlutusV3"][3] = Value::Null
        }),
        ("costs not a list", |v| {
            v["costModels"]["PlutusV3"] = "".into()
        }),
        ("major float", |v| {
            v["protocolVersion"]["major"] = 11.5.into()
        }),
        ("major string", |v| {
            v["protocolVersion"]["major"] = "11".into()
        }),
        ("steps float", |v| {
            v["maxTxExecutionUnits"]["steps"] = 1e10.into()
        }),
        ("size missing", |v| {
            v.as_object_mut().unwrap().remove("maxTxSize");
        }),
        ("price string", |v| {
            v["executionUnitPrices"]["priceSteps"] = "0.0000721".into()
        }),
        ("ref script price string", |v| {
            v["minFeeRefScriptCostPerByte"] = "15".into()
        }),
        ("ref script price missing", |v| {
            v.as_object_mut()
                .unwrap()
                .remove("minFeeRefScriptCostPerByte");
        }),
        ("prices missing", |v| {
            v.as_object_mut().unwrap().remove("executionUnitPrices");
        }),
    ];
    for (what, edit) in cases {
        assert_cannot_check(what, &edited(&format!("{what}.json"), edit));
    }
}

#[test]
fn koios_unreachable_cannot_be_checked() {
    let _serial = serial();
    // A `curl` that fails as an offline machine's would; no request is made.
    let bin = Path::new(env!("CARGO_TARGET_TMPDIR")).join("check_koios/offline-bin");
    std::fs::create_dir_all(&bin).unwrap();
    let curl = bin.join("curl");
    std::fs::write(
        &curl,
        "#!/bin/sh\necho 'curl: (6) Could not resolve host' >&2\nexit 6\n",
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let out = Command::new(SCRIPT)
        .env_remove("CHECK_KOIOS_RESPONSE")
        .env("PATH", path)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let v = one_object(&out.stdout);
    assert_eq!(v["ok"], false);
    assert!(
        v["detail"].as_str().unwrap().contains("cannot be reached"),
        "{v}"
    );
}

/// Every test in this binary holds this lock for its whole run. On Linux,
/// `execve` of a file that some process still has open for writing fails
/// with ETXTBSY ("Text file busy"). A test writes its stand-in executables
/// and then runs them; if another test thread forks (any `Command::spawn`)
/// while the file is open for writing, the child holds a copy of that
/// descriptor until its own exec, and an exec of the stand-in in that window
/// fails. Writing to a temp name and renaming does not help: the inherited
/// descriptor is on the same inode. Holding one lock from before the first
/// write until every spawned process has exited means no fork in this
/// binary can overlap a write. (macOS has no ETXTBSY for scripts, so this
/// showed only on Linux CI.)
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}
