# mldsa44-verify

Write the portable C that a future Plutus `verifyMlDsaSignature` builtin
(CIP-0206) would call: ML-DSA-44 verification (FIPS 204) in as few
instructions as possible, accepting and rejecting exactly what FIPS 204
does. A submission is a patch to `src/`, the C sources. The judge compiles
it under strict rules, checks its answers in four builds and under
Valgrind, and counts its instructions against the reference's.

**Status: draft.** The judge is being built and the spike has not run:
the bar, the ranked expression's weights and every `[[targets]]` value are
placeholders. Tracking issue: Ryun1/improve.blue#73.

This README is for anyone who wants to know what is judged and how:
participants, their coding agents and reviewers. To take part, follow
[SUBMITTING.md](SUBMITTING.md); a coding agent is handed
[PROMPT.md](PROMPT.md). [RULES.md](RULES.md), [SCORING.md](SCORING.md),
[SAFETY.md](SAFETY.md) and [THREAT_MODEL.md](THREAT_MODEL.md) have the
detail.

## Why

Every verify builtin Plutus has today is C behind the FFI: Ed25519 calls
libsodium, ECDSA and Schnorr call libsecp256k1 (`cardano-crypto-class`).
A post-quantum builtin will be the same: a C function in
`cardano-crypto-class/cbits` plus a Haskell wrapper. CIP-0206 specifies the
builtin and leaves its cost model to be calibrated from native benchmarks,
with the shape of Ed25519's: a constant plus a slope in message length.
`verifyEd25519Signature`'s CPU intercept is 53,384,111 units (about 53 µs:
Plutus CPU units are picoseconds on the benchmark machine). CIP-0206's
indicative ML-DSA-44 time is about 0.84 ms. A verify twice as fast is a
builtin half the price, for every script that calls it.

The path upstream: a cardano-base pull request adding the C to
`cardano-crypto-class/cbits` with a `Cardano.Crypto.DSIGN` instance, then
the Plutus builtin, `budgeting-bench` and a fitted cost model, activated
at a hard fork. A record here is the fastest portable C found for that
pull request, not a cost.

## The interface

`baseline/include/pqverify.h`, frozen:

```c
int mldsa44_verify(const uint8_t pk[1312], const uint8_t *msg, size_t msglen,
                   const uint8_t sig[2420]);
```

Pure ML-DSA-44 verify (FIPS 204 Algorithm 3, ctx = "", M′ = `0x00 ‖ 0x00 ‖
msg`). `pk` and `sig` are the raw FIPS 204 encodings; the CIP-0206 version
header is parsed in Haskell before the call, and lengths are fixed by the
interface. Returns 1 if valid, 0 if not; never reads past the given
lengths; never fails. The header also defines `PQV_DECLASSIFY`, which marks
the constant-time exemptions ([RULES.md](RULES.md)).

## The baseline and the reference

[pq-code-package/mldsa-native](https://github.com/pq-code-package/mldsa-native)
v2.1.0, a C90 fork of the ML-DSA reference with CBMC proofs of memory and
type safety, which liboqs ships. Built for ML-DSA-44 with the portable C
backend only (`MLD_CONFIG_USE_NATIVE_BACKEND_ARITH` and `_FIPS202` unset)
and trimmed to the verify path by `judge/vendor/trim-mldsa-native.py`: no
`debug.c`, no `ct.c`, no native backends; MSVC branches, the CET header,
inline-assembly value barriers (identities here: verify handles public
data only), CBMC pragmas and computed includes removed, so that it passes
the build's source policy. The script records each edit; none changes what
verify returns. `src/pqverify.c` defines `mldsa44_verify` over
`mld_sign_verify` as one compilation unit. `reference/` is a frozen copy of
`baseline/`; participants edit their copy of `baseline/src/`. Licences:
[NOTICE](NOTICE).

## How a submission is judged

`setup.sh` builds the judge (`judge/`, Rust) and the reference's runners.
Then, for each submission:

1. **Build** (`build.sh`, the only step that compiles submission bytes;
   sandboxed in CI). The source policy, then four builds of `src/` with the
   judge's driver `judge/c/runner.c`: `gcc` (scored), `clang`, `asan`
   (ASan and UBSan), `ct` (the constant-time build). The `gcc`, `asan` and
   `ct` builds must preprocess `src/` to the same tokens. Each tree is linked
   into one object, checked for writable data and outside calls, and
   left exporting only `mldsa44_verify`. Output: `.bin/{gcc,clang,asan,ct}`
   and the list of `PQV_DECLASSIFY` uses.
2. **Verify** (`verifier/run`). 96 cases from the seed, in eleven classes
   ([SAFETY.md](SAFETY.md)). The frozen reference must give every expected
   answer first (else an infrastructure failure). Then the candidate, in
   order: the gcc build, the clang build, the ASan and UBSan build,
   memcheck on the gcc build, the constant-time check (the `ct` build
   under memcheck with every input byte undefined), and the stack limit
   (64 KiB). The first failure is the verdict. Output:
   `{"ok": …, "detail": …}`.
3. **Score** (`bench/run`). 512 cases from the seed (384 valid, 128 one-bit
   twins); the reference must answer all as expected (else an
   infrastructure failure), then the candidate must. Callgrind counts each call's
   instructions for the reference and the candidate;
   `speedup = (0.5·mean + 0.5·max)_ref ÷ (0.5·mean + 0.5·max)_cand`. Then
   the slope on 32- against 4,128-byte messages and the paired wall-time
   guard. Output: `{"metrics": {…}}` ([SCORING.md](SCORING.md)).

The cases come from plutus-ml-dsa-44's generator (`judge/harness/src/mldsa.rs`
and `mldsa/fips.rs`) over RustCrypto `ml-dsa =0.1.2`, which checks every
case as it makes it. `judge/bin/cases` (built by `setup.sh`) prints a
seed's cases as JSON lines: `cases verify 7`, `cases workload 7`,
`cases slope 7`, or `--raw` for the driver's binary encoding.

