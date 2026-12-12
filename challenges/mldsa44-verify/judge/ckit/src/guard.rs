//! Paired CPU time: the reference (B) and the candidate (C) timed on one
//! pinned CPU in mirrored blocks of four fresh runs (BCCB or CBBC), each
//! block at one code-layout phase (block k uses phase k mod phases, the same
//! phase on both sides), on one code path. The mirror pattern flips every
//! `phases` blocks as well as every block, so no phase always gets the same
//! order.
//!
//! One run ([`run_value`]): the runner's supervisor forks
//! [`Formula::children`] sandboxed children one after another, each calling
//! every case exactly once, in order; a child's time is its CPU time as the
//! kernel accounts it (`wait4`'s `ru_utime + ru_stime`), which nothing the
//! tree's code does can change. The run's value is the minimum over its
//! children of CPU time / cases (nanoseconds per verify). Every child's
//! answers are compared with the expectations: a wrong answer in a timed run
//! is the candidate's failure (the reference's: the judge's). A block's
//! ratio is median(B runs) / median(C runs); the result
//! ([`Paired::speedup`]) is the geometric mean of the blocks' ratios.
//!
//! Spread: `cross_block`, the largest deviation of a block's ratio from the
//! geometric mean of its phase's blocks (layout moves a phase's ratio
//! repeatably by several percent, which is not noise; NaN when a phase has
//! fewer than two blocks, so it can never pass as zero), and rel-MAD of each
//! side's run values (reported).

use crate::runner::{self, CodePath, Fail, Timed};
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

/// The candidate more than 8% slower than the reference (candidate time >
/// 1.08 x reference time) is `regressed`: a speedup under 1 / 1.08 (about
/// 0.926).
pub const MAX_SLOWDOWN: f64 = 1.08;

/// How one run is timed.
#[derive(Clone, Copy, Debug)]
pub struct Formula {
    /// Sandboxed children per run; the run's value is their minimum.
    pub children: u32,
}

/// A run's value: the minimum over its children of CPU time / `n`
/// (nanoseconds per verify).
pub fn run_value(runs: &[Timed], n: usize) -> f64 {
    runs.iter()
        .map(|r| r.cpu_ns as f64 / n as f64)
        .fold(f64::INFINITY, f64::min)
}

/// The first answer of a timed child that is not the expected one.
pub fn first_wrong(runs: &[Timed], expect: &[i64]) -> Option<String> {
    runs.iter().enumerate().find_map(|(k, r)| {
        r.answers
            .iter()
            .zip(expect)
            .enumerate()
            .find(|(_, (g, w))| g != w)
            .map(|(i, (g, w))| format!("child {k}, case {i}: returned {g}, expected {w}"))
    })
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
    /// mean; NaN when a phase has fewer than two blocks.
    pub cross_block: f64,
    /// The largest deviation of a block's ratio from the overall geometric
    /// mean, layout included (reported).
    pub cross_block_all: f64,
    /// Median run value per side, nanoseconds per verify.
    pub ns_candidate: f64,
    pub ns_reference: f64,
    /// Over every run, the median of (slowest child / fastest child − 1):
    /// how much the children of one run differ (reported).
    pub child_spread: f64,
    /// The largest wall time / CPU time of any child (reported: near 1
    /// when nothing preempted the children).
    pub max_wall_cpu: f64,
}

/// One timed run of one side, summarised.
#[derive(Clone, Debug, PartialEq)]
pub struct RunStats {
    /// [`run_value`].
    pub value: f64,
    /// Slowest child / fastest child − 1.
    pub spread: f64,
    /// The largest wall / CPU time of its children.
    pub wall_cpu: f64,
}

impl RunStats {
    pub fn of(runs: &[Timed], n: usize) -> RunStats {
        let cpu: Vec<f64> = runs.iter().map(|r| r.cpu_ns as f64).collect();
        let min = cpu.iter().copied().fold(f64::INFINITY, f64::min);
        let max = cpu.iter().copied().fold(0.0, f64::max);
        RunStats {
            value: run_value(runs, n),
            spread: max / min - 1.0,
            wall_cpu: runs
                .iter()
                .map(|r| r.wall_ns as f64 / r.cpu_ns as f64)
                .fold(0.0, f64::max),
        }
    }
}

