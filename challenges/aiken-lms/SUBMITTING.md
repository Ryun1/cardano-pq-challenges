# Submitting to aiken-lms

The task: write a Plutus V3 program that the judge accepts and that costs
less to use on mainnet than the reference, measured by `fee_ratio`. The
program verifies one LMS signature: RFC 8554 HSS with L = 1,
`LMS_SHA256_M32_H10` and `LMOTS_SHA256_N32_W4`. It is applied to three Data
bytestrings (`B`): the 60-byte public key, the message and the 2,512-byte
signature. If the signature is a valid signature of the message under the
key with those parameters, it must return the signature's leaf index (0 to
1023) as an integer; if the input is not a valid RFC 8554 signature of the
message under the key, it must return −1. Any other result fails, and so
does an error, except where the key or the signature has the wrong length:
there an evaluation error is accepted in place of −1. A key or signature of
the right length whose typecode names a parameter set with other lengths
still needs −1, not an error. A signature genuinely valid under another RFC
8554 parameter set is outside the contract and never tested: either answer
is accepted. `README.md` states the contract in full and describes the cases, the
baseline and what it costs.

A submission is one patch file. It changes only `program.flat.hex` (the
scored program) and, if you like, files under `src/` (your source, kept for
review). Run the first block below in the directory where you want the
clone; run everything else from the clone's root, with `cb` on your PATH.

## In short

Your submission id is your GitHub login in lower case, a hyphen and a short
name of your own, for example `alice-prefix-once`; it names your patch file
and your branch. Replace `yourlogin-short-name` on the first line of each
block with it. The first block forks and clones the repository, puts `cb`
on your PATH, makes a branch and copies the baseline to `work/aiken-lms/`:

```sh
ID=yourlogin-short-name
gh repo fork Ryun1/cardano-pq-challenges --clone
cd cardano-pq-challenges
scripts/get-cb.sh && export PATH="$PWD/.cb/bin:$PATH"
[ "$ID" != yourlogin-short-name ] && git switch -c "$ID" && cb work aiken-lms
```

If you paste this block with its first line unedited, the fork, the clone
and the `cb` download still happen, but no branch and no `work/` directory
are made. Do not paste the whole block again: you are now inside the
clone, and it would clone again inside it. Instead, in the same terminal,
set your id (`ID=` followed by it) and paste only the block's last line:

```sh
[ "$ID" != yourlogin-short-name ] && git switch -c "$ID" && cb work aiken-lms
```

Then edit `work/aiken-lms/program.flat.hex` (and, if you like,
`work/aiken-lms/src/`). The second block, run from the clone's root in the
same terminal (in a new terminal, first run
`export PATH="$PWD/.cb/bin:$PATH"` there), writes your patch, checks it
locally the way the judging workflows will, and only if every
step succeeds commits that one file, pushes your branch and opens the pull
request. Change the summary to one line (up to 120 characters) saying what
you changed. `cb patch` also takes `--model` and `--harness`, which are
published with your result: add them only with true values.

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

`scripts/get-cb.sh` downloads the `cb` release pinned in `cb.pin`, checks
its sha256 before running it, and prints its path. Where no prebuilt `cb`
exists (macOS on Intel, Linux on arm64, or a glibc older than 2.39) it exits
3 and prints the `cargo install` command that builds the same version from
source. `cb score` builds the judge once with Rust (install it with rustup);
later runs reuse the build. The sections below explain each step.

## What you must beat, and what you can build on

The bar is the current record, not the baseline. The record and who holds
it are on the challenge's page of the site and in
`challenges/aiken-lms/results.jsonl`: the last line whose `status` is
`promoted` (or the `baseline` line if there is none), with its
`submission` id, `by` and `value` (`fee_ratio` against the baseline).
`jq -c 'select(.status == "promoted" or .status == "baseline") | {submission, by, value}' challenges/aiken-lms/results.jsonl | tail -n 1`
prints it. A submission becomes the record only if Accept measures it at
least 1.01 times the record on the same samples. The `cb score` in the
second block reports `fee_ratio` against the baseline; to compare with the
record, run it with `--against-record` added, as
`cb score aiken-lms --patch "challenges/aiken-lms/submissions/$ID.patch" --against-record`:
`score.json` then also has `paired.ratio`, your program against the
record's on the same samples, which must be at least 1.01 (this needs the
clone's history, which an ordinary clone has). A valid patch below the bar
still lands, as `valid_not_promoted`.

