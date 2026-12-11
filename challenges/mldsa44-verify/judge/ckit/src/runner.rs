//! Driving a built runner (`judge/c/runner.c`): the case encoding, plain
//! check runs, Valgrind's memcheck (with and without the constant-time
//! marking), Callgrind per-call instruction counts and wall time.

use crate::proc;
use std::path::Path;
use std::time::Duration;

/// One input to the verify function.
#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    pub pk: Vec<u8>,
    pub msg: Vec<u8>,
    pub sig: Vec<u8>,
}

/// The runner's stdin: per case `u32 msglen LE ‖ pk ‖ sig ‖ msg`. The
/// runner checks nothing but the message length, so every pk and sig must
/// have the lengths it was built for.
pub fn encode(inputs: &[Input]) -> Vec<u8> {
    let mut v = Vec::new();
    for c in inputs {
        v.extend((c.msg.len() as u32).to_le_bytes());
        v.extend(&c.pk);
        v.extend(&c.sig);
        v.extend(&c.msg);
    }
    v
}

/// Why a run gave no answers: the candidate's doing (`Candidate`) or the
/// judge's environment (`Infra`).
#[derive(Debug, PartialEq)]
pub enum Fail {
    Candidate(String),
    Infra(String),
}

impl Fail {
    pub fn text(&self) -> &str {
        match self {
            Fail::Candidate(s) | Fail::Infra(s) => s,
        }
    }
}

/// The answers of a `check` run and its stack high-water mark.
#[derive(Debug)]
pub struct Checked {
    pub answers: Vec<i64>,
    pub stack: u64,
}

