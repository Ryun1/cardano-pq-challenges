# Task: a cheaper Plutus V3 program for plutus-slh-dsa

You are improving one Plutus V3 program. Your goal is to maximise
`fee_ratio`: the mainnet fee of running the reference program over a
workload, divided by the fee of running yours, while your program stays
correct on every case the verifier checks.

## The program and its interface

The program is applied to Data arguments and must return the expected value.
In this toy it takes two arguments, each a Data integer (`I n`), and must
return their sum as an integer (not as Data). An argument that is not a Data
integer must make it fail with an evaluation error. It must be right for
integers of any size; the cases use arguments in [−2^62, 2^62), so sums of
at most 2^63 in magnitude. [KIT-TOY]

The verifier runs fixed edge cases, cases drawn from a seed you cannot know
in advance (`CB_SEED`, fresh per run), and malformed inputs. A program that
is right only on the cases you have seen will fail. [KIT-TOY]

## What you may edit

Edit only `work/plutus-slh-dsa/program.flat.hex` (the scored program, the flat
encoding as hex text) and files under `work/plutus-slh-dsa/src/` (your source, kept
for review, never built or read by the judge). Never edit anything else: not
the challenge directory `challenges/plutus-slh-dsa/`, not the judge, not the
reference, and no other file in the repository. A patch that touches any
other path is refused.

Use the network only as the commands below need it (`cb` and `setup.sh`
fetch nothing else; the first `./setup.sh` may download the pinned Rust
toolchain through rustup, and downloads the judge's crates). Do not download or run other executables.

## Commands

Run from the repository root:

    cb work plutus-slh-dsa                                   # copy the baseline to work/plutus-slh-dsa/
    (cd challenges/plutus-slh-dsa && ./setup.sh)             # build the judge once
    challenges/plutus-slh-dsa/judge/bin/uplc-judge check work/plutus-slh-dsa/program.flat.hex
    challenges/plutus-slh-dsa/judge/bin/uplc-judge import <prog.uplc> --out work/plutus-slh-dsa/program.flat.hex
    cb patch plutus-slh-dsa --id <login>-<name> --summary "<one line>"
    cb score plutus-slh-dsa --patch challenges/plutus-slh-dsa/submissions/<login>-<name>.patch

- `uplc-judge check` refuses or accepts a program file without running it.
- `uplc-judge import` encodes a textual program (`.uplc`), or unwraps hex
  wrapped in up to two CBOR bytestrings or a JSON object's top-level
  `compiledCode`, into `program.flat.hex`.
- `uplc-judge eval --program <file> --cases <json>` runs a program on cases
  `{"cases": [{"id": "a", "args": [{"int": "2"}, {"int": "3"}]}]}` (also
  `{"bytes": "<hex>"}` and `{"cbor": "<hex>"}` arguments) and prints each
  result, its cpu and mem, and the fees.
- `cb patch` writes the submission file (`--id` must start with your GitHub
  login and `-`); `cb score` applies it to the baseline and runs the real
  verify and score, writing `score.json`. A patch that `cb score` does not
  verify is not worth submitting.

## How the fee is computed

    fee = mem × 0.0577 + cpu × 0.0000721 + ref_bytes × 15   (lovelace per run)

`ref_bytes` is your flat program's size plus 1 to 3 bytes of CBOR header.
Size is paid on every run, at 15 lovelace per byte: a smaller program and a
cheaper-to-run program both raise the score, and trading size for steps is
the game. An improvement must beat the record by at least 1%.

For this toy the baseline is `λa b. a + (b + 0)`, 18 bytes: 158.8346884
lovelace to run plus 285 for its bytes. `λa b. a + b` (14 bytes) gets
`fee_ratio` 1.2727253149616768. [KIT-TOY]

## What the judge refuses (do not waste runs on these)

- More than 16,384 bytes of flat; a file over 1 MiB; a UTF-8 byte-order
  mark or any byte other than hex digits and whitespace; CBOR-wrapped hex
  (use `import`); bytes after the program.
- A program version other than 1.0.0 or 1.1.0; `constr` or `case` in a
  1.0.0 program.
- A builtin a protocol-version-11 node does not have, and the array
  builtins `lengthOfArray`, `listToArray`, `indexArray` (the judge cannot
  run them); array and BLS12-381 constants.
- A free variable anywhere outside `constr` and `case`.
- Constants beyond the node's limits: integers outside ±2^262143,
  bytestrings over 65,536 bytes, types of more than 32 tags, `constr` with
  more than 1,024 fields; terms nested more than 32,768 deep, Data more than
  16,384 deep.
- At run time: more than 100,000,000,000 cpu or 165,000,000 mem in one case,
  or more than 90 s of wall time in one case. A verify run may take at most
  60 s + 0.8 s per case, and when scoring, your program gets its own 60 s +
  0.8 s per workload case. A case whose program uses `sliceByteString` and
  returns a value is evaluated a second time, with the node's argument
  checks added (it fails `node-rejects` if one fails); that second run
  counts in the same wall-time limits, never in the budget. [KIT-TOY]
- Running out of budget, an evaluator panic (`evaluator-panic`), `overflow`
  and `node-rejects` (a call the node would reject) are failures even where
  an error is expected. Stay away from the edges where the judge's evaluator
  is known to differ from the node (listed in
  `challenges/plutus-slh-dsa/THREAT_MODEL.md`, "Known divergences from the node",
  which is not a complete list): `constrData` with a tag below 0 or of 2^64 or more,
  `expModInteger` with a base or exponent outside [−2^8191, 2^8191 − 1] or
  a modulus above 2^8191 − 1, `sliceByteString` with a start or a length
  outside [−2^63, 2^63 − 1], `indexByteString` with an index outside [−2^127, 2^127 − 1], and
  `shiftByteString` or `rotateByteString` by an amount outside
  [−2^63, 2^63 − 1].

On mainnet an integer past ±2^262143 or a bytestring over 65,536 bytes
passed to an arithmetic or bytestring builtin fails; the judge cannot check
that at run time. The Haskell differential, which runs the node's own
evaluator, runs on the kit's fixed programs and probes in the builder's CI
and, in a challenge, only if that challenge's own workflows run it: it never
sees your program unless this challenge runs it on candidates. Keep inside
those bounds yourself.

The judge also caps its own memory at 4 GiB and is stopped by time limits.
Its evaluator copies constructor values where the node shares them, so a
program that is cheap on the budget can still run out of memory or time
here; such a program is rejected (`memory-limit`, `judge-died` or a time
limit), not retried.
