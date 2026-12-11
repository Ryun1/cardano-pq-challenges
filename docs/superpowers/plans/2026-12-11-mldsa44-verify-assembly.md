# mldsa44-verify v2: platform backends, 32-byte messages, wall time (plan)

Decided by Ryan, 2026-12-11 (last three after the spikes):

1. Change `mldsa44-verify` **in place**. Build it on branch `mldsa44-asm`; **do not deploy** (no
   PR merge, no results reset) until Ryan says. The challenge is live with entrants (six people,
   nine landed patches by the evening of 2026-12-11), so deploying resets their records.
2. Platform-specific backends are allowed, as the C behind today's builtins already does, and the
   baseline enables them: mldsa-native v2.1.0 with its native backends.
3. Rank by wall time on one core, as a `speedup` (cb 0.6.3 cannot rank absolute µs: Preflight's
   A/A band is fixed around 1.0 and the baseline's two runs must agree on the absolute value, while
   runner CPUs differ by up to 50%). µs per verify is printed as a secondary metric.
4. 32-byte messages only. Variable length is a separate challenge, later.
5. x86_64 may use AVX2 and POPCNT (mldsa-native's backend needs exactly these; no current builtin
   uses AVX, so this goes beyond precedent, knowingly), plus BMI1/BMI2/ADX as blst does. No
   AVX-512. aarch64: ARMv8.0 AdvSIMD; no SHA3-extension instructions (Valgrind 3.22 cannot run
   them, and they were slower on the arm runner).

## Spike results (2026-12-11, checked against run logs and sources)

- Valgrind on native backends (runs 48872808622, 48873413242): memcheck, the constant-time check,
  Callgrind and the stack guard work unchanged on mldsa-native's AVX2 and aarch64 backends. The
  ct check passes with the same five declassify sites as the portable baseline, all in C. Native
  UseHint is branch-free assembly (no rewrite needed). The x86 backend needs only `-mavx2` and
  uses `popcnt`. Native object: only memcpy/memset undefined, no writable data, no constructors,
  no runtime CPU detection. Stack about 29 KB. µs per verify (gcc): native 34.5 / 31.6 / 31.2 on
  Xeon 8573C / EPYC 7763 / Neoverse-N2; portable 79.8 / 82.8 / 52.9. clang is 15-28% faster than
  gcc on the native build: the scored compiler stays gcc-13. The arm runner (`ubuntu-24.04-arm`)
  has gcc-13 and clang-18; today's judge passes there. Spike code:
  `/Users/ryan/auto-research/cardano-pq-spike-native/spike/` (`entry.c`, `patch.py`, `config.h`,
  `run.sh`).
