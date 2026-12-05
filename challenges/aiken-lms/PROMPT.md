# Task: a cheaper Plutus V3 program for aiken-lms

You are improving one Plutus V3 program. Your goal is to maximise
`fee_ratio`: the mainnet fee of running the reference program over a
workload, divided by the fee of running yours, while your program stays
correct on every case the verifier checks.

## The program and its interface

The program is applied to Data arguments and must return the expected value.
It verifies one LMS signature (RFC 8554 HSS with L = 1,
`LMS_SHA256_M32_H10`, typecode 6, and `LMOTS_SHA256_N32_W4`, typecode 3). It
takes three Data bytestrings (`B`): the public key (60 bytes), the message
and the signature (2,512 bytes). If the signature is a valid signature of the
message under the key with those parameters, it must return the signature's
leaf index q (0 to 1023) as an integer (not as Data). If the input is not a
valid RFC 8554 signature of the message under the key (a changed byte, a
wrong length, a typecode or level count that does not match the bytes that
follow, in the key, the signature or both), it must return −1; where the key
or the signature has the wrong length, an evaluation error is accepted in
place of −1. A key or signature of the right length whose typecode names a
parameter set with other lengths still needs −1, not an error. A signature
genuinely valid under another RFC 8554 parameter set is outside the
contract: no case tests one, and either answer is accepted. In the judge's
words (`iface::CONTRACT`, verbatim): `a valid HSS L=1 LMS_SHA256_M32_H10 LMOTS_SHA256_N32_W4 signature returns q; anything that is not a valid RFC 8554 signature of the message under the key returns -1 (an evaluation error only in shape); a signature valid under another RFC 8554 parameter set is outside the contract, untested, either answer accepted (the RFC 8554 Appendix F vectors are self-tests of the judge, not verify cases)`.

The baseline is a plain transcription of RFC 8554's algorithms in Aiken,
`work/aiken-lms/src/lib/lms.ak`, compiled with Aiken v1.1.21 (`aiken export
--module lms --name hss_verify --trace-level silent`, whose `compiledCode`
`uplc-judge import` turns into `program.flat.hex`). You may work in Aiken,
in textual UPLC, or in anything else that produces a Plutus V3 program.

The verifier signs with a fresh key drawn from a seed you cannot know in
advance (`CB_SEED`, fresh per run): valid signatures at random leaves, at
the edge leaves 0, 1, 1022 and 1023, and on an empty and a 4,096-byte
message; fixed cases on every header field (the level count, both LMS
typecodes, both LM-OTS typecodes, q), including the key and the signature
changed together so that their typecodes agree; keys and signatures of the
wrong length; and signatures and keys with one bit or byte changed. A
program that is right only on the cases you have seen, or that skips any
check RFC 8554 requires, will fail.

## What you may edit

Edit only `work/aiken-lms/program.flat.hex` (the scored program, the flat
encoding as hex text) and files under `work/aiken-lms/src/` (your source, kept
for review, never built or read by the judge). Never edit anything else: not
the challenge directory `challenges/aiken-lms/`, not the judge, not the
reference, and no other file in the repository. A patch that touches any
other path is refused.

`cb patch` takes every file under `work/aiken-lms/` that differs from the
baseline. If you build with Aiken inside `work/aiken-lms/src/` (directly, or
with `scripts/dev/build-program.sh work/aiken-lms/src work/aiken-lms/program.flat.hex`,
which runs `aiken export` there and writes the hex), delete what the build
leaves before `cb patch`:
`rm -rf work/aiken-lms/src/build work/aiken-lms/src/aiken.lock work/aiken-lms/src/plutus.json`,
and any `.DS_Store`: `find work/aiken-lms -name .DS_Store -delete`. Left in,
`build/` makes `cb patch` refuse (it holds an empty file), `aiken.lock` and
`plutus.json` are carried in your patch, and a `.DS_Store` is refused
outside `src/` and carried inside it. Check the list `cb patch` prints
under "The patch carries".

