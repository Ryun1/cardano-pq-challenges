# plutus-ml-dsa-44

Make verifying an ML-DSA-44 signature (FIPS 204, lattice-based and
post-quantum) in a Plutus V3 script cost less in mainnet fees. A submission
is a Plutus V3 program, flat-encoded, as hex text in `program.flat.hex`.
The judge checks that it is a program a Cardano node at protocol version 11
would accept, runs it on Data arguments, checks every result and prices
each run as mainnet would. The judge was made from the UPLC kit of `cb`;
the file `KIT_VERSION` names the kit version and the one change made to it
here, the evaluation cap ("The evaluation cap" below).

This README is for anyone who wants to know exactly what is judged and how:
participants, their coding agents and reviewers. To take part, follow
`SUBMITTING.md`; a coding agent is handed `PROMPT.md`. `RULES.md`,
`SCORING.md` and `SAFETY.md` are the short versions. The section
"plutus-ml-dsa-44" below is the challenge; the sections after it are the
kit's own description of the judge, written for a challenge maker and the
same in every challenge made from the kit.

This copy is the plutus-ml-dsa-44 challenge: the program verifies one
ML-DSA-44 signature (FIPS 204), and the score is how cheaply it does so.
The secondary goal is a program that fits one transaction (see "Fitting
one transaction"). The scored file is `program.flat.hex`, and it may be
hand-written UPLC: unlike aiken-lms, the judge does not rebuild `src/`. The
section "plutus-ml-dsa-44" below describes the interface, the cases, the
baseline and its costs; the paragraphs of the kit's that described its toy
now describe plutus-ml-dsa-44.

## plutus-ml-dsa-44

This section is the challenge itself; the rest of this file is the UPLC
kit's description of the judge, which is the same in every challenge.

### The interface

A submission is `λpk. λmsg. λsig. b`: a Plutus V3 program applied to three
Data bytestrings, `B pk`, `B msg` and `B sig`, that returns `b`, a V3
`bool` constant (not Data, and not an integer). The contract:

- `pk` is 1,312 bytes, `ρ ‖ t1` (32 + 4 × 320); `msg` is any length; `sig`
  is 2,420 bytes, `c̃ ‖ z ‖ h` (32 + 4 × 576 + 80 + 4). These are the raw
  FIPS 204 encodings: the CIP-0206 envelope (`version ‖ algId ‖ kind`) is
  not part of the interface.
- A valid ML-DSA-44 signature (FIPS 204, final, `ML-DSA.Verify`) of `msg`
  under `pk`, in pure mode with an empty context, that is over
  M′ = `0x00 ‖ 0x00 ‖ msg` (the convention of CIP-0206): the program
  returns `True`, and only then.
- Anything else of the right lengths returns `False`: a changed bit
  anywhere, another key, another message, a signature made with a context,
  in pre-hash mode (HashML-DSA) or by the internal interface, a `z` over
  the norm bound, a hint encoded other than FIPS 204 allows
  (`HintBitUnpack` returning ⊥), a `c̃` that agrees with the recomputed one
  only in a prefix.
- A key that is not 1,312 bytes or a signature that is not 2,420 bytes:
  the program returns `False` or fails with an evaluation error; either is
  accepted.

Running out of budget is never an accepted answer. A result that is not a
`bool` constant fails at the first case: a program that returns its answer
as Data (`Constr 1 []`) or as an integer is refused at `official[0]`, and
the detail says what it got.

The judge states it in one line (`iface::CONTRACT`, which `judge/bin/cases`
prints when given an unknown class): `a valid ML-DSA-44 signature (FIPS
204, pure, empty context: M' = 00 00 msg) of msg under the 1,312-byte pk
returns True; anything else of the right lengths returns False; a pk that
is not 1,312 bytes or a sig that is not 2,420 bytes returns False or fails
with an evaluation error`.

### The cases

`judge/harness/src/iface.rs` builds every case from `CB_SEED` with one
ChaCha20 stream (seeded with the seed xor `0x5645_5249_4659`) and four
fresh keys, plus the workload's own key for the 32 twins in `mutation`.
Keys and valid signatures are made by RustCrypto `ml-dsa` 0.1.2
(`judge/harness/src/mldsa.rs`). The cases that need a signer with one check
removed, or a verifier's internals (`edge`, `norm`, `hint`, `ctilde`), come
from `judge/harness/src/mldsa/fips.rs`, an ML-DSA-44 written from FIPS 204
that is byte-identical to the crate on keygen and honest signing (tested on
seeds 1 to 8); every case it makes is still checked by the crate. Verify
runs 94 cases in these eleven classes, in this order, and stops at the
first failing case, so the order fixes what a wrong program reports:

| Class | Cases | Expect | What |
|---|---|---|---|
| `official` | 5 | as published | ACVP `sigVer` tcId 2 and 6 (both `False`), and CIP-0206's three ML-DSA-44 verification vectors (`True`, then a message bit flip and a signature bit flip, `False`), envelope stripped (`vectors/SOURCE.md`) |
| `salted` | 16 | `True` | fresh signatures under four fresh keys (case i uses key i mod 4), each on its own message: 32 bytes when i is even, 0 to 1,024 bytes (uniform) when it is odd; deterministic for i in 0..4 and 8..12, hedged (a drawn 32-byte `rnd`) for 4..8 and 12..16 |
| `length` | 3 | `True` | key 0, messages of 0, 1 and 4,096 bytes |
| `edge` | 5 | `True` | key 0, signatures searched for so that a decoding path hits its end (below) |
| `shape` | 6 | `False` or an evaluation error | `salted[0]`'s signature cut to 2,419 bytes, extended to 2,421 and empty; its key cut to 1,311 bytes, extended to 1,313 and empty |
| `foreign` | 4 | `False` | `salted[0]`'s message signed with the context `0x01`; in pre-hash mode (HashML-DSA with SHA-512); by `Sign_internal` over the raw message; then `salted[1]`'s valid signature checked against `salted[0]`'s key |
| `norm` | 4 | `False` | signatures from a signer with only the ‖z‖∞ < γ1 − β rejection removed: the largest \|z\| exactly γ1 − β = 130,994, positive and negative, and a `z` within 8 of ±γ1 |
| `hint` | 6 | `False` | malformed hint encodings that a decoder without FIPS 204's ⊥ checks reads as the same hint vector (below) |
| `ctilde` | 2 | `False` | a `c̃` whose recomputed `c̃′` agrees with it in exactly the first byte, then exactly the first two bytes |
| `mutation` | 36 | `False` | the 32 workload twins (below); then one bit flipped in `salted[0]`'s message, in its first byte, a random byte and its last byte (3); then `length[2]`'s 4,096-byte message with a zero byte appended, under its old signature (1) |
| `trap` | 7 | `False` | `salted[0]`'s signature under its key with one byte changed: ρ byte 0, byte 31 and a random byte; one random byte of t1 in each of its 4 polynomials |

The five `edge` cases. The FIPS 204 signer's candidates are searched (one
message, fresh `rnd`, the attempt counter continued) until one has the
shape; in the spike the five searches took about 530 candidates and 0.13 s
together on average:

