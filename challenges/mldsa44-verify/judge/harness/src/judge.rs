//! What the binaries share: paths, limits, the seed and JSON output.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// The interface symbol.
pub const SYMBOL: &str = "mldsa44_verify";
/// The candidate's tree and the build's outputs, relative to the workspace
/// (the challenge directory `cb` runs the commands in).
pub const CANDIDATE_SRC: &str = "candidate/src";
pub const CANDIDATE_BIN: &str = ".bin";
/// The reference's runners, built by setup.sh from reference/src.
pub const REFERENCE_SRC: &str = "reference/src";
pub const REFERENCE_BIN: &str = "judge/bin/ref";
pub const INCLUDE: &str = "judge/c/include";
pub const RUNNER_C: &str = "judge/c/runner.c";
/// The Ed25519 calibration timer (judge/c/ed25519_time.c), built by setup.sh.
pub const ED25519_TIME: &str = "judge/bin/ed25519-time";
/// Plutus's CPU intercept of verifyEd25519Signature (picoseconds on the
/// Plutus benchmark machine): the calibration point of implied_cpu_units.
pub const ED25519_CPU_UNITS: f64 = 53_384_111.0;
/// The stack a verify may use (RULES.md).
pub const STACK_LIMIT: u64 = 64 * 1024;

/// Time limits per runner invocation. A verify of the baseline takes about
/// 0.1 to 0.3 ms natively and 50 times that under Valgrind; these are far
/// above both, to tell a hang from a slow runner.
pub const NATIVE_LIMIT: Duration = Duration::from_secs(120);
pub const VALGRIND_LIMIT: Duration = Duration::from_secs(900);

pub fn kit(root: &Path) -> (PathBuf, PathBuf) {
    (root.join(INCLUDE), root.join(RUNNER_C))
}

/// CB_SEED (cb sets it); 1 if unset, for runs by hand.
pub fn seed() -> u64 {
    std::env::var("CB_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1)
}

pub fn env_or<T: std::str::FromStr>(name: &str, default: T) -> T {
    std::env::var(name)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

pub fn json_str(s: &str) -> String {
    serde_json::Value::String(s.to_string()).to_string()
}

/// Prints verify's one JSON object and exits: 0 passed, 1 the candidate
/// failed, 2 the judge or its environment failed.
pub fn verdict(ok: bool, infra: bool, detail: &str) -> ! {
    if infra {
        println!(
            "{{\"ok\": false, \"infra\": true, \"detail\": {}}}",
            json_str(detail)
        );
        std::process::exit(2);
    }
    println!("{{\"ok\": {ok}, \"detail\": {}}}", json_str(detail));
    std::process::exit(if ok { 0 } else { 1 });
}

/// Prints bench's error object and exits 1 (candidate) or 2 (infra).
pub fn bench_error(infra: bool, e: &str) -> ! {
    if infra {
        println!("{{\"error\": {}, \"infra\": true}}", json_str(e));
        std::process::exit(2);
    }
    println!("{{\"error\": {}}}", json_str(e));
    std::process::exit(1);
}

/// A fresh scratch directory under the system temp dir.
pub fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "pqv-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let _ = std::fs::create_dir_all(&d);
    d
}