- cb 0.6.3: `direction = "minimise"` parses but Preflight fails and records mix machines. Rank
  `speedup`; bench prints `us_per_verify` too. Accept's comparison against the record is same
  machine, same job, sequential (cb builds the record's tree and scores it after the candidate);
  bench only ever sees its own workspace. `wall_speedup` is the key the PR comment prints.
- Vectors: none of the five official vectors has a 32-byte message. Wycheproof
  `testvectors_v1/mldsa_44_verify_test.json` at C2SP/wycheproof
  c0cfeee0654850a5f407628a00381e6e685227cd (sha256 f70759c9...9d0e, Apache-2.0) has 51 cases with a
  32-byte message and no context: 5 invalid (tcId 15-19, hint encodings) and 46 valid.
- Other builtins: blst uses x86_64/aarch64 assembly with runtime-detected ADX/BMI2/SHA and
  `-mno-avx`; libsodium's Ed25519 verify is portable C; libsecp256k1 0.3.2 uses plain x86_64 asm.
- Wall-time noise on the runner: pending (sets the metric formula, reps, and the bar).

## Contract (fixed; the work packages build against it)

**Header `pqverify.h`** (frozen; three byte-identical copies as today):

```c
int mldsa44_verify(const uint8_t pk[1312], const uint8_t msg[32], const uint8_t sig[2420]);
int mldsa44_verify_x86_64(const uint8_t pk[1312], const uint8_t msg[32], const uint8_t sig[2420]);
int mldsa44_verify_aarch64(const uint8_t pk[1312], const uint8_t msg[32], const uint8_t sig[2420]);
```

`mldsa44_verify` is required and portable. The other two are optional, defined only by the arch
directory of that name. All return 1 for a valid signature (FIPS 204 pure mode, empty context,
M' = 00 00 msg) and 0 otherwise. `PQV_DECLASSIFY` unchanged.

**Source tree `src/`**:
- Portable part: every file outside `src/x86_64/` and `src/aarch64/`. Today's rules unchanged.
  Units: the top-level `src/*.c`.
- `src/x86_64/` and `src/aarch64/`: units are that directory's top-level `*.c` and `*.S` files.
  They may include `immintrin.h` (x86_64) / `arm_neon.h` (aarch64) and any file of `src/` by
  relative path. `.S` is preprocessed GNU assembler (AT&T or `.intel_syntax` on x86). Inline `asm`
  stays refused in every `.c` file.
- A build for architecture A compiles the portable units with today's flags and A's directory (if
  present) with the same flags plus, on x86_64, `-mavx2 -mpopcnt -mbmi -mbmi2 -madx`; aarch64 adds
  nothing. The other architecture's directory is not compiled, only policy-scanned and
  cross-assembled.
- Every build variant (gcc, clang, asan, ct) links both parts into one object; kept globals are
  `mldsa44_verify` and, when the directory defines it, `mldsa44_verify_<A>`.

**Driver** (`judge/c/runner.c`): case encoding is `pk[1312] ‖ sig[2420] ‖ msg[32]`, 3,764 bytes a
case, no length prefix. A new first argument selects the path: `portable` or `native`. `native`
calls `mldsa44_verify_<A>` when the object defines it (weak reference) and the CPU has the ISA (the
driver checks: AVX2, POPCNT, BMI1, BMI2, ADX via cpuid + xgetbv on x86_64; nothing on aarch64);
when the object has no native entry, `native` is the portable path; when the CPU lacks the ISA it
exits with the runner's own failure code (infra). `pqv_measured` stays the measured frame.

**Verdicts**: every verify check runs on both paths (once when there is no native entry). The
scored path is `native`. Bench prints `speedup` (reference native-path time / candidate
native-path time, same run, interleaved), `us_per_verify`, `reference_us_per_verify`,
`portable_us_per_verify`, `wall_speedup` (= `speedup`), `guard`, Callgrind instructions of the
scored path, `implied_cpu_units`, `cpu_model`. `guard = "regressed"` when the candidate's portable
path is more than 8% slower than the reference's portable path.

## Work packages (files owned)

- **WP1 baseline**: `judge/vendor/trim-mldsa-native.py`, `baseline/`, `reference/`,
  `judge/c/include/pqverify.h`. Portable part adapted to the 32-byte interface; native parts
  `src/x86_64/` and `src/aarch64/` from mldsa-native's native backends (second namespace), with
  the declassify sites; passes today's source policy plus the arch-directory allowances.
- **WP2 kit and driver**: `judge/ckit/`, `judge/c/runner.c`, `judge/harness/src/bin/*`,
  `judge/harness/src/judge.rs`, `setup.sh`, `build.sh`, `verifier/run`, `bench/run`,
  `preflight/`. Arch-directory policy, per-directory flags, `.S` units, mnemonic allowlist
  (objdump), cross-assembly, path selection, both-path verify, the differential, the wall-time
  score and guard, tests and preflight patches.
- **WP3 cases and vectors**: `judge/harness/src/cases.rs`, `mldsa.rs`, `mldsa/`, `vectors/`,
  harness tests of cases. 32-byte messages only; `official` from Wycheproof; a differential set.
- **WP4 docs, config, CI, migration** (after WP1-3 integrate): the challenge's `.md` files,
  `challenge.toml`, `context.toml`, `judge/ckit/README.md`, MAINTAINING.md, the arm job, and the
  deploy steps: move `results.jsonl` and `submissions/*.patch` to a history directory cb does not
  scan, re-run Preflight, re-record the baseline, tell the entrants.

## Cases (WP3)

- All messages 32 bytes. `length` and `long` go; `salted` 32-byte only; `mutation` keeps the
  message bit flips, loses the appended byte.
- `official`: Wycheproof's 5 invalid (tcId 15-19) and 10 valid boundary cases (tcId 56-63, 79,
  80), from a trimmed, pinned copy with its sha256 in `vectors/SOURCE.md`.
- New `differential` set for verify: about 10,000 cases (valid, one-bit mutations of sig, pk and
  msg in every region, the trap and hint classes at volume) run natively on both paths of the gcc
  build; the two paths' answers must be identical and match the expectations.

## Score (WP2, parameters from the wall-time spike)

- Workload: 512 fresh cases per run (384 valid, 128 one-bit twins), 32-byte messages.
- Per side, time per verify from repeated passes over the workload on one pinned CPU; candidate
  and reference interleaved in mirrored blocks (BCCB/CBBC) as the guard does today.
- `min_improvement_bips`, blocks, reps and `max_dispersion` from the spike.

## Deploy (only on Ryan's word)

PR from `mldsa44-asm`; CI; merge; move the v1 results and patches to history; Preflight; Accept
baseline; announce. Then the variable-length challenge.
