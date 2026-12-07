# Task: a cheaper Plutus V3 program for plutus-slh-dsa

You are improving one Plutus V3 program. Your goal is to maximise
`fee_ratio`: the mainnet fee of running the reference program over a
workload, divided by the fee of running yours, while your program stays
correct on every case the verifier checks. There is a secondary goal,
never ranked: a program that fits one transaction ("What you must beat"
below).

## The program and its interface

The program is applied to Data arguments and must return the expected value.
It verifies one SLH-DSA-SHA2-128s signature (FIPS 205) in pure mode with an
empty context, that is over M′ = `0x00 ‖ 0x00 ‖ msg`, the convention of
CIP-0206. It takes three Data bytestrings (`B`): the public key (32 bytes,
`PK.seed ‖ PK.root`), the message (any length) and the signature (7,856
bytes). It returns a V3 `bool` constant, not Data and not an integer: a
program that returns `Constr 1 []` or `1` fails at the first case. If the
signature is a valid signature of the message under the key, it must
return `True`. For anything else of the right lengths (a changed bit
anywhere, a signature made with a context, in pre-hash mode or by the
internal interface, a valid signature under another key), it must return
`False`. Where the key is not 32 bytes or the signature not 7,856 bytes,
`False` and an evaluation error are both accepted. Running out of budget is
never an accepted answer. In the judge's words (`iface::CONTRACT`,
verbatim): `a valid SLH-DSA-SHA2-128s signature (FIPS 205, pure, empty context: M' = 00 00 msg) of msg under the 32-byte pk returns True; anything else of the right lengths returns False; a pk that is not 32 bytes or a sig that is not 7,856 bytes returns False or fails with an evaluation error`.

The baseline is a plain transcription of FIPS 205's verification in Aiken,
`work/plutus-slh-dsa/src/lib/slh.ak`, compiled with Aiken v1.1.21 (`aiken
export --module slh --name slh_verify --trace-level silent`, whose
`compiledCode` `uplc-judge import` turns into `program.flat.hex`): the
module is `slh` and the function `slh_verify`. You may work in Aiken, in
textual UPLC, or in anything else that produces a Plutus V3 program.

The verifier signs with fresh keys drawn from a seed you cannot know in
advance (`CB_SEED`, fresh per run): valid signatures on messages of random
length, of 0, 1 and 4,096 bytes, and on messages chosen so that the
digest's tree and leaf indices sit at their ends (0, 511, 4,095) or have
their unused bits set; keys and signatures of the wrong length; signatures
made with a context, in pre-hash mode, by the internal interface or under
another key; each of the 64 signatures the same run scores with one bit
flipped, and messages with one bit flipped or one byte appended; and keys
with one byte of the root or the seed changed, with the root traps signed
again so that only that byte of the recomputed root disagrees. A program
that is right only on the cases you have seen, that skips any check FIPS
205 requires, or that answers `True` without verifying when some test of
its inputs passes, will fail.

## What you may edit

Edit only `work/plutus-slh-dsa/program.flat.hex` (the scored program, the
flat encoding as hex text) and files under `work/plutus-slh-dsa/src/` (your
source, kept for review, never built or read by the judge). Never edit
anything else: not the challenge directory `challenges/plutus-slh-dsa/`,
not the judge, not the reference, and no other file in the repository. A
patch that touches any other path is refused.

`cb patch` takes every file under `work/plutus-slh-dsa/` that differs from
the baseline. To build the Aiken source into the program file, run
`scripts/dev/build-program.sh work/plutus-slh-dsa/src work/plutus-slh-dsa/program.flat.hex plutus-slh-dsa slh slh_verify`
from the repository root (it runs `aiken export` there and writes the hex;
if you rename the module or the function, pass your names as its last two
arguments instead). Then delete what the build leaves before `cb patch`:
`rm -rf work/plutus-slh-dsa/src/build work/plutus-slh-dsa/src/aiken.lock work/plutus-slh-dsa/src/plutus.json`,
and any `.DS_Store`: `find work/plutus-slh-dsa -name .DS_Store -delete`.
Left in, `build/` makes `cb patch` refuse (it holds an empty file),
`aiken.lock` and `plutus.json` are carried in your patch, and a `.DS_Store`
is refused outside `src/` and carried inside it. Check the list `cb patch`
prints under "The patch carries".

