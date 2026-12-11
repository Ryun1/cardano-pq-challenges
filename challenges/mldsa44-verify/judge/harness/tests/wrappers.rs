//! verifier/run and bench/run around a stand-in judge: a judge that prints
//! nothing is the environment's failure whatever its exit status, and what a
//! judge prints passes through with its status.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

fn challenge() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A copy of `script` (verifier/run or bench/run) in a fresh challenge
/// directory whose judge/bin/<bin> prints `out` and exits `code`. Returns
/// the wrapper's exit status and stdout.
fn wrapped(script: &str, bin: &str, out: &str, code: i32) -> (Option<i32>, String) {
    let tag = format!("{}-{code}-{}", script.replace('/', "-"), out.len());
    let dir = std::env::temp_dir().join(format!("pqv-wrap-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let w = dir.join(script);
    std::fs::create_dir_all(w.parent().unwrap()).unwrap();
    std::fs::create_dir_all(dir.join("judge/bin")).unwrap();
    std::fs::copy(challenge().join(script), &w).unwrap();
    let j = dir.join("judge/bin").join(bin);
    std::fs::write(&j, format!("#!/bin/sh\nprintf '%s' '{out}'\nexit {code}\n")).unwrap();
    for p in [&w, &j] {
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let o = Command::new("bash").arg(&w).output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    (
        o.status.code(),
        String::from_utf8_lossy(&o.stdout).into_owned(),
    )
}

fn json(s: &str) -> serde_json::Value {
    serde_json::from_str(s.trim()).unwrap_or_else(|e| panic!("{s:?}: {e}"))
}

#[test]
fn a_silent_judge_is_infra_whatever_its_status() {
    for code in [0, 1, 2, 101] {
        let (st, out) = wrapped("verifier/run", "verify", "", code);
        let v = json(&out);
        assert_eq!(st, Some(2), "verify exit {code}: {out}");
        assert_eq!(
            (v["ok"].as_bool(), v["infra"].as_bool()),
            (Some(false), Some(true))
        );
        let (st, out) = wrapped("bench/run", "bench", "", code);
        let v = json(&out);
        assert_eq!(st, Some(2), "bench exit {code}: {out}");
        assert_eq!(v["infra"].as_bool(), Some(true));
        assert!(v["error"].is_string());
    }
}

#[test]
fn a_judges_object_passes_through() {
    let (st, out) = wrapped(
        "verifier/run",
        "verify",
        r#"{"ok": false, "detail": "x"}"#,
        1,
    );
    assert_eq!((st, json(&out)["detail"].as_str()), (Some(1), Some("x")));
    let (st, out) = wrapped("bench/run", "bench", r#"{"metrics": {"speedup": 1}}"#, 0);
    assert_eq!(st, Some(0));
    assert_eq!(json(&out)["metrics"]["speedup"].as_i64(), Some(1));
}