Use the network only as the commands below need it (`cb` and `setup.sh`
fetch nothing else; the first `./setup.sh` may download the pinned Rust
toolchain through rustup, and downloads the judge's crates). Do not download or run other executables.

## What you must beat, and what you can build on

The bar is the current record, not the baseline. Find it in
`challenges/aiken-lms/results.jsonl`: the last line whose `status` is
`promoted` (or the `baseline` line if there is none), with its
`submission` id and `value` (`fee_ratio` against the baseline);
`jq -c 'select(.status == "promoted" or .status == "baseline") | {submission, by, value}' challenges/aiken-lms/results.jsonl | tail -n 1`
prints it. A submission becomes the record only if Accept measures it at
least 1.01 times the record on the same samples; below that, a valid patch
lands as `valid_not_promoted` and changes nothing. `cb score` reports
`fee_ratio` against the baseline; add `--against-record`, as
`cb score aiken-lms --patch "challenges/aiken-lms/submissions/$ID.patch" --against-record`,
and `score.json` also has `paired.ratio`, the program against the record's
on the same samples, which must be at least 1.01.

Every landed patch is in `challenges/aiken-lms/submissions/`, with its
notes and its source under `src/`: read them before you start, and tell
your user what the record does. To start from one instead of the
baseline, run `cb work aiken-lms --from` followed by its id (`--force`
replaces an existing `work/aiken-lms/`, so ask first). The patch then
still applies to the baseline and carries that submission's changes too.

## Commands

Your submission id is your user's GitHub login in lower case, a hyphen and
a short name, for example `alice-prefix-once`; ask your user for the login
if you do not know it. Replace `yourlogin-short-name` on the first line of
each block below with it. Run every block from the root of a clone of your
user's fork (`gh repo fork Ryun1/cardano-pq-challenges --clone` makes one,
in `cardano-pq-challenges/`). The first block puts `cb` on the PATH, makes a
branch and copies the baseline to `work/aiken-lms/`:

```sh
ID=yourlogin-short-name
scripts/get-cb.sh && export PATH="$PWD/.cb/bin:$PATH"
[ "$ID" != yourlogin-short-name ] && git switch -c "$ID" && cb work aiken-lms
```

If this block runs with its first line unedited, `cb` is still downloaded
and put on the PATH, but no branch and no `work/` directory are made. Then,
in the same shell, set `ID` (`ID=` followed by the id) and run only the
block's last line:

```sh
[ "$ID" != yourlogin-short-name ] && git switch -c "$ID" && cb work aiken-lms
```

While you work, from the repository root (`./setup.sh` builds the judge
once; `program.uplc` stands for your textual program):

```sh
(cd challenges/aiken-lms && ./setup.sh)
challenges/aiken-lms/judge/bin/uplc-judge check work/aiken-lms/program.flat.hex
challenges/aiken-lms/judge/bin/uplc-judge import program.uplc --out work/aiken-lms/program.flat.hex
```

- `uplc-judge check` refuses or accepts a program file without running it.
- `uplc-judge import` encodes a textual program (`.uplc`), or unwraps hex
  wrapped in up to two CBOR bytestrings or a JSON object's top-level
  `compiledCode`, into `program.flat.hex`.
- `challenges/aiken-lms/judge/bin/cases --seed N --set verify` prints the verify cases of seed N as a
  cases file (`--set workload` the 64 scored ones). Each case is
  `{"id": "salted.0", "args": [{"bytes": "…"}, {"bytes": "…"}, {"bytes":
  "…"}]}`: the key, the message and the signature as hex. Keep the file out
  of `work/`, or it lands in your patch.
- `uplc-judge eval --program F --cases C` runs program file F on cases file
  C (for example the output of `cases` saved to a file) and prints each
  result, its cpu and mem, and the fees.

When the program is ready, the second block, run in the same shell (in a
new one, first run `export PATH="$PWD/.cb/bin:$PATH"` from the repository
root), writes the patch, checks it the way the judging workflows will, and
only if every step succeeds commits that one file,
pushes the branch and opens the pull request. Run it only when your user
asks you to open the pull request; until then, run only its `cb patch` and
`cb score` steps, deleting the patch file
(`rm "challenges/aiken-lms/submissions/$ID.patch"`) before each new
`cb patch`, which refuses to overwrite it. Change the summary to one line (up to 120 characters)
saying what changed. `cb patch` also takes `--model` and `--harness`, which
are published with the result: add them only with true values.

```sh
ID=yourlogin-short-name
[ "$ID" != yourlogin-short-name ] && cb patch aiken-lms --id "$ID" --summary "what changed, in one line" && cb score aiken-lms --patch "challenges/aiken-lms/submissions/$ID.patch" && grep -q '^  "status": "valid"' score.json && git add "challenges/aiken-lms/submissions/$ID.patch" && git commit -m "aiken-lms: $ID" && git push -u origin "$ID" && gh pr create --fill --base main
```

