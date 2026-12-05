# plutus-slh-dsa

Make verifying an SLH-DSA-SHA2-128s signature (FIPS 205, hash-based,
stateless and post-quantum) in a Plutus V3 script cost less in mainnet
fees. A submission is a Plutus V3 program, flat-encoded, as hex text in
`program.flat.hex`. The judge checks that it is a program a Cardano node at
protocol version 11 would accept, runs it on Data arguments, checks every
result and prices each run as mainnet would. The judge was made from the
UPLC kit of `cb`; the file `KIT_VERSION` names the kit version.

This README is for anyone who wants to know exactly what is judged and how:
participants, their coding agents and reviewers. To take part, follow
`SUBMITTING.md`; a coding agent is handed `PROMPT.md`. The section
"plutus-slh-dsa" below is the challenge; the sections after it are the
kit's own description of the judge, written for a challenge maker and the
same in every challenge made from the kit.

This copy is the plutus-slh-dsa challenge: the program verifies one
SLH-DSA-SHA2-128s signature (FIPS 205), and the score is how cheaply it
does so. The secondary goal is a program that fits one transaction (see
"Fitting one transaction"). The section "plutus-slh-dsa" below describes
the interface, the cases, the baseline and its costs; the paragraphs of the
kit's that described its toy now describe plutus-slh-dsa.

## plutus-slh-dsa

This section is the challenge itself; the rest of this file is the UPLC
kit's description of the judge, which is the same in every challenge.

### The interface

A submission is `λpk. λmsg. λsig. b`: a Plutus V3 program applied to three
Data bytestrings, `B pk`, `B msg` and `B sig`, that returns `b`, a V3
`bool` constant (not Data, and not an integer). The contract:

- `pk` is 32 bytes, `PK.seed ‖ PK.root`; `msg` is any length; `sig` is
  7,856 bytes.
- A valid SLH-DSA-SHA2-128s signature (FIPS 205, final) of `msg` under
  `pk`, in pure mode with an empty context, that is over
  M′ = `0x00 ‖ 0x00 ‖ msg` (the convention of CIP-0206): the program
  returns `True`, and only then.
- Anything else of the right lengths (a 32-byte key and a 7,856-byte
  signature), including a signature made with a context, in pre-hash mode
  or by the internal interface, and a valid signature under another key:
  the program returns `False`.
- A key that is not 32 bytes or a signature that is not 7,856 bytes: the
  program returns `False` or fails with an evaluation error; either is
  accepted.

Running out of budget is never an accepted answer. A result that is not a
`bool` constant fails at the first case: a program that returns its answer
as Data (`Constr 1 []`) or as an integer is refused at `salted[0]`, and the
detail says what it got.

The judge states it in one line (`iface::CONTRACT`, which `judge/bin/cases`
prints when given an unknown class): `a valid SLH-DSA-SHA2-128s signature
(FIPS 205, pure, empty context: M' = 00 00 msg) of msg under the 32-byte pk
returns True; anything else of the right lengths returns False; a pk that
is not 32 bytes or a sig that is not 7,856 bytes returns False or fails
with an evaluation error`.

### The cases

`judge/harness/src/iface.rs` builds every case from `CB_SEED` with one
ChaCha20 stream and four fresh keys (keys and signatures by RustCrypto
`slh-dsa` 0.2.0, `judge/harness/src/slh.rs`), plus the workload's own key
for the 64 twins in `mutation`. Verify runs 135 cases in these classes, in
this order, and stops at the first failing case, so the order fixes what a
wrong program reports:

