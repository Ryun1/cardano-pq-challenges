//! The paired wall-time guard (the Rust kit's, provably.fast v3): the
//! reference (B) and the candidate (C) run in mirrored blocks, BCCB then
//! CBBC, each run a fresh process over the same cases.

use crate::runner::{self, Fail};
use std::path::Path;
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

/// The candidate more than 8% slower than the reference in wall time
/// (candidate time > 1.08 x reference time, RULES.md) is `regressed`: a
/// speedup under 1 / 1.08 (about 0.926).
pub const MAX_SLOWDOWN: f64 = 1.08;

#[derive(Debug)]
pub struct Guard {
    /// Reference time / candidate time (geometric mean over blocks).
    pub speedup: f64,
    pub rel_mad_candidate: f64,
    pub rel_mad_reference: f64,
    /// The largest deviation of a block's ratio from the mean ratio.
    pub cross_block: f64,
    /// Median nanoseconds per pass over the cases, per side.
    pub ns_candidate: f64,
    pub ns_reference: f64,
}

impl Guard {
    /// `unstable` if a spread is over `max_dispersion` (too noisy to judge:
    /// an infra failure, not a rejection), else `regressed` if the candidate
    /// is more than 8% slower ([`MAX_SLOWDOWN`]), else `pass`.
    pub fn verdict(&self, max_dispersion: f64) -> &'static str {
        let stable = self.rel_mad_candidate <= max_dispersion
            && self.rel_mad_reference <= max_dispersion
            && self.cross_block <= max_dispersion;
        if !stable {
            "unstable"
        } else if self.speedup < 1.0 / MAX_SLOWDOWN {
            "regressed"
        } else {
            "pass"
        }
    }
}

/// Each run: `reps` passes, the run's value is their median. A failed run
/// of the candidate is the candidate's failure; any failure of the
/// reference's run (the frozen build) is Infra.
pub fn guard(
    reference: &Path,
    candidate: &Path,
    bytes: &[u8],
    blocks: usize,
    reps: u32,
    dir: &Path,
    limit: Duration,
) -> Result<Guard, Fail> {
    let run = |exe: &Path| runner::time(exe, bytes, reps, dir, limit).map(|v| median(&v));
    let one = |exe: &Path| {
        if exe == reference {
            run(exe).map_err(|e| Fail::Infra(format!("the reference's timing run: {}", e.text())))
        } else {
            run(exe)
        }
    };
    one(candidate)?; // warm up both sides
    one(reference)?;
    let (mut all_b, mut all_c, mut ratios) = (Vec::new(), Vec::new(), Vec::new());
    for k in 0..blocks {
        let order = if k % 4 == 0 || k % 4 == 3 {
            [false, true, true, false]
        } else {
            [true, false, false, true]
        };
        let (mut b, mut c) = (Vec::new(), Vec::new());
        for cand in order {
            if cand {
                c.push(one(candidate)?);
            } else {
                b.push(one(reference)?);
            }
        }
        ratios.push(median(&c) / median(&b));
        all_b.extend(b);
        all_c.extend(c);
    }
    let g = (ratios.iter().map(|r| r.ln()).sum::<f64>() / ratios.len() as f64).exp();
    Ok(Guard {
        speedup: 1.0 / g,
        rel_mad_candidate: rel_mad(&all_c),
        rel_mad_reference: rel_mad(&all_b),
        cross_block: ratios
            .iter()
            .map(|r| (r / g - 1.0).abs())
            .fold(0.0, f64::max),
        ns_candidate: median(&all_c),
        ns_reference: median(&all_b),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats() {
        assert_eq!(median(&[3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&[4.0, 1.0, 2.0, 3.0]), 2.5);
        assert!((rel_mad(&[10.0, 11.0, 9.0, 10.0, 30.0]) - 0.1).abs() < 1e-12);
    }

    fn g(speedup: f64) -> Guard {
        Guard {
            speedup,
            rel_mad_candidate: 0.01,
            rel_mad_reference: 0.01,
            cross_block: 0.01,
            ns_candidate: 1.0,
            ns_reference: 1.0,
        }
    }

    #[test]
    fn regressed_means_more_than_8_percent_slower() {
        // Candidate 1.079x the reference's time: passes; 1.081x: regressed,
        // whatever max_dispersion is.
        for d in [0.02, 0.08, 0.2] {
            assert_eq!(g(1.0 / 1.079).verdict(d), "pass", "{d}");
            assert_eq!(g(1.0 / 1.081).verdict(d), "regressed", "{d}");
        }
        assert_eq!(g(0.925).verdict(0.08), "regressed");
        assert_eq!(g(0.927).verdict(0.08), "pass");
        let mut noisy = g(1.0);
        noisy.cross_block = 0.09;
        assert_eq!(noisy.verdict(0.08), "unstable");
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_reference_run_is_infra() {
        use crate::runner::tests::fake_runner;
        let d = std::env::temp_dir();
        let t = Duration::from_secs(20);
        let good = fake_runner("guard-good", "5\\n", 0);
        let bad = fake_runner("guard-bad", "", 1);
        // The candidate's failure stays the candidate's...
        assert!(matches!(
            guard(&good, &bad, b"", 1, 1, &d, t),
            Err(Fail::Candidate(_))
        ));
        // ...the reference's (any exit) is the judge's.
        match guard(&bad, &good, b"", 1, 1, &d, t) {
            Err(Fail::Infra(e)) => assert!(e.contains("reference"), "{e}"),
            other => panic!("{other:?}"),
        }
    }
}
