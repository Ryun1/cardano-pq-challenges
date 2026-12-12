# Fix 1: the run-time half (notes for the integrator)

Branch `mldsa44-asm-fix1`. What the score depends on now, and what changed
in the code; measurements; residual risks; the doc statements that are now
wrong (not rewritten here).

## What was built

- `judge/c/runner.c`: the supervisor and the sandboxed child.
  - Cases go into one read-only arena (`read_cases`): each field 64-byte
    aligned with at least 16 bytes of gap, the gaps unaddressable for memcheck
    (`VALGRIND_MAKE_MEM_NOACCESS`) and ASan (`ASAN_POISON_MEMORY_REGION`),
    then `mprotect(PROT_READ)` before any tree code runs, in every mode.
  - `check` and `time` natively: the supervisor never calls tree code. Per
    run it maps a fresh `MAP_SHARED` results area, makes a pipe and forks
    (`sandboxed_run`). The child (`child`): `PR_SET_PDEATHSIG` SIGKILL (and
    checks its parent), no core file, closes fds 0-2, starts the verify
    thread on the judge's painted 1 MiB stack (made once by the supervisor,
    copy-on-write in each child), then locks its main thread to futex,
    exit_group, exit, rt_sigreturn, restart_syscall, and only then lets the
    verify thread go. The verify thread arms the stack guard and the SIGSEGV
    handler, writes "R" to the pipe, locks itself to exit_group, exit,
    rt_sigreturn (`lock_thread`: `PR_SET_NO_NEW_PRIVS`, `SECCOMP_SET_MODE_FILTER`,
    arch checked in the BPF, default `SECCOMP_RET_KILL_PROCESS`), and calls
    each case once in order, writing each answer into the shared area; in
    check mode it scans its own stack, writes the figure and `DONE`, and
    `_exit(0)`s. If its own lock fails it is still unfiltered and writes "F".
  - The supervisor `wait4`s, takes `ru_utime + ru_stime` as the CPU time and
    fork-to-reap as wall time, and classifies: no "R" or an "F" = the sandbox
    could not be set up (exit 70, infra: the tree's code never ran); after
    "R", a signal (SIGSYS from the filter named as such), a non-zero exit
    (exit 70 included), a write to the inputs, or `DONE` missing is the
    candidate's (exit 4, `CHILD_FAILED`; exit 3 for the guard).
  - `time <children> <cpu>`: pins itself to `<cpu>`, then K children one
    after another, a line per child `run <cpu_ns> <wall_ns> <answers...>`.
  - Under Valgrind (`RUNNING_ON_VALGRIND`), in `check-plain`, and in the
    sanitizer build's `check` (see deviations), one process as before, the
    inputs still read-only; it prints `ready` and flushes before the first
    call, so a later exit 70 is the candidate's.
  - `PQV_TEST_NO_ADX` is gone. Testing the native path under Rosetta (no
    ADX) now means patching a scratch copy of runner.c (drop `bit_ADX` from
    `need7`); and see "Rosetta" below: the sandbox cannot run there at all,
    so such a test also uses `check-plain`.
- `judge/ckit/src/runner.rs`: `Header` (`sandbox` / `ready` / none) and
  `failed`: sandbox: exit 3/4 and the time limit are the candidate's,
  anything else (exit 70, a signal on the supervisor, odd output) infra;
  ready: everything is the candidate's (exit 70 too); no header: infra.
  `parse_check` classifies malformed output the same way. `time` returns
  `Timed { cpu_ns, wall_ns, answers }` per child; malformed = infra.
  `check_plain_with` for fix 2's emulated runs. `native_entry` failures are
  infra (no tree code runs).
- `judge/ckit/src/guard.rs`: run value = min over children of CPU / n;
  `first_wrong` on every child of every run, both sides (reference = infra);
  `cross_block` is NaN when a phase has fewer than two blocks; `mirrored(k,
  phases)` flips the BCCB/CBBC pattern every `phases` blocks when `phases` is
  even; `verdict`: scored unstable first, then `regressed` only when the
  portable comparison is stable, `unstable` when the portable one is not
  stable and its speedup is under the bar or within its own spread of it.
  Reported: `child_spread` (median over runs of slowest/fastest child − 1),
  `max_wall_cpu`.
- `judge/ckit/src/toolchain.rs` (14 lines): `PORTABLE_RUNNER = "gcc-portable"`,
  built in the same loop as the others with only the portable units, the
  scored flags and `-DPQV_STACK_LIMIT`, keeping only `mldsa44_verify`; in
  `outputs()`.
- `judge/harness/src/cases.rs`: `workload` = 1,024 cases, a fresh key each,
  256 twins at positions from a seeded Fisher-Yates shuffle (not every
  fourth: a verify that can find its call index must not be able to answer
  by position), each case from its own sub-seed so the generation runs on
  every core.
- `judge/harness/src/judge.rs`: `SCORED` (K = 5), `PORTABLE` (K = 3),
  `SCORED_BLOCKS` 12, `PORTABLE_BLOCKS` 8, `CALLGRIND_CASES` 256; `env_or`
  returns an error for a set but unparsable value.
- `judge/harness/src/bin/bench.rs`: blocks raised to 2 x phases if fewer are
  asked (`blocks_requested` reported); `CB_PERF_*` garbled or a non-positive
  dispersion = infra; pre-checks of both paths (portable on `gcc-portable`);
  Callgrind on the first 256 cases; the portable guard on `gcc-portable`
  (one phase, 8 blocks, K = 3); timing on the highest-numbered allowed CPU;
  `ed25519-time 21 <cpu>`. New keys: `timer`, `children`,
  `portable_children`, `child_spread`, `max_wall_cpu`, `blocks_requested`,
  `portable_blocks`, `instr_cases` (34 keys).
- `judge/harness/src/bin/verify.rs`: the portable path of the scored
  compiler on `gcc-portable` (cases, differential's portable side, stack);
  the combined `gcc` build's portable path is still checked (cases), as are
  clang, asan, memcheck and ct on both paths.
- `judge/c/ed25519_time.c`: optional `<cpu>` argument (pinned),
  `CLOCK_PROCESS_CPUTIME_ID`.
- `setup.sh`, `build.sh` comments, `challenge.toml`: eight runners.
- Tests: `ckit` runner (headers, classification of every failure kind, time
  parsing), guard (min-of-K, wrong answer in a timed child of either side,
  one block per phase, unstable portable guard, order vs phase);
  `harness/tests/panic.rs` (garbled `CB_PERF_*`), `cases.rs` (workload:
  distinct keys, messages, signatures; twins one bit from their parents;
  positions), `bench_reference.rs` (updated), and `harness/tests/sandbox.rs`
  (Linux: runner.c linked with hostile trees that call `getpid`, `syscall`,
  `pthread_create`, `_exit(70)`, write their inputs, or hang).
- `preflight/broken/cache-in-input.patch`.

## Status (interim)

Code and macOS checks done: `cargo fmt --all --check`, `cargo clippy --locked
--all-targets -- -D warnings` and `cargo test --locked --release` pass on
macOS (ckit 45 tests; harness unit and integration tests; `sandbox.rs` is
Linux-only). runner.c compiled cleanly with gcc-13 in the aarch64 container
and behaved as designed against hostile trees by hand (getpid, fork:
SIGSYS, exit 4; a write to sig: "wrote to its read-only inputs", exit 4;
`_exit(70)`: candidate's in both modes; a hang: killed at the limit).

Not yet done (Docker wedged, see below): the Linux pipeline (setup, build,
verify, bench as root and nobody), `sandbox.rs` on Linux, the preflight
patches, the wait4 precision measurement, the empty-child overhead, the A/A
runs, the exploit's score, the load-time hook probes, Rosetta.

Docker: a by-hand test of a tree that calls `fork()` in `check-plain` (no
sandbox) fork-bombed the container; its PID 1 is `sleep infinity`, which
never reaps, so the zombies hold the VM's pid space and dockerd cannot
answer. It needs Docker Desktop restarted. Future containers for this:
`docker run --init --pids-limit 4096 ...`.