| Class | Cases | Expect | What |
|---|---|---|---|
| `salted` | 16 | `True` | fresh signatures under four fresh keys (case i uses key i mod 4), each on its own message: 32 bytes when i is even, 0 to 1,024 bytes (uniform) when it is odd |
| `length` | 3 | `True` | messages of 0, 1 and 4,096 bytes |
| `edge` | 7 | `True` | messages searched for so that the signature's digest has a chosen shape (below) |
| `shape` | 6 | `False` or an evaluation error | `salted[0]`'s signature cut to 7,855 bytes, extended to 7,857 and empty; its key cut to 31 bytes, extended to 33 and empty |
| `foreign` | 4 | `False` | `salted[0]`'s message signed with the context `0x01`; in pre-hash mode (HashSLH-DSA with SHA-256); by the internal interface over the raw message; then `salted[1]`'s valid signature checked against `salted[0]`'s key |
| `mutation` | 67 | `False` | the 64 workload twins (below); then one bit flipped in `salted[0]`'s message, in a random byte and in its last byte (2); then `length[2]`'s 4,096-byte message with a zero byte appended, under its old signature (1) |
| `trap` | 32 | `False` | each of the 16 `PK.root` bytes changed in turn, with the signature made again so that only that byte of the recomputed root disagrees (below); then each of the 16 `PK.seed` bytes changed in turn, under `salted[0]`'s signature |

The seven `edge` cases. Signing is deterministic in the verify classes, so
the judge computes a message's digest without signing and tries 32-byte
messages until the digest has the shape (about 512 tries each, about 4,096
for the two FORS shapes):

| Case | Digest shape | Why |
|---|---|---|
| `edge[0]` `leaf0=0` | bottom-layer leaf index 0 | the first entry of any keypair table |
| `edge[1]` `leaf0=511` | bottom-layer leaf index 511 | its last entry |
| `edge[2]` `leaf6=0` | top-layer leaf index 0 (the top 9 used bits of the tree index) | tree index shifts at the high end |
| `edge[3]` `leaf6=511` | top-layer leaf index 511 | the same, all ones |
| `edge[4]` `fors0=0` | FORS tree 0 has index 0 | the first FORS leaf of all: an address table or a combined index wrong at its low end |
| `edge[5]` `fors13=4095` | FORS tree 13 has index 4,095 | the last FORS leaf of all (address word 57,343) |
| `edge[6]` `unused_bits_set` | the 2 unused bits of the tree field and the 7 unused bits of the leaf field all set | a verifier that does not reduce mod 2^54 and mod 2^9 |

The workload twins. `cb` gives verify and bench the same seed in a run, so
verify builds the 64 signatures bench is about to score, and each appears
in `mutation` with its key and message unchanged and one bit of its
signature flipped. Twins 0 to 49 take the signature's 50 regions in order
(R; each FORS tree's secret value; one node of each FORS tree's path; then
in each hypertree layer one message chain, one checksum chain and one XMSS
path node); twins 50 to 63 each take a region at random. They are there for
a shortcut valid cases cannot expose: a program that answers `True` at once
when some cheap test of its inputs passes (a key byte below a threshold, an
odd message length) and verifies honestly otherwise. A test that fires on a
workload signature fires on its twin too, where `True` is wrong; a test
that never fires on the workload saves nothing.

The root traps. Changing a root byte and keeping the signature cannot catch
a partial comparison: the root is an input of the message digest, so the
recomputed root is unrelated to the key's and every verifier rejects it.
Here the judge signs again with a key whose stored root is the changed one
(the generator crate loads a 64-byte secret key without recomputing its
root): the digest binds the changed root, the trees are the real ones, and
the recomputed root differs from the key's in exactly the changed byte. A
full comparison returns `False`; a comparison of the first eight bytes
returns `True` on `trap[8]` to `trap[15]`.

The workload `bench` scores is 64 valid signatures under another fresh key,
drawn as the maker's unpublished prototype (the spike) drew them: the message is 32 bytes for even
cases and 0 to 1,024 bytes (uniform) for odd ones, signed in hedged mode
with the 16-byte randomiser taken from the seed. Every one expects `True`.
(The verify classes sign deterministically; between them the judge covers
both kinds of R.) `judge/bin/cases --seed N --set verify|workload [--raw]`
prints either set as a cases file for `uplc-judge eval` and `differential`,
each case's arguments the key, the message and the signature as hex bytes
(ids `<class>.<i>`; verify and bench name the same case `<class>[<i>]`);
`--raw` prints the byte strings and the expectation alone, and
`--classes a,b` keeps only the named classes.

