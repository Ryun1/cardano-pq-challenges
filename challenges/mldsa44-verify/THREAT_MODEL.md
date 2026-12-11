# Threat model

Required before launch; reviewed in the PR that opens the challenge.
Answer every question. "N/A" needs a reason. The challenge is a draft:
what is planned and not yet built is marked **planned**.

## How could a wrong answer pass the verifier?

- Finite or reusable inputs (is the input set fresh per run? how many?): Fresh, except five published vectors. The contract (`cases::CONTRACT`): `mldsa44_verify returns 1 for a valid ML-DSA-44 signature (FIPS 204, pure, empty context: M' = 00 00 msg) of msg under the 1,312-byte pk, and 0 for anything else`. Each verify run has 96 cases made from `CB_SEED` (ChaCha20, in a fixed order of draws, `judge/harness/src/cases.rs`), each class there to stop a kind of wrong or lazy verifier: `official` (5 fixed vectors: ACVP `sigVer` tcId 2 and 6 and CIP-0206's three ML-DSA-44 verification vectors, `vectors/SOURCE.md`; they stop only a misread of the standard, since code can memorise them), `salted` (16 valid signatures under four fresh keys, on 32-byte messages or messages of 0 to 1,024 bytes, deterministic and hedged), `length` (messages of 0, 1 and 4,096 bytes), `long` (8 hedged signatures of messages of 1,025 to 16,384 bytes), `edge` (5 valid signatures searched for: a `z` coefficient of exactly ±(γ1 − β − 1), a hint of exactly ω = 80 ones, the lightest hint of a search, a hinted coefficient where Decompose wraps), `foreign` (4: a signature made with context `0x01`, a HashML-DSA signature with SHA-512, a `Sign_internal` signature of the raw message, a valid signature checked against another key), `norm` (4: signatures from a signer with only the norm rejection removed, the largest |z| exactly γ1 − β, positive and negative, or far over it), `hint` (6: a valid signature with its hint encoding made malformed so that HintBitUnpack returns ⊥ while a lax decoder reads the same hint: two indices out of order in the first and the last polynomial, an index repeated, a non-zero byte in the first and the last unused slot, the last count set to ω + 1 on a searched base), `ctilde` (2: `c̃` ground so that the recomputed `c̃′` agrees in exactly the first byte, then the first two), `mutation` (36: 32 hedged signatures with one bit flipped, the first 13 one in each region of the signature and the rest in random regions, then a bit flipped in the first, a random and the last byte of a message, and a 4,096-byte message with one byte appended) and `trap` (7: one byte of ρ changed at 0, 31 or at random, and one byte of each t1 polynomial). There is no `shape` class: the C interface takes fixed-length `pk[1312]` and `sig[2420]`, and length checks belong to the Haskell wrapper. Every expectation is checked twice per run: by RustCrypto `ml-dsa =0.1.2` when the case is made (a disagreement panics, an infrastructure failure), and by the frozen reference C (`reference/`, mldsa-native v2.1.0) before the candidate is judged (a disagreement is an infrastructure failure, `"infra": true`). The issue's third per-run oracle, OpenSSL 3.5, is a preflight cross-check instead (`judge/crosscheck/openssl-check.sh`: OpenSSL's verdict on every verify and workload case of seeds 1-165 by default, 100,320 cases; 0 disagreements with OpenSSL 4.1.0 on seeds 1-165 and 3.6.3 on seeds 1000-1164, 2026-12-11), because the `ubuntu-24.04` runner ships OpenSSL 3.0, which has no ML-DSA. The scored workload is another 512 cases of the same seed (384 valid, 128 one-bit twins), and the candidate must answer all of them. Fresh seeds after submission: the pull request's score job draws one, and Accept draws two more.
- Caching or precomputation (can a table or memo pay off without knowing the seed?): No. Keys, messages and signatures come from the seed. A cache across calls is impossible: the object check refuses writable data, so nothing persists between calls. A precomputed table of constants (ζ powers, Keccak round constants) is allowed and is not a shortcut; a wrong entry fails every valid case.
- Reading the reference, oracle, seed or expected output: Not possible. The verify can call nothing but `memcpy`, `memset`, `memmove` and `memcmp` (the object check), includes only `<stdint.h>`, `<stddef.h>` and `<string.h>`, has no inline assembly, and so has no system call to open a file or read the environment. It sees only its three arguments. The runner copies each input into a buffer of exactly its length, so a read past it is an ASan or memcheck error.
- Timing tricks (detecting the benchmark, doing less work when measured): The rank is Callgrind's instruction count, deterministic for a binary and its input. The code cannot tell Callgrind from a plain run without a system call or assembly. The builds cannot be told apart either: `PQV_CT`, `__SANITIZE_ADDRESS__`, `__has_feature`, `__OPTIMIZE__` and the like are refused in the source, and the build compares the tokens from `src/` in the `cc -E` output of the `gcc`, `asan` and `ct` builds, literal contents included, and refuses any difference but `PQV_DECLASSIFY`'s own expansion, so no predefined macro or stringified `PQV_DECLASSIFY` (whose text differs between the scored and `ct` builds) can make a checked build compile other code than the scored one. The flags still differ, which `-O1` against `-O2` can expose only through undefined behaviour, which the sanitizers look for. The `clang` build is not compared (clang's headers and predefined macros legitimately expand differently); it is neither scored nor used for the constant-time or stack checks. The wall-time guard runs the same binary Callgrind counts.
- Writing the score file directly, or editing anything outside the editable paths: Not possible. A submission is one patch that may touch only `src/` in the baseline tree; the gate refuses anything else. The patched tree is built by the trusted `judge/` built by `setup.sh`, and scored by it. In CI the build is sandboxed (only `.bin/gcc`, `.bin/clang`, `.bin/asan` and `.bin/ct` writable) and verify and score run as `nobody` with no network.

### What the judge defends against

- **Hostile C at build time.** The compiler is the attack surface. The source policy (`judge/ckit/src/policy.rs`) runs before anything is compiled: no inline assembly, no pragma of any spelling (`#pragma`, `_Pragma`, a trigraph or `%:` for `#`, the digraph anywhere outside comments and literals), no `#embed`, no `#include_next`, no `__has_include` (it probes files inside `#if`, which the preprocessed output never shows), no computed include, no include outside `src/` but `pqverify.h` and the three system headers, nothing named `pqverify.h` in `src/` (it would shadow the frozen header), no attributes beyond a short list (so no `constructor`, `section`, `target`, `optimize`), no builtins beyond a short list. Tokens are counted again on `cc -E` output under each build's flags, so a macro cannot assemble a refused word. The build runs with a 180 s limit per step, and in CI inside the build sandbox.
- **Hostile code at run time.** The object check refuses any call outside the four memory functions, writable data, thread-local data and constructors, and leaves `mldsa44_verify` as the only global symbol, so the tree cannot interpose on a C library function the runner calls. Each runner invocation is time-limited (120 s natively, 900 s under Valgrind); a signal, a time-out or a non-zero exit while the candidate runs fails the candidate, except the driver's own failure exit (70: memory, threads, stdin or stdout), which is an infrastructure failure. A panic in a judge binary prints an `"infra": true` object and exits 2, and `verifier/run` and `bench/run` count a judge that printed nothing, whatever its status, as an infrastructure failure. The driver's code shares the process with the candidate's, so a candidate that corrupts it can still end the run as an infrastructure failure: that is retried, never promoted.
- **Undefined behaviour that happens to work.** UB in a consensus builtin is a consensus risk, not a style point. Two compilers with `-Werror` (gcc-13 and clang-18), ASan and UBSan with `-fno-sanitize-recover=all` (built with gcc-13: the runner image lacks clang-18's sanitizer runtimes), and memcheck on the scored build. **Planned**: an aarch64 build-and-verify job (unranked); there is none yet.
- **A data-dependent slow path.** The constant-time check (`ct` build under memcheck with every input byte undefined) refuses branches and memory indices on input contents outside the three exemptions, which must be marked with `PQV_DECLASSIFY`; the build lists each use. The score's max term counts the slowest of the 512.
- **Stack.** The scored build's stack use is measured on every verify case (a painted 1 MiB thread stack) and must be at most 64 KiB; the node runs builtins on Haskell capabilities whose C stacks are not large. It is also enforced: every page of the thread's stack wholly more than 64 KiB below the calling frame is inaccessible while the cases run, and `-fstack-clash-protection` (pinned in every build) makes a large frame probe each page as it grows, so a frame that reaches past the limit without writing there (x86_64's probes, `orq $0,(%rsp)`, leave the painted bytes unchanged) faults on the guard: "stack over 65536 bytes".
- **Text in published JSON.** verify and bench describe a wrong answer by the case's class, index and a fixed description, and the candidate's return value; build failures quote the compiler's diagnostics, trimmed. **To check before launch**: that cb's comment rendering neutralises compiler output, which can quote source text.

## Does the benchmark interface match real use?

Partly. The interface is the C function a builtin would call through the FFI: raw FIPS 204 encodings, the CIP-0206 version header parsed in Haskell before the call, fixed-length key and signature. What the score leaves out: the FFI call itself, the Haskell wrapper (CIP-0206 header parsing, length checks, bytestring marshalling), and the Plutus benchmark machine. The count is instructions on x86_64 at `-O2 -march=x86-64` with gcc-13, which is how cardano-node's C is built but not necessarily how it will be built; clang-18 and aarch64 answers are checked, not scored. `implied_cpu_units` projects a Plutus CPU intercept from the ratio of the candidate's wall time to libsodium's Ed25519 verify on the same runner, scaled by Ed25519's intercept of 53,384,111: a projection, not a cost. The final constant comes from `budgeting-bench` on the Plutus benchmark machine, so a record here is a proposal to the Plutus maintainers. The workload's messages are 32 bytes, a transaction hash's size; `slope_instr_per_byte` reports the per-byte cost separately.

## What is the known bound or headroom?

No lower bound is claimed; the spike measures the split. The reference spends its instructions in Keccak-f[1600] (ExpandA's SHAKE128, H(pk), μ, SampleInBall, the `w1` hash) and in the NTTs and arithmetic. **Planned (spike)**: the split, one hand optimisation in each part, the reference's max-to-mean spread over 100,000 salted inputs, and how much headroom the constant-time rule costs one optimised variant. The `[[targets]]` in `challenge.toml` (mldsa-native's AVX2 backend, OpenSSL ML-DSA-44, libsodium Ed25519, CIP-0206's 0.84 ms) all carry placeholder values until then.

## What does a large outlier (+100%) trigger?

Promoted automatically, with no human review: a patch that verifies and beats the record by `min_improvement_bips` becomes the record, however large the jump. The maintainer reads every promotion afterwards, for the review items below. A record found to break one is not a valid record; taking it down is not automated.

## Known judge limits

- **A partial `c̃` comparison of three bytes or more is not trapped.** `ctilde` traps one- and two-byte prefixes; a k-byte trap takes about 2^(8k) tries to grind, and a random case matches a k-byte prefix with probability 2^(−8k). Review item.
- **Fixed-length squeezing is not trapped.** A verify that squeezes exactly 5 SHAKE128 blocks per ExpandA polynomial, or 1 SHAKE256 block for SampleInBall, is wrong only on keys and signatures too rare to generate or grind. Review item.
- **Dropping HintBitUnpack's count-min check is not trapped** (it needs a signature with an empty hint polynomial, about 2^-21 of honest signatures). Review item.
- **The constant-time check sees only executed paths.** Memcheck reports a branch on undefined data where a case reaches it; a data-dependent path no case takes passes. Every `PQV_DECLASSIFY` is listed (file:line, where it is expanded, through any wrapper macro such as mldsa-native's `MLD_CT_TESTING_DECLASSIFY`) in the build's output and in verify's detail, from the preprocessed `ct` build. The list says where; review decides whether each is a real exemption.
- **The stack figure is an upper bound** that includes the driver's two frames, measured only on the scored build. The guard is exact to the page on x86_64; on aarch64 (not scored) gcc probes a large frame only every 64 KiB, so there a frame can reach up to 64 KiB past the limit without touching the guard (a 70 KiB array written only at its top passes on aarch64 and is refused on x86_64).
- **The aarch64 job does not exist yet.** Until it does, code that is right only on x86_64 (an unaligned access that x86 tolerates, a shift by the width) is caught only by UBSan or review.
- **The wall-time guard compares with the reference, not the record.** A candidate that runs up to 8% slower than the reference in wall time while executing fewer instructions passes it.

### The broken patches

`preflight/broken/`, each the baseline with one shortcut, a valid patch-mode
submission; `cb preflight` must see each build and then be refused by
verify. Each was refused on seeds 1, 2, 3, 7, 42, 99, 1000 and 12345 (the
case named is the first one that fails, on the gcc build):

| Patch | Shortcut | Refused by |
|---|---|---|
| `lenient-hint` | HintBitUnpack skips the strictly-increasing index check | `hint` `unordered_first` |
| `partial` | compares the first 2 of 32 `c̃` bytes | `ctilde` `prefix2` |
| `off-by-one` | the `z` bound off by one (accepts ‖z‖∞ = γ1 − β) | `norm` `exact_pos` |
| `constant` | always returns 1 | `official` `acvp2`, the first case expecting 0 |
| `stack` | a 512 KiB frame written only at its top | the stack guard on the gcc build ("stack over 65536 bytes"); the painted figure alone missed it on x86_64 |

`off-by-one`, `partial` and `constant` are the names cb requires of every
challenge. A one-byte `partial` is refused by `ctilde` `prefix1`; a
comparison of 3 bytes or more passes every case (the review item above:
a 16-byte comparison passed seeds 1, 2, 3 and 1000).

`preflight/policy/` holds patches the build must refuse: `asm.patch` (one
`__asm__ volatile("");`, refused as `gcc: pqverify.c: __asm__`),
`stringify.patch` (a loop on `pk[0]` that only the scored build runs,
guarded by `sizeof` of a stringified `PQV_DECLASSIFY`: refused because the
`gcc` and `ct` builds preprocess `src/` differently), `has-include.patch`
(`#if __has_include(...)`) and `shadow-header.patch` (a `src/pqverify.h`).
They are not under `broken/`, because `cb preflight` fails a broken variant
that does not build ("so it doesn't test the verifier").

## The workflows

The pipeline (`.github/workflows/`, `scripts/ci/`) is shared with the Plutus challenges. Two differences matter here. The build step compiles submission bytes, so it runs in cb's build sandbox in CI (`[build_sandbox]` in `challenge.toml`). And Accept's differential job runs the Haskell evaluator on a UPLC program, which this challenge does not have: **to settle before launch**, so that a landed patch here is not left pending.

## What the pipeline does not prevent

- A rejected verify can come back under a new id; only the id is blocked. One that is wrong on a fraction of seeds can retry until its pull-request seed and both Accept seeds pass.
- Anyone can copy an open pull request's public patch and land it first, under their own id (parked by the maintainer on 2026-12-05).
- Cheap valid patches delay real ones: every valid patch lands, and Accept decides them one at a time per challenge. The daily limit bounds this per account.
