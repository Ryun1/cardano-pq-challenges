//! `bench/run`: instructions rank, paired wall time guards.
//!
//! On the seed's 512-case workload (`cases::workload`), Callgrind counts the
//! instructions of each call (the measured frame `pqv_measured`) for the
//! reference and the candidate (both gcc builds). Per side
//! `cost = 0.5 * mean + 0.5 * max`, and `speedup = cost_ref / cost_cand`
//! ranks (SCORING.md). The reference's answers on the workload must be right
//! (else an infra failure), then the candidate's (else it is not scored).
//! Reported, never ranked: means and maxima, the per-byte slope of the
//! candidate on 32- against 4,128-byte messages, and the paired wall-time
//! guard (mirrored blocks; `regressed` rejects, `unstable` is an infra
//! failure). Prints {"metrics": {...}}.
use ckit::runner::{self, Fail};
use ckit::{guard, toolchain};
use harness::cases::{self, MlDsaCase};
use harness::judge::{self, bench_error};
use std::path::Path;

fn counts(exe: &Path, cases: &[MlDsaCase], tag: &str, side: &str) -> Vec<u64> {
    let bytes = runner::encode(&cases.iter().map(MlDsaCase::input).collect::<Vec<_>>());
    let work = judge::scratch(tag);
    let r = runner::callgrind(exe, &bytes, cases.len(), &work, judge::VALGRIND_LIMIT);
    let _ = std::fs::remove_dir_all(&work);
    match r {
        Ok(v) => v,
        Err(Fail::Candidate(e)) if side == "candidate" => {
            bench_error(false, &format!("callgrind: {e}"))
        }
        Err(e) => bench_error(true, &format!("callgrind ({side}): {}", e.text())),
    }
}

/// The first workload case whose answer is not its expected one.
fn first_wrong(work: &[MlDsaCase], got: &[i64]) -> Option<String> {
    work.iter()
        .zip(got)
        .enumerate()
        .find(|(_, (k, &g))| g != k.expect as i64)
        .map(|(i, (case, got))| {
            format!(
                "workload[{i}] ({}): returned {got}, expected {}",
                case.what, case.expect as i64
            )
        })
}

fn mean(v: &[u64]) -> f64 {
    v.iter().map(|&x| x as f64).sum::<f64>() / v.len() as f64
}

/// `implied_cpu_units` (SCORING.md, a projection, never ranked): Plutus's
/// Ed25519 intercept scaled by the candidate's wall time per verify over
/// libsodium's Ed25519 verify, both timed on this machine in this session.
/// Returns the JSON values of ed25519_us_per_verify, implied_cpu_units and
/// implied_cpu_units_note (null where they cannot be measured).
fn implied_cpu_units(root: &Path, candidate_us: f64) -> (String, String, String) {
    let tool = root.join(judge::ED25519_TIME);
    let note = |s: &str| ("null".to_string(), "null".to_string(), judge::json_str(s));
    if !tool.is_file() {
        return note("judge/bin/ed25519-time is missing (setup.sh builds it against libsodium)");
    }
    let o = match ckit::proc::run(
        &tool.display().to_string(),
        &["21"],
        root,
        &[],
        judge::NATIVE_LIMIT,
    ) {
        Ok(o) if o.ok() => o,
        Ok(o) => return note(&format!("ed25519-time {}: {}", o.how(), o.stderr_tail(300))),
        Err(e) => return note(&e),
    };
    let ns: f64 = match String::from_utf8_lossy(&o.stdout).trim().parse() {
        Ok(v) if v > 0.0 => v,
        _ => return note("ed25519-time printed no time"),
    };
    let ed_us = ns / 1000.0;
    let implied = (judge::ED25519_CPU_UNITS * candidate_us / ed_us).round();
    (
        format!("{ed_us:.3}"),
        format!("{implied:.0}"),
        judge::json_str(
            "a projection, not a cost: 53,384,111 (Plutus's verifyEd25519Signature intercept) x \
             this run's wall time per verify / libsodium Ed25519 verify's on the same machine",
        ),
    )
}

