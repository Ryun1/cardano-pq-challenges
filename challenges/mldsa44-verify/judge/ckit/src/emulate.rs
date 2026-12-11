//! The other architecture's native path, run for its answers under
//! user-mode emulation. Submissions are judged on x86_64, where
//! `src/aarch64/` would otherwise only be compiled and read: there the build
//! also links the tree for aarch64 ([`crate::toolchain::EMULATED_RUNNER`],
//! the `gcc` build's flags, Ubuntu's `gcc-13-aarch64-linux-gnu`), and verify
//! runs its native path under `qemu-aarch64` (Ubuntu's `qemu-user`) on the
//! verify cases and a slice of the differential set. Answers only: no
//! timing, no Valgrind, no stack figure. A wrong answer or a crash is the
//! candidate's failure; a missing emulator, or the runner's own failure
//! exit, is the judge's.
//!
//! An aarch64 judge (CI's arm job) does not emulate x86_64: there
//! `src/x86_64/` stays cross-compiled, policy-scanned and disassembled only.

use crate::proc;
use crate::runner::{Fail, RUNNER_FAILED};
use crate::toolchain;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The runner's command word for a plain check of answers. The sandboxed
/// check cannot run under the emulator (its system-call filter would apply
/// to the emulator itself), so this names the driver's unsandboxed check.
pub const EMULATED_CHECK: &str = "check";
/// The emulator, and the root it loads the aarch64 C library from.
pub const QEMU: &str = "qemu-aarch64";
pub const SYSROOT: &str = "/usr/aarch64-linux-gnu";
/// Every this-many-th differential case is run emulated (about 2,000 of
/// 10,031, every class).
pub const DIFFERENTIAL_STRIDE: usize = 5;

/// The emulated runner of the build in `bin` (`.bin/`), on a judge that
/// emulates one ([`toolchain::emulated_arch`]).
pub fn runner(bin: &Path) -> Option<PathBuf> {
    toolchain::emulated_arch().map(|_| bin.join(toolchain::EMULATED_RUNNER))
}

/// The differential cases run emulated: every [`DIFFERENTIAL_STRIDE`]-th.
pub fn slice<T: Clone>(cases: &[T]) -> Vec<T> {
    cases.iter().step_by(DIFFERENTIAL_STRIDE).cloned().collect()
}

/// The answers of the emulated runner `exe` on its native path for `n`
/// cases (`bytes`, as `runner::encode` writes them).
pub fn check(
    exe: &Path,
    bytes: &[u8],
    n: usize,
    dir: &Path,
    limit: Duration,
) -> Result<Vec<i64>, Fail> {
    let present = proc::run(QEMU, &["--version"], dir, b"", Duration::from_secs(30))
        .map(|o| o.ok())
        .unwrap_or(false);
    if !present {
        return Err(Fail::Infra(format!(
            "{QEMU} is not installed (setup.sh installs qemu-user)"
        )));
    }
    let exe_s = exe.display().to_string();
    let args = ["-L", SYSROOT, exe_s.as_str(), "native", EMULATED_CHECK];
    let o = proc::run(QEMU, &args, dir, bytes, limit).map_err(Fail::Infra)?;
    if o.status == Some(RUNNER_FAILED) && !o.timed_out {
        return Err(Fail::Infra(format!(
            "the emulated runner failed: {}",
            o.stderr_tail(2000)
        )));
    }
    if !o.ok() {
        return Err(Fail::Candidate(format!(
            "{}\n{}",
            o.how(),
            o.stderr_excerpt(2000)
        )));
    }
    answers(&o.stdout, n).map_err(|e| Fail::Candidate(format!("runner output: {e}")))
}

/// The first `n` lines of a check's output as answers (what follows, the
/// stack line, is not read).
pub fn answers(stdout: &[u8], n: usize) -> Result<Vec<i64>, String> {
    let text = String::from_utf8_lossy(stdout);
    let v: Vec<i64> = text
        .lines()
        .take(n)
        .map(|l| {
            l.trim()
                .parse::<i64>()
                .map_err(|_| format!("bad answer line {l:?}"))
        })
        .collect::<Result<_, _>>()?;
    if v.len() == n {
        Ok(v)
    } else {
        Err(format!("{} answers for {n} cases", v.len()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_and_slices() {
        assert_eq!(answers(b"1\n0\nstack 100\n", 2), Ok(vec![1, 0]));
        assert!(answers(b"1\n", 2).is_err());
        assert!(answers(b"1\nx\n", 2).is_err());
        let v: Vec<usize> = (0..10_031).collect();
        let s = slice(&v);
        assert_eq!(s.len(), 2007);
        assert_eq!((s[0], s[1]), (0, 5));
        assert_eq!(EMULATED_CHECK, "check");
    }
}