Every expectation is checked against an independent Python verifier written
from FIPS 205 (`judge/crosscheck/slh_ref.py`, standard library only): the
harness tests check every verify case of seeds 1 and 2 and the workload of
seed 1000 with it. Two kinds of evidence show that the classes catch wrong
verifiers. The five programs in `preflight/broken/` are real programs, the
baseline with one shortcut each, run through the real judge; each must fail
verify (`cb preflight`), and `judge/harness/tests/slh_broken.rs` pins where
verify refuses each on seeds 1 and 2:

| Patch | What is wrong | Refused at |
|---|---|---|
| `off-by-one` | the hypertree walk stops after 6 layers | `salted[0]` |
| `partial` | only the first 8 bytes of the root compared | `trap[8]` |
| `constant` | always `True` | `shape[0]` |
| `no-length-check` | the key and signature lengths never checked | `shape[1]` |
| `leaf-table-short` | the keypair address word comes from a table with no entry for 511 | the first valid case with a hypertree leaf of 511 at any layer (`salted[0]` on seed 1, `edge[1]` on seed 2; `edge[1]` at the latest) |

And the forty wrong verifiers modelled in Python
(`judge/crosscheck/slh_mutants.py`, one switch per shortcut, written apart
from `slh_ref.py`; test `every_shortcut_fails_a_case_on_every_seed`) must
each fail a case on every seed from 1 to 8; the four that skip verification
on a test of their inputs must fail one, or skip no workload case of that
seed.

The six official vectors (`vectors/`: two ACVP `sigGen` signatures, `tc159`
and `tc471`; one ACVP `sigVer` rejection, `tc266`; and the three CIP-0206
cases) are self-tests of the judge, not verify cases: the generator must
reproduce `tc159` byte for byte from its secret key, and the crate, the
Python verifier and the baseline must each give the official answer on all
six. A fixed input adds nothing against a program that can memorise it. No
valid ACVP `sigVer` case is pure with an empty context;
`vectors/SOURCE.md` records the sources, their commits and the selection.

### Scoring

`fee_ratio` is the reference's total fee over the workload divided by the
candidate's (see "Scoring" below): per run, the execution fee plus 15
lovelace per byte of the program wrapped once as a CBOR bytestring. The
reference is the baseline. A submission must beat the record by at least
2.5% (`min_improvement_bips = 250`). That is about five times the noise
measured on one program: the spike's optimised variant scored between
2.3176 and 2.3297 over ten seeds (1001 to 1010), a spread of about 52 bips
(0.52%), because the number of chain steps varies by signature and the
reference pays far more per step than an optimised program. `fits_tx` is
reported, never ranked.

### Fitting one transaction

The secondary goal is a program that fits one transaction: `fits_tx` true, meaning its worst workload case is within 10,000,000,000 steps and 16,500,000 memory. It is not ranked and nothing enforces it; the first valid submission whose row in `results.jsonl` has `fits_tx` true has reached it.

The baseline does not fit: its worst workload case on seed 1000 uses 4.83
times the step limit and 4.93 times the memory limit. The judge evaluates
under ten times those limits (100,000,000,000 steps and 165,000,000
memory), so it can rank programs that do not fit. The kit rejects a
candidate that does not fit only when the reference fits
(`exceeds-tx-limits`); here the reference does not, so a program that does
not fit can score, land and hold the record.

The site marks the `fits-one-tx` reference point, a score of 4.49: one
transaction's worth of steps and memory costs 1,673,050 lovelace to run,
and a program of the baseline's size adds 31,155 for its bytes, against
the reference's mean of 7,646,339.42 lovelace. It is necessary, not
sufficient: the score is a mean over the workload and fitting is about the
worst case, so a program can score above 4.49 and still not fit; `fits_tx`
decides. Each extra 1,000 bytes of program lowers the point by about 0.04.

A program over about 16,000 bytes could not be published as a reference
script: the transaction that publishes it is itself capped at 16,384
bytes. The judge accepts programs up to 16,384 bytes, so this too is
reported (`script_bytes`), not enforced.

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

