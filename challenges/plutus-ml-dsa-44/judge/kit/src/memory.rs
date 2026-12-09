//! The judge's memory cap: a counting global allocator.
//!
//! The evaluation budget does not bound memory: the `uplc` crate copies a
//! constructor value (`Value::Constr`) at every variable lookup where the
//! node shares it, so a program of a few hundred bytes that doubles a
//! constructor 30 times asks for tens of gigabytes while its budget stays
//! tiny. Every judge binary that evaluates (`verify`, `bench`, `uplc-judge`)
//! installs [`CappedAlloc`] as its global allocator with the cap
//! [`MEMORY_CAP`]: it counts the bytes of live heap, and an allocation that
//! would take the count past the cap ends the process at once. It writes the
//! line the binary prepared at start-up ([`prepare`]: the binary's own
//! candidate-failure object, code [`MEMORY_LIMIT`]) to stdout with a raw
//! `write(2)` and leaves with `_exit(1)`: nothing on that path allocates.
//!
//! The process prints exactly one JSON object: the cap's line and
//! [`crate::watchdog::emit_and_exit`] share one guard,
//! [`crate::watchdog::claim_verdict`]. When the guard is already taken (the
//! watchdog or `main` is printing and about to exit), a thread that goes past
//! the cap sleeps in a loop of raw `usleep(3)` calls until the printer ends
//! the process, so it never gets the memory; only the printer's own thread
//! is let through (it must finish printing, and exits right after).
//!
//! What is counted: every allocation through the global allocator, on every
//! thread. Thread stacks (the guarded evaluation thread has 1 GiB) are
//! mapped by the system, not allocated here, and are not counted. The cap is
//! on live heap bytes, not on resident memory; the allocator's own overhead
//! comes on top. It works the same on macOS and Linux (the kernel's address
//! space limit is not used: macOS does not enforce it).

use std::alloc::{GlobalAlloc, Layout, System};
use std::ffi::{c_int, c_void};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

/// The most live heap a judge process may hold: 4 GiB.
pub const MEMORY_CAP: usize = 4 << 30;

/// The code of a run that went past [`MEMORY_CAP`]: the candidate's failure.
pub const MEMORY_LIMIT: &str = "memory-limit";

/// What a capped run says, after its code: the text every binary's prepared
/// line uses.
pub const MEMORY_LIMIT_TEXT: &str =
    "the judge went over its memory cap (4 GiB of live heap) running the program";

const _: () = assert!(MEMORY_CAP == 4 << 30, "MEMORY_LIMIT_TEXT names 4 GiB");

/// The line printed when no binary prepared one (a library user's process).
const FALLBACK_LINE: &[u8] =
    b"{\"error\":\"memory-limit: the judge went over its memory cap (4 GiB of live heap) running the program\"}\n";

static LINE: OnceLock<Box<[u8]>> = OnceLock::new();

/// Prepares the line the cap prints: `object` on one line. Call it first in
/// `main`, before anything evaluates; a second call changes nothing.
pub fn prepare(object: &serde_json::Value) {
    let mut line = object.to_string().into_bytes();
    line.push(b'\n');
    let _ = LINE.set(line.into_boxed_slice());
}

/// The line the cap prints now.
pub fn prepared_line() -> &'static [u8] {
    LINE.get().map_or(FALLBACK_LINE, |l| l)
}

extern "C" {
    fn write(fd: c_int, buf: *const c_void, count: usize) -> isize;
    fn _exit(status: c_int) -> !;
    fn usleep(usec: u32) -> c_int;
}

/// Writes `bytes` to file descriptor `fd` with `write(2)`, retrying a short
/// or interrupted write a bounded number of times. Allocates nothing.
fn write_raw(fd: c_int, mut bytes: &[u8]) {
    let mut tries = 0;
    while !bytes.is_empty() && tries < 64 {
        tries += 1;
        // SAFETY: the pointer and length come from a live slice.
        let n = unsafe { write(fd, bytes.as_ptr().cast(), bytes.len()) };
        if n > 0 {
            bytes = &bytes[(n as usize).min(bytes.len())..];
        }
    }
}

/// What the global allocator does past the cap: unless another path is
/// already printing the process's one object, print the prepared line and
/// `_exit(1)`. When another thread is printing it, wait for that thread to
/// end the process ([`park_unless_claimant`]).
fn print_and_exit() {
    if !crate::watchdog::claim_verdict() {
        park_unless_claimant();
        return;
    }
    write_raw(
        2,
        b"uplc judge: the memory cap was reached; the process stops\n",
    );
    write_raw(1, prepared_line());
    // SAFETY: `_exit` ends the process; nothing runs after it.
    unsafe { _exit(1) }
}

/// The guard is taken. On the thread that took it (the printer allocating
/// while it prints), returns: the allocation goes ahead and the process
/// exits right after. On any other thread, never returns: it sleeps until
/// the printer ends the process. Allocates nothing and takes no lock.
fn park_unless_claimant() {
    if crate::watchdog::verdict_claimed_by_this_thread() {
        return;
    }
    loop {
        // SAFETY: `usleep` has no preconditions; an early wake just loops.
        unsafe { usleep(10_000) };
    }
}

