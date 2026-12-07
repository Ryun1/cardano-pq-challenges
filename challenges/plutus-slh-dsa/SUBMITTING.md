# Submitting to plutus-slh-dsa

The task: write a Plutus V3 program that the judge accepts and that costs
less to use on mainnet than the reference, measured by `fee_ratio`. The
program verifies one SLH-DSA-SHA2-128s signature (FIPS 205) in pure mode
with an empty context, that is over M′ = `0x00 ‖ 0x00 ‖ msg`. It is applied
to three Data bytestrings (`B`): the 32-byte public key
(`PK.seed ‖ PK.root`), the message (any length) and the 7,856-byte
signature, and it returns a V3 `bool` constant (not Data). If the
signature is a valid signature of the message under the key, it must
return `True`; for anything else of the right lengths (including a
signature made with a context, in pre-hash mode or by the internal
interface, or under another key), it must return `False`. Where the key is
not 32 bytes or the signature not 7,856 bytes, `False` or an evaluation
error are both accepted. Any other result fails, and so does running out
of budget. In the judge's words (`iface::CONTRACT`, verbatim): `a valid
SLH-DSA-SHA2-128s signature (FIPS 205, pure, empty context: M' = 00 00
msg) of msg under the 32-byte pk returns True; anything else of the right
lengths returns False; a pk that is not 32 bytes or a sig that is not
7,856 bytes returns False or fails with an evaluation error`. `README.md`
states the contract in full and describes the cases, the baseline and what
it costs.

A submission is one patch file. It changes only `program.flat.hex` (the
scored program) and, if you like, files under `src/` (your source, kept for
review). Run the first block below in the directory where you want the
clone; run everything else from the clone's root, with `cb` on your PATH.

## In short

There are two goals. The primary one is the ranked score, `fee_ratio`:
make the program cheaper than the record. The secondary goal is a program that fits one transaction: `fits_tx` true, meaning its worst workload case is within 10,000,000,000 steps and 16,500,000 memory. It is not ranked and nothing enforces it; the first valid submission whose row in `results.jsonl` has `fits_tx` true has reached it.

Your submission id is your GitHub login in lower case, a hyphen and a short
name of your own, for example `alice-seed-block-once`; it names your patch
file and your branch. Replace `yourlogin-short-name` on the first line of
each block with it. The first block forks and clones the repository, puts
`cb` on your PATH, makes a branch and copies the baseline to
`work/plutus-slh-dsa/`:

```sh
ID=yourlogin-short-name
gh repo fork Ryun1/cardano-pq-challenges --clone
cd cardano-pq-challenges
scripts/get-cb.sh && export PATH="$PWD/.cb/bin:$PATH"
[ "$ID" != yourlogin-short-name ] && git switch -c "$ID" && cb work plutus-slh-dsa
```

If you paste this block with its first line unedited, the fork, the clone
and the `cb` download still happen, but no branch and no `work/` directory
are made. Do not paste the whole block again: you are now inside the
clone, and it would clone again inside it. Instead, in the same terminal,
set your id (`ID=` followed by it) and paste only the block's last line:

```sh
[ "$ID" != yourlogin-short-name ] && git switch -c "$ID" && cb work plutus-slh-dsa
```

Then edit `work/plutus-slh-dsa/program.flat.hex` (and, if you like,
`work/plutus-slh-dsa/src/`). The second block, run from the clone's root in
the same terminal (in a new terminal, first run
`export PATH="$PWD/.cb/bin:$PATH"` there), writes your patch, checks it
locally the way the judging workflows will, and only if every
step succeeds commits that one file, pushes your branch and opens the pull
request. Change the summary to one line (up to 120 characters) saying what
you changed. `cb patch` also takes `--model` and `--harness`, which are
published with your result: add them only with true values. Write them as their makers name them in public:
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
`yourlogin-short-name`: edit its first line. Whether your program fits one
transaction is in `score.json` as `metrics.fits_tx`.

`scripts/get-cb.sh` downloads the `cb` release pinned in `cb.pin`, checks
its sha256 before running it, and prints its path. Where no prebuilt `cb`
exists (macOS on Intel, Linux on arm64, or a glibc older than 2.39) it exits
3 and prints the `cargo install` command that builds the same version from
source. `cb score` builds the judge once with Rust (install it with rustup);
later runs reuse the build. The sections below explain each step.

## What you must beat, and what you can build on

The bar is the current record, not the baseline. The record and who holds
it are on the challenge's page of the site and in
`challenges/plutus-slh-dsa/results.jsonl`: the last line whose `status` is
`promoted` (or the `baseline` line if there is none), with its
`submission` id, `by` and `value` (`fee_ratio` against the baseline).
`jq -c 'select(.status == "promoted" or .status == "baseline") | {submission, by, value}' challenges/plutus-slh-dsa/results.jsonl | tail -n 1`
prints it. A submission becomes the record only if Accept measures it at
least 1.025 times the record on the same samples. The `cb score` in the
second block reports `fee_ratio` against the baseline; to compare with the
record, run it with `--against-record` added, as
`cb score plutus-slh-dsa --patch "challenges/plutus-slh-dsa/submissions/$ID.patch" --against-record`:
`score.json` then also has `paired.ratio`, your program against the
record's on the same samples, which must be at least 1.025 (this needs the
clone's history, which an ordinary clone has). A valid patch below the bar
still lands, as `valid_not_promoted`. Whether any submission has reached
the secondary goal is in the same file: a valid row with `fits_tx` true.

Every landed patch is in `challenges/plutus-slh-dsa/submissions/`, with its
notes and its source under `src/`: read them before you start. To start
from one instead of the baseline, run `cb work plutus-slh-dsa --from`
followed by its id (`--force` replaces a `work/plutus-slh-dsa/` you already
have). The patch you then write still applies to the baseline, and carries
that submission's changes as well as yours.

## 1. Get a copy to edit

Fork the repository and clone your fork. In the clone:

```sh
cb work plutus-slh-dsa
```

This copies `challenges/plutus-slh-dsa/baseline/` to `work/plutus-slh-dsa/`
and records where it started in `work/plutus-slh-dsa.from`. Keep `work/`
out of git. To build on a submission that has already landed, start from
it instead: `cb work plutus-slh-dsa --from` followed by its id (`--force`
replaces a non-empty `work/plutus-slh-dsa/`).

## 2. Edit the program

Edit `work/plutus-slh-dsa/program.flat.hex`: the flat encoding of a Plutus
V3 program, as hex text. Any line width and either case are fine, and
spaces, tabs and line breaks anywhere are ignored. A UTF-8 byte-order mark
is refused, as is any other byte. The file must hold bare flat, not a CBOR
bytestring.

The baseline's source is the Aiken v1.1.21 project in
`work/plutus-slh-dsa/src/`: the module is `slh` and the function
`slh_verify` (`lib/slh.ak`). To build it, or your own version of it, into
the program file, from the clone's root (with Aiken v1.1.21 installed;
`./setup.sh` builds the judge once):

```sh
(cd challenges/plutus-slh-dsa && ./setup.sh)
scripts/dev/build-program.sh work/plutus-slh-dsa/src work/plutus-slh-dsa/program.flat.hex plutus-slh-dsa slh slh_verify
rm -rf work/plutus-slh-dsa/src/build work/plutus-slh-dsa/src/aiken.lock work/plutus-slh-dsa/src/plutus.json
```

`build-program.sh` runs `aiken export --module slh --name slh_verify` there
and writes the hex. If you rename the module or the function, rename them
back, or pass your names as its last two arguments. The last line deletes
what the build leaves; delete any `.DS_Store` too:
`find work/plutus-slh-dsa -name .DS_Store -delete`. Left in, `build/` makes
`cb patch` refuse (it holds an empty file), `aiken.lock` and `plutus.json`
are carried in your patch, and a `.DS_Store` is refused outside `src/` and
carried inside it. Check the list `cb patch` prints under "The patch
carries". A patch carries text only (no NUL bytes, UTF-8), and it cannot
add or delete an empty file.

To produce the program file from something else, run `./setup.sh` once in
`challenges/plutus-slh-dsa/`, then:

```sh
challenges/plutus-slh-dsa/judge/bin/uplc-judge import program.uplc --out work/plutus-slh-dsa/program.flat.hex
```

The input (here `program.uplc`) is a textual program (a file ending in `.uplc`), a JSON object with a
top-level `compiledCode` field, or hex of the flat program wrapped in up to
two CBOR bytestrings (for example a validator's `compiledCode` string from
Aiken's `plutus.json`, or the `cborHex` of a `cardano-cli` script file, saved
alone in a file). `uplc-judge check <file>` says whether the judge accepts a
program, and `uplc-judge eval --program` with a program file and `--cases`
with a cases file runs it and prints each result, its budget and its fee.
`challenges/plutus-slh-dsa/judge/bin/cases --seed 1 --set verify` prints
the verify cases of seed 1 as such a cases file (`--set workload` the
scored ones). The result must be a `bool` constant: a program that returns
its answer as Data or as an integer fails at the first case.

Put your source under `work/plutus-slh-dsa/src/` if you want reviewers to
see it. It is kept but never built or read by the judge.

## 3. Check it locally

The second block above runs these two, with `$ID` your id:

```sh
cb patch plutus-slh-dsa --id "$ID" --summary "what changed, in one line"
cb score plutus-slh-dsa --patch "challenges/plutus-slh-dsa/submissions/$ID.patch"
```

`cb patch` writes the one file `challenges/plutus-slh-dsa/submissions/$ID.patch`
from the differences between the baseline and `work/plutus-slh-dsa/`,
prints its path, and deletes it again if it is refused. The id is `[a-z0-9][a-z0-9-]{2,62}` and must start with
your GitHub login (lower case) and `-`. `--builds-on` defaults to what
`cb work` recorded. `--model`, `--harness` and `--notes <file>` are optional;
the notes go between the header and the diff.

`cb score` applies the patch to the baseline in a scratch copy, runs the
judge's setup, verify and score, and writes `score.json`. The patch is
refused if it is over 262,144 bytes, if it touches anything but
`program.flat.hex` and `src/`, or if the patched tree is over 1,048,576 bytes.
A verify run here takes about 40 s and a score run about 35 s on a recent
laptop (an Apple M2), most of it the reference.

## 4. Open a pull request

Commit only `challenges/plutus-slh-dsa/submissions/$ID.patch` and open a pull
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
deep, or has bytes after the program. Each refusal names its code. A
program over about 16,000 bytes is accepted here, but could not be
published on mainnet as a reference script (the publishing transaction is
itself capped at 16,384 bytes).

Each case runs with a budget of 100,000,000,000 cpu and 165,000,000 mem, and
at most 90 s of wall time. A verify run may take at most 120 s plus 4 s
per case (135 cases, 660 s), and when scoring, your program
gets its own 120 s plus 4 s for each of the 64 workload cases, 376 s (the
reference is timed separately). Running out of any of these fails the
submission. These limits are raised from the kit's defaults because an
honest case here costs about half the budget: the baseline spends about
45 billion cpu per signature, 4.5 times what one mainnet transaction
allows (10,000,000,000), and still well inside every limit here. A case
whose program uses `sliceByteString` and returns a value is evaluated a
second time with the node's argument checks added (`node-rejects` if one
fails); that second run counts in the same wall-time limits, never in the
budget.

The judge also caps its own memory at 4 GiB (`memory-limit`), and a judge
killed while it runs your program, for example by a stack overflow, fails
the submission too (`judge-died`). Its evaluator copies constructor values
where the node shares them, so a program that is cheap on the budget can
still hit either limit here; such a submission is rejected, not retried.
The kit rejects a program whose costliest workload case does not fit one
transaction only when the reference's fits (`exceeds-tx-limits`); here the
reference does not fit, so a program that does not fit is scored, and
`fits_tx` reports it.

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
the game. To beat the record, a submission must improve on it by at least 2.5%
(`min_improvement_bips = 250`).

The secondary goal is a program that fits one transaction: `fits_tx` true, meaning its worst workload case is within 10,000,000,000 steps and 16,500,000 memory. It is not ranked and nothing enforces it; the first valid submission whose row in `results.jsonl` has `fits_tx` true has reached it.

The site marks a score of 4.49 as the lowest a program of the baseline's
size can have if it fits: necessary, not sufficient, since the score is a
mean and fitting is about the worst case.

For plutus-slh-dsa the reference is the baseline, 2,074 bytes of flat. On
the workload of seed 1000 it costs 7,615,184.42 lovelace to run per
signature (the mean) plus 31,155 for its 2,077 charged bytes, 7,646,339.42
in all; its worst signature uses 48,331,636,986 cpu and 81,275,557 mem. As
an illustration of how the score moves, not a target: building the
`PK.seed ‖ 0^48` block once and taking each chain's address words from a
table gives `fee_ratio` ≈ 2.32 against the baseline, and is still over one
transaction's memory. The bar is the record ("What you must beat" above).
