# The C verify kit (v0)

The generic part of a judge for a **portable C verify function**: a perf
challenge scored by Callgrind instructions, with a wall-time guard, where a
submission is C sources under `src/`. Made for `mldsa44-verify` and meant
to be copied by its siblings, `slhdsa128s-verify`, `shrincs-verify` and
`leansphincs-verify`. It lives in this repository, not in `cb`: cb 0.6.3
refuses any `kit` but `rust` and `uplc`, so a challenge built on it names
no kit in `challenge.toml` and records the kit in `KIT_VERSION`. A later cb
release can embed it as `kits/c`.

## What is generic

`judge/ckit/` (a Rust library crate, no ML-DSA in it):

| Module | What it does |
|---|---|
| `policy` | The source policy, before anything compiles: the source pass (files, no file named like the interface header, directives, includes, trigraphs and the `%:` digraph, build-detection names, `__has_include`) and the preprocessed pass on `cc -E` output (refused tokens, the `__builtin_*` and `__attribute__` allowlists), the tree's tokens for the same-code check (with `PQV_DECLASSIFY`'s two expansions made one), with the list of `PQV_DECLASSIFY` uses. Unit-tested. |
| `toolchain` | The pins (gcc-13, clang-18, binutils), the frozen flags (stack-clash protection pinned), the four builds (`gcc`, `clang`, `asan`, `ct`), the same-code check (the `gcc`, `asan` and `ct` builds preprocess the tree to the same tokens), the object checks (no writable data or constructors, no call outside `memcpy` `memset` `memmove` `memcmp` and libgcc's popcount helpers, the symbol defined, only it exported) and the link with the driver (the `gcc` driver with `-DPQV_STACK_LIMIT`, its `pqv_measured` checked unrenamed). Writes each runner by copying over its output file, as cb's build sandbox requires. |
| `runner` | The driver protocol: case encoding, `check` runs, memcheck, the constant-time run, Callgrind per-call counts over `pqv_measured`, `time` runs; failures split into the candidate's and the infrastructure's (the driver's own failure exit, 70, is infrastructure). |
| `guard` | The paired wall-time guard: mirrored BCCB/CBBC blocks, rel-MAD, cross-block spread, `pass` / `regressed` (more than 8% slower, `MAX_SLOWDOWN`) / `unstable`; a failed reference run is infrastructure. |
| `proc` | Running a tool with stdin, a time limit and captured output. |

`judge/c/` (frozen C):

- `runner.c`, the driver: reads cases from stdin, copies each input into a
  buffer of exactly its length, `run check` (answers and the stack
  high-water mark on a painted 1 MiB thread stack; built with
  `-DPQV_STACK_LIMIT=<bytes>`, the stack below the limit is an
  inaccessible guard and reaching it exits 3) and `run time <reps>`; its
  own failures exit 70;
  every call goes through `pqv_measured`, the frame Callgrind measures; in
  the `ct` build it marks the inputs undefined before each call and the
  result defined after, and defines `pqv_declassify`.
- `include/pqverify.h`, the interface header: the function and
  `PQV_DECLASSIFY`.

The rules these enforce are written out for participants in the
challenge's `RULES.md`; copy it with the kit.

## What a challenge supplies

1. **The symbol and its header.** Replace the prototype in
   `judge/c/include/pqverify.h` (and the copy in `baseline/include/`), keep
   the `PQV_DECLASSIFY` block, and set `SYMBOL` in the harness's
   `judge.rs`, which goes into `toolchain::Kit`.
2. **The driver's sizes and call.** In `runner.c`: `PK_LEN`, `SIG_LEN`
   (and the order of fields in a case, if it changes), and the one line in
   `pqv_measured` that calls the function. `MAX_MSG` and `STACK_SIZE` if
   the scheme needs other limits. `runner::encode` must write the same
   layout.
3. **The cases.** A harness crate (here `judge/harness/`) that makes the
   verify cases and the scored workload from `CB_SEED`, each with its
   expected answer, from a generator you trust; the reference must agree
   with every expectation at run time.
4. **The binaries.** `cbuild` (the policy and `build_runners`), `verify`
   (the reference first, then the four builds, memcheck, the constant-time
   check and the stack limit) and `bench` (the reference's answers, then
   the candidate's, Callgrind on both sides, the ranked expression, the
   guard, the reported metrics). Each installs a panic hook first
   (`judge::on_panic`: a panic prints the infra object and exits 2). This
   challenge's are in `judge/harness/src/bin/`; most of each is generic.
5. **The challenge's files.** `baseline/` and `reference/`, `setup.sh`
   (builds the judge and the reference's runners), `build.sh`,
   `verifier/run`, `bench/run`, and in `challenge.toml` a `[build_sandbox]`
   with the four runners as `outputs`.
6. **Its limits.** The stack limit (`STACK_LIMIT`, 64 KiB here, passed to
   the kit as `Kit::stack_limit`) and the time limits per runner invocation (`NATIVE_LIMIT`, `VALGRIND_LIMIT`),
   sized for the scheme.

Scheme-specific decisions stay with the challenge: which data-dependent
loop bounds are exemption (3) under the constant-time rule (WOTS+ chain
lengths in SLH-DSA and SHRINCS, rejection sampling in ML-DSA), and whether
the workload needs ground worst-case inputs (SLH-DSA does: its verify cost
depends on the signature by design).

## How to copy it

1. Copy `judge/ckit/` and `judge/c/` unchanged, and the workspace's
   `Cargo.toml` and `rust-toolchain.toml`.
2. Make your harness crate (from `judge/harness/`, replacing `mldsa.rs`,
   `mldsa/` and `cases.rs`) and adapt the header and `runner.c` as above.
3. Run the policy's unit tests (`cargo test -p ckit`) and keep them green.
4. Record in `KIT_VERSION` the kit version and every change you made to
   `ckit/` or `c/` beyond the points above, so the kits can be merged back.
