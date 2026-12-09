# plutus-ml-dsa-44 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add `challenges/plutus-ml-dsa-44/` as a draft challenge: verify an ML-DSA-44 (FIPS 204) signature in a Plutus V3 program for the lowest fee, judged by the UPLC kit, ready for Preflight.

**Architecture:** A copy of `challenges/plutus-slh-dsa/` (judge kit, cost model, runners, wrapper, differential) with the SLH-DSA parts swapped for ML-DSA-44: a generator built from the spike's `eval/mldsa` crate, new case classes in `iface.rs`, the spike's plain Aiken baseline as baseline and reference, a Python reference and mutant model, six broken patches, and docs in aiken-lms's agent-first style. Submissions are raw UPLC: `program.flat.hex` is scored, `src/` is kept for review and never built.

**Tech Stack:** Rust (judge, `uplc =1.1.24`, `ml-dsa =0.1.2`, ChaCha20), Aiken v1.1.21 (baseline only), Python 3 stdlib (cross-check), OpenSSL ≥ 3.5 (local cross-check), bash.

**Spec:** GitHub issue Ryun1/improve.blue#44 (`gh issue view 44 --comments`), as amended by the spike: `/Users/ryan/auto-research/plutus-ml-dsa-44-spike/RESULTS-A.md` (generator, references, case feasibility), `RESULTS-B.md` (baseline, cost), `RESULTS-C.md` (arrays). Where the spike and the issue disagree, the decisions below win.

## Decisions (override the issue)