fn parse_check(stdout: &[u8], n: usize) -> Result<Checked, String> {
    let text = String::from_utf8_lossy(stdout);
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() != n + 1 {
        return Err(format!("{} lines of output for {n} cases", lines.len()));
    }
    let answers = lines[..n]
        .iter()
        .map(|l| {
            l.trim()
                .parse::<i64>()
                .map_err(|_| format!("bad answer line {l:?}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let stack = lines[n]
        .strip_prefix("stack ")
        .and_then(|s| s.trim().parse().ok())
        .ok_or("no stack line")?;
    Ok(Checked { answers, stack })
}

/// Runs `exe check` (optionally under `wrapper` and its arguments) on `n`
/// encoded cases. A signal, a time-out or a non-zero exit is the
/// candidate's failure: the runner itself does nothing that can fail on a
/// well-formed input but the call.
pub fn check_with(
    wrapper: Option<(&str, &[&str])>,
    exe: &Path,
    bytes: &[u8],
    n: usize,
    dir: &Path,
    limit: Duration,
) -> Result<(Checked, proc::Out), Fail> {
    let exe_s = exe.display().to_string();
    let (cmd, args): (&str, Vec<&str>) = match wrapper {
        Some((w, a)) => (
            w,
            a.iter().copied().chain([exe_s.as_str(), "check"]).collect(),
        ),
        None => (exe_s.as_str(), vec!["check"]),
    };
    let o = proc::run(cmd, &args, dir, bytes, limit).map_err(Fail::Infra)?;
    if !o.ok() {
        return Err(Fail::Candidate(format!(
            "{}\n{}",
            o.how(),
            o.stderr_excerpt(3000)
        )));
    }
    let c =
        parse_check(&o.stdout, n).map_err(|e| Fail::Candidate(format!("runner output: {e}")))?;
    Ok((c, o))
}

pub fn check(
    exe: &Path,
    bytes: &[u8],
    n: usize,
    dir: &Path,
    limit: Duration,
) -> Result<Checked, Fail> {
    check_with(None, exe, bytes, n, dir, limit).map(|(c, _)| c)
}

/// Valgrind memcheck's exit code for "errors found".
const MEMCHECK_ERRORS: i32 = 99;

/// Runs `exe check` under memcheck. For the constant-time build the
/// runner marks the inputs undefined, so a branch or index on them is a
/// memcheck error ("Conditional jump or move depends on uninitialised
/// value(s)", "Use of uninitialised value").
pub fn memcheck(
    exe: &Path,
    bytes: &[u8],
    n: usize,
    dir: &Path,
    limit: Duration,
) -> Result<Checked, Fail> {
    let code = format!("--error-exitcode={MEMCHECK_ERRORS}");
    let args = [
        "--tool=memcheck",
        code.as_str(),
        "--exit-on-first-error=yes",
        "--track-origins=yes",
        "--leak-check=no",
        "--num-callers=30",
        "-q",
    ];
    let exe_s = exe.display().to_string();
    let mut a: Vec<&str> = args.to_vec();
    a.extend([exe_s.as_str(), "check"]);
    let o = proc::run("valgrind", &a, dir, bytes, limit).map_err(Fail::Infra)?;
    if o.status == Some(MEMCHECK_ERRORS) {
        return Err(Fail::Candidate(format!(
            "memcheck: {}",
            o.stderr_tail(6000)
        )));
    }
    if !o.ok() {
        return Err(Fail::Candidate(format!(
            "under memcheck: {}\n{}",
            o.how(),
            o.stderr_tail(3000)
        )));
    }
    parse_check(&o.stdout, n)
        .map_err(|e| Fail::Candidate(format!("runner output under memcheck: {e}")))
}

/// Instructions per call of the measured frame (`pqv_measured`), one per
/// case in order, from Callgrind's dump after each call (the runner's
/// CALLGRIND_DUMP_STATS in check mode).
pub fn callgrind(
    exe: &Path,
    bytes: &[u8],
    n: usize,
    work: &Path,
    limit: Duration,
) -> Result<Vec<u64>, Fail> {
    std::fs::create_dir_all(work).map_err(|e| Fail::Infra(e.to_string()))?;
    let out = work.join("cg.out");
    let out_arg = format!("--callgrind-out-file={}", out.display());
    let exe_s = exe.display().to_string();
    let args = [
        "--tool=callgrind",
        "--toggle-collect=pqv_measured",
        "--collect-atstart=no",
        "--separate-threads=no",
        "-q",
        out_arg.as_str(),
        exe_s.as_str(),
        "check",
    ];
    let o = proc::run("valgrind", &args, work, bytes, limit).map_err(Fail::Infra)?;
    if !o.ok() {
        return Err(Fail::Candidate(format!(
            "under callgrind: {}\n{}",
            o.how(),
            o.stderr_tail(3000)
        )));
    }
    // cg.out.1 .. cg.out.n, one per call; cg.out (the exit dump) is empty.
    let mut counts = Vec::with_capacity(n);
    for k in 1..=n {
        let f = work.join(format!("cg.out.{k}"));
        let text = std::fs::read_to_string(&f)
            .map_err(|e| Fail::Infra(format!("callgrind dump {}: {e}", f.display())))?;
        let v = text
            .lines()
            .find_map(|l| {
                l.strip_prefix("totals:")
                    .or_else(|| l.strip_prefix("summary:"))
            })
            .and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok())
            .ok_or_else(|| Fail::Infra(format!("no totals in {}", f.display())))?;
        counts.push(v);
        let _ = std::fs::remove_file(&f);
    }
    if work.join(format!("cg.out.{}", n + 1)).exists() {
        return Err(Fail::Infra(format!("more than {n} callgrind dumps")));
    }
    Ok(counts)
}

/// `exe time reps`: nanoseconds per pass over the cases.
pub fn time(
    exe: &Path,
    bytes: &[u8],
    reps: u32,
    dir: &Path,
    limit: Duration,
) -> Result<Vec<f64>, Fail> {
    let r = reps.to_string();
    let o = proc::run(&exe.display().to_string(), &["time", &r], dir, bytes, limit)
        .map_err(Fail::Infra)?;
    if !o.ok() {
        return Err(Fail::Candidate(format!(
            "timing run: {}\n{}",
            o.how(),
            o.stderr_tail(2000)
        )));
    }
    let v: Vec<f64> = String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter_map(|l| l.trim().parse().ok())
        .collect();
    if v.len() != reps as usize {
        return Err(Fail::Infra(format!("{} timings for {reps} reps", v.len())));
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoding() {
        let i = Input {
            pk: vec![1, 2],
            msg: vec![9; 3],
            sig: vec![7],
        };
        assert_eq!(encode(&[i]), vec![3, 0, 0, 0, 1, 2, 7, 9, 9, 9]);
    }

    #[test]
    fn check_output() {
        let c = parse_check(b"1\n0\n7\nstack 1234\n", 3).unwrap();
        assert_eq!(c.answers, vec![1, 0, 7]);
        assert_eq!(c.stack, 1234);
        assert!(parse_check(b"1\nstack 3\n", 2).is_err());
        assert!(parse_check(b"1\nx\nstack 3\n", 2).is_err());
    }
}