/// The pure part of [`paired`]: per block its phase, the B runs, the C
/// runs.
pub fn summarise(blocks: &[(usize, Vec<RunStats>, Vec<RunStats>)], phases: usize) -> Paired {
    let value = |v: &[RunStats]| v.iter().map(|r| r.value).collect::<Vec<_>>();
    let ratios: Vec<(f64, usize)> = blocks
        .iter()
        .map(|(p, b, c)| (median(&value(b)) / median(&value(c)), *p))
        .collect();
    let all: Vec<f64> = ratios.iter().map(|r| r.0).collect();
    let g = geomean(&all);
    let per_phase =
        |p: usize| -> Vec<f64> { ratios.iter().filter(|r| r.1 == p).map(|r| r.0).collect() };
    let phase_ratios: Vec<f64> = (0..phases)
        .map(|p| {
            let v = per_phase(p);
            if v.is_empty() {
                f64::NAN
            } else {
                geomean(&v)
            }
        })
        .collect();
    let cross_block = if (0..phases).any(|p| per_phase(p).len() < 2) {
        f64::NAN
    } else {
        ratios
            .iter()
            .map(|(r, p)| (r / phase_ratios[*p] - 1.0).abs())
            .fold(0.0, f64::max)
    };
    let bs: Vec<f64> = blocks.iter().flat_map(|b| value(&b.1)).collect();
    let cs: Vec<f64> = blocks.iter().flat_map(|b| value(&b.2)).collect();
    let every = || blocks.iter().flat_map(|b| b.1.iter().chain(b.2.iter()));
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
        child_spread: median(&every().map(|r| r.spread).collect::<Vec<_>>()),
        max_wall_cpu: every().map(|r| r.wall_cpu).fold(0.0, f64::max),
    }
}

/// Whether block `k` of a comparison over `phases` layout phases is
/// mirrored (CBBC) rather than BCCB: it alternates every block and, with
/// an even number of phases (whose blocks would otherwise always get the
/// same order), flips every `phases` blocks, so each phase sees both orders.
pub fn mirrored(k: usize, phases: usize) -> bool {
    let flip = phases.is_multiple_of(2) && (k / phases.max(1)) % 2 == 1;
    (k % 2 == 1) != flip
}

