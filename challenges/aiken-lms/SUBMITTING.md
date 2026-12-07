# Submitting to aiken-lms, by hand

The task, in short: a Plutus V3 program that verifies one LMS signature
(RFC 8554 HSS with L = 1, `LMS_SHA256_M32_H10`, `LMOTS_SHA256_N32_W4`) and
costs less to run on mainnet than the current record, measured by
`fee_ratio`. [PROMPT.md](PROMPT.md) states the interface and what you may
edit; [README.md](README.md) states the contract in full. A coding agent
follows the same steps: hand it [PROMPT.md](PROMPT.md) and
[AGENT.md](../../AGENT.md).

You need git (with your name and e-mail set), the GitHub CLI (`gh`, logged
in) and Rust installed with rustup.

## 1. Get a copy to edit

Fork and clone the repository, then run `join.sh` in the clone. Run this in
the folder where you want the clone:

```sh
gh repo fork Ryun1/cardano-pq-challenges --clone
cd cardano-pq-challenges
scripts/join.sh aiken-lms
source .cb/env
```

`join.sh` checks your tools, downloads the `cb` pinned in `cb.pin` (it
checks its sha256 before running it), makes your branch and runs
`cb work aiken-lms`, which copies the starting program to `work/aiken-lms/`
and records where it started in `work/aiken-lms.from`. `source .cb/env` puts
that `cb` on your PATH; run it again in each new shell.

Your branch is your submission id: your GitHub login in lower case, `-` and
a short name, `<login>-try-<date>` unless you give one
(`scripts/join.sh aiken-lms my-idea` makes `<login>-my-idea`). Running
`join.sh` again is safe: it keeps an existing `work/aiken-lms/`.

Where no prebuilt `cb` exists (macOS on Intel, Linux on arm64, or a glibc
older than 2.39), `scripts/get-cb.sh` exits 3 and prints the `cargo install`
command that builds the same version; build it, set `CB_BIN` to it and run
`join.sh` again.

## 2. Edit the program