Every landed patch is in `challenges/aiken-lms/submissions/`, with its
notes and its source under `src/`: read them before you start. To start
from one instead of the baseline, run `cb work aiken-lms --from` followed
by its id (`--force` replaces a `work/aiken-lms/` you already have). The
patch you then write still applies to the baseline, and carries that
submission's changes as well as yours.

## 1. Get a copy to edit

Fork the repository and clone your fork. In the clone:

```sh
cb work aiken-lms
```

This copies `challenges/aiken-lms/baseline/` to `work/aiken-lms/` and records
where it started in `work/aiken-lms.from`. Keep `work/` out of git. To build on a
submission that has already landed, start from it instead:
`cb work aiken-lms --from` followed by its id (`--force` replaces a
non-empty `work/aiken-lms/`).

## 2. Edit the program

Edit `work/aiken-lms/program.flat.hex`: the flat encoding of a Plutus V3
program, as hex text. Any line width and either case are fine, and spaces,
tabs and line breaks anywhere are ignored. A UTF-8 byte-order mark is
refused, as is any other byte. The file must hold bare flat, not a CBOR
bytestring.

To produce it from something else, run `./setup.sh` once in
`challenges/aiken-lms/`, then:

```sh
challenges/aiken-lms/judge/bin/uplc-judge import program.uplc --out work/aiken-lms/program.flat.hex
```

The input (here `program.uplc`) is a textual program (a file ending in `.uplc`), a JSON object with a
top-level `compiledCode` field, or hex of the flat program wrapped in up to
two CBOR bytestrings (for example a validator's `compiledCode` string from
Aiken's `plutus.json`, or the `cborHex` of a `cardano-cli` script file, saved
alone in a file). `uplc-judge check <file>` says whether the judge accepts a
program, and `uplc-judge eval --program` with a program file and `--cases`
with a cases file runs it and prints each result, its budget and its fee.
`challenges/aiken-lms/judge/bin/cases --seed 1 --set verify` prints the
verify cases of seed 1 as such a cases file (`--set workload` the scored
ones).

Put your source under `work/aiken-lms/src/` if you want reviewers to see it. It
is kept but never built or read by the judge.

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
under "The patch carries". A patch carries text only (no NUL bytes,
UTF-8), and it cannot add or delete an empty file.

## 3. Check it locally

The second block above runs these two, with `$ID` your id:

```sh
cb patch aiken-lms --id "$ID" --summary "what changed, in one line"
cb score aiken-lms --patch "challenges/aiken-lms/submissions/$ID.patch"
```

`cb patch` writes the one file `challenges/aiken-lms/submissions/$ID.patch`
from the differences between the baseline and `work/aiken-lms/`, prints its
path, and deletes it again if it is refused. The id is `[a-z0-9][a-z0-9-]{2,62}` and must start with
your GitHub login (lower case) and `-`. `--builds-on` defaults to what
`cb work` recorded. `--model`, `--harness` and `--notes <file>` are optional;
the notes go between the header and the diff.

`cb score` applies the patch to the baseline in a scratch copy, runs the
judge's setup, verify and score, and writes `score.json`. The patch is
refused if it is over 262,144 bytes, if it touches anything but
`program.flat.hex` and `src/`, or if the patched tree is over 1,048,576 bytes.

## 4. Open a pull request

