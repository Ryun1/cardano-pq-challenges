# The C verify kit (v1)

The generic part of a judge for a **C verify function with optional
platform backends**: a perf challenge ranked by paired wall time on one
core, where a submission is C (and, in two architecture directories,
intrinsics and `.S` assembly) under `src/`. Made for `mldsa44-verify` and
meant to be copied by its siblings: a variable-length ML-DSA-44 challenge,
`slhdsa128s-verify`, `shrincs-verify` and `leansphincs-verify`. It lives in
this repository, not in `cb`: cb 0.6.3 refuses any `kit` but `rust` and
`uplc`, so a challenge built on it names no kit in `challenge.toml` and
records the kit in `KIT_VERSION`. A later cb release can embed it as
`kits/c`.

## What is generic

`judge/ckit/` (a Rust library crate, no ML-DSA in it):

| Module | What it does |
|---|---|
| `policy` | The source policy, before anything compiles. The two parts of the tree (`ARCH_DIRS`: `src/x86_64/`, `src/aarch64/`; everything else portable) and their units (top-level `.c` of `src/`; top-level `.c` and `.S` of each architecture directory). The source pass (files, `.S` only in the architecture directories, no file named like the interface header, directives, includes with the per-part rules and intrinsics headers, trigraphs and the `%:` digraph, build-detection names, `__has_include`; in `.S`, no `.include`/`.incbin` or assembler text macros) and the preprocessed pass on `cc -E` output (refused tokens, the `__builtin_*` and `__attribute__` allowlists, the intrinsics' expansions in architecture units only); the tree's tokens for the same-code check (with `PQV_DECLASSIFY`'s two expansions made one), with the list of `PQV_DECLASSIFY` uses. Unit-tested. |
| `machine` | The machine-code check: `objdump -d -z` of every unit object, each instruction against the architecture's allowlist (x86_64 up to AVX2, BMI1/2, ADX, POPCNT; aarch64 ARMv8.0 AdvSIMD), refusals by name, operand and encoding (system calls, `cpuid`, timers, EVEX, atomics, SHA3, ...), undecodable bytes, x86_64 direct branches into an instruction. A linear sweep: indirect jumps into an instruction are review's. Unit-tested on real objdump output. |
| `toolchain` | The pins (gcc-13, clang-18, binutils), the frozen flags (stack-clash protection pinned) and the per-directory ISA flags (`ISA_X86_64`), the four builds (`gcc`, `clang`, `asan`, `ct`), the cross-compiles (`CROSS_TARGETS`, clang-18, freestanding, objects only, and the non-host directory's preprocessed pass), the same-code check (the `gcc`, `asan` and `ct` builds preprocess every host unit to the same tokens), the object checks (no writable data or constructors, no call outside `memcpy` `memset` `memmove` `memcmp` and libgcc's popcount helpers, the portable part linked alone, entry symbols only from their own part, only they exported) and the link with the driver (the `gcc` driver with `-DPQV_STACK_LIMIT`, its `pqv_measured` checked unrenamed), the scored runner once per layout phase (`Kit::layout_phases`, a judge-owned padding object before the tree). Writes each runner by copying over its output file, as cb's build sandbox requires. |
| `runner` | The driver protocol: case encoding, the code path (`CodePath::Portable`, `Native`), `entries`, `check` runs, memcheck, the constant-time run, Callgrind per-call counts over `pqv_measured`, pinned `time` runs; failures split into the candidate's and the infrastructure's (the driver's own failure exit, 70, is infrastructure). |
| `guard` | Paired wall time: mirrored BCCB/CBBC blocks of fresh runs, block k at layout phase k mod phases on both sides, a run's value the mean over cases of each case's median over the timed passes (`Formula`), the speedup the geometric mean of the block ratios, `cross_block` within a phase (layout is reported, not noise), rel-MAD; the verdict `unstable` / `regressed` (the portable comparison more than 8% slower, `MAX_SLOWDOWN`) / `pass`; a failed reference run is infrastructure. |
| `proc` | Running a tool with stdin, a time limit and captured output. |

`judge/c/` (frozen C):

- `runner.c`, the driver: reads cases from stdin (fixed-size records),
  copies each input into a buffer of exactly its length, picks the path
  (`portable`, or `native`: the host's `<symbol>_<arch>` by weak reference
  when the object defines it and the CPU has its ISA, checked by `cpuid`
  and `xgetbv` on x86_64, ADX not required under Valgrind;
  `PQV_TEST_NO_ADX=1` skips ADX for testing under Rosetta only); `run
  entries`; `run <path> check` (answers and the stack high-water mark on a
  painted 1 MiB thread stack; built with `-DPQV_STACK_LIMIT=<bytes>`, the
  stack below the limit is an inaccessible guard and reaching it exits 3);
  `run <path> time <warmup> <passes> <cpu>` (pinned, per call
  `CLOCK_MONOTONIC_RAW`); its own failures exit 70. Every call goes
  through `pqv_measured`, the frame Callgrind measures; in the `ct` build
  it marks the inputs undefined before each call and the result defined
  after, and defines `pqv_declassify`.
- `include/pqverify.h`, the interface header: the portable function, the
  optional native entries, and `PQV_DECLASSIFY`.

The rules these enforce are written out for participants in the
challenge's `RULES.md`; copy it with the kit.

## What a challenge supplies

1. **The symbol and its header.** Replace the prototypes in
   `judge/c/include/pqverify.h` (and the copies in `baseline/include/` and
   `reference/include/`), keep the native entries' `<symbol>_<arch>`
   naming and the `PQV_DECLASSIFY` block, and set `SYMBOL` in the
   harness's `judge.rs`, which goes into `toolchain::Kit`.
2. **The driver's sizes and call.** In `runner.c`: `PK_LEN`, `SIG_LEN`,
   `MSG_LEN` (`CASE_LEN`) and the order of fields in a case, and the calls in
   `pqv_measured`. A variable-length sibling puts a length back into the
   case encoding (v0's `u32 msglen` prefix) and changes `runner::encode`
   to match. `STACK_SIZE` if the scheme needs another limit.
3. **The cases.** A harness crate (here `judge/harness/`) that makes the
   verify cases, the differential set and the scored workload from
   `CB_SEED`, each with its expected answer, from a generator you trust;
   the reference must agree with every expectation at run time, on both
   paths.
4. **The binaries.** `cbuild` (the policy and `build_runners`), `verify`
   (the reference first, then the native-entry agreement, each build on
   each path, the differential across paths, memcheck, the constant-time
   check and the stack limit) and `bench` (the reference's answers, then
   the candidate's, Callgrind on both sides, the paired wall time on the
   native path and the portable guard, the reported metrics). Each
   installs a panic hook first (`judge::on_panic`: a panic prints the
   infra object and exits 2). This challenge's are in
   `judge/harness/src/bin/`; most of each is generic.
5. **The challenge's files.** `baseline/` and `reference/`, `setup.sh`
   (builds the judge and the reference's runners), `build.sh`,
   `verifier/run`, `bench/run`, and in `challenge.toml` a `[build_sandbox]`
   with the seven runners as `outputs` (`toolchain::outputs`) and `[perf]`
   with the scored blocks and `max_dispersion` (passed as
   `CB_PERF_BLOCKS`, `CB_PERF_MAX_DISPERSION`).
6. **Its limits and timing.** The stack limit (`STACK_LIMIT`, 64 KiB here,
   `Kit::stack_limit`), the time limits per runner invocation
   (`NATIVE_LIMIT`, `VALGRIND_LIMIT`), and the wall-time parameters in
   `judge.rs` (`LAYOUT_PHASES`, `WALL`, `SCORED_BLOCKS`, `PORTABLE_BLOCKS`,
   `MAX_DISPERSION`), measured for the scheme on the runners.

Scheme-specific decisions stay with the challenge: which data-dependent
loop bounds are exemption (3) under the constant-time rule (WOTS+ chain
lengths in SLH-DSA and SHRINCS, rejection sampling in ML-DSA), whether the
workload needs ground worst-case inputs (SLH-DSA does: its verify cost
depends on the signature by design), and whether a mean over cases is the
right run value (it is for ML-DSA-44, whose slowest case is 1.03-1.04
times the mean).

## How to copy it

1. Copy `judge/ckit/` and `judge/c/` unchanged, and the workspace's
   `Cargo.toml` and `rust-toolchain.toml`.
2. Make your harness crate (from `judge/harness/`, replacing `mldsa.rs`,
   `mldsa/` and `cases.rs`) and adapt the header and `runner.c` as above.
3. Run the kit's unit tests (`cargo test -p ckit`) and keep them green.
4. Record in `KIT_VERSION` the kit version and every change you made to
   `ckit/` or `c/` beyond the points above, so the kits can be merged back.
5. Add the challenge to CI's arm job if it has an `src/aarch64/` backend
   (`scripts/ci/check-arm.sh <slug>`).
