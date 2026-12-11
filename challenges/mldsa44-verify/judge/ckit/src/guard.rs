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
    /// `pass`, `regressed` (slower beyond `max_dispersion`) or `unstable`
    /// (too noisy to judge: an infra failure, not a rejection).
    pub fn verdict(&self, max_dispersion: f64) -> &'static str {
        let stable = self.rel_mad_candidate <= max_dispersion
            && self.rel_mad_reference <= max_dispersion
            && self.cross_block <= max_dispersion;
        if !stable {
            "unstable"
        } else if self.speedup < 1.0 - max_dispersion {
            "regressed"
        } else {
            "pass"
        }
    }
}

/// Each run: `reps` passes, the run's value is their median.
pub fn guard(
    reference: &Path,
    candidate: &Path,
    bytes: &[u8],
    blocks: usize,
    reps: u32,
    dir: &Path,
    limit: Duration,
) -> Result<Guard, Fail> {
    let one = |exe: &Path| runner::time(exe, bytes, reps, dir, limit).map(|v| median(&v));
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
}