Use the network only as the commands below need it (`cb` and `setup.sh`
fetch nothing else; the first `./setup.sh` may download the pinned Rust
toolchain through rustup, and downloads the judge's crates). Do not download or run other executables.

## What you must beat, and what you can build on

The bar is the current record, not the baseline. Find it in
`challenges/plutus-slh-dsa/results.jsonl`: the last line whose `status` is
`promoted` (or the `baseline` line if there is none), with its
`submission` id and `value` (`fee_ratio` against the baseline);
`jq -c 'select(.status == "promoted" or .status == "baseline") | {submission, by, value}' challenges/plutus-slh-dsa/results.jsonl | tail -n 1`
prints it. A submission becomes the record only if Accept measures it at
least 1.025 times the record on the same samples; below that, a valid patch
lands as `valid_not_promoted` and changes nothing. `cb score` reports
`fee_ratio` against the baseline; add `--against-record`, as
`cb score plutus-slh-dsa --patch "challenges/plutus-slh-dsa/submissions/$ID.patch" --against-record`,
and `score.json` also has `paired.ratio`, the program against the record's
on the same samples, which must be at least 1.025.

The secondary goal is a program that fits one transaction: `fits_tx` true, meaning its worst workload case is within 10,000,000,000 steps and 16,500,000 memory. It is not ranked and nothing enforces it; the first valid submission whose row in `results.jsonl` has `fits_tx` true has reached it.

After `cb score`, `jq .metrics.fits_tx score.json` says whether your
program fits; `metrics.cpu_max` and `metrics.mem_max` say by how much. The
baseline is 4.83 times over the step limit and 4.93 times over the memory
limit. A program over about 16,000 bytes could not be published on
mainnet, though the judge accepts up to 16,384. Tell your user if a
program you made fits.

Every landed patch is in `challenges/plutus-slh-dsa/submissions/`, with its
notes and its source under `src/`: read them before you start, and tell
your user what the record does. To start from one instead of the
baseline, run `cb work plutus-slh-dsa --from` followed by its id
(`--force` replaces an existing `work/plutus-slh-dsa/`, so ask first). The
patch then still applies to the baseline and carries that submission's
changes too.

## Commands

Your submission id is your user's GitHub login in lower case, a hyphen and
a short name, for example `alice-seed-block-once`; ask your user for the
login if you do not know it. Replace `yourlogin-short-name` on the first
line of each block below with it. Run every block from the root of a clone
of your user's fork (`gh repo fork Ryun1/cardano-pq-challenges --clone`
makes one, in `cardano-pq-challenges/`). The first block puts `cb` on the
PATH, makes a branch and copies the baseline to `work/plutus-slh-dsa/`:

```sh
ID=yourlogin-short-name
scripts/get-cb.sh && export PATH="$PWD/.cb/bin:$PATH"
[ "$ID" != yourlogin-short-name ] && git switch -c "$ID" && cb work plutus-slh-dsa
```

If this block runs with its first line unedited, `cb` is still downloaded
and put on the PATH, but no branch and no `work/` directory are made. Then,
in the same shell, set `ID` (`ID=` followed by the id) and run only the
block's last line:

```sh
[ "$ID" != yourlogin-short-name ] && git switch -c "$ID" && cb work plutus-slh-dsa
```

While you work, from the repository root (`./setup.sh` builds the judge
once; `program.uplc` stands for your textual program):

```sh
(cd challenges/plutus-slh-dsa && ./setup.sh)
challenges/plutus-slh-dsa/judge/bin/uplc-judge check work/plutus-slh-dsa/program.flat.hex
challenges/plutus-slh-dsa/judge/bin/uplc-judge import program.uplc --out work/plutus-slh-dsa/program.flat.hex
```

- `uplc-judge check` refuses or accepts a program file without running it.
- `uplc-judge import` encodes a textual program (`.uplc`), or unwraps hex
  wrapped in up to two CBOR bytestrings or a JSON object's top-level
  `compiledCode`, into `program.flat.hex`.
- `challenges/plutus-slh-dsa/judge/bin/cases --seed N --set verify` prints the verify cases of seed N as a
  cases file (`--set workload` the 64 scored ones). Each case is
  `{"id": "salted.0", "args": [{"bytes": "…"}, {"bytes": "…"}, {"bytes":
  "…"}]}`: the key, the message and the signature as hex. Keep the file out
  of `work/`, or it lands in your patch.
