# aiken-lms

Make verifying an LMS signature (RFC 8554, hash-based and post-quantum) in
a Plutus V3 script cost less in mainnet fees. A submission is a Plutus V3
program, flat-encoded, as hex text in `program.flat.hex`. The judge checks
that it is a program a Cardano node at protocol version 11 would accept,
runs it on Data arguments, checks every result and prices each run as
mainnet would. The judge was made from the UPLC kit of `cb`; the file
`KIT_VERSION` names the kit version.

This README is for anyone who wants to know exactly what is judged and how:
participants, their coding agents and reviewers. To take part, follow
`SUBMITTING.md`; a coding agent is handed `PROMPT.md`. The section
"aiken-lms" below is the challenge; the sections after it are the kit's own
description of the judge, written for a challenge maker and the same in
every challenge made from the kit.

This copy is the aiken-lms challenge: the program verifies one LMS (RFC
8554) signature, and the score is how cheaply it does so. Unlike the kit,
aiken-lms judges source as well as the program: `program.flat.hex` must be
exactly what the submission's Aiken source in `src/` builds to with the
pinned Aiken v1.1.21 (`aiken.pin`, `verifier/source-check`; "Source
check" below), so hand-written UPLC is refused. The section
"aiken-lms" below describes the interface, the cases, the baseline and its
costs; the paragraphs of the kit's that described its toy now describe
aiken-lms.

## aiken-lms

This section is the challenge itself; the rest of this file is the UPLC
kit's description of the judge, which is the same in every challenge.

### The interface

A submission is `λpk. λmsg. λsig. i`: a Plutus V3 program applied to three
Data bytestrings, `B pk`, `B msg` and `B sig`, that returns an integer
constant (not Data). The contract:

- A valid RFC 8554 HSS signature of `msg` under `pk` with L = 1,
  `LMS_SHA256_M32_H10` (typecode 6) and `LMOTS_SHA256_N32_W4` (typecode 3),
  so a 60-byte key and a 2,512-byte signature: the program returns its leaf
  index q (0 to 1023, the same as its LMS index at L = 1).
- An input that is not a valid RFC 8554 signature of the message under the
  key (a changed byte, a wrong length, a typecode or level count that does
  not match the bytes that follow, in the key, the signature or both): the
  program returns −1. An evaluation error is accepted in place of −1 only
  in the `shape` class (a key or a signature of the wrong length). A key or
  signature of the right length whose typecode names a parameter set with
  other lengths still needs −1, not an error.
- A signature that is genuinely valid under another RFC 8554 parameter set
  (another L, H or W) is outside the contract: no case tests one, and either
  answer is accepted.

The judge states it in one line (`iface::CONTRACT`, which `judge/bin/cases`
prints when given an unknown class): `a valid HSS L=1 LMS_SHA256_M32_H10 LMOTS_SHA256_N32_W4
signature returns q; anything that is not a valid RFC 8554 signature of the
message under the key returns -1 (an evaluation error only in shape); a
signature valid under another RFC 8554 parameter set is outside the
contract, untested, either answer accepted (the RFC 8554 Appendix F vectors
are self-tests of the judge, not verify cases)`.

### The cases

`judge/harness/src/iface.rs` builds every case from `CB_SEED` with one
ChaCha20 stream (and a second, separate one for five `range` cases) and a fresh HSS key (keys and signatures by `hbs-lms`,
`judge/harness/src/lms.rs`). Verify runs 217 cases in these classes,
in this order:

| Class | Cases | Expect | What |
|---|---|---|---|
| `salted` | 16 | q | valid signatures at random leaves (not 0, 1, 1022 or 1023), each on its own message |
| `index` | 7 | q | valid signatures at leaves 0, 1, 1022, 1023 and one more random leaf, then one on an empty message and one on a 4,096-byte message |
| `header` | 21 | −1 | each of the 3 high bytes of the 7 four-byte header fields (signature: Nspk, q, LM-OTS type, LMS type; key: L, LMS type, LM-OTS type) made non-zero |
| `range` | 30 | −1 | q = 1024 and 2^32 − 1; another defined typecode (W8 and H15 in the signature, W8 and H5 in the key) and the unassigned 0xFF for each of the four typecodes; L = 2; Nspk = 1; then eighteen that change the key and the signature together, consistently (both LM-OTS types W8; both LMS types H5; both 7; key L = 2 with signature Nspk = 1; and fourteen more, see `iface::range_cases`), so that the typecodes agree but do not match the bytes that follow |
| `shape` | 8 | −1 or an evaluation error | a signature truncated, extended or empty; a key truncated, extended (by a zero or another byte), empty or only its first 4 bytes |
| `mutation` | 87 | −1 | one bit flipped in each region of a valid case: every header field, C, each of the 67 chain values, each of the 10 path nodes, the message, and the key's L, typecodes and identifier I |
| `trap` | 48 | −1 | one byte of the key's root (32) or identifier (16) changed |

The workload `bench` scores is 64 valid signatures at random leaves of
another key drawn from the seed, on random messages; every one expects its
leaf index. `judge/bin/cases --seed N --set verify` (or `--set workload`, and `--raw`
for the byte strings alone) prints either set as a cases file for
`uplc-judge eval` and `differential`, each case's arguments the key, the
message and the signature as hex bytes (ids `<class>.<i>`; verify and bench
name the same case `<class>[<i>]`).
Every expectation is checked against an independent Python reference
(`judge/crosscheck/lms_ref.py`). Two kinds of evidence show that the classes
catch lazy verifiers: the six wrong programs in `preflight/broken/`, real
programs run through the real judge, must each fail verify
(`judge/harness/tests/lms_broken.rs`, and `cb preflight`); and of the 38
verifiers modelled in Python (`judge/crosscheck/lms_mutants.py`, test
`every_shortcut_fails_a_case_on_every_seed`), the 37 wrong ones must each
fail a case on every seed from 1 to 8 (one, `truncated_path`, is not
wrong: it returns −1 exactly where the contract does).

The RFC 8554 Appendix F vectors (`vectors/`) are L = 2 and use H5 and W8,
so they are outside the contract and are not verify cases: they check the
judge's own LMS code, and a harness test pins that the reference, a
general HSS verifier, returns 170 and 100 on them at this cost. That is a
fact about the reference, not a requirement: a submission need only meet
the L = 1 contract above.

| Vector | Result | cpu | mem |
|---|---|---|---|
| TC1 (L=2) | 170 | 35,688,156,628 | 43,590,653 |
| TC2 (L=2) | 100 | 21,818,066,178 | 28,901,710 |

Both cost more than one transaction allows (10,000,000,000 cpu) and stay
under the evaluation cap.

### Scoring

`fee_ratio` is the reference's total fee over the workload divided by the
candidate's (see "Scoring" below): per run, the execution fee plus 15
lovelace per byte of the program wrapped once as a CBOR bytestring. The
reference is the baseline. A submission must beat the record by at least
1% (`min_improvement_bips = 100`). `fits_tx` is reported, never ranked.

### Fidelity

`bench` also reports what a submission costs inside one realistic spending
validator: `fidelity_wrapper_fee` (and its execution part,
`fidelity_wrapper_exec_fee`), in lovelace. It is reported on the site and
**never ranked**: `fee_ratio` alone decides the score, and a candidate that
fails inside the wrapper still scores (the metric is then `null` with
`fidelity_wrapper_error`, for example `case 0: expected unit, got …`). The
one exception is the judge's memory cap (`memory-limit`) or its death
(`judge-died`) during the wrapper's runs: either rejects the submission, as
in any other phase (see "The wrapper" below).

The wrapper (`judge/wrapper/wrapper.uplc`, 210 bytes of flat) is a
*stateful lock*: a Plutus V3 spending validator `λf. λctx. …` that the
judge applies to the candidate as `f`. The locked output's inline datum is
`Constr 0 [B pk, I next_index]`; the redeemer is `B sig`. It:

1. reads `ctx = Constr 0 [txInfo, redeemer, scriptInfo]` with `scriptInfo =
   Constr 1 [ownRef, Constr 0 [datum]]` and `datum = Constr 0 [B pk, I
   next_index]`; it refuses any purpose other than spending (a `scriptInfo`
   tag other than 1) and a spend without a datum. It reads fields 0 and 1
   of the datum only: the datum's constructor tag is not checked and extra
   fields are ignored (no security effect: step 6 requires the continuing
   output to carry the normal form);
2. takes `outputs`, field 2 of `txInfo`;
3. computes `msg = blake2b_256(serialiseData(listData [ownRef, listData
   outputs]))`;
4. calls the candidate: `i = f pk (bData msg) redeemer`;
5. fails unless `i ≥ next_index` and `i ≥ 0`: a verifier's −1 means "not
   a valid signature" and never unlocks, whatever the datum says;
6. fails unless the first output's datum is the inline datum `Constr 0
   [B pk, I (i + 1)]` (compared with `equalsData`);
7. returns `unit`. Anything else (a missing field, the wrong kind of Data,
   an error in the candidate) is an error.

So a spend is accepted only with a valid signature over the outputs and
the spent input's reference, at a leaf no earlier than the lock's counter
(and never on a verifier's −1),
and only if the lock is carried on with the counter past that leaf: a
leaf cannot unlock this UTxO's chain twice. The counter is per UTxO, not
per key: several UTxOs locked under one key each accept the same leaf once
(each with its own `ownRef`, so the one-time key signs two messages, after
which anyone can forge at that leaf against any other UTxO whose counter
is at most that leaf), and one transaction can spend two of them with one
leaf and one continuing output. Keep one UTxO per key, or bind the lock
with a thread token.

The cases are `iface::wrapper_cases(seed)` (seed from `CB_SEED`, salted
with `0x5752_4150`, a fresh key): four spends, each with one input (the
lock, 5 ada), a continuing output (the lock, 5 ada, the new datum) and a
payment of 1 ada to a key, a fee of 300,000 and no signatories. Case k
signs at leaf `q = leaves[k]` with the lock's `next_index = q − k` (case 0
at exactly `next_index`). `judge/bin/wrapper-cases --seed <n>` prints them.
`harness/tests/lms_wrapper.rs` checks that the baseline inside the wrapper
accepts every case and that the wrapper refuses a spend whose counter is
past the leaf, whose new datum is wrong, whose outputs changed after
signing, whose signature is at another leaf, whose `ownRef` changed after
signing, or on which the verifier answers −1 under a negative counter; and
a context whose purpose is not spending, or that spends without a datum.

Measured with the baseline (= the reference), on `wrapper_cases(1)` (pinned
in `lms_wrapper.rs`):

| | cpu (mean) | mem (mean) | fee (lovelace, mean) |
|---|---|---|---|
| The bare call, `f pk (B msg) (B sig)` | 3,378,605,377 | 6,431,834.5 | 642,539.30 (614,714.30 execution + 27,825 script) |
| Inside the wrapper | 3,422,498,095 | 6,457,200.5 | 650,347.58 (619,342.58 execution + 31,005 scripts) |
| The wrapper's overhead | +43,892,718 (1.30%) | +25,366 (0.39%) | +7,808.28 (1.22%): +4,628.28 execution, +3,180 for its 210 bytes |

The overhead is the same 43,892,718 cpu and 25,366 mem on every case (the
contexts have the same shape). On seed 1000, the reference's
`fidelity_wrapper_fee` is 646,205.04 lovelace (execution 615,200.04).

What the wrapper is **not**:

- It is one example validator, written by hand for this measurement, not
  an audited contract or a recommended design. Do not deploy it.
- It checks only what the seven steps say. It does not check the
  continuing output's address or value, that the transaction spends one
  lock, or anything about the other inputs or the validity range. (A lock
  created with a negative counter is spendable from leaf 0, but never on a
  verifier's −1.)
- Its counter is per UTxO. Nothing ties together the UTxOs at the lock's
  address under one key: each accepts the same leaf once, and one
  transaction can spend two of them with one leaf and a single continuing
  output (double satisfaction; the continuing output's value is not
  checked). No third party can move funds, since every signature commits to
  `ownRef` and all the outputs. Keep one UTxO per key, or bind the lock with
  a thread token.
- `LMS_SHA256_M32_H10` has 1,024 leaves (0 to 1023): a lock whose counter
  reaches 1,024 can never be spent again, so only the minimum ada belongs
  in the last continuing output.
- Its contexts are mocks built by the judge (see "The wrapper" below): the
  transaction ids, hashes and amounts are drawn from the seed, and the
  fee measured is the script part only, not a transaction's size-based fee.
- Its fee is not ranked, and a cheaper wrapped run does not improve a
  submission's standing.

### The baseline

`baseline/program.flat.hex` is a plain transcription of RFC 8554's
algorithms in Aiken (`baseline/src/lib/lms.ak`), 1,852 bytes of flat
(1,855 charged). On the workload of seed 1000, as
`judge/harness/tests/lms_iface.rs` asserts:

| | cpu | mem |
|---|---|---|
| mean per signature | 3,383,128,596 | 6,436,213 |
| worst signature | 3,878,718,848 | 6,993,123 |

That is a fee of 643,118 lovelace per run: 615,293 to execute and 27,825
for the script's bytes. The worst signature fits one transaction at 38.8%
of its steps (10,000,000,000) and 42.4% of its memory (16,500,000, the
pinned `maxTxExecutionUnits`). The hashing itself, about 515 SHA-256 calls
per signature, is estimated at about 0.25e9 cpu
(Ryun1/auto-research-challenge-builder#122), so most of the baseline's
cost is the work around the hashes. As an illustration of how the score
moves, not a target: building the `I ‖ u32str(q)` prefix once, and
`I ‖ q ‖ u16str(i)` once per chain, gives `fee_ratio` ≈ 1.121
(`exec_fee_ratio` ≈ 1.127) against the baseline. The bar is the current
record, which is far above that: it is the last `promoted` line of
`results.jsonl` and is shown on the site (`SUBMITTING.md`, "What you must
beat, and what you can build on").

### `sliceByteString` and the judge's guard

An LMS verifier slices its inputs constantly. The judge is the `uplc`
crate 1.1.24 plus guards: when a run returns a value and the program holds
`sliceByteString`, the judge runs it again in a guarded twin, and if any
slice there has a start or a length outside [−2^63, 2^63 − 1] the case's
outcome is the error `node-rejects` (the node would fail the call), which
never passes a case. For a participant this changes nothing unless the
program passes such out-of-range slice arguments. A program that contains
the builtin is evaluated twice, inside the same time limits.

### Source check

A submission is Aiken source plus the program it builds to. `setup.sh`
installs the Aiken compiler `aiken.pin` names (v1.1.21: the release asset
for the OS and machine, checked against its sha256, or elsewhere an `aiken`
on PATH whose `--version` is exactly `aiken v1.1.21+42babe5`) as
`judge/bin/aiken`. Before any case runs, `verifier/run` runs
`verifier/source-check`, which fails the candidate (exit 1) when:

- `source-missing`: there is no `candidate/src/aiken.toml` (or no
  `candidate/program.flat.hex`);
- `source-dependencies`: `src/aiken.toml` declares dependencies, or the
  build fetched a package anyway (a directory in its `build/packages/`): the
  build is meant to be offline, and in CI it runs as `nobody` with no
  network;
- `source-build-failed`: `aiken export --module lms --name hss_verify
  --trace-level silent`, run on a copy of `src/` without `build/` in an
  empty environment (its address space capped at 4 GiB on Linux), fails
  or runs past 300 s, or `uplc-judge import`
  refuses its output (Aiken prints its diagnostics only to a terminal:
  run `aiken check` in `src/` to see them);
- `source-mismatch`: the built program's hex is not `program.flat.hex`'s,
  both taken without whitespace and in lower case.

The entry point is therefore always `lms.hss_verify`, written in Aiken. The
check takes a few seconds. Its 300 s limit is its own: it runs before, and
does not count toward, the judge's verify time limit (only `cb`'s one-hour
cap on the whole verify command covers both).

### Rebuilding the baseline

With the judge set up (`./setup.sh` here, which also installs the pinned
Aiken), from the repository root:

```sh
scripts/dev/build-program.sh challenges/aiken-lms/baseline/src out.hex
```

`out.hex` is byte-identical to `baseline/program.flat.hex` (sha256 of the
flat bytes `631cbb95d7c36e95dbb86f6f70781db1e6f511043cd7286dfdd99124f5e02192`);
`baseline/src/README.md` has the details. A participant rebuilds their own
`program.flat.hex` the same way, from `work/aiken-lms/src`.

### What never changes

`judge/kit/` (`uplc-kit`, the generic judge and `uplc-judge`) and the
generic harness (`harness/src/lib.rs`, `src/bin/verify.rs`,
`src/bin/bench.rs`, `src/bin/wrapper-cases.rs`) are the kit's, the same in every challenge. The
reference, the cost model and the cases are the maintainer's. A submission
changes only `program.flat.hex` and `src/`.

No file describes the kit's toy any more. The Haskell differential's fixed
inputs are aiken-lms's own: `judge/differential/programs/` holds the
baseline and the six broken programs of `preflight/broken/`,
`toy-cases.json` (the kit's file name) five verify cases of seed 1,
`sample/` the baseline applied to two of them, and `run-ci.sh` the judge's
results for those two; `judge/harness/tests/differential_files.rs` pins all
of it. No file carries the kit's toy marker (KIT-TOY in square brackets),
which `cb preflight` (from `cb` 0.2.0) reports as a placeholder.

## Layout

| Path | What it is | Who edits it |
|---|---|---|
| `challenge.toml` | Patch mode, `family = "resource"`, `kit = "uplc"`, objective `fee_ratio` (maximise), `min_improvement_bips = 100` | the maker (slug, status) |
| `README.md` | This file | the maker |
| `SUBMITTING.md` | How to submit (patch mode) | the maker: rewrite the marked paragraphs |
| `PROMPT.md` | The prompt a participant's coding agent is given | the maker: rewrite the marked paragraphs |
| `THREAT_MODEL.md` | Answers `cb`'s threat-model questions; preflight checks every one is answered | the maker: rewrite the marked paragraphs |
| `context.toml` | Why the challenge matters, for the public site | the maker: rewrite all of it |
| `.gitignore` | `judge/bin/`, `judge/target/`, `__pycache__/` | nobody |
| `setup.sh` | Builds `judge/` once per source hash into a cache and copies `uplc-judge`, `verify`, `bench`, `wrapper-cases` and `cases` into `judge/bin/`; aiken-lms: also installs the pinned Aiken as `judge/bin/aiken` | nobody |
| `aiken.pin` | aiken-lms only: the Aiken version every `src/` is built with, and the sha256 of each release asset | the maker: to re-pin Aiken, then rebuild the baseline and the broken patches |
| `verifier/run` | `cb`'s verify command: runs `verifier/source-check` (aiken-lms only), then `judge/bin/verify` | nobody |
| `verifier/source-check` | aiken-lms only: fails the candidate unless `program.flat.hex` is what `src/` builds to (see "Source check") | the maker |
| `bench/run` | `cb`'s score command: runs `judge/bin/bench` | nobody |
| `baseline/program.flat.hex` | The tree every patch applies to: the program participants start from | the maker |
| `baseline/src/` | Its source, which builds to it (see "Source check"): an Aiken v1.1.21 project (`lib/lms.ak`, `lib/lms_tests.ak`, `README.md`) | the maker |
| `reference/program.flat.hex` | The program whose fee is the ratio's numerator; never edited by a submission | the maker |
| `preflight/broken/{off-by-one,partial,constant,ignore-lms-typecode,ignore-pk-ots-type,low-byte-typecode}.patch` | Six patches that must each fail verify, each a lazy verifier (source change and rebuilt hex) | the maker |
| `vectors/` | The RFC 8554 Appendix F test vectors, `extract.py` and `SOURCE.md` | the maker |
| `judge/Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml` | The judge workspace (`kit`, `harness`), Rust 1.97.1, `uplc =1.1.24` | only to add a harness dependency |
| `judge/kit/` | `uplc-kit`, the generic judge, and the `uplc-judge` command | never |
| `judge/harness/src/lib.rs`, `src/bin/verify.rs`, `src/bin/bench.rs`, `src/bin/wrapper-cases.rs` | The generic `verify`, `bench` and `wrapper-cases` | never |
| `judge/harness/src/lms.rs`, `src/bin/cases.rs` | The HSS/LMS case generator (over `hbs-lms`), and `cases`, which prints the cases for the differential and the cross-check | the maker |
| `judge/harness/src/iface.rs` | The adapter: which cases run and what each must return, and the wrapper's cases (`wrapper_cases`) | the maker |
| `judge/wrapper/` | `wrapper.uplc` and `wrapper.flat.hex`: the spending validator `bench` runs the candidate inside, for `fidelity_wrapper_fee`: aiken-lms's stateful lock (see "Fidelity") | the maker: replace or delete |
| `judge/harness/tests/lms_gen.rs`, `lms_iface.rs`, `lms_broken.rs`, `lms_wrapper.rs` | The adapter's tests: the generator, the cases and their cross-check, the broken patches, the wrapper and its cases | the maker |
| `judge/crosscheck/` | The independent Python reference every expectation is checked against (`lms_ref.py`) and the 38 modelled wrong verifiers the classes must catch (`lms_mutants.py`), standard library only | the maker |
| `judge/harness/tests/time_limits.rs` | The time-limit measurements (ignored test) | never |
| `judge/cost-model/` | `plutusv3-costs.json` and `mainnet.json` (the pinned mainnet cost model and prices), `SOURCE.md`, `NODE_LIMITS.md`, `check-koios.sh` | only to re-pin (below) |
| `judge/differential/` | The Haskell differential: `uplc.pin`, `fetch-uplc.sh`, `run-ci.sh`, `report.pl`, `toy-cases.json`, `programs/`, `probes/`, `divergence/`, `divergence-probes.txt`, `sample/` | the maker: `toy-cases.json`, `programs/`, `sample/` and the toy's results in `run-ci.sh` |

## What to replace

1. `judge/harness/src/iface.rs`: `verify_cases(seed)` and `workload(seed)`,
   each returning `Vec<Case>`. A `Case` is a class name (used in messages and
   counts, reported in the order first seen), the Data arguments, and an
   `Expect`: `Int`, `Bool`, `Error`, `IntOrError` or `BoolOrError`.
   - Salt the verify cases from the seed, so a program that is right only on
     cases it could know in advance fails. aiken-lms draws every case from
     `CB_SEED` (`ChaCha20Rng`), with a fresh key.
   - Every workload case must expect a value, not an error: `bench` requires
     the candidate and the reference to be right on every case.
   - An expected integer must be at most 4,096 bytes: a larger result comes
     back as a digest, which never matches an `Expect::Int`.
   - `Expect::Error` (and `IntOrError`, `BoolOrError`) is met only by an
     evaluation error whose fixed code is in `EVALUATION_ERROR_CODES`
     (`judge/kit/src/eval.rs`). Running out of budget (`out-of-budget`), a
     panic in the evaluator (`evaluator-panic`), an unknown kind of error
     (`evaluation-error`), `overflow` (raised at the pinned evaluator's
     own representation limits) and `node-rejects` (a call the node would
     reject, caught by the judge's guarded twin run) never count as the
     expected error. A code is
     accepted only if the evaluator raises it exactly where the node fails.
     `node-rejects` is never accepted even though the node does fail there:
     a program that, on a case expecting an error, fails by slicing with a
     start or length outside [−2^63, 2^63 − 1] fails that case here, where
     the node would count the error. The judge is stricter than the node on
     such a case, never laxer.
   - `TIME_LIMITS` (below) is also set here.
2. `judge/harness/tests/toy.rs`: replace it with tests of your adapter.
3. `judge/harness/Cargo.toml`: add the dependencies a case generator needs
   (for example a reference implementation that computes the expected
   values), then regenerate `judge/Cargo.lock` with `cargo` and commit it:
   `setup.sh` builds with `--locked --offline` after a `cargo fetch --locked`.
4. `baseline/program.flat.hex` and `baseline/src/`: the starting program and
   its source. `judge/bin/uplc-judge import <in> --out <file>` writes the hex
   from a textual program (`.uplc`), from a JSON object with a top-level
   `compiledCode` field, or from hex of the flat program wrapped in up to two
   CBOR bytestrings (for example the `compiledCode` string of a validator in
   Aiken's `plutus.json`, or the `cborHex` of a `cardano-cli` script file,
   saved alone in a file).
5. `reference/program.flat.hex`: usually the baseline; `fee_ratio` is the
   reference's fee divided by the candidate's.
6. `preflight/broken/*.patch`: three patches against the new baseline, each
   a wrong program that verify must refuse, named for what is wrong with it.
   Make each with `cb work <slug>`, then `cb patch <slug> --id <id> --summary
   "broken: …"`, which writes the patch file with its `Challenge:` line and
   no more (unlike `cb submit`, it neither scores, commits nor opens a pull
   request); then move it from `submissions/<id>.patch` to
   `preflight/broken/<name>.patch`.
7. `judge/differential/programs/`, `toy-cases.json` and `sample/`, and the
   expected results in `run-ci.sh` (in the kit as shipped, `sample/` and
   `run-ci.sh` carry the KIT-TOY marker, in square brackets; aiken-lms has
   replaced all four): the programs and cases the Haskell differential runs. The differential runs
   on the kit's fixed programs and probes in the builder's CI
   (`Ryun1/auto-research-challenge-builder`) and, in a challenge, only if
   that challenge's own workflows run it. It never sees a submission unless
   the challenge runs it on candidates: nothing in this kit does.
8. The marked paragraphs in `THREAT_MODEL.md`, `SUBMITTING.md`,
   `PROMPT.md` and this file, and all of `context.toml`.
9. `judge/wrapper/` and `wrapper_cases(seed)` in `iface.rs` (see "The
   wrapper" below): a validator that calls your program the way a real one
   would, and the mock ScriptContexts it reads. Or delete `judge/wrapper/`:
   `bench` then still scores, and reports `fidelity_wrapper_fee: null` with
   `fidelity_wrapper_error` naming the missing file. `cb preflight` warns
   while `judge/wrapper/wrapper.uplc` still carries the toy's KIT-TOY
   marker (in square brackets).

### The wrapper

`bench` reports, and never ranks, what the candidate's script costs when a
spending validator calls it on a mock context: after the score is known it
evaluates
`[[wrapper candidate] context]` on each of `iface::wrapper_cases(seed)` and
adds to `metrics`:

- `fidelity_wrapper_fee`: the mean fee of one wrapped run in lovelace, the
  execution fee plus the reference-script fee of the candidate's bytes and
  the wrapper's, each wrapped once as a CBOR bytestring (as `uplc-judge eval
  --wrapper` charges);
- `fidelity_wrapper_exec_fee`: its execution part alone.

Every wrapped run must return unit, as a Plutus V3 validator must. A wrapper
that is missing, refused, fails on a case or passes its time limit gives
both `null` and `fidelity_wrapper_error` (`case <i>: …`, `cannot read
judge/wrapper/wrapper.flat.hex`, …), and the score is unchanged: a candidate
right on the workload that fails inside the wrapper still scores. Only the
judge's memory cap (`memory-limit`) or its death (`judge-died`) during the
wrapper's runs rejects the submission, as in any other phase: neither can
leave the score standing. The
contexts are the judge's own data, built from the seed with
`uplc_kit::context::SpendContext` (a V3 `ScriptContext` for spending: the
16-field `TxInfo`, the redeemer and `SpendingScript`); nothing in them comes
from the submission. `judge/bin/wrapper-cases --seed <n>` prints them as a
cases file for `uplc-judge eval --wrapper` and `differential --wrapper`.

What the metric leaves out: it is the script part of the fee for a
wrapper on a mock context, not a transaction's fee.
`SpendContext::minimal` spends `own_ref` (an all-zero `TxId`, index 0) while
`txInfoInputs` is empty (a node always lists the spent input there, with its
`TxOut` and datum), `txInfoRedeemers` is empty (a node holds `Spending
own_ref` → the redeemer there), the fee is 0 and the transaction id all
zeros; and the transaction's size-based minimum fee (the protocol's
`minFeeA` × size + `minFeeB`) is not counted.

The reference-script fee is priced on the two scripts' bytes together, as
the ledger prices a transaction's reference scripts: if they pass the first
tier (25,600 bytes, each script counted with its CBOR header), the metric is
`null` with "the candidate and the wrapper together are past the
reference-script fee's first tier". The ranked `fee_ratio` is unchanged: it
counts the candidate alone.

In aiken-lms the wrapper is the stateful lock and `iface::wrapper_cases`
builds four spends of it with every field of the context filled in (the
spent input in `txInfoInputs`, random transaction ids, a fee of 300,000);
`txInfoRedeemers` is still empty. See "Fidelity" above.

### What a program should return

The Haskell differential compares results exactly only when they are an
integer, a bool, unit, a bytestring or Data. A string, list, pair or any other
result that it cannot compare in full is "not compared" (exit 2), never
agreement. So a challenge whose program returns a long string or list would
make every differential run fail as "not compared": return one of the five
checkable types. (A result over 4,096 bytes is reported as a digest, a kind,
a length and a sha256, by both the judge and the differential; equal results
still compare equal.)

### Never edit

`judge/kit/` (`uplc-kit`) and the generic harness (`harness/src/lib.rs`,
`src/bin/`) are the same in every challenge. Challenge-specific code lives
only in `harness/src/iface.rs`, in modules it adds, and in its tests.

In aiken-lms that code is `harness/src/iface.rs`, `harness/src/lms.rs`,
`harness/src/bin/cases.rs` (a binary the kit does not have), the tests
under `harness/tests/` and `crosscheck/`.

### Time limits

The budget does not bound wall time, so a watchdog does. One case may take
at most 90 s. A `verify` run may take at most 60 s + 0.8 s per case. `bench`
gives each program its own limit of 60 s + 0.8 s per workload case: the
reference first, then the candidate. The per-case limit is never above the
total. Past a limit the run prints `time limit exceeded at <class>[i]`: while
the candidate runs that is the candidate's failure (exit 1), while the
reference runs it is infrastructure (exit 2). The wrapper's runs come
last, in a third phase with its own limit of 60 s + 0.8 s per wrapper case;
a trip there gives `fidelity_wrapper_fee: null` with `time limit exceeded at
wrapper case <i>`, still exit 0 with the score.

For aiken-lms, verify's limit is 233.6 s (217 cases) and each
program's bench limit 111.2 s (64 cases), and the wrapper's phase 63.2 s
(4 cases; measured about 1.2 s, most of it generating the cases' key).

`cb` stops any verify or score run after 3,600 s and counts it as an
infrastructure failure. The judge's own message comes first only while the
run's limits add up to less than that: with the default limits, a verify of
at most 4,425 cases and a bench workload of at most 2,175 cases without a
wrapper (the candidate's limit starts when the reference ends, so it can
trip as late as 120 s + 1.6 s per workload case). Beyond that, or with
raised limits, a slow candidate is cut off by `cb`'s timeout as infra, not
failed by the judge.

These are `TimeLimits::DEFAULT` (`judge/kit/src/watchdog.rs`, with the
measurements behind them). A challenge whose honest cases are slower sets
its own `case` and `per_case` in its adapter:
`pub const TIME_LIMITS: TimeLimits = TimeLimits::DEFAULT;` in
`judge/harness/src/iface.rs` (trusted code). `uplc-judge eval` always uses
`TimeLimits::DEFAULT`, whatever the adapter sets (it is a maker's tool and
does not read the adapter): with raised limits, a case that verify and bench
allow can still trip `eval`.

## Scoring

Each case is run with an evaluation budget of 100,000,000,000 cpu and
165,000,000 mem (10 times the mainnet per-transaction limit). The fee of one
run is what a transaction that holds the program as a reference script pays
to run it once:

    fee = mem × 0.0577 + cpu × 0.0000721 + ref_bytes × 15   (lovelace)

`ref_bytes` is the flat program wrapped once as a CBOR bytestring: its length
plus 1 byte below 24 bytes, 2 below 256, 3 below 65,536. `fee_ratio` is the
reference's total fee over the workload divided by the candidate's, from
exact integer sums. A smaller program and a cheaper-to-run program both raise
it; trading size for steps is the game. `exec_fee_ratio` (execution fees
only) is reported beside it and does not rank.

For aiken-lms, on the workload of seed 1000, the baseline (1,852 bytes)
pays 615,293.05 lovelace per run to execute plus 1,855 × 15 = 27,825 for
its bytes, 643,118.05 in all. As an illustration of the mechanics (not a
target; the current record is on the site), the prefix-once variant described in
"aiken-lms" above (1,850 bytes) gets `fee_ratio` ≈ 1.121 and
`exec_fee_ratio` ≈ 1.127: its 2 bytes fewer count for less than its cheaper
execution.

`fits_tx` reports whether the costliest case fits one transaction (at most
10,000,000,000 cpu and 16,500,000 mem); it does not rank. When the
reference's costliest case fits and the candidate's does not, `bench`
rejects the candidate (exit 1, `exceeds-tx-limits: the candidate's largest
workload case (cpu C, mem M) does not fit in one mainnet transaction (cpu
10000000000, mem 16500000); the reference's does`): a script no transaction
can run is not a record. If the reference does not fit either, `fits_tx` is
only reported.

## Entry points and their JSON

Every entry point prints exactly one JSON object on stdout; diagnostics go to
stderr. `verifier/run` and `bench/run` run from the challenge directory, read
`candidate/program.flat.hex` (and `bench` `reference/program.flat.hex`) and
`CB_SEED`. They run the judge and wait for it: if it is killed by any
signal, they print the candidate's failure, `judge-died: the judge was
killed by signal N while running the program`, and exit 1. `verify`, `bench`
and `uplc-judge` also cap their live heap at 4 GiB
(`uplc_kit::memory::MEMORY_CAP`; `wrapper-cases` and `cases` evaluate
nothing and have none); past the cap they print `memory-limit: the judge went over its memory
cap (4 GiB of live heap) running the program` (as verify's `detail`,
bench's `error`, or `uplc-judge`'s `"refusal": "memory-limit"`) and exit 1.
See `THREAT_MODEL.md`, "Memory and death".

Verify and bench name a case `<class>[i]`: the i-th case of that class in
the adapter's order, counted from 0 (`salted[3]` is the fourth salted
case). Where a case needs an id outside these messages, for example in a
challenge's own tests or notes, the same case may be written `<class>.i`
(`salted.3`); the two spellings name the same case.

`cb` reads the JSON. A verify passes only on exit 0 with `"ok": true`; a
failed verify with `"infra": true` is `infra_failed`, any other `rejected`.
For bench, an object with `error` and without `"infra": true` is `rejected`
(with the error as the reason); `"infra": true` or no parsable object is
`infra_failed`, which the promotion drain retries; the exit status is not
read.

| Entry point | Output |
|---|---|
| `setup.sh` | `{"ok": true, "judge": "<16-hex key>", "cached": bool, "aiken": "v1.1.21", "secs": n}` (`aiken` in aiken-lms only), or `{"ok": false, "detail": …}` with exit 1 |
| `verifier/run` | Exit 0: `{"ok": true, "detail": "N cases passed: <class> n, …", "cases": N}` (aiken-lms: `"217 cases passed: salted 16, index 7, header 21, range 30, shape 8, mutation 87, trap 48"`, 217). Exit 1, the candidate failed: `{"ok": false, "detail": "<class>[i]: expected …, got …", "cases": N}`, `{"ok": false, "detail": "program refused (<code>): …"}`, `{"ok": false, "detail": "cannot read candidate/program.flat.hex"}`, `{"ok": false, "detail": "time limit exceeded at <class>[i]"}`, `{"ok": false, "detail": "memory-limit: …"}`, `{"ok": false, "detail": "judge-died: …"}` or, in aiken-lms, `{"ok": false, "detail": "source-missing\|source-dependencies\|source-build-failed\|source-mismatch: …"}` (no `cases`). Exit 2, the judge or its environment: `{"ok": false, "infra": true, "detail": …}` (a missing or bad `CB_SEED`, the cost model, a case argument past a node limit, a time limit before the first case, a judge fault) |
| `bench/run` | Exit 0: `{"metrics": {"fee_ratio", "exec_fee_ratio", "ref_script_fee_lovelace", "cpu_mean", "mem_mean", "cpu_max", "mem_max", "script_bytes", "fits_tx", "fidelity_wrapper_fee", "fidelity_wrapper_exec_fee"[, "fidelity_wrapper_error"]}, "n", "reference": {"cpu_mean", "mem_mean", "cpu_max", "mem_max", "script_bytes", "ref_script_fee_lovelace"}}`. Exit 1: `{"error": "workload[i]: …" \| "program refused (<code>): …" \| "time limit exceeded at workload[i]" \| "exceeds-tx-limits: …" \| "memory-limit: …" \| "judge-died: …" \| …}`. Exit 2: `{"error": …, "infra": true}` (a missing or bad `CB_SEED`, the cost model, or a reference that is missing, refused, wrong or over its time limit). A missing candidate is exit 1, `cannot read candidate/program.flat.hex` |
| `judge/bin/uplc-judge version` | `{"kit": "uplc", "uplc_crate": "1.1.24", "protocol_major": 11, "plutus_v3_params": 350, "plutus_v3_sha256": …}` |
| `judge/bin/uplc-judge check F` | `{"ok": true, "script_bytes", "version"}`, or `{"ok": false, "refusal": <code>, "detail"}` with exit 1 |
| `judge/bin/uplc-judge eval --program F --cases C [--wrapper W]` | `{"ok", "script_bytes", "version", "cap", "cases": [{"id", "result", "cpu", "mem", "fee_lovelace"}], "summary": {"n", "errors", "cpu_mean", "cpu_max", "mem_mean", "mem_max", "fee_mean_lovelace", "ref_script_fee_lovelace", "total_fee_mean_lovelace", "fits_tx"}}`. Past a time limit: `{"ok": false, "refusal": "time-limit", "detail": "time limit exceeded at case <id>"}`, exit 1 |
| `judge/bin/uplc-judge import IN --out F` | `{"ok": true, "out", "script_bytes"}` |
| `judge/bin/cases --seed N --set verify\|workload [--raw]` | `{"cases": [{"id": "<class>.<i>", "args": [{"bytes": "<pk>"}, {"bytes": "<msg>"}, {"bytes": "<sig>"}]}, …]}`, the same for the same seed; with `--raw`, `{"cases": [{"id", "pk", "msg", "sig", "expect"}]}` (hex, and q or `"-1\|error"`) for the Python cross-check |
| `judge/bin/wrapper-cases --seed N` | `{"cases": [{"id": "w0", "args": [{"cbor": "<context>"}]}, …]}`, the same for the same seed; a bad argument is `{"error": "usage: …"}` with exit 2 |
| `judge/bin/uplc-judge differential --program F --cases C --uplc EXE [--wrapper W] [--raw]` | `{"ran", "ok", "uplc", "cases": […], "detail"}`. Exit 0 agree, 1 disagree, 2 error or not compared, 3 not run (off Linux x86_64) |
| `judge/differential/fetch-uplc.sh DIR` | `{"ok", "path", "sha256"}`. Refuses (exit 3) unless Linux x86_64 with `GITHUB_ACTIONS=true` |
| `judge/cost-model/check-koios.sh` | `{"ok", "protocol_major", "plutus_v3_params", "plutus_v3_sha256", "prices_match", "max_tx_match", "ref_script_fee_match"}`. Exit 1 on drift, 2 if unreachable |

`uplc-judge` usage, I/O and judge errors are `{"ok": false, "error": …}` with
exit 2. Cases files are `{"cases": [{"id", "args": [{"int": "<decimal>"} |
{"bytes": "<hex>"} | {"cbor": "<hex>"}]}]}`. A result is `{"int"}`,
`{"bool"}`, `{"unit"}`, `{"bytes"}`, `{"cbor"}`, `{"digest": {"kind", "len",
"sha256"}}` (over 4,096 bytes), `{"term"}` (another type, at most 200
printable characters on one line) or `{"error", "code", "budget_exceeded"}`
(a fixed code and text per kind of error, never text from the program).

Refusal codes: `hex`, `bom`, `empty`, `cbor-wrapped`, `too-large`, `decode`,
`trailing-bytes`, `version`, `constr-case-in-1.0.0`, `builtin`,
`constr-fields`, `type-header`, `integer-bound`, `bytestring-bound`,
`free-variable`, `too-deep`, `judge-fault`. Each rule, its node source and
its test are in `judge/cost-model/NODE_LIMITS.md`.

## Re-pinning the cost model

`judge/cost-model/check-koios.sh` compares mainnet today with the pin (it
needs `curl` and `jq`) and exits 1 when they differ. The procedure is in
`judge/cost-model/SOURCE.md`, "Re-pinning": freeze ranking, replace
`plutusv3-costs.json` and `mainnet.json`, update both hashes, re-run the kit
tests (re-measuring, never editing values to pass), and record the change in
`THREAT_MODEL.md`.

## Tests

    cargo test --manifest-path judge/Cargo.toml

On macOS the differential's tests report "not run" (the Haskell executable is
fetched and run only on Linux x86_64 in GitHub Actions). The tests that depend
on the platform run under both of `UPLC_KIT_TEST_PLATFORM=other` and
`=linux-x86_64`, which `uplc-judge differential` honours for tests only:
`other` forces "not run" (never success), and off Linux the Linux path still
needs the pinned executable, which cannot run there. `run-ci.sh` reads no
platform; its log always ends with one JSON line.

## Setup cost (measured)

`setup.sh` builds the frozen judge (`judge/`, on `uplc =1.1.24` from the
committed `Cargo.lock`) once per judge source hash into
`${CB_UPLC_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/cb-uplc-judge}/<key>/bin/`
and copies `uplc-judge`, `verify`, `bench`, `wrapper-cases` and `cases` (mode 755)
into `judge/bin/`.
The key is the first 16 hex characters of the sha256 of the sorted per-file
sha256 list of `judge/` (relative paths, excluding `target/` and `bin/`)
followed by one line `<uname -s> <uname -m>` (for example `Linux x86_64`),
so the same judge on the same kind of machine hits the same cache entry in
any directory, and a cache shared across operating systems or machines never
hands one the other's binaries. In a git checkout that tracks `judge/`, the
list holds only the files `git ls-files` lists, so an untracked or ignored
file (`.DS_Store`, an editor's swap file, a `.pyc`) does not change the key;
`git add` a new judge file before running `setup.sh` by hand. Anywhere else
(a copy, `cb`'s scoring workspace) every file counts; a clean checkout and a
copy of it get the same key. The build is
`cargo fetch --locked` followed by `cargo build --locked --offline --release`:
after the fetch, the build needs no network. Before it, `setup.sh` checks
that `rustc --version` and `cargo --version` are the version
`judge/rust-toolchain.toml` pins (1.97.1), with or without rustup, and
clears the variables that would change the build (`RUSTC`, `RUSTC_WRAPPER`,
`RUSTFLAGS`, `CARGO_ENCODED_RUSTFLAGS`, `CARGO_BUILD_RUSTFLAGS`, every
`CARGO_PROFILE_*`, and the like).

The cache is trusted on its key alone: a file planted at
`<cache>/<key>/bin/verify` is the judge from then on. In a challenge's
scoring workflows, set `CB_UPLC_CACHE` to a directory under `$RUNNER_TEMP`
and never restore it from `actions/cache`. `$RUNNER_TEMP` is emptied after
every job, so each scoring job builds its own judge from the checked-out
source; a cache restored from `actions/cache`, or one in a home directory
that a self-hosted or shared runner keeps between jobs, can be written by
any job that can write that cache, including one running a fork's pull
request, and its key is computable from public sources.

These are the UPLC kit's own measurements, of the kit's toy judge, not of
this challenge's (which adds the LMS generator's crates); this challenge's
setup has not been measured. Measured on 2026-12-05 on an Apple M2 (8 cores, 16 GiB), macOS 26.6.2,
`rustc 1.97.1 (8bab26f4f 2026-07-14)`, `/bin/bash` 3.2.57, with
`/usr/bin/time -l` and an empty `CB_UPLC_CACHE`:

| Run | Wall | Peak RSS (largest child) | Output |
|---|---|---|---|
| Cold: empty cargo registry (fresh `CARGO_HOME`, 109 crates downloaded) and empty cache | 39.5 s | 595 MiB | `"cached": false, "secs": 39` |
| Cached: same directory, second run | 0.32 s | 37 MiB | `"cached": true, "secs": 0` |

A cold build with the crates already in the cargo registry (judge source
edited, so a new key) took 26 s; two such builds racing on the same key took
53 s each. These are numbers from one developer machine, not from a CI
runner; the `ubuntu-24.04` runner's time has not been measured.

Only the binaries are kept per key; the build's
`target/` directory is deleted after the copy.