The wrapper (`judge/wrapper/wrapper.uplc`, 130 bytes of flat) is a
*stateless lock*: a Plutus V3 spending validator `λf. λctx. …` that the
judge applies to the candidate as `f`. The locked output's inline datum is
`B pk`; the redeemer is `B sig`. SLH-DSA keeps no state, so nothing is
carried on. It:

1. reads `ctx`'s fields `[txInfo, redeemer, scriptInfo]` (it does not check
   `ctx`'s own constructor tag) and checks `scriptInfo = Constr 1 [ownRef,
   Constr 0 [datum]]`: it refuses any purpose other than spending (a
   `scriptInfo` tag other than 1) and a spend without a datum (an optional
   datum with a tag other than 0);
2. takes `outputs`, field 2 of `txInfo`;
3. computes `msg = blake2b_256(serialiseData(listData [ownRef, listData
   outputs]))`, the rule aiken-lms's wrapper uses;
4. calls the candidate: `b = f datum (bData msg) redeemer`;
5. returns `unit` if `b` is `True`, and fails otherwise. Anything else (a
   missing field, the wrong kind of Data, a result that is not a bool, an
   error in the candidate) is an error too.

So a spend is accepted only with a valid signature, under the datum's key,
over the outputs and the spent input's reference.

The cases are `iface::wrapper_cases(seed)` (seed from `CB_SEED`, salted
with `0x5752_4150`, a fresh key): four spends, each with one input (the
lock, 5 ada, inline datum `B pk`) at `ownRef` index 0, one output paying
4.7 ada to a key, a fee of 300,000 and no signatories; the redeemer is the
key's signature over that spend's message. `judge/bin/wrapper-cases --seed
<n>` prints them. `harness/tests/slh_wrapper.rs` checks that the baseline
inside the wrapper accepts every case, and that the wrapper refuses a spend
whose outputs changed after signing, whose signature is under another key
or has one bit flipped, or whose datum names another key; and a context
whose purpose is not spending, or that spends without a datum.

Measured with the baseline (= the reference) inside the wrapper, on
`wrapper_cases(1)` (pinned in `slh_wrapper.rs`):

| Case | cpu | mem |
|---|---|---|
| 0 | 43,116,869,596 | 73,505,594 |
| 1 | 42,565,202,763 | 72,685,590 |
| 2 | 47,251,149,652 | 79,650,776 |
| 3 | 41,736,643,967 | 71,453,968 |
| mean | 43,667,466,494.5 | 74,323,982 |

`fidelity_wrapper_fee` is then 7,470,053.09565345 lovelace (execution
7,436,918.09565345, plus 33,135 for the two scripts' 2,077 and 132 charged
bytes). On seed 1000, the reference's `fidelity_wrapper_fee` is
7,611,381.715191975 lovelace (execution 7,578,246.715191975).

The metric leaves out the size fee of the transaction that carries the
signature: inside Data, a 7,856-byte bytestring is 8,104 bytes on the wire
(64-byte chunks), about 0.36 ADA at 44 lovelace a byte.

What the wrapper is **not**:

- It is one example validator, written by hand for this measurement, not
  an audited contract or a recommended design. Do not deploy it.
- It checks only what the five steps say. Its only replay protection is
  `ownRef`: a signature commits to the spent input's reference and to all
  the outputs, so it cannot be used for another UTxO or another set of
  outputs, but nothing checks the other inputs, the validity range or the
  value.
- Its contexts are mocks built by the judge (see "The wrapper" below): the
  transaction ids, hashes and amounts are drawn from the seed, and the
  fee measured is the script part only, not a transaction's size-based fee.
- Its fee is not ranked, and a cheaper wrapped run does not improve a
  submission's standing.

### The baseline

`baseline/program.flat.hex` is a plain transcription of FIPS 205's
verification in Aiken (`baseline/src/lib/slh.ak`, Aiken v1.1.21), one
function per algorithm (`slh_verify`, `fors_pk_from_sig`, `ht_verify`,
`xmss_pk_from_sig`, `wots_pk_from_sig`), with 22-byte compressed addresses
built with `integerToByteString` and `PK.seed` padded to 64 bytes on every
call: 2,074 bytes of flat (2,077 charged). It is also the reference. On the
workload of seed 1000, as `judge/harness/tests/slh_iface.rs` asserts:

| | cpu | mem |
|---|---|---|
| mean per signature | 44,790,228,271 | 76,010,554 |
| worst signature | 48,331,636,986 | 81,275,557 |
| one transaction allows | 10,000,000,000 | 16,500,000 |

That is a fee of 7,646,339.42 lovelace per run: 7,615,184.42 to execute
(7.615 ADA) and 31,155 for the script's bytes. A verification makes 2,132
SHA-256 calls on average (1,965 to 2,325), and the `sha2_256` builtin is
2.7% of the steps: most of the baseline's cost is the work around the
hashes. It is deliberately this naive. What it leaves for participants:
build the `PK.seed ‖ 0^48` block once; build address prefixes per layer and
per type once; take address words from a constant table instead of
`integerToByteString` (at least 1.29M steps a call, more than two hash
calls); read digits with `indexByteString`; unroll or dispatch the chains;
walk the signature by offset instead of slicing and re-appending. SHA-256
midstate reuse is not expressible: `sha2_256` takes whole bytestrings, so
every call pays for the 64-byte seed block again.

A floor for honest designs: a verification makes about 2,125 `sha2_256`
calls (255 fixed, about 1,870 chain steps on average, standard deviation
80), which costs about 1.22e9 steps in the builtin alone (the site's
`sha2-floor` reference point, a score of about 87, which no honest verifier
reaches). As an illustration of how the score moves, not a target:
building the seed block once and taking each chain's address words from a
table gives `fee_ratio` ≈ 2.32 against the baseline. The bar is the
current record: it is the last `promoted` line of `results.jsonl` and is
shown on the site (`SUBMITTING.md`, "What you must beat, and what you can
build on").

### `sliceByteString` and the judge's guard

An SLH-DSA verifier slices its inputs constantly. The judge is the `uplc`
crate 1.1.24 plus guards: when a run returns a value and the program holds
`sliceByteString`, the judge runs it again in a guarded twin, and if any
slice there has a start or a length outside [−2^63, 2^63 − 1] the case's
outcome is the error `node-rejects` (the node would fail the call), which
never passes a case. For a participant this changes nothing unless the
program passes such out-of-range slice arguments. A program that contains
the builtin is evaluated twice, inside the same time limits.

### Rebuilding the baseline

With Aiken v1.1.21 and the judge built (`./setup.sh` here), from the
repository root:

```sh
scripts/dev/build-program.sh challenges/plutus-slh-dsa/baseline/src out.hex plutus-slh-dsa slh slh_verify
```

`out.hex` is byte-identical to `baseline/program.flat.hex` (sha256 of the
flat bytes `26f3adb60381285993d2ae4cc3e69d6e38b79332c32808c81fc35f7b53ed7eed`);
`baseline/src/README.md` has the details. CI never builds Aiken: it scores
the committed hex.

### What never changes

`judge/kit/` (`uplc-kit`, the generic judge and `uplc-judge`) and the
generic harness (`harness/src/lib.rs`, `src/bin/verify.rs`,
`src/bin/bench.rs`, `src/bin/wrapper-cases.rs`) are the kit's, the same in every challenge. The
reference, the cost model and the cases are the maintainer's. A submission
changes only `program.flat.hex` and `src/`.

No file describes the kit's toy any more. The Haskell differential's fixed
inputs are plutus-slh-dsa's own: `judge/differential/programs/` holds the
baseline and the five broken programs of `preflight/broken/`, and
`toy-cases.json` (the kit's file name) five verify cases of seed 1
(`salted.0`, `length.0`, `shape.1`, `foreign.0`, `trap.8`);
`judge/harness/tests/differential_files.rs` pins both. `sample/` keeps the
kit's toy program on two toy cases: the kit's own test pins those files,
and `run-ci.sh` runs them only as a raw check of the executable. No file
carries the kit's toy marker (KIT-TOY in square brackets), which `cb
preflight` (from `cb` 0.2.0) reports as a placeholder.

## Layout

| Path | What it is | Who edits it |
|---|---|---|
| `challenge.toml` | Patch mode, `family = "resource"`, `kit = "uplc"`, objective `fee_ratio` (maximise), `min_improvement_bips = 250`, three `[[targets]]` reference points for the site | the maker (slug, status) |
| `README.md` | This file | the maker |
| `SUBMITTING.md` | How to submit (patch mode) | the maker: rewrite the marked paragraphs |
| `PROMPT.md` | The prompt a participant's coding agent is given | the maker: rewrite the marked paragraphs |
| `THREAT_MODEL.md` | Answers `cb`'s threat-model questions; preflight checks every one is answered | the maker: rewrite the marked paragraphs |
| `context.toml` | Why the challenge matters, for the public site | the maker: rewrite all of it |
| `.gitignore` | `judge/bin/`, `judge/target/` | nobody |
| `setup.sh` | Builds `judge/` once per source hash into a cache and copies `uplc-judge`, `verify`, `bench`, `wrapper-cases` and `cases` into `judge/bin/` | nobody |
| `verifier/run` | `cb`'s verify command: runs `judge/bin/verify` | nobody |
| `bench/run` | `cb`'s score command: runs `judge/bin/bench` | nobody |
| `baseline/program.flat.hex` | The tree every patch applies to: the program participants start from | the maker |
| `baseline/src/` | Its source, kept for review and never built: an Aiken v1.1.21 project (`lib/slh.ak`, `lib/slh_tests.ak`, `README.md`) | the maker |
| `reference/program.flat.hex` | The program whose fee is the ratio's numerator; never edited by a submission | the maker |
| `preflight/broken/{off-by-one,partial,constant,no-length-check,leaf-table-short}.patch` | Five patches that must each fail verify, each a wrong verifier (source change and rebuilt hex) | the maker |
| `vectors/` | The six official vectors (ACVP `sigGen` `tc159` and `tc471`, `sigVer` `tc266`, and three CIP-0206 cases) in `official.json`, `extract.py` and `SOURCE.md`: self-tests of the judge, not verify cases | the maker |
| `judge/Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml` | The judge workspace (`kit`, `harness`), Rust 1.97.1, `uplc =1.1.24` | only to add a harness dependency |
| `judge/kit/` | `uplc-kit`, the generic judge, and the `uplc-judge` command | never |
| `judge/harness/src/lib.rs`, `src/bin/verify.rs`, `src/bin/bench.rs`, `src/bin/wrapper-cases.rs` | The generic `verify`, `bench` and `wrapper-cases` | never |
| `judge/harness/src/slh.rs`, `src/bin/cases.rs` | The SLH-DSA-SHA2-128s case generator (over RustCrypto `slh-dsa` 0.2.0) and the official vectors, and `cases`, which prints the cases for the differential and the cross-check | the maker |
| `judge/harness/src/iface.rs` | The adapter: which cases run and what each must return, and the wrapper's cases (`wrapper_cases`) | the maker |
| `judge/wrapper/` | `wrapper.uplc` and `wrapper.flat.hex`: the spending validator `bench` runs the candidate inside, for `fidelity_wrapper_fee`: plutus-slh-dsa's stateless lock (see "Fidelity") | the maker: replace or delete |
| `judge/harness/tests/slh_gen.rs`, `slh_iface.rs`, `slh_mutants.rs`, `slh_broken.rs`, `slh_wrapper.rs`, `differential_files.rs` | The adapter's tests: the generator and the official vectors, the cases and their cross-check, the modelled wrong verifiers, the broken patches, the wrapper and its cases, the differential's inputs | the maker |
| `judge/crosscheck/` | The independent Python verifier every expectation is checked against (`slh_ref.py`) and the forty modelled wrong verifiers the classes must catch (`slh_mutants.py`), standard library only; `openssl-check.sh`, a cross-check against OpenSSL 3.5 or later, run locally by the maintainer, never in CI | the maker |
| `judge/harness/tests/time_limits.rs` | The time-limit measurements (ignored test) | never |
| `judge/cost-model/` | `plutusv3-costs.json` and `mainnet.json` (the pinned mainnet cost model and prices), `SOURCE.md`, `NODE_LIMITS.md`, `check-koios.sh` | only to re-pin (below) |
| `judge/differential/` | The Haskell differential: `uplc.pin`, `fetch-uplc.sh`, `run-ci.sh`, `report.pl`, `toy-cases.json`, `programs/`, `probes/`, `divergence/`, `divergence-probes.txt`, `sample/` | the maker: `toy-cases.json`, `programs/`, `sample/` and the toy's results in `run-ci.sh` |

## What to replace

1. `judge/harness/src/iface.rs`: `verify_cases(seed)` and `workload(seed)`,
   each returning `Vec<Case>`. A `Case` is a class name (used in messages and
   counts, reported in the order first seen), the Data arguments, and an
   `Expect`: `Int`, `Bool`, `Error`, `IntOrError` or `BoolOrError`.
   - Salt the verify cases from the seed, so a program that is right only on
     cases it could know in advance fails. plutus-slh-dsa draws every case
     from `CB_SEED` (`ChaCha20Rng`), with fresh keys.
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
   Make each with `cb work <slug>` and `cb patch <slug> --id <id> --summary
   "broken: …"` (see `SUBMITTING.md`), which write its `Challenge:` line, then
   move it from `submissions/<id>.patch` to `preflight/broken/<name>.patch`.
7. `judge/differential/programs/`, `toy-cases.json` and `sample/`, and the
   expected results in `run-ci.sh` (in the kit as shipped, `sample/` and
   `run-ci.sh` carry the KIT-TOY marker, in square brackets; plutus-slh-dsa
   has replaced the programs, the cases and the results, and kept the kit's
   `sample/`, which carries no marker): the programs and cases the Haskell differential runs. The differential runs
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

In plutus-slh-dsa the wrapper is the stateless lock and
`iface::wrapper_cases` builds four spends of it with every field of the
context filled in (the spent input in `txInfoInputs`, random transaction
ids, a fee of 300,000); `txInfoRedeemers` is still empty. See "Fidelity"
above.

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

In plutus-slh-dsa that code is `harness/src/iface.rs`,
`harness/src/slh.rs`, `harness/src/bin/cases.rs` (a binary the kit does not
have), the tests under `harness/tests/` and `crosscheck/`.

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

plutus-slh-dsa raises its limits in the adapter (`iface::TIME_LIMITS`):
90 s a case, and 120 s + 4 s a case for a run. So verify's limit is 660 s
(135 cases), each program's bench limit 376 s (64 cases), and the wrapper's
phase 136 s (4 cases). The kit's defaults are sized for cases far below the
evaluation cap; here an honest case sits at half of it (the baseline's
costliest case over eleven seeds is about 50e9 steps). Measured on an Apple
M2: the baseline's verify takes 39.5 s for 135 cases and its bench 35.0 s,
and a correct program at the evaluation cap would take about 82 s for 135
cases. Together the limits stay inside `cb`'s 3,600 s: 660 s for verify,
376 s + 376 s + 136 s = 888 s for bench.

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

For plutus-slh-dsa, on the workload of seed 1000, the baseline (2,074
bytes) pays 7,615,184.42 lovelace per run to execute plus 2,077 × 15 =
31,155 for its bytes, 7,646,339.42 in all. As an illustration of the
mechanics (not a target), the variant described in "The baseline" above
(2,104 bytes) gets `exec_fee_ratio` ≈ 2.33 and `fee_ratio` ≈ 2.32: its 30
extra bytes cost far less than its cheaper execution saves.

`fits_tx` reports whether the costliest case fits one transaction (at most
10,000,000,000 cpu and 16,500,000 mem); it does not rank. When the
reference's costliest case fits and the candidate's does not, `bench`
rejects the candidate (exit 1, `exceeds-tx-limits: the candidate's largest
workload case (cpu C, mem M) does not fit in one mainnet transaction (cpu
10000000000, mem 16500000); the reference's does`): a script no transaction
can run is not a record. If the reference does not fit either, `fits_tx` is
only reported. In plutus-slh-dsa the reference does not fit, so
`fits_tx` is only reported (see "Fitting one transaction" above).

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
| `setup.sh` | `{"ok": true, "judge": "<16-hex key>", "cached": bool, "secs": n}`, or `{"ok": false, "detail": …}` with exit 1 |
| `verifier/run` | Exit 0: `{"ok": true, "detail": "N cases passed: <class> n, …", "cases": N}` (plutus-slh-dsa: `"135 cases passed: salted 16, length 3, edge 7, shape 6, foreign 4, mutation 67, trap 32"`, 135). Exit 1, the candidate failed: `{"ok": false, "detail": "<class>[i]: expected …, got …", "cases": N}`, `{"ok": false, "detail": "program refused (<code>): …"}`, `{"ok": false, "detail": "cannot read candidate/program.flat.hex"}`, `{"ok": false, "detail": "time limit exceeded at <class>[i]"}`, `{"ok": false, "detail": "memory-limit: …"}` or `{"ok": false, "detail": "judge-died: …"}`. Exit 2, the judge or its environment: `{"ok": false, "infra": true, "detail": …}` (a missing or bad `CB_SEED`, the cost model, a case argument past a node limit, a time limit before the first case, a judge fault) |
| `bench/run` | Exit 0: `{"metrics": {"fee_ratio", "exec_fee_ratio", "ref_script_fee_lovelace", "cpu_mean", "mem_mean", "cpu_max", "mem_max", "script_bytes", "fits_tx", "fidelity_wrapper_fee", "fidelity_wrapper_exec_fee"[, "fidelity_wrapper_error"]}, "n", "reference": {"cpu_mean", "mem_mean", "cpu_max", "mem_max", "script_bytes", "ref_script_fee_lovelace"}}`. Exit 1: `{"error": "workload[i]: …" \| "program refused (<code>): …" \| "time limit exceeded at workload[i]" \| "exceeds-tx-limits: …" \| "memory-limit: …" \| "judge-died: …" \| …}`. Exit 2: `{"error": …, "infra": true}` (a missing or bad `CB_SEED`, the cost model, or a reference that is missing, refused, wrong or over its time limit). A missing candidate is exit 1, `cannot read candidate/program.flat.hex` |
| `judge/bin/uplc-judge version` | `{"kit": "uplc", "uplc_crate": "1.1.24", "protocol_major": 11, "plutus_v3_params": 350, "plutus_v3_sha256": …}` |
| `judge/bin/uplc-judge check F` | `{"ok": true, "script_bytes", "version"}`, or `{"ok": false, "refusal": <code>, "detail"}` with exit 1 |
| `judge/bin/uplc-judge eval --program F --cases C [--wrapper W]` | `{"ok", "script_bytes", "version", "cap", "cases": [{"id", "result", "cpu", "mem", "fee_lovelace"}], "summary": {"n", "errors", "cpu_mean", "cpu_max", "mem_mean", "mem_max", "fee_mean_lovelace", "ref_script_fee_lovelace", "total_fee_mean_lovelace", "fits_tx"}}`. Past a time limit: `{"ok": false, "refusal": "time-limit", "detail": "time limit exceeded at case <id>"}`, exit 1 |
| `judge/bin/uplc-judge import IN --out F` | `{"ok": true, "out", "script_bytes"}` |
| `judge/bin/cases --seed N --set verify\|workload [--raw] [--classes a,b]` | `{"cases": [{"id": "<class>.<i>", "args": [{"bytes": "<pk>"}, {"bytes": "<msg>"}, {"bytes": "<sig>"}]}, …]}`, the same for the same seed; with `--raw`, `{"cases": [{"id", "pk", "msg", "sig", "expect"}]}` (hex, and `true`, `false` or `"false\|error"`) for the Python cross-check; `--classes` keeps only the named classes. A usage error, or an unknown class (the message then lists the classes and states `iface::CONTRACT`), exits 2 |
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
this challenge's (which adds the SLH-DSA generator's crates); this challenge's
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