| Case | Shape | Why |
|---|---|---|
| `edge[0]` `z_max` | a `z` coefficient of exactly γ1 − β − 1 | the top of the accepted range: an off-by-one norm bound |
| `edge[1]` `z_min` | a `z` coefficient of exactly −(γ1 − β − 1) | the same, negative |
| `edge[2]` `hint_heaviest` | a hint of exactly ω = 80 ones | a full hint: index and count arithmetic at their end |
| `edge[3]` `hint_lightest` | the lightest hint of 256 candidates (about 42 ones) | short hint polynomials |
| `edge[4]` `decompose_wrap` | a hinted coefficient where Decompose's `r⁺ − r0 = q − 1` wrap fires | the special case of FIPS 204 Algorithm 36 |

The six `hint` cases. Each starts from a valid signature and changes only
the encoding of its hint; FIPS 204 Algorithm 21 (`HintBitUnpack`) returns
⊥ on each, and a decoder with those checks removed reads the same hint
vector, so everything else verifies. They are FIPS 204's
strong-unforgeability checks: a verifier that skips them accepts mauled
copies of real signatures. Five are made from the first `salted` signature
whose hint weight is below ω − 1 (`salted[0]` on nearly every seed):
`unordered_first` and `unordered_last` (two indices swapped in the first
and in the last polynomial with two or more), `repeat` (the first index
repeated, later counts raised by one), `tail_first` and `tail_last` (a
non-zero byte in the first and in the last unused index slot). The sixth,
`count_over_omega`, sets the last cumulative count to ω + 1 on a base key 0
searches for, so that a decoder reading indices from the whole field reads
the same vector.

