# mldsa44-verify Implementation Plan

**Goal:** Add `challenges/mldsa44-verify/` as a draft **perf** challenge: the
portable C behind a future Plutus `verifyMlDsaSignature` builtin (CIP-0206),
ML-DSA-44, fewest instructions, accepting exactly what FIPS 204 accepts. Build
the C verify kit the siblings (#74 slhdsa128s-verify, #75 shrincs-verify, #76
leansphincs-verify) reuse.

**Spec:** Ryun1/improve.blue#73 (`gh issue view 73`). Where this plan and the
issue disagree, the decisions below win; each is reported back on the issue.

## Decisions (override the issue)

1. **No `kit = "c"` in `challenge.toml` yet.** cb 0.6.3 (pinned) refuses any kit
   but `rust` and `uplc`. The C kit is the judge's generic part, kept apart in
   `judge/ckit/` (Rust crate) and `judge/c/` (frozen C), with a README, so the
   siblings copy it and a later cb release can embed it as `kits/c`. Nothing
   in the challenge depends on cb knowing the kit.
2. **Patch mode**, like every challenge in this repo: `[submissions]`,
   `editable = ["src/"]` relative to `baseline/`, so `cb submit` works.
   `baseline/include/pqverify.h` is in the tree and frozen (not editable).
3. **Oracles on every run:** the frozen reference C (mldsa-native) and the
   RustCrypto `ml-dsa =0.1.2` crate, which the generator already asserts on
   every case. OpenSSL ≥ 3.5 is a preflight cross-check
   (`judge/crosscheck/openssl-check.sh`, 100k cases), because the
   ubuntu-24.04 runner ships OpenSSL 3.0, which has no ML-DSA.
4. **No `shape` class.** The C interface takes fixed-length `pk[1312]` and
   `sig[2420]`; length checks belong to the Haskell wrapper.
5. **Exemptions under option B** are marked in the candidate's code with
   `PQV_DECLASSIFY(ptr, len)` from the frozen `pqverify.h`: a no-op in the
   scored build, a Valgrind "make defined" in the constant-time build. The
   build reports every use (file:line) so a reviewer sees them all.

## Architecture

```
challenges/mldsa44-verify/
  challenge.toml  context.toml  README.md PROMPT.md RULES.md SCORING.md
  SAFETY.md SUBMITTING.md THREAT_MODEL.md NOTICE KIT_VERSION
  setup.sh        builds judge/ (Rust bins + reference runners) into a cache
  build.sh        judge/bin/cbuild candidate -> .bin/run-{gcc,clang,asan,ct}
  verifier/run    judge/bin/verify
  bench/run       judge/bin/bench
  baseline/{include/pqverify.h, src/}   mldsa-native v2.1.0, verify path, portable
  reference/      byte copy of baseline/ (frozen)
  vectors/        ACVP sigVer (ML-DSA-44 pure, external, empty ctx) + CIP-0206
  preflight/broken/{lenient-hint,partial,off-by-one,constant}.patch, preflight/policy/asm.patch
  judge/
    Cargo.toml rust-toolchain.toml
    ckit/     the kit: C source policy, compiler pins and flags, runner
              protocol, sanitizer/memcheck/ctgrind/stack passes, callgrind
              per-call counts, paired wall-time guard
    harness/  ML-DSA-44 specific: generator (from plutus-ml-dsa-44), case
              classes, workload; bins cases, verify, bench, cbuild
    c/        runner.c (frozen driver), pqv_ct.c (declassify for ctgrind)
    crosscheck/ openssl-check.sh
```

**Runner protocol.** `run-* MODE < cases.bin`; a case is
`u32 msglen LE ‖ pk[1312] ‖ sig[2420] ‖ msg`. MODE `check` writes one byte per
case (`'0'`/`'1'`) then the stack high-water mark; `time BLOCKREPS` writes
nanoseconds per pass. The runner calls `mldsa44_verify` on a 1 MiB thread
stack painted with a pattern; the measured high-water mark must be ≤ 64 KiB.
Callgrind runs `run-gcc check` with `--toggle-collect=mldsa44_verify
--dump-after=mldsa44_verify`: one dump per call gives per-call instructions.

**Build (only step that compiles submission bytes).** `cbuild`:
1. Policy scan of `candidate/src/**` (comments and string literals stripped):
   angle includes only `<stdint.h> <stddef.h> <string.h>`; quoted includes
   resolve inside `src/` (no `..`, no absolute); refused tokens `asm`
   `__asm` `__asm__` `_Pragma` `#pragma` `#embed` `#include_next` `#import`
   `__has_include` `__declspec` `__builtin_*` except an allowlist (`expect`,
   `unreachable`, `memcpy`, `memset`, `memmove`, `memcmp`, `bswap16/32/64`,
   `clz*`, `ctz*`, `popcount*`), `__attribute__` except names
   `unused always_inline noinline aligned const pure warn_unused_result
   noreturn`. Only `.c` and `.h` files.
2. Compile `src/*.c` (top level; subdirectories hold headers and `#include`d
   `.c`) + `judge/c/runner.c` with `gcc-13 -std=c99 -pedantic -Wall -Wextra
   -Werror -O2 -march=x86-64` (x86_64) or `-O2` (aarch64), then the same with
   `clang-18`, then clang `-O1 -fsanitize=address,undefined
   -fno-sanitize-recover=all`, then gcc with `-DPQV_CT` for ctgrind.
3. Object checks on the gcc objects (candidate only): no writable data
   (`.data`, `.bss` and their `.rel`/`.local` forms empty), and every
   undefined symbol is one of `memcpy memset memmove memcmp`.
4. Link in `/tmp`, then copy the bytes over the pre-created outputs (the CI
   sandbox bind-mounts them).

**Verify** (seeded): ~90 cases across classes `official salted length edge
foreign norm hint ctilde mutation trap`, plus 64 long messages (up to 16 KiB).
The reference must agree with every expectation (else infra: oracles
disagree). Then the candidate: `run-gcc` and `run-clang` must answer every
case; `run-asan` must run clean; Valgrind memcheck on `run-gcc` must report no
errors; ctgrind (`run-ct` under memcheck with inputs undefined) must report no
errors; the stack high-water mark must be ≤ 64 KiB.

**Score** (seeded): N = 512 cases: 384 valid with 32-byte messages, 128
invalid twins. Callgrind per-call instructions on `run-gcc` for candidate and
reference. `speedup = (0.5·mean_ref + 0.5·max_ref) / (0.5·mean_c + 0.5·max_c)`.
Reported: `mean_instr`, `max_instr`, `slope_instr_per_byte` (two lengths),
paired wall time BCCB/CBBC (`guard`), `implied_cpu_units` when libsodium is
present.

## Tasks

1. Vendor mldsa-native v2.1.0 → `baseline/` and `reference/`: config for
   ML-DSA-44, portable, verify only; policy edits (value barriers, volatile
   global, valgrind/windows includes, CPROVER pragmas); `pqverify.c` exposes
   `mldsa44_verify`. NOTICE. Builds clean under gcc and clang `-Werror`.
2. `judge/c/runner.c`, `pqverify.h`, and the `ckit` crate: policy scan, build,
   object checks, runner process wrapper, callgrind parsing, wall-time guard.
   Unit tests for the policy scan.
3. Port the generator (`mldsa.rs`, `mldsa/fips.rs`) and case classes from
   plutus-ml-dsa-44, without the UPLC types; add the 512-case workload.
4. `verify` and `bench` binaries; `setup.sh`, `build.sh`, `verifier/run`,
   `bench/run`; challenge.toml.
5. Broken patches; preflight; docs; spike numbers.