fn main() {
    judge::on_panic(judge::Shape::Bench);
    let root = std::env::current_dir().expect("cwd");
    let seed = judge::seed().unwrap_or_else(|e| bench_error(true, &e));
    let blocks: usize = judge::env_or("CB_PERF_BLOCKS", 4);
    let max_dispersion: f64 = judge::env_or("CB_PERF_MAX_DISPERSION", 0.08);
    let reference = root.join(judge::REFERENCE_BIN).join("gcc");
    let candidate = root.join(judge::CANDIDATE_BIN).join("gcc");

    let work = cases::workload(seed);
    let bytes = runner::encode(&work.iter().map(MlDsaCase::input).collect::<Vec<_>>());
    // Right answers first (fast native runs). The reference must give every
    // expected answer, or the judge is wrong (infra); a wrong candidate is
    // not scored.
    match runner::check(&reference, &bytes, work.len(), &root, judge::NATIVE_LIMIT) {
        Ok(c) => {
            if let Some(w) = first_wrong(&work, &c.answers) {
                bench_error(
                    true,
                    &format!("the reference disagrees with the generator: {w}"),
                );
            }
        }
        Err(e) => bench_error(
            true,
            &format!("the reference failed on the workload: {}", e.text()),
        ),
    }
    match runner::check(&candidate, &bytes, work.len(), &root, judge::NATIVE_LIMIT) {
        Ok(c) => {
            if let Some(w) = first_wrong(&work, &c.answers) {
                bench_error(false, &w);
            }
        }
        Err(Fail::Candidate(e)) => bench_error(false, &format!("workload: {e}")),
        Err(Fail::Infra(e)) => bench_error(true, &format!("workload: {e}")),
    }

    let ir = counts(&reference, &work, "cg-ref", "reference");
    let ic = counts(&candidate, &work, "cg-cand", "candidate");
    let (mean_r, max_r) = (mean(&ir), *ir.iter().max().unwrap() as f64);
    let (mean_c, max_c) = (mean(&ic), *ic.iter().max().unwrap() as f64);
    let cost_r = 0.5 * mean_r + 0.5 * max_r;
    let cost_c = 0.5 * mean_c + 0.5 * max_c;
    let speedup = cost_r / cost_c;

    let slope = cases::slope_cases(seed);
    let sc = counts(&candidate, &slope, "cg-slope", "candidate");
    let half = cases::SLOPE_CASES;
    let slope_per_byte =
        (mean(&sc[half..]) - mean(&sc[..half])) / (cases::SLOPE_LONG - cases::SLOPE_SHORT) as f64;

    let g = match guard::guard(
        &reference,
        &candidate,
        &bytes,
        blocks,
        21,
        &root,
        judge::NATIVE_LIMIT,
    ) {
        Ok(g) => g,
        Err(Fail::Candidate(e)) => bench_error(false, &format!("wall time: {e}")),
        Err(Fail::Infra(e)) => bench_error(true, &format!("wall time: {e}")),
    };
    let verdict = g.verdict(max_dispersion);
    let per_verify_us = g.ns_candidate / work.len() as f64 / 1000.0;
    let ref_per_verify_us = g.ns_reference / work.len() as f64 / 1000.0;
    let (ed_us, implied, implied_note) = implied_cpu_units(&root, per_verify_us);
    let tools: Vec<String> = toolchain::versions()
        .iter()
        .map(|v| judge::json_str(v))
        .collect();

    println!(
        "{{\"metrics\": {{\"speedup\": {speedup:.6}, \
         \"cost_instr\": {cost_c:.1}, \"reference_cost_instr\": {cost_r:.1}, \
         \"mean_instr\": {mean_c:.1}, \"max_instr\": {max_c}, \
         \"reference_mean_instr\": {mean_r:.1}, \"reference_max_instr\": {max_r}, \
         \"slope_instr_per_byte\": {slope_per_byte:.3}, \
         \"wall_speedup\": {:.4}, \"wall_rel_mad_candidate\": {:.4}, \"wall_rel_mad_reference\": {:.4}, \
         \"wall_cross_block\": {:.4}, \"guard\": \"{verdict}\", \
         \"wall_us_per_verify\": {per_verify_us:.2}, \"reference_wall_us_per_verify\": {ref_per_verify_us:.2}, \
         \"ed25519_us_per_verify\": {ed_us}, \"implied_cpu_units\": {implied}, \
         \"implied_cpu_units_note\": {implied_note}, \
         \"n\": {}, \"tools\": [{}]}}}}",
        g.speedup,
        g.rel_mad_candidate,
        g.rel_mad_reference,
        g.cross_block,
        work.len(),
        tools.join(", ")
    );
}