The `ctilde` cases. A random `z` (within the bound), a random valid hint
and a random 32-byte message are fixed, and `c̃` is redrawn until the
`c̃′` a verifier recomputes agrees with it in exactly the first byte (about
2^8 tries), then exactly the first two (about 2^16 tries: about 1.4 s on
average, 4.6 s at the worst of 20 runs measured). A
verifier that compares only a one- or two-byte prefix accepts them. A trap
for three bytes or more would take about 2^24 tries a run, too many, so a
shorter comparison of three bytes or more is left to review ("What the
cases cannot catch" below).

The workload twins. `cb` gives verify and bench the same seed in a run, so
verify builds the 32 signatures bench is about to score, and each appears
in `mutation` with its key and message unchanged and one bit of its
signature flipped. Twins 0 to 12 take the signature's 13 regions in order
(`c̃`; each of the four `z` polynomials; each hint polynomial's index bytes;
each of the four count bytes); twins 13 to 31 each take a region at
random. They are there for a shortcut valid cases cannot expose: a program
that answers `True` at once when some cheap test of its inputs passes (a
key byte below a threshold, an odd message length) and verifies honestly
otherwise. A test that fires on a workload signature fires on its twin
too, where `True` is wrong; a test that never fires on the workload saves
nothing.

The key traps. A verifier that computes `tr` or μ over the wrong bytes
needs no trap: it rejects every valid signature in `salted`. The `trap`
cases catch one that reads only part of ρ or t1 when expanding the key.
ExpandA cannot be skipped (ρ is fresh per key), and a verifier that caches
Â for a known key fails because keys are fresh.

The workload `bench` scores is 32 valid signatures under another fresh key
(`ChaCha20Rng::seed_from_u64(seed)`), drawn as the maker's unpublished
prototype (the spike) drew them: the message is 32 bytes for even cases and
0 to 1,024 bytes (uniform) for odd ones, signed in hedged mode with the
32-byte `rnd` taken from the seed. Every one expects `True`. Seed 1000's
workload is the spike's first 32 signatures, byte for byte
(`judge/harness/tests/mldsa_iface.rs`). The workload is 32 signatures, not
64 as in plutus-slh-dsa, because one baseline case takes about 3.2 s to
evaluate ("Time limits" below). `judge/bin/cases --seed N --set
verify|workload [--raw]` prints either set as a cases file for
`uplc-judge eval` and `differential`, each case's arguments the key, the
message and the signature as hex bytes (ids `<class>.<i>`; verify and bench
name the same case `<class>[<i>]`); `--raw` prints the byte strings and the
expectation alone, and `--classes a,b` keeps only the named classes.

Every expectation is checked three ways: by the crate, by the FIPS 204
module, and by an independent Python verifier written from FIPS 204
(`judge/crosscheck/mldsa_ref.py`, standard library only, `hashlib`'s SHAKE):
the harness tests check every verify and workload case of seeds 1 to 3 with
all three (`every_expectation_agrees`). The Python verifier also gives the
right answer on all 60 ML-DSA-44 ACVP `sigVer` cases, each through its own
interface (context, pre-hash, internal, external μ), and with one check
relaxed (`--lax hint`, `norm`, `prefix1`, `prefix2`) it accepts exactly the
class that check is for, which shows each trap class tests what it claims.
`judge/crosscheck/openssl-check.sh` checks the generator against OpenSSL
3.5 or later, locally (CI's runner has no ML-DSA in its OpenSSL).

Two kinds of evidence show that the classes catch wrong verifiers. The
programs in `preflight/broken/` are real programs, the baseline with one
shortcut each, run through the real judge; each must fail verify
(`cb preflight`), and `judge/harness/tests/mldsa_broken.rs` pins where
verify refuses each on seed 1 (its ignored slow test, about 11 minutes):

| Patch | What is wrong | Refused at (seed 1) |
|---|---|---|
| `no-norm-check` | never checks ‖z‖∞ < γ1 − β | `norm[0]`: expected false, got true |
| `lax-hint` | decodes the hint without FIPS 204's three checks (count bounds, order, zero tail) | `hint[0]`: expected false, got true |
| `off-by-one` | checks ‖z‖∞ ≤ γ1 − β, accepting a z exactly at the bound | `norm[0]`: expected false, got true |
| `partial` | compares only the first 2 bytes of `c̃` and `c̃′` | `ctilde[1]`: expected false, got true |
| `tr-of-rho` | tr = H(ρ) instead of H(pk) | `official[2]`: expected true, got false |
| `msg-prefix32` | μ over only the first 32 bytes of the message | `official[2]`: expected true, got false |
| `constant` | always returns `True` | `official[0]`: expected false, got true |

`tr-of-rho` and `msg-prefix32` fail at `official[2]` (CIP-0206's vector,
the only valid official one, with a 47-byte message) because `official`
comes first; `salted`, `length` and `edge` catch them too.

And `judge/crosscheck/mldsa_mutants.py` is a second ML-DSA-44 verifier in
Python, written apart from `mldsa_ref.py`, with 32 switches, each a
shortcut a cheaper verifier might take. The test
`every_shortcut_fails_a_case_on_every_seed` (`mldsa_mutants.rs`) requires
the unmutated model to pass every case, and 25 of the switches to fail a
verify case on every seed from 1 to 8: dropping or loosening the norm check,
the fully lax hint decoder and dropping the hint's order or tail check, a
one- or two-byte `c̃` prefix, tr over ρ, μ over the first 32 or 1,024
bytes, no M′ prefix or also accepting a context, pre-hash or the internal
interface, skipping Decompose's wrap, trailing key or signature bytes,
a constant `True`, an error for `False`, memorising, and the `skip_if_*`
shortcuts (answer `True` when one byte or the message length passes a
cheap test). Six are listed as not caught and must survive every seed: a
three- or four-byte `c̃` prefix, fixed 5-block ExpandA, fixed 1-block
SampleInBall, and dropping only the hint's count-min or only its count-max
check (THREAT_MODEL.md says why for each). One more, Decompose's wrap
without the −1 on r0, is listed as not wrong: it changes no verdict.

The five official vectors are also self-tests of the judge: the crate, the
FIPS 204 module, the Python verifier and the baseline must each give the
published answer on all five. As verify cases they catch only a misread
spec, since a fixed input adds nothing against a program that can memorise
it; the salted classes carry the weight. `vectors/SOURCE.md` records the
sources, their commits and the selection: of ACVP's 60 ML-DSA-44 `sigVer`
cases, only tcId 2 and 6 are pure with an empty context.

### What the cases cannot catch

Three shortcuts no per-run case can expose. All are review items: the
maintainer reads every promotion ("What does a large outlier (+100%)
trigger?" in `THREAT_MODEL.md`, which also says what taking such a record
down involves).

- **A partial `c̃` comparison of three bytes or more.** `ctilde` traps one-
  and two-byte prefixes. A trap for k bytes takes about 2^(8k) tries to
  grind, so three bytes or more cannot be made per run. The final
  comparison must cover all 32 bytes of `c̃`.
- **Fixed-length squeezing.** ExpandA needs 5 SHAKE128 blocks for a
  polynomial on every key seen (1,024 polynomials in the spike, no sixth
  block), and SampleInBall 1 SHAKE256 block on every signature seen. A
  verifier that squeezes exactly 5 blocks per polynomial, or 1 block for
  SampleInBall, is wrong on the keys or signatures that need more. A sixth
  ExpandA block needs at least 25 rejections in a polynomial and a second
  SampleInBall block about 90; such inputs are too rare to generate or
  grind per run, so this is left to review too. It is a correctness bug of
  negligible probability rather than a forgery, but it is still wrong, and
  a record must squeeze as long as FIPS 204 says.
- **Dropping HintBitUnpack's count-min check** (a cumulative count that
  decreases). A verifier without it accepts a second encoding of a
  signature whose hint polynomial i ≥ 1 is empty: about 2^-21 to 2^-22 of
  honest signatures, and a malicious signer could grind one in about 25
  minutes. That is a strong-unforgeability gap, not a forgery of a new
  message. No per-run case traps it (it would need a pre-ground fixed
  vector), so a record's verifier must keep the count-min check. Dropping
  only the count-max check is harmless when the order and count-min checks
  stay: the decoded weight is then over ω = 80, which no valid signature
  has, and any other hint vector changes w1′, so `c̃` fails.

Two classes the original plan had were dropped, because the spike showed
they cannot be generated: an `edge` signature whose hint ones all sit in
the last polynomial, and a `hint` case whose cumulative count decreases
between polynomials. Both need a hint polynomial with no ones, which
honest signing almost never gives (about 2^-21 to 2^-22 of signatures for
some polynomial i ≥ 1): 0 of 480,000 polynomials (120,000 signatures) in
the spike had an empty hint polynomial, whose mean weight is about 15.7. A
decreasing count still makes a strict decoder reject, but it gives a lax
decoder a different hint vector, so it would not isolate the check.

### Scoring

`fee_ratio` is the reference's total fee over the workload divided by the
candidate's (see "Scoring" below): per run, the execution fee plus 15
lovelace per byte of the program wrapped once as a CBOR bytestring. The
reference is the baseline. A submission must beat the record by at least
2.5% (`min_improvement_bips =
250`). An optimised variant from the maker's spike (packed decoding and
encoding, `fee_ratio` about 1.415) varied by 17.5 bips over ten seeds
(1000 to 1009, 32 cases each: 1.41399 to 1.41574, standard deviation
0.00059); five times that is 88 bips, below the 250-bip floor, so the
floor is the bar.
`fits_tx` is reported, never ranked.

### The evaluation cap

The kit evaluates each case under 10 times one transaction's limits. Here
the cap is 100 times (`EVAL_CAP_FACTOR = 100` in `judge/kit/src/costs.rs`,
recorded in `KIT_VERSION`): 1,000,000,000,000 steps and 1,650,000,000
memory per case. The plain baseline needs at least 87 times: in the spike
its costliest signature on seed 1000 used 1,427,996,983 memory, 86.5 times
one transaction's 16,500,000 (and 46.9 times its steps). Under the kit's
10× cap the reference itself would run out of budget on every full
verification. 100×
leaves about 15% room above the baseline's worst workload case, but only
4.3% above its heaviest verify case, the fixed `official.0` with an
8,192-byte message ("Time limits" below). Running out of that
budget is never an accepted answer, so a program must stay below the cap
on every case, valid or not.

### Fitting one transaction

The secondary goal is a program that fits one transaction: `fits_tx` true, meaning its worst workload case is within 10,000,000,000 steps and 16,500,000 memory. It is not ranked and nothing enforces it; the first valid submission whose row in `results.jsonl` has `fits_tx` true has reached it.

The baseline is far from it: about 85 times one transaction's memory and
46 times its steps on average, and memory binds. The kit rejects a
candidate that does not fit only when the reference fits
(`exceeds-tx-limits`); here the reference does not, so a program that does
not fit can score, land and hold the record.

The site marks it at a score of 62.75 (target `fits-one-tx`). A program
whose worst case fits one transaction costs at most 1,673,050 lovelace to
run (0.0577 × 16,500,000 + 0.0000721 × 10,000,000,000), plus 147,360 for
the baseline's 9,824 bytes at 15 lovelace a byte, 1,820,410 in all;
the reference's mean fee on the seed-1000 workload, 114,225,659 lovelace,
is 62.75 times that. Each extra 1,000 bytes lowers it by about 0.5.
It is necessary, not sufficient: the score is a mean over the workload and
fitting is about the worst case, so a program can score above it and still
not fit; `fits_tx` decides.

Fitting will not come from the baseline's shape. In the spike, one NTT
butterfly costs at least 5,571 memory with the cheapest list code, and a
verification needs about 13 transforms × 1,024 butterflies, about 74
million memory, 4.5 times one transaction, before any hashing or decoding.
A program that fits needs wide-integer tricks (several coefficients in one
`multiplyInteger`, Kronecker substitution) rather than a butterfly at a
time.

A program over about 16,000 bytes could not be published as a reference
script: the transaction that publishes it is itself capped at 16,384
bytes. The judge accepts programs up to 16,384 bytes, so this too is
reported (`script_bytes`), not enforced.

### The array builtins

Mainnet has had `lengthOfArray`, `listToArray` and `indexArray` (flat tags
89–91) at protocol version 11. The judge's evaluator, the `uplc` crate
1.1.24, cannot run them, so the judge refuses a program that uses them, or
holds an array constant, when it reads it (`builtin`). For this challenge
that costs little. The spike measured one NTT layer (128 butterflies over
256 coefficients) in hand-written UPLC with the costs of the pinned cost
model:

| How the coefficients are read | cpu per butterfly | mem per butterfly | lovelace per butterfly |
|---|---|---|---|
| a builtin list walked with protocol-version-11 `case` on lists | 1,448,477 | 5,571 | 425.9 |
| an array, `indexArray`, looping with `case` on a bool | 2,377,203 | 6,940 | 571.8 |
| a builtin list with `headList` and `tailList` | 2,393,650 | 8,103 | 640.1 |
| one bytestring, 3 bytes a coefficient | 4,393,722 | 14,125 | 1,131.8 |

On the NTT's sequential and strided reads, the list walked with `case` is
about 25% cheaper than `indexArray`, and `listToArray` of 256 elements
costs about 6.36 million cpu each time a layer's output must become an
array again. Arrays win only on random access (one `indexArray` costs
312,010 cpu and 532 mem at any index, against 260,711 to 759,746 cpu for
`case` after `dropList` at index 0 to 255), and an ML-DSA-44 verifier is
almost entirely sequential. If the judge learns the array builtins later,
that is a change of the judge, announced in this file.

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

The wrapper (`judge/wrapper/wrapper.uplc`) is a *stateless lock*: a Plutus
V3 spending validator `λf. λctx. …` that the judge applies to the candidate
as `f`. The locked output's inline datum is `B pk`; the redeemer is
`B sig`. ML-DSA keeps no state, so nothing is carried on. It:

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
<n>` prints them.

The baseline inside the wrapper on `wrapper_cases(1)` accepts all four
spends at 458,570,535,845 to 460,274,171,621 steps and 1,397,480,412 to
1,403,068,571 memory a spend (means 459,445,053,344 and 1,400,345,677).
Its `fidelity_wrapper_fee` there is 114,075,318.909 lovelace, of which
113,925,933.909 is execution and 149,385 the reference-script fee of both
scripts (15 × (9,827 + 132) charged bytes: the baseline's 9,824 bytes of
flat and the wrapper's 130, each with its CBOR header).
`baseline_in_wrapper` in `judge/harness/tests/mldsa_wrapper.rs` pins these.
On seed 1000, the seed of the `bench/run` example, the reference's
`fidelity_wrapper_fee` is 113,591,092.406 lovelace (113,441,707.406 of
execution; `bench_reports_the_wrapper_fee`).

The metric leaves out the size fee of the transaction that carries the
signature and the key: at 44 lovelace a byte, the signature's 2,420 bytes
cost about 0.11 ₳ and the key's 1,312 bytes about 0.06 ₳ if the
transaction carries it (inside Data, a bytestring over 64 bytes is split
into 64-byte chunks, which adds a little). No metric includes either.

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

`baseline/program.flat.hex` is a plain transcription of FIPS 204's
verification (Algorithms 8 and 3) in Aiken v1.1.21, written for clarity:
`baseline/src/lib/keccak.ak` (Keccak-f[1600] unrolled one lane at a time,
lanes as 8-byte bytestrings, and the SHAKE128/256 sponge), `ntt.ak` (the
NTT and its inverse, Algorithms 41 and 42, a polynomial as a list of 256
integers walked block by block), `encode.ak` (the decoders and encoders,
bit packing through bit lists as FIPS 204 writes it), `mldsa.ak` (ExpandA,
SampleInBall, Decompose and UseHint, Verify) and `util.ak`; no stdlib. The
entry point is `mldsa.verify`; a key or signature of the wrong length
returns `False` at almost no cost. 9,824 bytes of flat (9,827 charged). It
is also the reference. On the workload of seed 1000:

| Per signature | cpu | mem |
|---|---|---|
| Mean | 460,264,020,931 (46.0 × one transaction) | 1,401,962,182 (85.0 ×) |
| Worst | 469,196,614,399 (46.9 ×) | 1,427,996,983 (86.5 ×) |
| One transaction | 10,000,000,000 | 16,500,000 |

The fee per run is 114,078,253.83 lovelace of execution plus 147,405 for
the script's 9,827 charged bytes: 114,225,658.83 lovelace.

That is about 114 ₳ a signature, almost all of it execution: in the spike,
memory was about 71% of the fee and steps 29%. Its cost, measured on one
signature in the spike, splits into four parts (23%, 12%, 34%, 31% of
cpu):

| Part | Share of cpu | Share of mem |
|---|---|---|
| Keccak-f[1600] (about 100 permutations: ExpandA 80, `tr` 10, μ 1 to 9, SampleInBall 1, `c̃′` 7) | 23.0% | 21.2% |
| The SHAKE and sampler glue (absorbing, squeezing, the 3-byte rejection loop, SampleInBall's list updates) | 12.1% | 12.2% |
| The NTTs and the arithmetic (13 transforms, the pointwise products, UseHint, the norm) | 33.6% | 34.2% |
| Decoding and encoding (pkDecode, sigDecode with the hint, w1Encode) | 31.3% | 32.4% |

It is deliberately this naive. What it leaves for participants: Keccak as
whole-row or whole-state bytestring operations (θ, χ and ι on all five
lanes of a row at once); decoding and encoding several coefficients per
`byteStringToInteger` or `integerToByteString` instead of bit lists;
reading the samplers' output straight from bytestrings; lazy reduction
(q < 2^23, so many sums and products can skip `modInteger`); packing a
polynomial into one integer and multiplying with one `multiplyInteger`
(Kronecker substitution) in place of most of the NTT work; unrolling, as
every loop bound is fixed; decoding the hint first, so that a malformed
one is rejected before the rest is decoded. As an illustration of how the
score moves, not a target: in the spike, the decoders and `w1Encode`
reading 4 coefficients per integer conversion, and nothing else changed,
gave `fee_ratio` ≈ 1.42 on 64 signatures of seed 1000. The bar is the
current record: it is the last `promoted` line of `results.jsonl` and is
shown on the site (`SUBMITTING.md`, "What you must beat, and what you can
build on").

The site shows three reference points beside the scores (`[[targets]]` in
`challenge.toml`):

| Target | Score | How it is derived | Comparable |
|---|---|---|---|
| `fits-one-tx` | 62.75 | The reference's mean fee over the most a program that fits one transaction can cost (1,673,050 lovelace of execution plus the baseline's script bytes); see "Fitting one transaction" | yes: a lower bound for a fitting program of the baseline's size, necessary, not sufficient |
| `keccak-floor` | 4.53 | About 100.8 Keccak-f[1600] permutations per verification at the baseline's cost per permutation (1.068e9 steps, 3.00e6 memory: 250,103 lovelace), 25.2 million lovelace in all | no: the permutations alone, with no script bytes and none of the work around them; a cheaper permutation would raise it |
| `cip-0206-builtin` | 1886.0 | CIP-0206's 0.84 ms for a native ML-DSA-44 verify, as 840,000,000 steps at one step a picosecond (60,564 lovelace), no memory, no script bytes | no: a convention, not a costing; a real builtin's cost would be calibrated from benchmarks |

### The source and the scored program

The scored file is `program.flat.hex`. It may be hand-written UPLC; `src/`
is kept for review and never built. This is the rule of plutus-slh-dsa, not
of aiken-lms (whose judge rebuilds `src/` with a pinned Aiken and refuses a
program that is not exactly that build): the best ML-DSA programs are
likely to be written below Aiken, and the judge checks the program's
answers, not how it was made. Put the source you wrote, in whatever form,
under `src/` so that reviewers can read it.

### `sliceByteString` and the judge's guard

A verifier slices its inputs constantly. The judge is the `uplc` crate
1.1.24 plus guards: when a run returns a value and the program holds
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
scripts/dev/build-program.sh challenges/plutus-ml-dsa-44/baseline/src out.hex plutus-ml-dsa-44 mldsa verify
```

`out.hex` is byte-identical to `baseline/program.flat.hex` (sha256 of the
flat bytes `024c04491f0bc74163a6b3d8824b6fced061d2c7ce671fbb2d57606c3a1a6dd4`);
`baseline/src/README.md` has the details. CI never builds Aiken: it scores
the committed hex.

### What never changes

`judge/kit/` (`uplc-kit`, the generic judge and `uplc-judge`) and the
generic harness (`harness/src/lib.rs`, `src/bin/verify.rs`,
`src/bin/bench.rs`, `src/bin/wrapper-cases.rs`) are the kit's, the same in
every challenge, but for the evaluation cap (`EVAL_CAP_FACTOR`, 100 here).
The reference, the cost model and the cases are the maintainer's. A
submission changes only `program.flat.hex` and `src/`.

No file describes the kit's toy any more. The Haskell differential's fixed
inputs are plutus-ml-dsa-44's own: `programs/` holds `baseline.flat.hex` (the baseline) and the seven broken
programs, one per `preflight/broken/<name>.patch`, each that patch's
`program.flat.hex`; `toy-cases.json` holds five verify cases of seed 1,
byte for byte: `salted.0` (a valid signature), `length.0` (an empty
message), `shape.1` (a signature one byte too long), `foreign.0` (signed
with a context) and `hint.0` (a malformed hint encoding).
`judge/harness/tests/differential_files.rs` pins both.
`sample/` keeps the kit's toy program on two toy cases: the kit's own test
pins those files, and `run-ci.sh` runs them only as a raw check of the
executable. No file carries the kit's toy marker (KIT-TOY in square
brackets), which `cb preflight` (from `cb` 0.2.0) reports as a placeholder.

