//! A judge binary that panics (a judge bug) prints the infra object of its
//! shape and exits 2, never 101 with nothing on stdout (which cb would count
//! as the candidate's failed verify). The panic here is a real one: the
//! binaries' `current_dir().expect("cwd")`, run from a directory removed
//! after the shell entered it.
#![cfg(unix)]

use std::process::Command;

fn run_in_removed_dir(exe: &str, tag: &str) -> (Option<i32>, serde_json::Value) {
    let dir = std::env::temp_dir().join(format!("pqv-panic-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let o = Command::new("sh")
        .args(["-c", r#"cd "$1" && rmdir "$1" && exec "$2""#, "sh"])
        .arg(&dir)
        .arg(exe)
        .env_remove("CB_SEED")
        .output()
        .unwrap();
    let _ = std::fs::remove_dir(&dir);
    let out = String::from_utf8_lossy(&o.stdout);
    let v = serde_json::from_str(out.trim())
        .unwrap_or_else(|e| panic!("{tag}: stdout {out:?} is not one JSON object: {e}"));
    (o.status.code(), v)
}

#[test]
fn verify_and_cbuild_panics_are_infra() {
    for (exe, tag) in [
        (env!("CARGO_BIN_EXE_verify"), "verify"),
        (env!("CARGO_BIN_EXE_cbuild"), "cbuild"),
    ] {
        let (code, v) = run_in_removed_dir(exe, tag);
        assert_eq!(code, Some(2), "{tag}: {v}");
        assert_eq!(v["ok"].as_bool(), Some(false), "{tag}: {v}");
        assert_eq!(v["infra"].as_bool(), Some(true), "{tag}: {v}");
        assert!(v["detail"].as_str().unwrap().contains("panicked"), "{v}");
    }
}

#[test]
fn bench_panics_are_infra() {
    let (code, v) = run_in_removed_dir(env!("CARGO_BIN_EXE_bench"), "bench");
    assert_eq!(code, Some(2), "{v}");
    assert_eq!(v["infra"].as_bool(), Some(true), "{v}");
    assert!(v["error"].as_str().unwrap().contains("panicked"), "{v}");
}

/// A set but garbled CB_SEED is the judge's failure, never seed 1.
#[test]
fn a_garbled_seed_is_infra() {
    for (exe, key) in [
        (env!("CARGO_BIN_EXE_verify"), "detail"),
        (env!("CARGO_BIN_EXE_bench"), "error"),
    ] {
        let o = Command::new(exe)
            .env("CB_SEED", "12x")
            .current_dir(std::env::temp_dir())
            .output()
            .unwrap();
        let v: serde_json::Value =
            serde_json::from_str(String::from_utf8_lossy(&o.stdout).trim()).unwrap();
        assert_eq!(o.status.code(), Some(2), "{v}");
        assert_eq!(v["infra"].as_bool(), Some(true), "{v}");
        assert!(v[key].as_str().unwrap().contains("CB_SEED"), "{v}");
    }
}

/// A set but garbled CB_PERF_BLOCKS or CB_PERF_MAX_DISPERSION is the
/// judge's failure, never the default.
#[test]
fn garbled_perf_variables_are_infra() {
    for (var, value) in [
        ("CB_PERF_BLOCKS", "twelve"),
        ("CB_PERF_BLOCKS", "-1"),
        ("CB_PERF_MAX_DISPERSION", "2%"),
        ("CB_PERF_MAX_DISPERSION", "NaN"),
        ("CB_PERF_MAX_DISPERSION", "0"),
    ] {
        let o = Command::new(env!("CARGO_BIN_EXE_bench"))
            .env("CB_SEED", "1")
            .env(var, value)
            .current_dir(std::env::temp_dir())
            .output()
            .unwrap();
        let v: serde_json::Value =
            serde_json::from_str(String::from_utf8_lossy(&o.stdout).trim()).unwrap();
        assert_eq!(o.status.code(), Some(2), "{var}={value}: {v}");
        assert_eq!(v["infra"].as_bool(), Some(true), "{v}");
        assert!(v["error"].as_str().unwrap().contains("CB_PERF"), "{v}");
    }
}
