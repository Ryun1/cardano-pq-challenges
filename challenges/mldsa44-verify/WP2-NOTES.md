# WP2 notes (kit and driver): for the integrator; delete after integration

Branch `mldsa44-asm-wp2`. WP1 (e8e574c) and WP3 (2fb0536) are merged in. My earlier stand-ins for
their files have been dropped. No throwaway adaptation of another package's file is left.

## Driver (`judge/c/runner.c`)

- **Commands**
  - `run entries` prints `native <sym>|none`.
  - `run <portable|native> check`
  - `run <portable|native> time <warmup> <passes> <cpu>` pins the process to `<cpu>` with `sched_setaffinity`. It times each call with `CLOCK_MONOTONIC_RAW` and prints one row of nanoseconds per timed pass.
- **Case encoding:** a case is `pk‖sig‖msg[32]`, 3,764 bytes, with no prefix. Each field gets its own exact-length buffer.
- **Native entry**
  - It is a `#pragma weak` reference to `mldsa44_verify_<host arch>` and is called through a pointer inside `pqv_measured`. The painted stack, guard page, ct marking and Callgrind frame are unchanged on both paths.
  - Asking for `native` when the object has no native entry runs the portable path.
- **ISA check (x86_64)**
  - It uses cpuid and xgetbv to require AVX2 (with the OS saving YMM state), POPCNT, BMI1, BMI2 and ADX. This is the set the arch directory is compiled with.
  - If anything is missing, the runner prints the missing features and exits 70 (infra).
  - ADX is not required under Valgrind. Valgrind 3.22's synthetic CPUID does not advertise ADX (leaf 7 EBX = 0x27aa) even though VEX executes ADCX/ADOX. Requiring it there would make every memcheck, ct and Callgrind run on the native path an infra failure. This is a Contract finding.
  - `PQV_TEST_NO_ADX=1` also skips ADX. It exists for testing under Rosetta, which has no ADX; the wrappers never set it. WP1 notes that the current tree uses no ADX.
  - Nothing is checked on aarch64.

## Kit (`judge/ckit`)

- **`policy.rs`: source rules**
  - Arch directories are `src/x86_64/` and `src/aarch64/`. Their units are the top-level `.c` and `.S` files.
  - `.S` files are allowed only there; `.s` files are never allowed.
  - `immintrin.h` is allowed only in `x86_64/`, and `arm_neon.h` only in `aarch64/`.
  - The portable part may not include arch files, and neither arch directory may include the other's files.
  - Arch C units may use intrinsic expansions: `__builtin_ia32_*`, `__builtin_neon_*`, `__builtin_aarch64_*`, `__builtin_shufflevector`, `__builtin_convertvector`, `__builtin_constant_p` and `__extension__`.
  - Inline asm is still refused everywhere, including arch `.c` files.
  - In a `.S`, these directives are refused: `.include`, `.incbin`, `.macro`/`.endm`, `.irp`, `.irpc`, `.altmacro`, `.purgem` and `.exitm`. They are checked in the source and again after preprocessing. A `.S` may not mention `pqv_measured`. Mid-line `#` comments are fine; a line that starts with `#` must be a preprocessor directive.
- **`toolchain.rs`: build steps**
  - Per-unit flags: x86 arch units get `-mavx2 -mpopcnt -mbmi -mbmi2 -madx`, and `.S` files get `-Wa,--noexecstack`.
  - The same-code check (gcc = asan = ct) runs over every host unit.
  - Declassify sites and token paths have `..` collapsed. The five sites are listed once: `packing.c:150` and `sign.c:1308/1338/1344/1395`.
  - Kept globals are `mldsa44_verify` plus the native entry, if one is defined. Every build must agree with gcc on whether it is defined.
- **Machine-code check (`machine.rs`)**
  - It runs `objdump -d -z` (`-M intel` on x86) on every unit object of every build.
  - Allowlists hold 887 x86_64 mnemonics and 405 aarch64 mnemonics.
  - Refused on x86_64:
    - syscall/int, cpuid, rdtsc/rdpmc, rdrand/rdseed
    - xgetbv/xsave/ldmxcsr, fs/gs base and fs/gs operands
    - pushf/popf, privileged instructions, `lock`, MMX/x87
    - EVEX encoding (any AVX-512, including the VL ymm forms), mask registers
    - TSX, `(bad)`, data in `.text`
    - branch targets that land inside an instruction
  - Refused on aarch64:
    - svc/hvc/smc, mrs/msr/sys, barriers
    - SHA3/SHA512/SHA1/SHA2/AES, crc32, sm3/sm4
    - dot product/RDM, PAC/BTI
    - exclusive, acquire-release and LSE atomics
    - SVE/SME registers, `pmull .1q`
  - `notrack jmp/call` is allowed: Ubuntu gcc's `-fcf-protection` emits it for switch tables, and the x86 asan build tripped on it. The asan build therefore did not need to be scoped out.
  - Residual risk, left for review: an indirect jump into the middle of an instruction.
- **Cross-compiles**
  - clang-18 with `-ffreestanding -nostdlibinc` and a stub `string.h` builds every arch unit for its targets: x86_64-linux-gnu, x86_64-apple-darwin, x86_64-windows-gnu, aarch64-linux-gnu and aarch64-apple-darwin.
  - The non-host architecture is also preprocessed for Linux and run through the policy scan.
  - Windows is compiled only, never scanned, so WP1's Windows-only `sysv_abi` is never seen by the policy. On macOS (pqv-dev has no `llvm-objdump`), cross objects are compiled but not disassembled.