## Layout

| Path | What it is | Who edits it |
|---|---|---|
| `challenge.toml` | Patch mode, `family = "resource"`, `kit = "uplc"`, objective `fee_ratio` (maximise), `min_improvement_bips = 250`, three `[[targets]]` reference points for the site | the maker (slug, status) |
| `README.md` | This file | the maker |
| `SUBMITTING.md` | How to submit (patch mode, `scripts/join.sh`, `cb score`, `cb submit`) | the maker |
| `RULES.md`, `SCORING.md`, `SAFETY.md` | The rules, the scoring and the safety case in short, for participants | the maker |
| `PROMPT.md` | The prompt a participant's coding agent is given | the maker |
| `THREAT_MODEL.md` | Answers `cb`'s threat-model questions; preflight checks every one is answered | the maker |
| `context.toml` | Why the challenge matters, for the public site | the maker |
| `.gitignore` | `judge/bin/`, `judge/target/` | nobody |
| `setup.sh` | Builds `judge/` once per source hash into a cache and copies `uplc-judge`, `verify`, `bench`, `wrapper-cases` and `cases` into `judge/bin/` | nobody |
| `verifier/run` | `cb`'s verify command: runs `judge/bin/verify` | nobody |
| `bench/run` | `cb`'s score command: runs `judge/bin/bench` | nobody |
| `baseline/program.flat.hex` | The tree every patch applies to: the program participants start from | the maker |
| `baseline/src/` | Its source, kept for review and never built: an Aiken v1.1.21 project (`lib/mldsa.ak`, `keccak.ak`, `ntt.ak`, `encode.ak`, `util.ak`, the tests `keccak_tests.ak` and `ntt_tests.ak`, `README.md`) | the maker |
| `reference/program.flat.hex` | The program whose fee is the ratio's numerator; never edited by a submission | the maker |
| `preflight/broken/` | Seven patches (`no-norm-check`, `lax-hint`, `off-by-one`, `partial`, `tr-of-rho`, `msg-prefix32`, `constant`, each a `.patch`; `cb preflight` requires `constant`, `off-by-one` and `partial`): patches that must each fail verify, each a wrong verifier (source change and rebuilt hex) | the maker |
| `vectors/` | The five official vectors (ACVP `sigVer` tcId 2 and 6, and three CIP-0206 cases) in `official.json`, trimmed copies of the upstream files (all 60 ML-DSA-44 ACVP `sigVer` cases), `extract.py` and `SOURCE.md`: the `official` class, and self-tests of the judge | the maker |
| `judge/Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml` | The judge workspace (`kit`, `harness`), Rust 1.97.1, `uplc =1.1.24` | only to add a harness dependency |
| `judge/kit/` | `uplc-kit`, the generic judge, and the `uplc-judge` command | never |
| `judge/harness/src/lib.rs`, `src/bin/verify.rs`, `src/bin/bench.rs`, `src/bin/wrapper-cases.rs` | The generic `verify`, `bench` and `wrapper-cases` | never |
| `judge/harness/src/mldsa.rs`, `src/mldsa/fips.rs`, `src/bin/cases.rs` | The ML-DSA-44 case generator (over RustCrypto `ml-dsa` 0.1.2), the FIPS 204 module with its patched signers, the hint mauler and the `c̃` grinder, the official vectors, and `cases`, which prints the cases for the differential and the cross-check | the maker |
| `judge/harness/src/iface.rs` | The adapter: which cases run and what each must return, and the wrapper's cases (`wrapper_cases`) | the maker |
| `judge/wrapper/` | `wrapper.uplc` and `wrapper.flat.hex`: the spending validator `bench` runs the candidate inside, for `fidelity_wrapper_fee`: plutus-ml-dsa-44's stateless lock (see "Fidelity") | the maker: replace or delete |
| `judge/harness/tests/mldsa_gen.rs`, `mldsa_iface.rs`, `differential_files.rs`, `judge_bounds.rs`, `mldsa_mutants.rs`, `mldsa_broken.rs`, `mldsa_wrapper.rs` | The adapter's tests: the generator, the patched signers and the official vectors; the cases and their cross-check; the differential's inputs; the run scripts' bounds; the modelled wrong verifiers, the broken patches, the wrapper and its cases | the maker |
| `judge/crosscheck/` | The independent Python verifier every expectation is checked against (`mldsa_ref.py`) and the modelled wrong verifiers (`mldsa_mutants.py`, 32 switches, 25 of which the classes must catch on every seed tried), standard library only; `openssl-check.sh`, a cross-check against OpenSSL 3.5 or later, run locally by the maintainer, never in CI | the maker |
| `judge/harness/tests/time_limits.rs` | The time-limit measurements (ignored test) | never |
| `judge/cost-model/` | `plutusv3-costs.json` and `mainnet.json` (the pinned mainnet cost model and prices), `SOURCE.md`, `NODE_LIMITS.md`, `check-koios.sh` | only to re-pin (below) |
| `judge/differential/` | The Haskell differential: `uplc.pin`, `fetch-uplc.sh`, `run-ci.sh`, `report.pl`, `toy-cases.json`, `programs/`, `probes/`, `divergence/`, `divergence-probes.txt`, `sample/` | the maker: `toy-cases.json`, `programs/`, `sample/` and the toy's results in `run-ci.sh` |