/// The system allocator, counting live bytes against a cap. Past the cap it
/// calls its handler (in the binaries, [`print_and_exit`]); if the handler
/// returns, the allocation goes ahead.
pub struct CappedAlloc {
    live: AtomicUsize,
    cap: usize,
    over_cap: fn(),
}

impl CappedAlloc {
    /// The binaries' allocator: past `cap` live bytes, the prepared line and
    /// `_exit(1)`.
    pub const fn new(cap: usize) -> CappedAlloc {
        CappedAlloc::with_handler(cap, print_and_exit)
    }

    /// An allocator that calls `over_cap` past `cap` (tests: a small cap and
    /// a handler that records the call).
    pub const fn with_handler(cap: usize, over_cap: fn()) -> CappedAlloc {
        CappedAlloc {
            live: AtomicUsize::new(0),
            cap,
            over_cap,
        }
    }

    /// The live bytes counted now.
    pub fn live(&self) -> usize {
        self.live.load(Ordering::Relaxed)
    }

    /// Counts `n` more live bytes; past the cap, calls the handler.
    fn charge(&self, n: usize) {
        let before = self.live.fetch_add(n, Ordering::Relaxed);
        if before.saturating_add(n) > self.cap {
            (self.over_cap)();
        }
    }

    fn release(&self, n: usize) {
        self.live.fetch_sub(n, Ordering::Relaxed);
    }
}

// SAFETY: every call is passed to `System` unchanged; the counter only
// observes sizes.
unsafe impl GlobalAlloc for CappedAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        self.charge(layout.size());
        let p = System.alloc(layout);
        if p.is_null() {
            self.release(layout.size());
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        self.charge(layout.size());
        let p = System.alloc_zeroed(layout);
        if p.is_null() {
            self.release(layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout);
        self.release(layout.size());
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let old = layout.size();
        if new_size > old {
            self.charge(new_size - old);
        }
        let p = System.realloc(ptr, layout, new_size);
        match (p.is_null(), new_size > old) {
            // Failed: the old block is still live, at its old size.
            (true, true) => self.release(new_size - old),
            (true, false) => {}
            (false, true) => {}
            (false, false) => self.release(old - new_size),
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    static OVER: AtomicBool = AtomicBool::new(false);

    fn record() {
        OVER.store(true, Ordering::SeqCst);
    }

    #[test]
    fn the_allocator_counts_live_bytes_and_calls_its_handler_past_the_cap() {
        let a = CappedAlloc::with_handler(1_000, record);
        let l = |n| Layout::from_size_align(n, 8).unwrap();
        unsafe {
            let p = a.alloc(l(600));
            assert!(!p.is_null());
            assert_eq!(a.live(), 600);
            let z = a.alloc_zeroed(l(400));
            assert_eq!(a.live(), 1_000);
            assert_eq!(*z, 0);
            // At the cap exactly: not past it.
            assert!(!OVER.load(Ordering::SeqCst));
            // Shrinking and freeing give bytes back.
            let p = a.realloc(p, l(600), 100);
            assert_eq!(a.live(), 500);
            a.dealloc(z, l(400));
            assert_eq!(a.live(), 100);
            // Growing counts the difference; past the cap the handler runs
            // (and, as it returns, the allocation still goes ahead).
            let p = a.realloc(p, l(100), 1_001);
            assert!(!p.is_null());
            assert_eq!(a.live(), 1_001);
            assert!(OVER.swap(false, Ordering::SeqCst));
            a.dealloc(p, l(1_001));
            assert_eq!(a.live(), 0);
            // One allocation larger than the cap.
            let big = a.alloc(l(5_000));
            assert!(OVER.swap(false, Ordering::SeqCst));
            a.dealloc(big, l(5_000));
            assert_eq!(a.live(), 0);
        }
    }

    #[test]
    fn past_the_cap_only_the_printers_own_thread_goes_on() {
        // Nothing else in this test binary takes the guard. The claimant
        // runs on its own thread so that a wrong park fails the test (the
        // channel times out) instead of hanging it.
        let (tx, rx) = std::sync::mpsc::channel();
        let (release, hold) = std::sync::mpsc::channel::<()>();
        let printer = std::thread::spawn(move || {
            assert!(crate::watchdog::claim_verdict());
            print_and_exit();
            tx.send(()).unwrap();
            // Kept alive as in the binaries (the printer exits the process,
            // it never ends first): a thread that ended may hand its
            // pthread_t to the next one, which would then pass as the printer.
            let _ = hold.recv();
        });
        rx.recv_timeout(std::time::Duration::from_secs(10))
            .expect("the printer's own thread must be let through");
        // Any other thread waits for the printer to end the process: it
        // never comes back to the allocation.
        let other = std::thread::spawn(print_and_exit);
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(!other.is_finished());
        release.send(()).unwrap();
        printer.join().unwrap();
    }

    #[test]
    fn the_prepared_line_is_one_line_of_json() {
        let v: serde_json::Value = serde_json::from_slice(FALLBACK_LINE).unwrap();
        assert_eq!(
            v["error"],
            format!("{MEMORY_LIMIT}: {MEMORY_LIMIT_TEXT}").as_str()
        );
        assert_eq!(FALLBACK_LINE.iter().filter(|b| **b == b'\n').count(), 1);
        // The test binary never prepares one: the fallback is what it prints.
        assert_eq!(prepared_line(), FALLBACK_LINE);
    }
}
