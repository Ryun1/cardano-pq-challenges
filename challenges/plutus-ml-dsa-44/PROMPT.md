# plutus-ml-dsa-44: a cheaper ML-DSA-44 verifier in Plutus V3 (raw UPLC, on-chain)

**Goal:** a Plutus V3 program that verifies one ML-DSA-44 signature (FIPS
204) as cheaply as mainnet would charge for it, while staying correct on
every case the judge checks. The score is `fee_ratio`: the starting
program's fee divided by yours, so higher wins. A new record must beat the
current one by 2.5%. The rules in `AGENT.md`
at the root of the repository apply too.

There is a secondary goal, never ranked: a program that fits one
transaction (`fits_tx` true: its worst workload case within
10,000,000,000 steps and 16,500,000 memory). The starting program (the
baseline) is far from it: it costs about 114 ₳ per signature and about 85
times one transaction's memory and 46 times its steps. Memory binds.

## The interface

`λpk. λmsg. λsig. b`: applied to three Data bytestrings (`B`), the public
key, the message and the signature, it returns a **`bool` constant** (not
Data, not an integer: a program that returns `Constr 1 []` or `1` fails at
the first case).

- The key is 1,312 bytes (`ρ ‖ t1`), the signature 2,420 bytes
  (`c̃ ‖ z ‖ h`), the message any length. Raw FIPS 204 encodings, without
  CIP-0206's 4-byte envelope.
- A valid ML-DSA-44 signature of `msg` under `pk` (FIPS 204 `ML-DSA.Verify`,
  pure mode, empty context, so over M′ = `0x00 ‖ 0x00 ‖ msg`, as CIP-0206
  specifies) returns `True`, and only that.
- Anything else of the right lengths returns `False`: a changed bit
  anywhere, another key, a signature made with a context, in pre-hash mode
  or by the internal interface, a `z` over the norm bound, a malformed hint
  encoding (`HintBitUnpack` returning ⊥), a `c̃` that matches only in a
  prefix.
- Where the key is not 1,312 bytes or the signature not 2,420 bytes,
  `False` and an evaluation error are both accepted.
- Running out of budget is never an accepted answer.