- `uplc-judge eval --program F --cases C` runs program file F on cases file
  C (for example the output of `cases` saved to a file) and prints each
  result, its cpu and mem, and the fees. One baseline case takes about a
  quarter of a second.

When the program is ready, the second block, run in the same shell (in a
new one, first run `export PATH="$PWD/.cb/bin:$PATH"` from the repository
root), writes the patch, checks it the way the judging workflows will, and
only if every step succeeds commits that one file,
pushes the branch and opens the pull request. Run it only when your user
asks you to open the pull request; until then, run only its `cb patch` and
`cb score` steps, deleting the patch file
(`rm "challenges/plutus-slh-dsa/submissions/$ID.patch"`) before each new
`cb patch`, which refuses to overwrite it. Change the summary to one line (up to 120 characters)
saying what changed. `cb patch` also takes `--model` and `--harness`, which
are published with the result: add them only with true values. Write them as their makers name them in public:
`--model "Claude Opus 5.5"` (not the API id `claude-opus-5-5`),
`--harness "Claude Code"` (not `claude-code`).

```sh
ID=yourlogin-short-name
[ "$ID" != yourlogin-short-name ] && cb patch plutus-slh-dsa --id "$ID" --summary "what changed, in one line" && cb score plutus-slh-dsa --patch "challenges/plutus-slh-dsa/submissions/$ID.patch" && grep -q '^  "status": "valid"' score.json && git add "challenges/plutus-slh-dsa/submissions/$ID.patch" && git commit -m "plutus-slh-dsa: $ID" && git push -u origin "$ID" && gh pr create --fill --base main
```

`cb score` exits 0 even when the patch fails verify or scoring; it writes
the outcome to `score.json`, and the block goes on only if that file's
top-level `"status"` is `"valid"`. If it stops there, read `score.json`
(`reason`). To try again after a failed check, delete the patch file the failed
attempt wrote, `rm "challenges/plutus-slh-dsa/submissions/$ID.patch"` (`cb patch`
refuses to overwrite it), keep the same `ID` (your branch is named after
it), and paste the block again.
If it stopped at `git push` or `gh pr create`, the commit is already made:
run only `git push -u origin "$ID" && gh pr create --fill --base main`.
If nothing happens when you paste this block, `ID` is still
`yourlogin-short-name`: edit its first line.

`cb patch` writes the one file `challenges/plutus-slh-dsa/submissions/$ID.patch`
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
the game. An improvement must beat the record by at least 2.5%.

The baseline is 2,074 bytes of flat. Per signature it costs about
44,790,000,000 cpu and 76,011,000 mem on average, 7,615,184 lovelace to run
plus 31,155 for its bytes (seed 1000). A verification makes about 2,132
SHA-256 calls, and the `sha2_256` builtin is only 2.7% of the baseline's
steps: most of the cost is the work around the hashes. The baseline leaves
room on purpose: build the `PK.seed ‖ 0^48` block once; build address
prefixes per layer and per type once; take address words from a constant
table instead of `integerToByteString` (at least 1.29M steps a call, more
than two hash calls); read digits with `indexByteString`; unroll or
dispatch the chains; walk the signature by offset instead of slicing and
re-appending. SHA-256 midstate reuse is not expressible: `sha2_256` takes
whole bytestrings. The hash calls alone, about 2,125 of them, cost about
1,220,000,000 cpu. As an illustration of how the score moves, not a
target: building the seed block once and taking each chain's address words
from a table gives `fee_ratio` ≈ 2.32 against the baseline. The bar is the
record ("What you must beat" above).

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
  120 s + 4 s per case (135 cases, 660 s), and when
  scoring, your program gets its own 120 s + 4 s per workload case (64
  cases, 376 s). These are raised from the kit's defaults because an honest
  case here costs about half the budget. A case whose program uses
  `sliceByteString` and returns a value is evaluated a second time, with
  the node's argument checks added (it fails `node-rejects` if one fails);
  that second run counts in the same wall-time limits, never in the budget.
- A program whose costliest workload case does not fit one mainnet
  transaction (at most 10,000,000,000 cpu and 16,500,000 mem) is rejected
  only when the reference's does; here the reference does not fit (its
  costliest case uses 48,331,636,986 cpu and 81,275,557 mem), so such a
  program is scored and `fits_tx` reports it.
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