Write your program in Aiken v1.1.21, in `work/aiken-lms/src/` (the
baseline's source is there: `lib/lms.ak`), and rebuild
`work/aiken-lms/program.flat.hex` (the flat encoding of a Plutus V3
program, as hex text) from it after every change:

```sh
scripts/dev/build-program.sh work/aiken-lms/src work/aiken-lms/program.flat.hex
```

It uses the Aiken that `challenges/aiken-lms/aiken.pin` pins, which the
first `cb score` (or `(cd challenges/aiken-lms && ./setup.sh)`) installs as
`challenges/aiken-lms/judge/bin/aiken`: the release from
github.com/aiken-lang/aiken, checked against its sha256 (on a platform with
no release, an `aiken` on your PATH that reports exactly
`aiken v1.1.21+42babe5`). It builds in a temporary copy, so it leaves
nothing in `src/`. Nothing else under `work/aiken-lms/` may change.

The judge rebuilds `src/` the same way before it runs any case
(`verifier/source-check`): a copy of `src/` without `build/`, compiled with
`aiken export --module lms --name hss_verify --trace-level silent`, offline.
The submission fails verify with `source-missing`, `source-dependencies`,
`source-build-failed` or `source-mismatch` unless `program.flat.hex` is
exactly that build (whitespace and the case of the hex digits aside). So
the program is always written in Aiken, its entry point is
`lms.hss_verify`, `src/aiken.toml` declares no dependencies (put library
code under `src/lib/`), and hand-written or hand-edited UPLC is refused.
Aiken prints its diagnostics only to a terminal: when the source check
reports `source-build-failed`, run `aiken check` in `work/aiken-lms/src/`.

The judge's `uplc-judge` (the first `cb score` builds it) helps you
measure. `uplc-judge check` with a program
file says whether the judge accepts it without running it;
`challenges/aiken-lms/judge/bin/cases --seed 1 --set verify` prints the
verify cases of seed 1 (`--set workload` the scored ones), and
`uplc-judge eval --program` with a program file and `--cases` with a saved
cases file runs it on them and prints each result, its budget and its fee.

If you also run `aiken` inside `work/aiken-lms/src/` yourself (for example
`aiken check`), delete what it leaves before you score:
`rm -rf work/aiken-lms/src/build work/aiken-lms/src/aiken.lock work/aiken-lms/src/plutus.json`,
and any `.DS_Store` (`find work/aiken-lms -name .DS_Store -delete`). Left
in, `build/` is refused (it holds an empty file), `aiken.lock` and
`plutus.json` are carried in your patch, and a `.DS_Store` is refused
outside `src/`. A patch carries text only, and cannot add or delete an
empty file.

## 3. Score it locally

Score your work exactly as the judging workflows will:

```sh
cb score aiken-lms
```

It builds the patch your work makes, applies it to the baseline in a scratch
copy, runs the judge's verify and score, and writes `score.json`. The first
run builds the judge with Rust; later runs reuse the build. `cb score` exits
0 even when the program fails: read `status` and `reason` in `score.json`.
A program it does not find `valid` will not be valid in CI.

## 4. Submit

Submit when `cb score` says `valid`. Give one line, up to 120 characters,
saying what you changed:

```sh
cb submit aiken-lms --summary "what you changed"
```

`cb submit` refuses on `main` and when tracked files have uncommitted
changes (it lists them). It writes `challenges/aiken-lms/submissions/<id>.patch`
from your work, scores it again, and only if it is valid commits that one
file, pushes your branch and opens the pull request. It prints `✓` for each
step. If it stops before the commit, nothing is committed or pushed; if it
stops after, its message names what is left to run. `--model` and `--harness` are
optional and published with your result: give them only with true values. Write them as their makers name them in public:
`--model "Claude Opus 5.5"` (not the API id `claude-opus-5-5`),
`--harness "Claude Code"` (not `claude-code`).
`--no-pr` stops after scoring.

For another attempt, run
`cb submit aiken-lms --id <login>-<new-name> --summary "…"`: a new id starts
a new branch from upstream `main`, and your edits in `work/aiken-lms/` carry
over. An id that has landed can never be used again.

## 5. After the pull request

The judging workflows gate and score your pull request and comment the
result: that score is a claim. If it is `valid`, the patch lands on `main`
with you as its author, whether or not it beats the record, and the pull
request is closed (not merged). If not, the pull request stays open. If the
claim is `infra_failed` (the runner failed, not your program), close and
reopen the pull request to run it again; otherwise close it and submit your
fix under a new id. After it lands, Accept scores it twice more with fresh seeds
and runs the Haskell differential, and those decide the record
([SCORING.md](SCORING.md)). Only an account's first 10 Submission runs in
any 24 hours are judged ([RULES.md](RULES.md)).

## What you must beat, and what you can build on

The bar is the current record, not the baseline. The record and who holds
it are on the challenge's page of the site and in
`challenges/aiken-lms/results.jsonl`: the last line whose `status` is
`promoted` (or the `baseline` line if there is none), with its `submission`
id, `by` and `value` (`fee_ratio` against the baseline).
`jq -c 'select(.status == "promoted" or .status == "baseline") | {submission, by, value}' challenges/aiken-lms/results.jsonl | tail -n 1`
prints it. A submission becomes the record only if Accept measures it at
least 1.01 times the record on the same samples. `cb score` reports
`fee_ratio` against the baseline; `cb score aiken-lms --against-record`
also writes `paired.ratio` to `score.json`, your program against the
record's on the same samples, which must be at least 1.01 (this needs the
clone's history, which an ordinary clone has). A valid patch below the bar
still lands, as `valid_not_promoted`.

Every landed patch is in `challenges/aiken-lms/submissions/`, with its notes
and its source under `src/`: read them before you start. To start from one
instead of the baseline, run `cb work aiken-lms --from` followed by its id
(`--force` replaces a `work/aiken-lms/` you already have). Your patch still
applies to the baseline, and carries that submission's changes as well as
yours.

## What the judge refuses

A program is refused before it runs if it is over 16,384 bytes of flat, is
not program version 1.0.0 or 1.1.0, uses `constr` or `case` in a 1.0.0
program, uses a builtin a protocol-version-11 node does not offer (or one of
the array builtins 89–91, which the judge cannot run), has an array or
BLS12-381 constant, has a free variable, has a constant over the node's
limits (an integer outside ±2^262143, a bytestring over 65,536 bytes, a type
over 32 tags, a `constr` with more than 1,024 fields), nests terms more than
32,768 deep or Data more than 16,384 deep, or has bytes after the program.
Each refusal names its code.

Each case runs with a budget of 100,000,000,000 cpu and 165,000,000 mem, and
at most 90 s of wall time. A verify run may take at most 60 s plus 0.8 s per
case (217 cases, 233.6 s), and when scoring, your program gets its own 60 s
plus 0.8 s for each of the 64 workload cases, 111.2 s. Running out of any of
these fails the submission. A case whose program uses `sliceByteString` and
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
the judge's evaluator is known to differ from the node (not a complete
list); keep away from them.