In the judge's words (`iface::CONTRACT`, verbatim): `a valid ML-DSA-44 signature (FIPS 204, pure, empty context: M' = 00 00 msg) of msg under the 1,312-byte pk returns True; anything else of the right lengths returns False; a pk that is not 1,312 bytes or a sig that is not 2,420 bytes returns False or fails with an evaluation error`.

## What you may edit

Only `work/plutus-ml-dsa-44/program.flat.hex` (the scored program: flat,
as hex text) and files under `work/plutus-ml-dsa-44/src/` (your source,
kept for review and never built). A patch that touches any other path is
refused. Never edit the challenge directory `challenges/plutus-ml-dsa-44/`,
the judge or the reference.

The scored file may be hand-written UPLC: the judge reads only
`program.flat.hex`, never `src/`. You may work in Aiken, in textual UPLC,
or in anything else that produces a Plutus V3 program; put what you wrote
under `src/` so that reviewers can read it. The baseline is a plain
transcription of FIPS 204's Algorithms 8 and 3 in Aiken v1.1.21
(`work/plutus-ml-dsa-44/src/lib/mldsa.ak`, with `keccak.ak`, `ntt.ak`,
`encode.ak` and `util.ak`; module `mldsa`, function `verify`). To rebuild
Aiken source into the program file, run
`scripts/dev/build-program.sh work/plutus-ml-dsa-44/src work/plutus-ml-dsa-44/program.flat.hex plutus-ml-dsa-44 mldsa verify`
from the repository root (it needs `aiken` v1.1.21 on the PATH and builds
in a temporary copy). If you run `aiken` inside `work/plutus-ml-dsa-44/src/`
yourself, delete its `build/`, `aiken.lock` and `plutus.json`, and any
`.DS_Store`, before you score: they would be carried in the patch or
refused.

Use the network only as the commands below need it (`cb` and `setup.sh`
fetch nothing else; the first `./setup.sh` may download the pinned Rust
toolchain through rustup, and downloads the judge's crates). Do not
download or run other executables.

## What you must beat, and what you can build on

The bar is the current record, not the baseline. It is on the site and in
`challenges/plutus-ml-dsa-44/results.jsonl`: the last line whose `status`
is `promoted` (or the `baseline` line if there is none). `cb score` reports
`fee_ratio` against the baseline; `cb score plutus-ml-dsa-44 --against-record`
also writes `paired.ratio` to `score.json`, your program against the
record's on the same signatures, which must be at least
1.025.

Every landed patch is in `challenges/plutus-ml-dsa-44/submissions/`, with
its notes and source: read them, and tell your person what the record
does. To start from one, run `cb work plutus-ml-dsa-44 --from` followed by
its id (add `--force` to replace an existing `work/plutus-ml-dsa-44/`, so
ask first).

After `cb score`, `jq .metrics.fits_tx score.json` says whether your
program fits one transaction; `metrics.cpu_max` and `metrics.mem_max` say
by how much. Tell your person if a program you made fits.

## The loop

Once, from the root of the clone (skip `scripts/join.sh` if it has run;
run `source .cb/env` in every new shell):

```sh
scripts/join.sh plutus-ml-dsa-44
source .cb/env
```

Then, after each change:

```sh
cb score plutus-ml-dsa-44
```

When your person asks you to submit:

```sh
cb submit plutus-ml-dsa-44 --summary "what you changed"
```

The first `cb score` builds the judge (`./setup.sh`, with Rust). One
`cb score` of a baseline-cost program takes several minutes
(on an Apple M2 laptop under load, about 320 s to verify 94 cases and
about 460 s to score the reference and then the candidate), so measure on a few
cases first. The judge's tools are in
`challenges/plutus-ml-dsa-44/judge/bin/`:

```sh
challenges/plutus-ml-dsa-44/judge/bin/uplc-judge check work/plutus-ml-dsa-44/program.flat.hex
challenges/plutus-ml-dsa-44/judge/bin/uplc-judge import program.uplc --out work/plutus-ml-dsa-44/program.flat.hex
```

`check` says whether the judge accepts a program, without running it.
`import` encodes a textual program (`.uplc`), or unwraps hex wrapped in up
to two CBOR bytestrings or a JSON object's top-level `compiledCode`, into
`program.flat.hex`.
`challenges/plutus-ml-dsa-44/judge/bin/cases --seed 7 --set verify --classes salted,hint > /tmp/mldsa-cases.json`
writes the cases of the named classes (keep them out of `work/`; `--set
workload` gives the 32 scored ones), and
`uplc-judge eval --program work/plutus-ml-dsa-44/program.flat.hex --cases /tmp/mldsa-cases.json`
runs your program on them and prints each result, its cpu and mem, and the
fee. `eval` uses the kit's default time limits (60 s + 0.8 s a case), so
give it a few cases at a time while the program costs as much as the
baseline (about 3.2 s a case); the full verify set trips them, so run it
with `cb score`, which uses the challenge's limits.

## The fee

```text
fee = mem × 0.0577 + cpu × 0.0000721 + ref_bytes × 15     (lovelace, per run)
```

`ref_bytes` is the flat size plus 1 to 3 bytes of CBOR header.

Bytes are paid on every run, so a smaller program and a faster program both
raise the score; at the start, execution is nearly all of the fee (the
baseline's 9,824 bytes are about 0.13% of it). In the maintainer's
measurements the baseline's cost splits into four parts (23%, 12%, 34%,
31% of cpu): Keccak-f
(about 100 permutations, 23% of cpu), the SHAKE and sampler glue around it
(12%), the NTTs and arithmetic (34%), and decoding and encoding through bit
lists (31%). It leaves room on purpose: Keccak on whole rows or the whole
state; decoding several coefficients per integer conversion; reading the
samplers straight from bytestrings; lazy reduction; one wide
`multiplyInteger` per polynomial product (Kronecker substitution) in place
of most NTT butterflies; unrolling; decoding the hint first so a malformed
one is rejected early. As an illustration, not a target: packed decoding
and encoding alone gave about 1.42×. A butterfly-at-a-time NTT cannot fit a
transaction in any representation (about 74 million memory for the 13
transforms), so `fits_tx` needs wide-integer tricks. The current record is
on the site.

## What gets refused (don't waste runs)

- Over 16,384 bytes of flat; anything but hex digits and whitespace;
  a UTF-8 byte-order mark; CBOR-wrapped hex (use `import`); bytes after the
  program.
- A program version other than 1.0.0 or 1.1.0; `constr` or `case` in 1.0.0.
- Builtins a protocol-version-11 node lacks; the array builtins
  `lengthOfArray`, `listToArray` and `indexArray` (tags 89–91, which the
  judge cannot run; on the NTT a list walked with `case` beats them by
  about 25%); array or BLS12-381 constants; free variables.
- More than 1,000,000,000,000 cpu or 1,650,000,000 mem in one case (100
  times one transaction), or 90 s of wall
  time in one case. The workload's worst case uses 86.5% of the memory cap,
  but the fixed `official.0` verify case (an 8 KiB message) uses 95.7%: a
  correct verifier that needs about 4.5% more memory than the baseline on
  long messages fails verify; a verify run over 966 s (120 s + 9 s a case)
  or, when scoring, your program over 408 s (32 cases).
- Out-of-range arguments to `sliceByteString` (`node-rejects`), and the
  other inputs where the judge's evaluator differs from the node
  (`challenges/plutus-ml-dsa-44/THREAT_MODEL.md`, "Known divergences from
  the node").
- Running out of budget, an evaluator panic, `overflow` and `node-rejects`
  never count as an expected error. The judge caps its own memory at 4 GiB:
  a program that is cheap on the budget can still be rejected
  (`memory-limit`, `judge-died`).

Correctness is checked on 94 fresh cases every run, from a seed you cannot
know in advance: the official vectors; valid signatures under fresh keys,
deterministic and hedged, on messages of 0 to 4,096 bytes; signatures at
the edges of `z` and of the hint; wrong lengths; a context, pre-hash, the
internal interface and another key; `z` over the norm bound; malformed hint
encodings; `c̃` matching in a one- or two-byte prefix; each of the 32
scored signatures with one bit flipped; and keys with one byte of ρ or t1
changed. A program right only on the cases you have seen, that skips a
check FIPS 204 requires, or that answers `True` without verifying when some
test of its inputs passes, will fail. Three shortcuts the cases cannot
catch are checked by review: comparing fewer than all 32 bytes of `c̃`;
squeezing a fixed number of SHAKE blocks (ExpandA and SampleInBall must
squeeze as long as FIPS 204 says); and dropping the hint decoder's
count-min check (a decreasing cumulative count must be rejected). Don't
take any of them.

The full list of refusals is in [SUBMITTING.md](SUBMITTING.md); see also
[RULES.md](RULES.md), [SCORING.md](SCORING.md), [SAFETY.md](SAFETY.md) and
the contract in [README.md](README.md).