### The driver

`judge/c/runner.c` reads cases from stdin (per case: `u32 msglen` little
endian, `pk[1312]`, `sig[2420]`, `msg`) and copies each input into a heap
buffer of exactly its length (`NULL` for an empty message). `run check`
calls the verify on each case on one thread with a painted 1 MiB stack and
prints one answer per line and then `stack <bytes>`; in the `gcc` build
the stack below the 64 KiB limit is a guard, and reaching it exits 3
("stack over 65536 bytes"). The driver's own failures (memory, threads,
stdin, stdout) exit 70, an infrastructure failure. `run time <reps>`
prints the nanoseconds of each pass over all cases. Every call goes
through `pqv_measured`, the frame Callgrind measures. In the `ct` build it
marks the inputs undefined for memcheck before each call and the result
defined after it.

## The kit

The generic part of the judge, the **C verify kit**, is kept apart so that
the sibling challenges (`slhdsa128s-verify`, `shrincs-verify`,
`leansphincs-verify`) reuse it: `judge/ckit/` (the source policy,
toolchain pins and flags, object checks, the driver protocol, memcheck,
ctgrind, Callgrind and the wall-time guard) and `judge/c/` (the driver and
the interface header). It is in this repository, not in `cb`: cb 0.6.3
knows only the `rust` and `uplc` kits, so `challenge.toml` names no kit.
[judge/ckit/README.md](judge/ckit/README.md) says what a challenge
supplies; `KIT_VERSION` records the version.

## Layout

```text
challenge.toml  context.toml  NOTICE  KIT_VERSION  results.jsonl
README.md PROMPT.md RULES.md SCORING.md SAFETY.md SUBMITTING.md THREAT_MODEL.md
setup.sh        build the judge and the reference's runners
build.sh        judge/bin/cbuild: candidate/src -> .bin/{gcc,clang,asan,ct}
verifier/run    judge/bin/verify
bench/run       judge/bin/bench
baseline/       include/pqverify.h (frozen), src/ (editable)
reference/      frozen copy of baseline/
vectors/        ACVP sigVer and CIP-0206 vectors (vectors/SOURCE.md)
preflight/broken/  broken patches cb preflight must see refused by verify
preflight/policy/  patches the build must refuse (asm, stringify, has-include,
                   shadow-header)
submissions/    landed patches
judge/          ckit/ (the kit), c/ (driver, header), harness/ (ML-DSA-44
                cases and the cbuild, verify, bench, cases binaries), vendor/
```

## Requirements

The judge runs on Linux x86_64 (the `ubuntu-24.04` runner): gcc-13,
clang-18, Valgrind and binutils, plus Rust through rustup for the judge,
and libsodium (`libsodium-dev`) for the Ed25519 timing behind
`implied_cpu_units`. `setup.sh` refuses to run elsewhere and names what is
missing.
On another architecture it runs, but the counts are not the runner's; on
macOS it does not run ([SUBMITTING.md](SUBMITTING.md)).

## Before launch

What the spike and the launch still have to settle (issue #73's checklist):
the baseline's instruction count and wall time on the runner; where the
instructions go (Keccak against NTT and arithmetic); the reference's
max-to-mean spread; whether `0.5·mean + 0.5·max` tracks wall time; the
cross-seed spread and from it `min_improvement_bips`; the constant-time
check on the baseline and what option B costs an optimised variant; the
`[[targets]]` values; `implied_cpu_units` against a local
`budgeting-bench`; the broken patches; the OpenSSL cross-check; the
aarch64 job; and how Accept, written for Plutus programs, judges a C
challenge.