1. **Raw UPLC.** No source rule, no `aiken.pin`, no `verifier/source-check`. `editable = ["program.flat.hex", "src/"]`; `src/` is kept for review, never built (the plutus-slh-dsa rule).
2. **Evaluation cap 100×** one transaction (`EVAL_CAP_FACTOR = 100` in this challenge's `judge/kit/src/costs.rs` only). The baseline needs ≥ 87× (max case 86.5× memory).
3. **Workload 32** valid signatures (`WORKLOAD_CASES = 32`), so 32 mutation twins.
4. **No array builtins.** The kit keeps refusing tags 89–91; the gap is documented in `context.toml` and `THREAT_MODEL.md` with RESULTS-C's numbers (lists with `case` beat `indexArray` by ~25% on an NTT layer).
5. **Classes** (from RESULTS-A, issue's two infeasible shapes dropped): `official` 5, `salted` 16, `length` 3, `edge` 5, `shape` 6, `foreign` 4, `norm` 4, `hint` 6, `ctilde` 2, `mutation` 36 (32 twins + 4 message cases), `trap` 7 = **94** verify cases.
6. **Interface:** raw FIPS 204 encodings, no CIP-0206 envelope; pure mode, empty context, M′ = 0x00‖0x00‖msg.

## Global Constraints

- Work in the worktree `/Users/ryan/auto-research/cardano-pq-mldsa44` on branch `plutus-ml-dsa-44`. Commit per task; never push, open a PR, comment on GitHub or dispatch a workflow.
- Never write `[skip ci]`, `[skip actions]` or any skip marker in a commit message, even quoted.
- `rm` is blocked by a hook outside `/tmp`: use `git rm`, `git mv`, `mv`, or overwrite.
- Pins: Aiken v1.1.21; `uplc =1.1.24`; `ml-dsa =0.1.2`; the cost model files are byte copies of plutus-slh-dsa's.
- `challenge.toml`: `slug = "plutus-ml-dsa-44"`, `family = "resource"`, `direction = "maximise"`, `status = "draft"`, `kit = "uplc"`, `runner = "ubuntu-24.04"`, `mode = "patch"`, `base = "baseline"`, `max_patch_bytes = 262144`, `max_tree_bytes = 1048576`, `expr = "fee_ratio"`, `[inputs] salted = true`.
- Fee per run = 0.0577 × mem + 0.0000721 × cpu + 15 × script bytes (lovelace), the kit's existing formula.
- ML-DSA-44 sizes: pk 1,312 B (`ρ ‖ t1`), sig 2,420 B (`c̃ ‖ z ‖ h`).
- The kit outside `costs.rs` (and tests that pin the factor) stays byte-identical to plutus-slh-dsa's.
- Spike sources to copy from: `/Users/ryan/auto-research/plutus-ml-dsa-44-spike/` (`eval/mldsa/src/{fips.rs,bin/gen.rs,bin/cverify.rs}`, `py/mldsa_ref.py`, `py/acvp.py`, `py/ossl_verify.py`, `refs/`, `mldsa/` baseline modules only, not `*_v1.ak`).

## Review Focus

1. **A candidate that runs to the 100× cap on every case** must finish verify and bench inside the watchdog limits and the workflow timeouts, and be refused as `exceeds` / out-of-budget, not as an infra failure. Test: Task 4 `time_limits` measures `t_cap` with a program that loops to the cap, and asserts `94 × t_cap` < the verify total limit.
2. **Fee sums at the higher cap.** 32 cases at 100× cap must not overflow or misround the ratio (`lib.rs` quotient). Test: Task 4 `judge_bounds` gains a case summing 32 cap-charged runs.
3. **Messages of 0, 1 and 4,096 bytes** (μ spans 1 to 33 Keccak blocks) must verify. Covered by `length`; Task 3 asserts the baseline accepts all three.
4. **A verifier that squeezes a fixed number of SHAKE blocks** (5 per ExpandA polynomial, 1 for SampleInBall) can't be trapped per run. Task 8's `THREAT_MODEL.md` lists it as a review item; Task 5's mutant model includes the switch and records it as not caught.
5. **Run time on a 2-vCPU runner.** If verify + bench exceeds the Submission workflow's 45 min, scoring breaks for everyone. Task 9 measures both phases locally, doubles for the runner, and raises workflow timeouts if the estimate exceeds 60% of a limit.

---

### Task 1: Scaffold from plutus-slh-dsa, cap 100×

**Files:**
- Create: `challenges/plutus-ml-dsa-44/` by copying `challenges/plutus-slh-dsa/` minus `submissions/*.patch`, `results.jsonl`, `baseline/`, `reference/`, `vectors/`, `preflight/broken/*`, `judge/crosscheck/slh_*`, `judge/harness/src/slh.rs`, `judge/harness/tests/slh_*.rs`, `judge/differential/{programs,sample}`.
- Modify: `challenges/plutus-ml-dsa-44/challenge.toml` (Global Constraints values; no `[[targets]]` yet; `min_improvement_bips = 250` placeholder with a comment "set in Task 7"), `judge/kit/src/costs.rs:45` (`EVAL_CAP_FACTOR: i64 = 100`), any kit test that pins 10, `KIT_VERSION` (append "; EVAL_CAP_FACTOR 100 for this challenge").
- Create: `results.jsonl` empty, `submissions/.gitkeep`.

**Interfaces:**
- Produces: a buildable judge workspace at `challenges/plutus-ml-dsa-44/judge` with crate `harness` (still referring to a stub `mldsa` module) and `Costs::eval_cap()` = 100 × tx limits.

- [ ] **Step 1:** Copy the tree with `rsync -a --exclude target --exclude 'submissions/*.patch' …`, then `git rm`-equivalent deletions on the copy for the excluded paths (they're untracked yet, so `mv` them to `/tmp`).
- [ ] **Step 2: Failing test** in `judge/kit/src/costs.rs` tests: `eval_cap_is_100x` asserting `mainnet().eval_cap() == ExUnits { cpu: 1_000_000_000_000, mem: 1_650_000_000 }`. Run `cargo test --release -p uplc-kit eval_cap_is_100x` → FAIL (10×).
- [ ] **Step 3:** Set the factor to 100; update tests that pin the 10× values (grep `EVAL_CAP_FACTOR`, `100_000_000_000`, `165_000_000`).
- [ ] **Step 4:** Stub `harness/src/mldsa.rs` (`pub const PK_LEN: usize = 1312; pub const SIG_LEN: usize = 2420;`) and point `lib.rs`/`iface.rs` at it so the workspace compiles with SLH-specific iface code commented out behind `todo!()` (replaced in Task 3). `cargo test --release -p uplc-kit` → all pass except the ones RESULTS-C says need `differential/` files, which must still pass here because `differential/` is copied.
- [ ] **Step 5: Commit** `plutus-ml-dsa-44: scaffold from plutus-slh-dsa's judge; evaluation cap 100x`.

### Task 2: Generator, vectors and cross-checks

**Files:**
- Create: `judge/harness/src/mldsa.rs` (from the spike's `fips.rs` + `gen.rs`), `judge/harness/tests/mldsa_gen.rs`, `vectors/{official.json,SOURCE.md,extract.py}`, `judge/crosscheck/{mldsa_ref.py,openssl-check.sh}`.
- Modify: `judge/harness/Cargo.toml` (+`ml-dsa = "=0.1.2"`, `hybrid-array` if `verify_mu` needs it; drop `slh-dsa`), `judge/Cargo.lock`.

**Interfaces:**
- Produces (in `mldsa.rs`):
  - `pub const PK_LEN: usize = 1312; pub const SIG_LEN: usize = 2420; pub const OMEGA: usize = 80; pub const GAMMA1: i32 = 1 << 17; pub const BETA: i32 = 78;`
  - `pub mod sig_off { pub const CTILDE: usize = 0; pub const Z: usize = 32; pub const Z_POLY: usize = 576; pub const H: usize = 2336; }` (z: 4 × 576 B; h: 80 + 4 B)
  - `pub struct Key { pub pk: [u8; PK_LEN], .. }` with `generate(&mut ChaCha20Rng) -> Key` (ξ from the stream, `SigningKey::from_seed`), `sign_hedged(&self, msg, rnd: &[u8; 32]) -> Vec<u8>`, `sign(&self, msg)` (deterministic), `sign_ctx(&self, msg, ctx)`, `sign_prehash_sha512(&self, msg)`, `sign_internal(&self, m_prime: &[&[u8]])`.
  - Patched signers on `fips.rs`: `sign_no_norm_check(&self, msg, rng) -> Vec<u8>` (z-bound rejection removed), `search_edge(&self, kind: EdgeKind, rng) -> (Vec<u8>, Vec<u8>)` returning (msg, sig), `EdgeKind::{ZMax, ZMin, HintHeaviest, HintLightest, DecomposeWrap}`.
  - `maul_hint(sig: &[u8], kind: HintMaul) -> Vec<u8>`, `HintMaul::{UnorderedA, UnorderedB, Repeat, TailA, TailB, CountAboveOmega}`.
  - `grind_ctilde_prefix(key, prefix_bytes: usize, rng) -> (Vec<u8>, Vec<u8>)`.
  - `pub fn verify(pk, msg, sig) -> bool` (crate) and `pub fn verify_fips(pk, msg, sig) -> bool` (`fips.rs`).
  - `pub fn vectors() -> Vec<Vector>` (the 5 official cases, from `vectors/official.json` via `include_str!`).

- [ ] **Step 1: Failing tests** in `mldsa_gen.rs`:
  - `keygen_and_signing_match_the_crate`: for seeds 1..=8, `fips.rs` keygen and hedged signing are byte-identical to the crate.
  - `deterministic`: `Key::generate` + `sign_hedged` from seed 7 twice give identical bytes.
  - `official_vectors`: 5 cases, expectations [False, False, True, False, False] in RESULTS-A's order (ACVP tcId 2, 6; CIP-0206 v0, v1, v2), and both verifiers agree.
  - `patched_signers_hit_their_shapes`: each `EdgeKind` result satisfies its predicate (e.g. ZMax has a coefficient == γ1−β−1) and verifies; `sign_no_norm_check` output has ‖z‖∞ ≥ γ1−β and is rejected by both verifiers.
  - `hint_mauls_are_lax_only`: each maul is rejected by both strict verifiers and accepted by `mldsa_ref.py --lax hint` (run via `std::process::Command("python3", ["-I", …])`).
  - `ctilde_prefix`: the 2-byte grind's c̃′ matches c̃ in exactly 2 leading bytes and the signature is rejected.
  Run `cargo test --release -p harness --test mldsa_gen` → FAIL (not implemented).
- [ ] **Step 2:** Port the spike code into `mldsa.rs` (keep `fips.rs` as `mldsa/fips.rs` submodule if cleaner). Vectors: copy `refs/` sources and provenance into `vectors/SOURCE.md` (ACVP-Server c719d09, CIPs PR #1300 head 5e7cbd7 / merge 09adeff, sha256s); `extract.py` regenerates `official.json` byte-identically.
- [ ] **Step 3:** `judge/crosscheck/mldsa_ref.py` from the spike's (with `--check <cases.jsonl>`, `--lax hint,norm,prefix1,prefix2`, `--acvp`); `openssl-check.sh` modelled on `slh`'s.
- [ ] **Step 4:** Run `cargo test --release -p harness --test mldsa_gen` → PASS; `python3 -I judge/crosscheck/mldsa_ref.py --acvp ../../plutus-ml-dsa-44-spike/refs/…` → 60/60; `judge/crosscheck/openssl-check.sh` → all accepted/rejected/identical.
- [ ] **Step 5: Commit** `plutus-ml-dsa-44: ML-DSA-44 generator over ml-dsa 0.1.2 and a FIPS 204 signer, official vectors, Python and OpenSSL cross-checks`.

### Task 3: Baseline, reference, interface and classes

**Files:**
- Create: `baseline/src/{aiken.toml,README.md,lib/keccak.ak,lib/ntt.ak,lib/encode.ak,lib/mldsa.ak,lib/mldsa_tests.ak}` (spike `mldsa/`, baseline modules only), `baseline/program.flat.hex`, `reference/program.flat.hex` (identical bytes), `judge/harness/tests/mldsa_iface.rs`.
- Modify: `judge/harness/src/iface.rs`, `judge/harness/src/bin/cases.rs`, `scripts/dev/build-program.sh` (comment example only, if the slug list is documented there).

**Interfaces:**
- Consumes: Task 2's `mldsa` API.
- Produces (in `iface.rs`): `CONTRACT: &str`; `CLASSES: [(&str, usize); 11]` = Decision 5's counts in that order; `WORKLOAD_CASES = 32`; `struct MlDsaCase { class, what, pk, msg, sig, expect }` with `to_case()`; `verify_mldsa_cases(seed) -> Vec<MlDsaCase>`; `workload_mldsa_cases(seed)`; `verify_cases(seed) -> Vec<Case>`; `workload(seed) -> Vec<Case>`; `TIME_LIMITS` (placeholder copied from SLH; set in Task 4).
- Baseline export: `aiken export --module mldsa --name mldsa_verify --trace-level silent`; build with `scripts/dev/build-program.sh challenges/plutus-ml-dsa-44/baseline/src <out> plutus-ml-dsa-44 mldsa mldsa_verify`.

- [ ] **Step 1: Failing tests** in `mldsa_iface.rs`:
  - `class_counts`: per class, `verify_mldsa_cases(s)` for s in 1..=3 has exactly Decision 5's counts, total 94.
  - `every_expectation_agrees`: for seeds 1..=3, every case's `expect` equals `mldsa::verify` and `verify_fips` (shape cases: both False) and `mldsa_ref.py --check` (one subprocess per seed over a JSONL file).
  - `workload_is_32_valid_mixed_lengths`: 32 cases, all valid, even i 32-byte messages, odd i 0..=1024.
  - `seed_determinism`: two calls equal; seeds 1 and 2 differ.
  - `baseline_passes_verify` (`#[ignore]`, slow): the baseline program returns the expected value on every case of seed 1, including `length`'s 0, 1 and 4,096-byte messages (Review Focus 3).
  Run → FAIL.
- [ ] **Step 2:** Write `iface.rs` classes from the issue's table as amended in RESULTS-A (edge without "all hints in last polynomial"; hint without "decreasing count"; mutation = 32 twins covering c̃, each z polynomial, each hint polynomial's indices and count byte in turn, then random regions, plus message flips first/random/last byte and the 4,096-byte message with a zero byte appended; trap = ρ first/last/random byte, one t1 byte per polynomial). One ChaCha20 stream per seed drawn in a fixed documented order, plus the workload's own stream for twins, as SLH does.
- [ ] **Step 3:** Copy the baseline; `aiken check` in `baseline/src` passes (89 tests in the spike minus the 5 v1 tests = 84). Build `program.flat.hex` twice → identical; copy to `reference/`. Record its sha256 and size (spike: 9,824 B) in `baseline/src/README.md`.
- [ ] **Step 4:** `cargo test --release -p harness --test mldsa_iface` → PASS; `cargo test --release -p harness --test mldsa_iface -- --ignored` → PASS.
- [ ] **Step 5: Commit** `plutus-ml-dsa-44: the spike's FIPS 204 Aiken baseline as baseline and reference; eleven verify classes; 32-case workload`.

### Task 4: Time limits, cap bounds and the wrapper

**Files:**
- Modify: `iface.rs` (`TIME_LIMITS`, `WRAPPER_CASES`, `lock_spends`, `wrapper_cases`), `judge/harness/tests/{time_limits.rs,judge_bounds.rs}`.
- Create: `judge/harness/tests/mldsa_wrapper.rs`. Keep `judge/wrapper/wrapper.{uplc,flat.hex}` unchanged (datum `B pk`, redeemer `B sig`, message = blake2b_256 of `serialiseData(List [ownRef, List outputs])`); pk 1,312 B fits a datum.

**Interfaces:**
- Consumes: Task 3's `verify_cases`, `workload`, baseline.
- Produces: `TIME_LIMITS` such that verify total ≥ 2.5 × (94 × t_cap) and each bench phase ≥ 2.5 × (32 × t_cap), where t_cap is measured on this laptop.

- [ ] **Step 1:** Run the `time_limits` measurement (`cargo test --release -p harness --test time_limits -- --ignored --nocapture`) with the baseline and with a loop-to-cap program; record t (valid case) and t_cap.
- [ ] **Step 2: Failing tests:** `time_limits` asserts `94 * t_cap * 2.5 <= TIME_LIMITS.for_cases(94).total` and per-case limit ≥ 3 × t_cap; `judge_bounds::fee_sum_of_32_cap_runs` asserts the ratio of 32 cap-charged runs over 32 cap-charged runs is exactly 1 and the sum is computed without overflow (Review Focus 2); `mldsa_wrapper::baseline_in_wrapper` asserts all `wrapper_cases(1)` accept and pins mean `fidelity_wrapper_fee`. Run → FAIL.
- [ ] **Step 3:** Set `TIME_LIMITS` from the measurement (comment the numbers, as SLH's does); adapt `lock_spends` to ML-DSA keys; pin the measured wrapper numbers.
- [ ] **Step 4:** Run the three tests → PASS. Run `CB_SEED=1 ./verifier/run` and `CB_SEED=1000 ./bench/run` after `./setup.sh` from the challenge dir; record wall times (expect ~7 min and ~5 min on this laptop).
- [ ] **Step 5: Commit** `plutus-ml-dsa-44: time limits for a 100x cap, stateless-lock wrapper, measured run times`.

### Task 5: Mutant model and broken patches

**Files:**
- Create: `judge/crosscheck/mldsa_mutants.py`, `judge/harness/tests/{mldsa_mutants.rs,mldsa_broken.rs}`, `preflight/broken/{no-norm-check,lax-hint,ctilde-prefix2,tr-of-rho,msg-prefix32,constant}.patch`.

**Interfaces:**
- Consumes: Task 3's cases; baseline source.
- Produces: each broken patch applies to `baseline/` and changes `program.flat.hex` (and `src/`); `mldsa_broken.rs` pins the class and index where each is first refused on seed 1.

- [ ] **Step 1:** `mldsa_mutants.py`: a second FIPS 204 verifier, stdlib only, sharing no code with `mldsa_ref.py`, with switches for cheaper wrong verifiers: skip norm; lax hint (each sub-check separately); c̃ prefix 1/2/3/4 bytes; tr over ρ only; μ over the first 32 message bytes; ignore context bytes; fixed 5-block ExpandA; fixed 1-block SampleInBall; skip w1 rounding wrap; `skip_if_*` early-True on a cheap byte test. `--workload FILE` reports which workload cases each skip answers without verifying.
- [ ] **Step 2: Failing test** `mldsa_mutants.rs`: on seeds 1..=8 the unmutated model passes every case; every switch except the documented not-caught list (prefix ≥ 3 bytes, fixed-block squeezes) fails some case on every seed. Run → FAIL until the model exists, then PASS.
- [ ] **Step 3:** Build each broken variant in Aiken (copy of baseline with one shortcut, per the issue's list), export, and write the patch as a diff of `program.flat.hex` and `src/` against `baseline/`. **Failing test** `mldsa_broken.rs`: each patch applies and verify refuses it at the pinned class (`no-norm-check` → `norm`, `lax-hint` → `hint`, `ctilde-prefix2` → `ctilde`, `tr-of-rho` → `salted.0`, `msg-prefix32` → `length` or `salted` odd, `constant` → first False case).
- [ ] **Step 4:** Run both tests → PASS (`--ignored` if slow, then run them ignored).
- [ ] **Step 5: Commit** `plutus-ml-dsa-44: mutant model; six broken patches, each refused where the classes say`.

### Task 6: Differential programs and cases

**Files:**
- Create: `judge/differential/{programs,sample}/` for this challenge (regenerate as plutus-slh-dsa did: see its `differential/` README or `run-ci.sh` for which files are challenge-owned), keep `divergence/`, `probes/`, `uplc.pin`, `fetch-uplc.sh`, `report.pl`, `run-ci.sh` byte-identical.
- Modify: `judge/harness/tests/differential_files.rs` expectations.

- [ ] **Step 1:** Read `run-ci.sh` and `differential_files.rs` to list challenge-owned files; regenerate them from the baseline and seed-1 cases.
- [ ] **Step 2:** `cargo test --release -p harness --test differential_files` → PASS; `judge/differential/run-ci.sh --dry-run` (or the kit's `run_ci_dry_run` test) → PASS. Do not download or run Haskell `uplc`.
- [ ] **Step 3: Commit** `plutus-ml-dsa-44: differential programs and cases are the challenge's`.

### Task 7: Noise threshold and targets

**Files:**
- Modify: `challenge.toml` (`min_improvement_bips`, three `[[targets]]`). The cheap variant stays in the spike (`out/v1.flat.hex`); only its numbers enter the repo.

- [ ] **Step 1:** Using the judge's `bench` with `candidate = spike out/v1.flat.hex`, score seeds 1000–1009 (32 cases each). Record min/max/mean/sd of fee_ratio. Set `min_improvement_bips` to the smallest multiple of 50 ≥ 5 × the range in bips, never below 250; comment the measurement in `challenge.toml` as SLH does.
- [ ] **Step 2:** Compute the targets with the reference's mean fee on the seed-1000 workload (exact, from bench output) and write them as SLH's three entries:
  - `fits-one-tx` (derived, comparable): ref_fee / (1,673,050 + 15 × 9,824).
  - `keccak-floor` (composite, different): 100.8 permutations × the judge-model cost of the spike's best permutation (re-measure the issue comment's `rows` variant under `eval` if available, else the baseline's 1.068e9 cpu / 3.00e6 mem, and say which in `source`).
  - `cip-0206-builtin` (composite, different): 840,000,000 steps × 0.0000721 = 60,564 lovelace, no memory or bytes; note the one-step-per-picosecond caveat verbatim from SLH's.
- [ ] **Step 3:** `cb preflight plutus-ml-dsa-44` (after `source .cb/env`) parses the toml; fix any field it refuses.
- [ ] **Step 4: Commit** `plutus-ml-dsa-44: noise threshold from ten seeds; three targets`.

### Task 8: Challenge docs and context

**Files:**
- Create: `challenges/plutus-ml-dsa-44/{README.md,PROMPT.md,SUBMITTING.md,RULES.md,SCORING.md,SAFETY.md,THREAT_MODEL.md,context.toml}`.

**Interfaces:**
- Consumes: `iface::CONTRACT` (quote verbatim), class table, targets, time and cost numbers from Tasks 3–7.

- [ ] **Step 1:** Model the structure on aiken-lms's agent-first docs (`join.sh`, `cb score`, `cb submit`, `RULES.md`, `SCORING.md`, `SAFETY.md`), with plutus-slh-dsa's content for the UPLC interface. RULES.md states the raw-UPLC rule in place of aiken-lms's source rule: "The scored file is `program.flat.hex`. It may be hand-written UPLC; `src/` is kept for review and never built."
- [ ] **Step 2:** `context.toml`: every field of plutus-slh-dsa's, rewritten. `cautions` must include: no array builtins (judge refuses tags 89–91; RESULTS-C's numbers); the 100× evaluation cap and why; key and signature size fees (sig 2,420 B ≈ 0.11 ₳, pk 1,312 B ≈ 0.06 ₳ at 44 lovelace/B), never ranked; the fixed-squeeze and ≥3-byte c̃ prefix review items. `sources`: FIPS 204, CIP-0206, CIPs PR #1341, CPS-0027, CPS-0030, ACVP, RustCrypto ml-dsa, EIP-8355, ZKNOX.
- [ ] **Step 3:** `THREAT_MODEL.md` from the issue's threat-model notes, updated with RESULTS-A (dropped classes and why) and the mutant model's not-caught list.
- [ ] **Step 4:** `scripts/test/docs.test.sh` → PASS (it reads every challenge).
- [ ] **Step 5: Commit** `plutus-ml-dsa-44: challenge docs, threat model and context`.

### Task 9: Repository wiring and full checks

**Files:**
- Modify: `README.md` (challenge table row and section), `MAINTAINING.md` ("More than one challenge": three challenges; Accept order), `SECURITY.md`, `site.toml` (`[[upcoming]]` entry for the slug, removed at open), `scripts/test/ci-scripts.test.sh`, `scripts/dev/{hostile.sh,hostile-cases.tsv,web-fixture.sh}` and `web/test/config.test.ts` where they enumerate challenges, `.github/workflows/*.yml` timeouts only if Step 2 requires.

- [ ] **Step 1:** `git grep -n plutus-slh-dsa -- ':!challenges' ':!docs/superpowers'` and add plutus-ml-dsa-44 wherever the list is of all challenges.
- [ ] **Step 2:** From Task 4's laptop times, estimate a runner as 2×. If verify + bench > 0.6 × the Submission (45 min) or Accept (45/75 min) job limits, or CI's challenges job (90 min) would exceed 0.6 × its limit with the new judge's tests and preflight, raise those `timeout-minutes` and say so in MAINTAINING.md (Review Focus 5).
- [ ] **Step 3:** Run `scripts/ci/check-challenges.sh --skip-preflight aiken-lms` → PASS; `cb preflight plutus-ml-dsa-44` → every check passes, not blocked; `scripts/test/lint.sh`, `scripts/test/ci-scripts.test.sh`, `scripts/test/workflows.test.sh`, and the web tests (`cd web && npm test`) → PASS.
- [ ] **Step 4: Commit** `docs: plutus-ml-dsa-44 in the README, SECURITY, MAINTAINING and site; CI wiring`.

### After the tasks (maintainer, not agents)

Whole-branch review; then ask Ryan before: pushing and opening the draft PR, commenting the spike results on #44, dispatching Preflight, recording the baseline, and opening the challenge (MAINTAINING.md "Launching a challenge").
