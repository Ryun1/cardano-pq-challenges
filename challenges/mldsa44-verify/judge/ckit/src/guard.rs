//! Paired wall time: the reference (B) and the candidate (C) timed on one
//! pinned CPU in mirrored blocks of four fresh runs (BCCB, then CBBC,
//! alternating), each block at one code-layout phase (block k uses phase
//! k mod phases, the same phase on both sides), on one code path.
//!
//! One run ([`run_value`]): the driver's untimed warm-up passes, then timed
//! passes over the cases, every call timed; per case the median over the
//! passes; the run's value is the mean over the cases of those medians
//! (nanoseconds per verify). A block's ratio is median(B runs) / median(C
//! runs); the result ([`Paired::speedup`]) is the geometric mean of the
//! blocks' ratios. The parameters are the challenge's ([`Formula`]).
//!
//! Spread: `cross_block`, the largest deviation of a block's ratio from the
//! geometric mean of its phase's blocks (layout moves a phase's ratio
//! repeatably by several percent, which is not noise), and rel-MAD of each
//! side's run values (reported).

use crate::runner::{self, CodePath, Fail};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub fn median(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = s.len();
    if n == 0 {
        f64::NAN
    } else if n % 2 == 1 {
        s[n / 2]
    } else {
        (s[n / 2 - 1] + s[n / 2]) / 2.0
    }
}

/// median(|x − median|) / median.
pub fn rel_mad(v: &[f64]) -> f64 {
    let m = median(v);
    let d: Vec<f64> = v.iter().map(|x| (x - m).abs()).collect();
    median(&d) / m
}

fn geomean(v: &[f64]) -> f64 {
    (v.iter().map(|r| r.ln()).sum::<f64>() / v.len() as f64).exp()
}

/// The candidate more than 8% slower than the reference in wall time
/// (candidate time > 1.08 x reference time) is `regressed`: a speedup under
/// 1 / 1.08 (about 0.926).
pub const MAX_SLOWDOWN: f64 = 1.08;

/// How one run is timed.
#[derive(Clone, Copy, Debug)]
pub struct Formula {
    /// Untimed passes over the cases at the start of each run.
    pub warmup_passes: u32,
    /// Timed passes; each call's time, per case the median over these.
    pub timed_passes: u32,
}

/// A run's value from its per-call times (one row of `n` per timed pass):
/// per case the median over the passes, then the mean over the cases.
pub fn run_value(rows: &[Vec<u64>]) -> f64 {
    let n = rows.first().map_or(0, Vec::len);
    let per_case: Vec<f64> = (0..n)
        .map(|i| median(&rows.iter().map(|r| r[i] as f64).collect::<Vec<_>>()))
        .collect();
    per_case.iter().sum::<f64>() / n as f64
}

/// The result of a paired comparison.
#[derive(Debug, Clone)]
pub struct Paired {
    /// Reference time / candidate time: the geometric mean of the blocks'
    /// ratios.
    pub speedup: f64,
    /// Per block, its ratio and its layout phase (index).
    pub blocks: Vec<(f64, usize)>,
    /// Per layout phase, the geometric mean of its blocks' ratios.
    pub phase_ratios: Vec<f64>,
    pub rel_mad_candidate: f64,
    pub rel_mad_reference: f64,
    /// The largest deviation of a block's ratio from its phase's geometric
    /// mean (0 when no phase has two blocks).
    pub cross_block: f64,
    /// The largest deviation of a block's ratio from the overall geometric
    /// mean, layout included (reported).
    pub cross_block_all: f64,
    /// Median run value per side, nanoseconds per verify.
    pub ns_candidate: f64,
    pub ns_reference: f64,
}

/// The pure part of [`paired`]: the blocks' run values (per block: its
/// phase, the B values, the C values).
pub fn summarise(blocks: &[(usize, Vec<f64>, Vec<f64>)], phases: usize) -> Paired {
    let ratios: Vec<(f64, usize)> = blocks
        .iter()
        .map(|(p, b, c)| (median(b) / median(c), *p))
        .collect();
    let all: Vec<f64> = ratios.iter().map(|r| r.0).collect();
    let g = geomean(&all);
    let phase_ratios: Vec<f64> = (0..phases)
        .map(|p| {
            let v: Vec<f64> = ratios.iter().filter(|r| r.1 == p).map(|r| r.0).collect();
            if v.is_empty() {
                f64::NAN
            } else {
                geomean(&v)
            }
        })
        .collect();
    let cross_block = ratios
        .iter()
        .map(|(r, p)| (r / phase_ratios[*p] - 1.0).abs())
        .fold(0.0, f64::max);
    let bs: Vec<f64> = blocks.iter().flat_map(|b| b.1.clone()).collect();
    let cs: Vec<f64> = blocks.iter().flat_map(|b| b.2.clone()).collect();
    Paired {
        speedup: g,
        blocks: ratios.clone(),
        phase_ratios,
        rel_mad_candidate: rel_mad(&cs),
        rel_mad_reference: rel_mad(&bs),
        cross_block,
        cross_block_all: all.iter().map(|r| (r / g - 1.0).abs()).fold(0.0, f64::max),
        ns_candidate: median(&cs),
        ns_reference: median(&bs),
    }
}