/// Times `reference` against `candidate` on `path` over the encoded cases
/// `bytes`, whose expected answers are `expect`: `blocks` mirrored blocks,
/// block k at layout phase k mod `reference.len()` (each side's runner per
/// phase, the same phase on both sides), every run pinned to `cpu`. A
/// failed run of the candidate, or a wrong answer in it, is the candidate's
/// failure; any failure or wrong answer of a reference run is Infra.
#[allow(clippy::too_many_arguments)]
pub fn paired(
    reference: &[PathBuf],
    candidate: &[PathBuf],
    path: CodePath,
    bytes: &[u8],
    expect: &[i64],
    blocks: usize,
    formula: Formula,
    cpu: usize,
    dir: &Path,
    limit: Duration,
) -> Result<Paired, Fail> {
    assert_eq!(reference.len(), candidate.len(), "one runner per phase");
    let phases = reference.len();
    let n = expect.len();
    let run = |exe: &Path| -> Result<RunStats, Fail> {
        let runs = runner::time(exe, path, bytes, n, formula.children, cpu, dir, limit)?;
        match first_wrong(&runs, expect) {
            Some(w) => Err(Fail::Candidate(format!(
                "a timed run answered wrongly: {w}"
            ))),
            None => Ok(RunStats::of(&runs, n)),
        }
    };
    let mut out = Vec::with_capacity(blocks);
    for k in 0..blocks {
        let p = k % phases;
        let order = if mirrored(k, phases) {
            [true, false, false, true] // CBBC
        } else {
            [false, true, true, false] // BCCB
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

/// Within its own spread: `p.cross_block` at most `max_dispersion` (not
/// NaN) and a finite speedup.
pub fn stable(p: &Paired, max_dispersion: f64) -> bool {
    p.cross_block <= max_dispersion && p.speedup.is_finite()
}

/// The verdict of the scored comparison and the portable-path guard, in
/// order: `unstable` if the scored comparison is not [`stable`] (too noisy
/// to rank: an infra failure, not a rejection); `regressed` if the
/// candidate's portable path is more than 8% slower than the reference's
/// ([`MAX_SLOWDOWN`]) and the portable comparison is itself stable;
/// `unstable` if the portable comparison is not stable and its speedup is
/// under the bar or within its own spread of it; `pass` otherwise.
pub fn verdict(scored: &Paired, portable: &Paired, max_dispersion: f64) -> &'static str {
    let bar = 1.0 / MAX_SLOWDOWN;
    let portable_stable = stable(portable, max_dispersion);
    if !stable(scored, max_dispersion) {
        "unstable"
    } else if portable.speedup < bar && portable_stable {
        "regressed"
    } else if !portable_stable
        && portable
            .speedup
            .partial_cmp(&(bar * (1.0 + portable.cross_block)))
            != Some(std::cmp::Ordering::Greater)
    {
        "unstable"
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
        // The minimum over the children of CPU time / cases.
        let t = |cpu_ns, wall_ns| Timed {
            cpu_ns,
            wall_ns,
            answers: vec![1, 0],
        };
        let runs = vec![t(1000, 1100), t(900, 1800), t(950, 950)];
        assert_eq!(run_value(&runs, 2), 450.0);
        let s = RunStats::of(&runs, 2);
        assert!((s.spread - (1000.0 / 900.0 - 1.0)).abs() < 1e-12);
        assert_eq!(s.wall_cpu, 2.0);
        assert_eq!(first_wrong(&runs, &[1, 0]), None);
        let mut bad = runs.clone();
        bad[2].answers[1] = 1;
        assert_eq!(
            first_wrong(&bad, &[1, 0]).unwrap(),
            "child 2, case 1: returned 1, expected 0"
        );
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
            child_spread: 0.0,
            max_wall_cpu: 1.0,
        }
    }

    #[test]
    fn regressed_means_the_portable_path_more_than_8_percent_slower() {
        let scored = p(1.5, 0.01);
        assert_eq!(verdict(&scored, &p(1.0 / 1.079, 0.0), 0.02), "pass");
        assert_eq!(verdict(&scored, &p(1.0 / 1.081, 0.0), 0.02), "regressed");
        // The scored comparison's spread comes first...
        assert_eq!(verdict(&p(1.5, 0.03), &p(0.5, 0.0), 0.02), "unstable");
        // ...a fast native path does not excuse a slow portable one.
        assert_eq!(verdict(&p(3.0, 0.0), &p(0.9, 0.0), 0.02), "regressed");
    }

    #[test]
    fn an_unstable_portable_guard_is_never_regressed() {
        let scored = p(1.5, 0.01);
        // Under the bar but noisy: not a rejection.
        assert_eq!(verdict(&scored, &p(0.9, 0.05), 0.02), "unstable");
        assert_eq!(verdict(&scored, &p(0.9, f64::NAN), 0.02), "unstable");
        // Noisy, over the bar but within its spread of it.
        assert_eq!(verdict(&scored, &p(0.95, 0.05), 0.02), "unstable");
        // Noisy, but clear of the bar by more than its spread.
        assert_eq!(verdict(&scored, &p(1.0, 0.05), 0.02), "pass");
    }

    #[test]
    fn a_phase_with_one_block_is_never_stable() {
        // Four blocks, four phases: no within-phase spread to measure.
        let mk = |ph: usize, r: f64| {
            let s = |v| RunStats {
                value: v,
                spread: 0.0,
                wall_cpu: 1.0,
            };
            (ph, vec![s(r), s(r)], vec![s(1.0), s(1.0)])
        };
        let one = summarise(&[mk(0, 1.0), mk(1, 1.0), mk(2, 1.0), mk(3, 1.0)], 4);
        assert!(one.cross_block.is_nan(), "{one:?}");
        assert!(!stable(&one, 0.02));
        assert_eq!(verdict(&one, &p(1.0, 0.0), 0.02), "unstable");
        // A portable guard without a spread is never trusted either way.
        assert_eq!(verdict(&p(1.0, 0.0), &one, 0.02), "unstable");
    }

    #[test]
    fn layout_is_not_noise() {
        // Phase 0 ratio 1.10, phase 1 ratio 1.00, steady: no within-phase
        // spread, though the blocks differ by 10%.
        let s = |v| RunStats {
            value: v,
            spread: 0.0,
            wall_cpu: 1.0,
        };
        let mk = |ph: usize, r: f64| (ph, vec![s(r), s(r)], vec![s(1.0), s(1.0)]);
        let st = summarise(&[mk(0, 1.1), mk(1, 1.0), mk(0, 1.1), mk(1, 1.0)], 2);
        assert!(st.cross_block < 1e-12, "{st:?}");
        assert!(st.cross_block_all > 0.04);
        assert!((st.speedup - (1.1f64).sqrt()).abs() < 1e-12);
        assert!((st.phase_ratios[0] - 1.1).abs() < 1e-12);
        let noisy = summarise(&[mk(0, 1.1), mk(1, 1.0), mk(0, 1.0), mk(1, 1.0)], 2);
        assert!(noisy.cross_block > 0.04);
    }

    #[test]
    fn order_is_not_confounded_with_phase() {
        // Four phases, twelve blocks: every phase sees both orders.
        for ph in 0..4 {
            let orders: Vec<bool> = (0..12)
                .filter(|k| k % 4 == ph)
                .map(|k| mirrored(k, 4))
                .collect();
            assert!(
                orders.contains(&true) && orders.contains(&false),
                "phase {ph}: {orders:?}"
            );
        }
        // One phase (the portable guard): plain alternation.
        assert_eq!(
            (0..4).map(|k| mirrored(k, 1)).collect::<Vec<_>>(),
            [false, true, false, true]
        );
    }

    #[cfg(unix)]
    #[test]
    fn failed_or_wrong_runs() {
        use crate::runner::tests::fake_runner;
        let d = std::env::temp_dir();
        let t = Duration::from_secs(20);
        let f = Formula { children: 2 };
        let x = CodePath::Native;
        let want = [1, 0];
        let good = vec![fake_runner(
            "guard-good",
            "sandbox\\nrun 10 11 1 0\\nrun 12 12 1 0\\n",
            0,
        )];
        let bad = vec![fake_runner("guard-bad", "sandbox\\n", 4)];
        // The second child of each run answers wrongly.
        let wrong = vec![fake_runner(
            "guard-wrong",
            "sandbox\\nrun 10 11 1 0\\nrun 5 5 1 1\\n",
            0,
        )];
        let run =
            |b: &[PathBuf], c: &[PathBuf], blocks| paired(b, c, x, b"", &want, blocks, f, 0, &d, t);
        assert!(matches!(run(&good, &bad, 1), Err(Fail::Candidate(_))));
        match run(&good, &wrong, 1) {
            Err(Fail::Candidate(e)) => assert!(e.contains("child 1, case 1"), "{e}"),
            other => panic!("{other:?}"),
        }
        match run(&bad, &good, 1) {
            Err(Fail::Infra(e)) => assert!(e.contains("reference"), "{e}"),
            other => panic!("{other:?}"),
        }
        match run(&wrong, &good, 1) {
            Err(Fail::Infra(e)) => assert!(e.contains("reference"), "{e}"),
            other => panic!("{other:?}"),
        }
        let r = run(&good, &good, 2).unwrap();
        assert_eq!(r.speedup, 1.0);
        assert_eq!(r.ns_candidate, 5.0, "min(10, 12) / 2 cases");
        assert!((r.max_wall_cpu - 1.1).abs() < 1e-12);
    }
}