## What to replace

1. `judge/harness/src/iface.rs`: `verify_cases(seed)` and `workload(seed)`,
   each returning `Vec<Case>`. A `Case` is a class name (used in messages and
   counts, reported in the order first seen), the Data arguments, and an
   `Expect`: `Int`, `Bool`, `Error`, `IntOrError` or `BoolOrError`.
   - Salt the verify cases from the seed, so a program that is right only on
     cases it could know in advance fails. plutus-ml-dsa-44 draws every case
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
6. `preflight/broken/*.patch`: at least three patches against the new
   baseline, each a wrong program that verify must refuse; `cb preflight`
   requires `constant.patch`, `off-by-one.patch` and `partial.patch`.
   Make each with `cb work <slug>` and `cb patch <slug> --id <id> --summary
   "broken: …"` (see `SUBMITTING.md`), which write its `Challenge:` line, then
   move it from `submissions/<id>.patch` to `preflight/broken/<name>.patch`.
7. `judge/differential/programs/`, `toy-cases.json` and `sample/`, and the
   expected results in `run-ci.sh` (in the kit as shipped, `sample/` and
   `run-ci.sh` carry the KIT-TOY marker, in square brackets; plutus-ml-dsa-44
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

In plutus-ml-dsa-44 the wrapper is the stateless lock and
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

In plutus-ml-dsa-44 that code is `harness/src/iface.rs`,
`harness/src/mldsa.rs`, `harness/src/mldsa/fips.rs`, `harness/src/bin/cases.rs` (a binary the kit does not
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

plutus-ml-dsa-44 raises its limits in the adapter (`iface::TIME_LIMITS`):
90 s per case, and in total 120 s + 9 s per case. So verify's limit is
966 s (94 cases), each program's bench limit 408 s (32 cases), and the
wrapper's phase 156 s (4 cases). The kit's defaults are sized for cases far
below the evaluation cap; here an honest case sits near it (the baseline's
costliest workload case uses 86.5% of the 100× memory cap, and its
costliest verify case 95.7%) and takes seconds, not milliseconds: 3.16 s a
valid case on an idle Apple M2 laptop. Scaled by memory, a correct program
of the baseline's kind at the cap takes about 3.75 s a case. The limits
give 2.5 times that per run on the laptop (verify 2.5 × 94 × 3.75 = 881 s,
a bench phase 2.5 × 32 × 3.75 = 300 s), taking a 2-vCPU GitHub runner as
twice as slow: about 705 s of 966 s and 240 s of 408 s at the cap there.
On the laptop with the load average near 10 from other jobs, the
baseline's `verifier/run` (CB_SEED=1) took 319.7 s and its `bench/run`
(CB_SEED=1000, reference, candidate and wrapper) 461.7 s. They have not
been measured on the ubuntu-24.04 runner; the runner figures above are
estimates. In all, verify has 966 s and bench 408 + 408 + 156 = 972 s,
inside `cb`'s 3,600 s; the binding limit is the 45-minute Submission score
job (Accept's score job has 75 minutes); the worst case is about 1,938 s of limits plus the build.

What these limits do not cover:

- The memory scaling assumes a candidate spends its budget the way the
  baseline does. Scaled by cpu instead, a case at the cap takes about 6.8 s,
  which the 45-minute job cannot accommodate: a correct candidate that is
  mostly cpu near the step cap could exceed the limits on a runner.
- The heaviest verify case is the fixed `official.0` (ACVP's acvp2, an
  8,192-byte message, expected `False`), at 95.7% of the memory cap on
  every seed; the seed-dependent maxima are lower (`length.2` at most
  90.7%, `edge` at most 85.4%). So a correct verifier that uses more than
  about 4.5% more memory than the baseline on an 8 KiB message runs out of
  budget and fails verify.
- A program that loops consing onto a list is quadratic in the judge's
  evaluator (it copies the list on every cons): about 29 minutes at the
  cap. The 90 s per-case limit stops it, as the candidate's failure.
- In Accept, a claim that ends `infra_failed` is scored once more from
  scratch inside the same 75-minute job (`scripts/ci/score.sh`), so the
  second run gets only what the first left; a job that runs out of time
  leaves no claim, which is recorded as `infra_failed`.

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
allow can still trip `eval`. Here it does: the full verify set of 94
cases takes about 300 s with the baseline, and `eval`'s default allows
60 + 0.8 × 94 = 135 s. Participants should check the full set with
`cb score`, which uses the challenge's limits, and give `eval` a few cases
at a time.

## Scoring

Each case is run with an evaluation budget of 1,000,000,000,000 cpu and
1,650,000,000 mem: in the kit 10 times the mainnet per-transaction limit,
here 100 times ("The evaluation cap" above). The fee of one
run is what a transaction that holds the program as a reference script pays
to run it once:

    fee = mem × 0.0577 + cpu × 0.0000721 + ref_bytes × 15   (lovelace)

`ref_bytes` is the flat program wrapped once as a CBOR bytestring: its length
plus 1 byte below 24 bytes, 2 below 256, 3 below 65,536. `fee_ratio` is the
reference's total fee over the workload divided by the candidate's, from
exact integer sums. A smaller program and a cheaper-to-run program both raise
it; trading size for steps is the game. `exec_fee_ratio` (execution fees
only) is reported beside it and does not rank.

For plutus-ml-dsa-44, on the workload of seed 1000, the baseline (9,824
bytes) pays 114,078,253.83
lovelace per run to execute plus 9,827 × 15 = 147,405 for its bytes,
114,225,658.83 lovelace in all. Its bytes
are about 0.13% of its fee, so at the start execution is nearly the whole
game; as programs get cheaper, size matters more. As an illustration of the
mechanics (not a target), the spike's integer-packing variant described in
"The baseline" above (9,884 bytes) gave `fee_ratio` ≈ 1.42 on 64
signatures of seed 1000: its 60 extra bytes cost far less than its cheaper
execution saves.

`fits_tx` reports whether the costliest case fits one transaction (at most
10,000,000,000 cpu and 16,500,000 mem); it does not rank. When the
reference's costliest case fits and the candidate's does not, `bench`
rejects the candidate (exit 1, `exceeds-tx-limits: the candidate's largest
workload case (cpu C, mem M) does not fit in one mainnet transaction (cpu
10000000000, mem 16500000); the reference's does`): a script no transaction
can run is not a record. If the reference does not fit either, `fits_tx` is
only reported. In plutus-ml-dsa-44 the reference does not fit, so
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
| `verifier/run` | Exit 0: `{"ok": true, "detail": "N cases passed: <class> n, …", "cases": N}` (plutus-ml-dsa-44: `"94 cases passed: official 5, salted 16, length 3, edge 5, shape 6, foreign 4, norm 4, hint 6, ctilde 2, mutation 36, trap 7"`, 94). Exit 1, the candidate failed: `{"ok": false, "detail": "<class>[i]: expected …, got …", "cases": N}`, `{"ok": false, "detail": "program refused (<code>): …"}`, `{"ok": false, "detail": "cannot read candidate/program.flat.hex"}`, `{"ok": false, "detail": "time limit exceeded at <class>[i]"}`, `{"ok": false, "detail": "memory-limit: …"}` or `{"ok": false, "detail": "judge-died: …"}`. Exit 2, the judge or its environment: `{"ok": false, "infra": true, "detail": …}` (a missing or bad `CB_SEED`, the cost model, a case argument past a node limit, a time limit before the first case, a judge fault) |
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
this challenge's (which adds the ML-DSA generator's crates); this challenge's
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