/// Times `reference` against `candidate` on `path`: `blocks` mirrored
/// blocks, block k at layout phase k mod `reference.len()` (each side's
/// runner per phase, the same phase on both sides), every run pinned to
/// `cpu`. A failed run of the candidate is the candidate's failure; any
/// failure of a reference run is Infra.
#[allow(clippy::too_many_arguments)]
pub fn paired(
    reference: &[PathBuf],
    candidate: &[PathBuf],
    path: CodePath,
    bytes: &[u8],
    n: usize,
    blocks: usize,
    formula: Formula,
    cpu: usize,
    dir: &Path,
    limit: Duration,
) -> Result<Paired, Fail> {
    assert_eq!(reference.len(), candidate.len(), "one runner per phase");
    let phases = reference.len();
    let run = |exe: &Path| {
        runner::time(
            exe,
            path,
            bytes,
            n,
            formula.warmup_passes,
            formula.timed_passes,
            cpu,
            dir,
            limit,
        )
        .map(|rows| run_value(&rows))
    };
    let mut out = Vec::with_capacity(blocks);
    for k in 0..blocks {
        let p = k % phases;
        let order = if k % 2 == 0 {
            [false, true, true, false] // BCCB
        } else {
            [true, false, false, true] // CBBC
        };
        let (mut b, mut c) = (Vec::new(), Vec::new());
        for cand in order {
            if cand {
                c.push(run(&candidate[p])?);
            } else {
                b.push(run(&reference[p]).map_err(|e| {
                    Fail::Infra(format!("the reference's timing run: {}", e.text()))
                })?);
            }
        }
        out.push((p, b, c));
    }
    Ok(summarise(&out, phases))
}

/// The verdict of the scored comparison and the portable-path guard:
/// `unstable` if the scored comparison's `cross_block` is over
/// `max_dispersion` (too noisy to rank: an infra failure, not a rejection),
/// else `regressed` if the candidate's portable path is more than 8% slower
/// than the reference's ([`MAX_SLOWDOWN`]), else `pass`.
pub fn verdict(scored: &Paired, portable: &Paired, max_dispersion: f64) -> &'static str {
    if scored.cross_block > max_dispersion || !scored.speedup.is_finite() {
        "unstable"
    } else if portable.speedup < 1.0 / MAX_SLOWDOWN {
        "regressed"
    } else {
        "pass"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats() {
        assert_eq!(median(&[3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&[4.0, 1.0, 2.0, 3.0]), 2.5);
        assert!((rel_mad(&[10.0, 11.0, 9.0, 10.0, 30.0]) - 0.1).abs() < 1e-12);
        // Per case the median over passes, then the mean over cases.
        let rows = vec![vec![10, 100], vec![12, 90], vec![11, 1000]];
        assert_eq!(run_value(&rows), (11.0 + 100.0) / 2.0);
    }

    fn p(speedup: f64, cross_block: f64) -> Paired {
        Paired {
            speedup,
            blocks: vec![],
            phase_ratios: vec![],
            rel_mad_candidate: 0.01,
            rel_mad_reference: 0.01,
            cross_block,
            cross_block_all: cross_block,
            ns_candidate: 1.0,
            ns_reference: 1.0,
        }
    }

    #[test]
    fn regressed_means_the_portable_path_more_than_8_percent_slower() {
        let scored = p(1.5, 0.01);
        assert_eq!(verdict(&scored, &p(1.0 / 1.079, 0.0), 0.02), "pass");
        assert_eq!(verdict(&scored, &p(1.0 / 1.081, 0.0), 0.02), "regressed");
        // The portable comparison's spread does not make it unstable...
        assert_eq!(verdict(&scored, &p(1.0, 0.5), 0.02), "pass");
        // ...the scored one's does, before regressed.
        assert_eq!(verdict(&p(1.5, 0.03), &p(0.5, 0.0), 0.02), "unstable");
        // A fast native path does not excuse a slow portable one.
        assert_eq!(verdict(&p(3.0, 0.0), &p(0.9, 0.0), 0.02), "regressed");
    }

    #[test]
    fn layout_is_not_noise() {
        // Phase 0 ratio 1.10, phase 1 ratio 1.00, steady: no within-phase
        // spread, though the blocks differ by 10%.
        let mk = |p: usize, r: f64| (p, vec![r, r], vec![1.0, 1.0]);
        let s = summarise(&[mk(0, 1.1), mk(1, 1.0), mk(0, 1.1), mk(1, 1.0)], 2);
        assert!(s.cross_block < 1e-12, "{s:?}");
        assert!(s.cross_block_all > 0.04);
        assert!((s.speedup - (1.1f64).sqrt()).abs() < 1e-12);
        assert!((s.phase_ratios[0] - 1.1).abs() < 1e-12);
        let noisy = summarise(&[mk(0, 1.1), mk(1, 1.0), mk(0, 1.0), mk(1, 1.0)], 2);
        assert!(noisy.cross_block > 0.04);
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_reference_run_is_infra() {
        use crate::runner::tests::fake_runner;
        let d = std::env::temp_dir();
        let t = Duration::from_secs(20);
        let f = Formula {
            warmup_passes: 0,
            timed_passes: 1,
        };
        let good = vec![fake_runner("guard-good", "5 5\\n", 0)];
        let bad = vec![fake_runner("guard-bad", "", 1)];
        let x = CodePath::Native;
        assert!(matches!(
            paired(&good, &bad, x, b"", 2, 1, f, 0, &d, t),
            Err(Fail::Candidate(_))
        ));
        match paired(&bad, &good, x, b"", 2, 1, f, 0, &d, t) {
            Err(Fail::Infra(e)) => assert!(e.contains("reference"), "{e}"),
            other => panic!("{other:?}"),
        }
        let r = paired(&good, &good, x, b"", 2, 2, f, 0, &d, t).unwrap();
        assert_eq!(r.speedup, 1.0);
    }
}
