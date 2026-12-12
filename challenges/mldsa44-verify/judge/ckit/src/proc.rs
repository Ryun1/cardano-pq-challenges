//! Running a command with a time limit, its output captured.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug)]
pub struct Out {
    pub status: Option<i32>,
    /// Killed by a signal (the signal number), the time limit's included.
    pub signal: Option<i32>,
    pub timed_out: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub secs: f64,
}

impl Out {
    pub fn ok(&self) -> bool {
        self.status == Some(0)
    }

    /// The last `n` bytes of stderr, as text, for messages.
    pub fn stderr_tail(&self, n: usize) -> String {
        let s = String::from_utf8_lossy(&self.stderr);
        let s = s.trim();
        if s.len() > n {
            let mut k = s.len() - n;
            while !s.is_char_boundary(k) {
                k += 1;
            }
            format!("...{}", &s[k..])
        } else {
            s.to_string()
        }
    }

    /// Up to `n` bytes of stderr for a failure message: from the first line
    /// that names the error (a sanitizer's `ERROR:` or `runtime error:`
    /// headline) when there is one, else the tail.
    pub fn stderr_excerpt(&self, n: usize) -> String {
        let s = String::from_utf8_lossy(&self.stderr);
        let at = s
            .lines()
            .find(|l| l.contains("ERROR: ") || l.contains("runtime error:"))
            .map(|l| l.as_ptr() as usize - s.as_ptr() as usize);
        match at {
            Some(k) => {
                let rest = s[k..].trim();
                let mut end = rest.len().min(n);
                while !rest.is_char_boundary(end) {
                    end -= 1;
                }
                if end < rest.len() {
                    format!("{}...", &rest[..end])
                } else {
                    rest.to_string()
                }
            }
            None => self.stderr_tail(n),
        }
    }

    /// What went wrong, in a few words: a status, a signal or the time limit.
    pub fn how(&self) -> String {
        if self.timed_out {
            format!("ran over its time limit ({:.0} s)", self.secs)
        } else if let Some(s) = self.signal {
            format!("killed by signal {s}")
        } else {
            format!("exited {}", self.status.unwrap_or(-1))
        }
    }
}

/// Runs `cmd` in `dir` with `stdin` as its input, killing it after `limit`.
/// Err only if it cannot be started.
pub fn run(
    cmd: &str,
    args: &[&str],
    dir: &Path,
    stdin: &[u8],
    limit: Duration,
) -> Result<Out, String> {
    let start = Instant::now();
    let mut child = Command::new(cmd)
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start {cmd}: {e}"))?;
    let mut sin = child.stdin.take().expect("piped stdin");
    let input = stdin.to_vec();
    let feeder = std::thread::spawn(move || {
        let _ = sin.write_all(&input);
    });
    let mut sout = child.stdout.take().expect("piped stdout");
    let mut serr = child.stderr.take().expect("piped stderr");
    let out_t = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = sout.read_to_end(&mut b);
        b
    });
    let err_t = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = serr.read_to_end(&mut b);
        b
    });
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if start.elapsed() > limit => {
                timed_out = true;
                let _ = child.kill();
                break child.wait().map_err(|e| e.to_string())?;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(e) => return Err(format!("{cmd}: {e}")),
        }
    };
    let _ = feeder.join();
    let stdout = out_t.join().unwrap_or_default();
    let stderr = err_t.join().unwrap_or_default();
    #[cfg(unix)]
    let signal = std::os::unix::process::ExitStatusExt::signal(&status);
    #[cfg(not(unix))]
    let signal = None;
    Ok(Out {
        status: status.code(),
        signal,
        timed_out,
        stdout,
        stderr,
        secs: start.elapsed().as_secs_f64(),
    })
}