Commit only `challenges/aiken-lms/submissions/$ID.patch` and open a pull
request that adds exactly that one file. The judging workflows verify and
score it and comment the result on the pull request: that score is a
claim. If its status is `valid`, the patch lands on `main` (committed with
you as its author, whether or not it beats the record) and the pull
request is closed, not merged; otherwise the pull request stays open, and
pushing again runs it again. After the patch lands, the Accept workflow
scores it twice more, each time with a fresh seed, and runs the Haskell
differential on it; those decide the record. If either run fails for
infrastructure reasons, or the differential runs and disagrees with the
judge, the verdict is `infra_failed`, whatever else happened: the patch
stays on `main`, Accept tries again, and after three such verdicts it is
left for the maintainer. If the differential cannot run at all (its
Haskell executable cannot be fetched), nothing is logged: the patch stays
pending until the daily scheduled Accept run or the next landing tries
again. Otherwise, if either run rejects it (for
example, it fails verify on a new seed), the verdict is `rejected`: the
patch file is deleted from `main`, and its id cannot be used again.

Every patch applies to the frozen baseline: a patch built on another
submission (`--from`) carries that submission's changes too, and
`Builds-on` only records where you started. Applying is exact (no fuzz).

The workflows always use the `cb` pinned on `main` at the time they run:
if the repository bumps its `cb` pin while your pull request is open, the
next run judges it with the new one. Pushing again re-gates the pull
request on the
current `main`.

## What the judge refuses

A program is refused before it runs if it is over 16,384 bytes of flat, is
not program version 1.0.0 or 1.1.0, uses `constr` or `case` in a 1.0.0
program, uses a builtin a protocol-version-11 node does not offer (or one of
the array builtins 89–91, which the judge cannot run), has a free variable,
has a constant over the node's limits (an integer outside ±2^262143, a
bytestring over 65,536 bytes, a type over 32 tags, a `constr` with more than
1,024 fields), nests terms more than 32,768 deep or Data more than 16,384
deep, or has bytes after the program. Each refusal names its code.

Each case runs with a budget of 100,000,000,000 cpu and 165,000,000 mem, and
at most 90 s of wall time. A verify run may take at most 60 s plus 0.8 s
per case (217 cases, 233.6 s), and when scoring, your program
gets its own 60 s plus 0.8 s for each of the 64 workload cases, 111.2 s (the
reference is timed separately). Running out of any of these fails the
submission. The baseline spends about 3.4 billion cpu per signature: about
a third of what one mainnet transaction allows (10,000,000,000), and far
inside every limit here. A case whose program uses `sliceByteString` and
returns a value is evaluated a second time with the node's argument checks
added (`node-rejects` if one fails); that second run counts in the same
wall-time limits, never in the budget.

The judge also caps its own memory at 4 GiB (`memory-limit`), and a judge
killed while it runs your program, for example by a stack overflow, fails
the submission too (`judge-died`). Its evaluator copies constructor values
where the node shares them, so a program that is cheap on the budget can
still hit either limit here; such a submission is rejected, not retried. A
program whose costliest workload case does not fit one transaction
(10,000,000,000 cpu and 16,500,000 mem) is rejected when the reference's
fits (`exceeds-tx-limits`).

Running out of budget, an evaluator panic, `overflow` and `node-rejects` (a
call the node would reject) never count as an expected error.
`THREAT_MODEL.md`, "Known divergences from the node", lists the inputs where
the judge's evaluator is known to differ from the node (not a complete list);
keep away from them.

## How it is scored

The fee of one run is what a transaction holding the program as a reference
script pays to run it once, in lovelace:
`fee = mem × 0.0577 + cpu × 0.0000721 + ref_bytes × 15`, where `ref_bytes` is the program's flat size plus 1 to 3 bytes of CBOR
header. `fee_ratio` is the reference's total fee over the workload divided by
yours. Size is priced at 15 lovelace per byte per run, so a smaller program
and a cheaper-to-run program both raise the score: trading size for steps is
the game. To beat the record, a submission must improve on it by at least 1%
(`min_improvement_bips = 100`).

For aiken-lms the reference is the baseline, 1,852 bytes of flat. On the
workload of seed 1000 it costs 615,293.05 lovelace to run per signature (the
mean) plus 27,825 for its 1,855 charged bytes, 643,118.05 in all. As an
illustration of how the score moves, not a target: building the
`I ‖ u32str(q)` prefix of the hashes once, and `I ‖ q ‖ u16str(i)` once per
chain, gives `fee_ratio` ≈ 1.121 (`exec_fee_ratio` ≈ 1.127) against the
baseline. The record is far above that ("What you must beat" above).