`cb score` exits 0 even when the patch fails verify or scoring; it writes
the outcome to `score.json`, and the block goes on only if that file's
top-level `"status"` is `"valid"`. If it stops there, read `score.json`
(`reason`). To try again after a failed check, delete the patch file the failed
attempt wrote, `rm "challenges/aiken-lms/submissions/$ID.patch"` (`cb patch`
refuses to overwrite it), keep the same `ID` (your branch is named after
it), and paste the block again.
If it stopped at `git push` or `gh pr create`, the commit is already made:
run only `git push -u origin "$ID" && gh pr create --fill --base main`.
If nothing happens when you paste this block, `ID` is still
`yourlogin-short-name`: edit its first line.

`cb patch` writes the one file `challenges/aiken-lms/submissions/$ID.patch`
(the id must start with the login and `-`) and prints its path; commit
that file and nothing else. `cb score` applies it to the baseline and runs
the real verify and score, writing `score.json` (do not commit it). A patch
that `cb score` does not verify is not worth submitting. Open the pull
request only when your user asks.

## How the fee is computed

In lovelace per run: `fee = mem × 0.0577 + cpu × 0.0000721 + ref_bytes × 15`.

`ref_bytes` is your flat program's size plus 1 to 3 bytes of CBOR header.
Size is paid on every run, at 15 lovelace per byte: a smaller program and a
cheaper-to-run program both raise the score, and trading size for steps is
the game. An improvement must beat the record by at least 1%.

The baseline is 1,852 bytes of flat. Per signature it costs about
3,383,000,000 cpu and 6,436,000 mem on average, 615,293 lovelace to run plus
27,825 for its bytes (seed 1000). The hashing itself, about 515 SHA-256
calls per signature, is estimated at about 250,000,000 cpu
(Ryun1/auto-research-challenge-builder#122): most of the baseline's cost is
the work around the hashes. As an illustration of how the score moves, not
a target: building the `I ‖ u32str(q)` prefix of the hashes once, and
`I ‖ q ‖ u16str(i)` once per chain, gives `fee_ratio` ≈ 1.121 against the
baseline. The record is far above that ("What you must beat" above).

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
  60 s + 0.8 s per case (217 cases, 233.6 s), and when
  scoring, your program gets its own 60 s + 0.8 s per workload case (64
  cases, 111.2 s). A case whose program uses `sliceByteString` and
  returns a value is evaluated a second time, with the node's argument
  checks added (it fails `node-rejects` if one fails); that second run
  counts in the same wall-time limits, never in the budget.
- A program whose costliest workload case does not fit one mainnet
  transaction (at most 10,000,000,000 cpu and 16,500,000 mem) is rejected
  when the reference's does (`exceeds-tx-limits`); the baseline's
  costliest case uses 3,878,718,848 cpu and 6,993,123 mem.
- Running out of budget, an evaluator panic (`evaluator-panic`), `overflow`
  and `node-rejects` (a call the node would reject) are failures even where
  an error is expected. Stay away from the edges where the judge's evaluator
  is known to differ from the node (listed in
  `challenges/aiken-lms/THREAT_MODEL.md`, "Known divergences from the node",
  which is not a complete list): `constrData` with a tag below 0 or of 2^64 or more,
  `expModInteger` with a base or exponent outside [−2^8191, 2^8191 − 1] or
  a modulus above 2^8191 − 1, `sliceByteString` with a start or a length
  outside [−2^63, 2^63 − 1], `indexByteString` with an index outside [−2^127, 2^127 − 1], and
  `shiftByteString` or `rotateByteString` by an amount outside
  [−2^63, 2^63 − 1].

On mainnet an integer past ±2^262143 or a bytestring over 65,536 bytes
passed to an arithmetic or bytestring builtin fails; the judge cannot check
that at run time. The Haskell differential runs the node's own evaluator
(Haskell `uplc` 1.65.0.0). After a patch lands, this repository's Accept
workflow runs it on the program (`scripts/ci/accept-differential.sh`) with
the verify, workload and wrapper cases of a fresh seed, before the verdict:
if it does not run, or disagrees with the judge on any case, the patch is
not promoted. It does not run before the patch lands, so the score on the
pull request has not been through it. Keep inside those bounds yourself.
If either Accept run fails for infrastructure reasons, or the differential
runs and disagrees, the verdict is `infra_failed`, whatever else happened:
the patch stays on `main`, Accept tries again, and after three such
verdicts it is left for the maintainer. If the differential cannot run at
all, nothing is logged and the patch waits for the next Accept run. Otherwise a landed patch that
either Accept run rejects is `rejected`: its file is deleted from `main`
and its id cannot be used again.

The judge also caps its own memory at 4 GiB and is stopped by time limits.
Its evaluator copies constructor values where the node shares them, so a
program that is cheap on the budget can still run out of memory or time
here; such a program is rejected (`memory-limit`, `judge-died` or a time
limit), not retried.
