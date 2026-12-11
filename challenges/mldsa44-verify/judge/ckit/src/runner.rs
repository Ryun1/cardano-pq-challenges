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

/// runner.c's exit code for its own failures (memory, threads, stdin or
/// stdout, usage): the judge's environment, never the candidate.
pub const RUNNER_FAILED: i32 = 70;
/// runner.c's exit code when the verify reached the stack guard (built with
/// `PQV_STACK_LIMIT`): the candidate's failure.
pub const STACK_OVER: i32 = 3;

/// A failed run of a runner (directly or under Valgrind, which exits with
/// its client's code): the runner's own failure is Infra, anything else the
/// candidate's, described by `what`.
fn failed(o: &proc::Out, what: &str, stderr: String) -> Fail {
    if o.status == Some(RUNNER_FAILED) && !o.timed_out {
        Fail::Infra(format!("{what}the runner failed: {stderr}"))
    } else if o.status == Some(STACK_OVER) && !o.timed_out {
        Fail::Candidate(format!("{what}{stderr}"))
    } else {
        Fail::Candidate(format!("{what}{}\n{stderr}", o.how()))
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
/// candidate's failure, except the runner's own failure exit
/// ([`RUNNER_FAILED`]), which is Infra.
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
        return Err(failed(&o, "", o.stderr_excerpt(3000)));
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
        return Err(failed(&o, "under memcheck: ", o.stderr_tail(3000)));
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
        return Err(failed(&o, "under callgrind: ", o.stderr_tail(3000)));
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
        return Err(failed(&o, "timing run: ", o.stderr_tail(2000)));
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
pub(crate) mod tests {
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

    /// A stand-in runner: a shell script that prints `out` and exits `code`.
    #[cfg(unix)]
    pub(crate) fn fake_runner(tag: &str, out: &str, code: i32) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("ckit-runner-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("run");
        std::fs::write(
            &p,
            format!(
                "#!/bin/sh\ncat >/dev/null\nprintf '{out}'\necho 'runner: x' >&2\nexit {code}\n"
            ),
        )
        .unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    #[cfg(unix)]
    #[test]
    fn the_runners_own_failure_is_infra() {
        let t = Duration::from_secs(20);
        let d = std::env::temp_dir();
        let exe = fake_runner("infra", "", RUNNER_FAILED);
        assert!(matches!(check(&exe, b"", 0, &d, t), Err(Fail::Infra(_))));
        assert!(matches!(time(&exe, b"", 1, &d, t), Err(Fail::Infra(_))));
        let exe = fake_runner("cand", "", 1);
        assert!(matches!(
            check(&exe, b"", 0, &d, t),
            Err(Fail::Candidate(_))
        ));
        let exe = fake_runner("stack", "", STACK_OVER);
        match check(&exe, b"", 0, &d, t) {
            Err(Fail::Candidate(e)) => assert!(e.contains("runner: x"), "{e}"),
            other => panic!("{other:?}"),
        }
        let exe = fake_runner("ok", "1\\nstack 7\\n", 0);
        assert_eq!(check(&exe, b"", 1, &d, t).unwrap().answers, vec![1]);
    }
}