- **Layout phases**
  - The scored gcc runner is linked four times: `pqv_layout_pad` (0/16/32/48 bytes of int3 on x86, `brk` on aarch64), then the candidate's `ld -r` object. The outputs are `.bin/gcc`, `gcc-16`, `gcc-32` and `gcc-48`.
  - Bench reports `layout_shifts` from nm. Measured: `0,16,32,48` on both architectures.

## Wall time (`ckit::guard`; constants in `judge/harness/src/judge.rs`)

- `WALL = Formula{warmup_passes: 2, timed_passes: 10}`. A run's value is the per-case median over the timed passes, then the mean over the 512 cases, with no max term.
- Pairing uses blocks alternating BCCB and CBBC. Block k uses phase `LAYOUT_PHASES[k % 4]`, the same phase for both sides. The block ratio is median(C)/median(B), inverted into a speedup, and the result is the geometric mean over blocks.
- Block counts: `SCORED_BLOCKS = 12` (overridden by `CB_PERF_BLOCKS`) on the native path, and `PORTABLE_BLOCKS = 4` for the portable guard.
- `MAX_DISPERSION = 0.02` (overridden by `CB_PERF_MAX_DISPERSION`). "unstable" is triggered by the scored comparison's **within-phase** cross-block spread. This is a decision: layout effects are reported as `phase_speedups`, not counted as noise. `cross_block_all` is also reported. The portable guard never triggers "unstable".
- One CPU, the first in `Cpus_allowed_list`, is used for every timed run. Bench times only, with nothing in parallel. Callgrind and verify use phase 0 only, and no hardware counters are used.
- `regressed` means the portable speedup is below 1/1.08.
- Bench keys (30): `speedup`, `wall_speedup`, the four `*us_per_verify` keys, `portable_speedup`, `guard`, the spreads, `phase_speedups`, `layout_shifts`, `blocks`, `cpu`, `instr`/`reference_instr` (native path, phase 0), `native_entry`, ed25519/`implied_cpu_units`, `cpu_model`, `n`, `tools`.

## For WP4 (not my files)

- `challenge.toml`
  - The `[build_sandbox] outputs` list must add `.bin/gcc-16`, `.bin/gcc-32` and `.bin/gcc-48`. `build.sh` and `setup.sh` already expect seven runners.
  - `max_tree_bytes` must rise: the tree is 1,052,850 bytes.
  - Set `CB_PERF_BLOCKS=12` and `CB_PERF_MAX_DISPERSION=0.02`.
- SCORING.md still describes the old guard: four blocks, 21 passes, 0.08.
- `judge/crosscheck/openssl-check.sh`: the header counts and `--kinds differential` were not updated.
- The preflight patches were re-diffed against WP1's baseline here. They need re-diffing again if `baseline/src` changes at merge.

## Preflight

- **broken** (all patch the shared `mldsa_native/src` or both entries, so both paths are wrong):
  - `constant`, `off-by-one`, `partial`, `lenient-hint` and `stack`
  - new: `native-differs`, where the native entries clear bit 0 of `msg[0]` and only the differential catches it
- **policy** (refused at build):
  - `asm` (inline asm in the portable `.c`), `asm-in-arch-c`, `immintrin-portable` and `asm-outside-arch` (a `.S` in `mldsa_native/src/`)
  - `avx512` (a zmm `vpaddd`; on aarch64, an SVE `add`), `rdtsc` (`mrs cntvct_el0` on aarch64) and `syscall` (`svc #0`)
  - existing: `has-include`, `shadow-header` and `stringify`
- A portable path slowed by more than 8% is covered by `guard::tests`.

## Verification (2026-12-11, merged tree)

- **Cargo checks** (`judge/`, macOS): `cargo fmt --all --check`, `cargo clippy --locked --all-targets -D warnings` and `cargo test --locked --release` all pass. ckit has 40 tests; the harness tests and the binaries' unit tests also pass.
- **aarch64 (pqv-dev Docker)**
  - setup, build, verify and bench all pass, both as root and as nobody.
  - verify takes about 12 s and covers 102 cases plus 10,031 differential cases on both paths. Stack use is 29,055 bytes portable and 28,959 native.
  - bench returns a speedup of 0.98–0.99 (A/A), with `layout_shifts` 0,16,32,48. The guard came out `unstable` because cross_block was 0.06 under Docker on a busy Mac.
  - Of the 6 broken patches, all are rejected by verify. Of the 10 policy patches, all are refused at build.
- **x86_64 (linux/amd64 container under Rosetta, "VirtualApple", no ADX)**
  - The build and the 5-target cross-compile pass.
  - Without the override, verify and bench exit 2 (infra, "lacks ... ADX"), as designed.
  - With `PQV_TEST_NO_ADX=1`, verify passes on both paths, as root and as nobody, with stack 28,327 / 28,767 bytes. bench gives a speedup of 0.995 and `layout_shifts` 0,16,32,48.
  - The `avx512`, `rdtsc` and `syscall` patches are refused by the x86 machine check. `asm-in-arch-c` is refused in the cross-compiled aarch64 unit's policy scan.
