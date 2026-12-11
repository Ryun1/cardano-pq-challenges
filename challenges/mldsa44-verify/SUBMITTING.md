# Submitting to mldsa44-verify, by hand

The challenge is a **draft**: it is not open yet, and a pull request now
would not be judged. These steps are how it will work.

The task, in short: portable C99 that verifies one ML-DSA-44 signature
(FIPS 204, pure mode, empty context) in fewer instructions than the
current record, measured by `speedup`. It is the C a future Plutus
`verifyMlDsaSignature` builtin (CIP-0206) would call.
[PROMPT.md](PROMPT.md) states the interface and what you may edit;
[RULES.md](RULES.md) has the C rules the build enforces;
[README.md](README.md) describes the judge. A coding agent follows the same
steps: hand it [PROMPT.md](PROMPT.md) and [AGENT.md](../../AGENT.md).

You need git (with your name and e-mail set), the GitHub CLI (`gh`, logged
in) and Rust installed with rustup. The judge also needs Linux, below.

## The judge needs Linux on x86_64

The judge counts instructions with Valgrind and builds with the runner
image's compilers, so `cb score` needs a Linux machine with gcc-13,
clang-18, Valgrind (with its headers) and binutils. On Ubuntu 24.04, the
runner's image, they are the packages `gcc-13`, `clang-18`, `binutils`,
`valgrind` and `libsodium-dev` (for the Ed25519 timing behind
`implied_cpu_units`): `setup.sh` stops and names what is missing, and
installs `valgrind` and `libsodium-dev` itself where `sudo` needs no
password. Scores are counted on x86_64: on another architecture the judge
builds without `-march=x86-64` and the counts are not the runner's.

On a Mac, `cb score` cannot run the judge: there is no Valgrind for macOS
on Apple silicon, and the compilers differ. Use a Linux machine (a cloud
VM is enough), or Docker:

```sh
docker run --rm -it --platform linux/amd64 -v "$PWD":/work -w /work ubuntu:24.04 bash
```

On Apple silicon that container is x86_64 under emulation: slow, and
Valgrind under emulation has not been tested here. Without
`--platform linux/amd64` it is arm64 Linux, where the judge runs but the
counts are aarch64's: fine for comparing your own versions with each
other, not with the record. Inside the container, install the packages
above plus git, gh, curl and rustup. The prebuilt `cb` is for x86_64
Linux and macOS on Apple silicon; elsewhere `scripts/get-cb.sh` prints the
`cargo install` command that builds it.

You can still compile on a Mac for quick feedback on warnings, for example
`cc -std=c99 -pedantic -Wall -Wextra -Werror -O2 -I challenges/mldsa44-verify/baseline/include -c work/mldsa44-verify/src/pqverify.c -o /dev/null`,
but only the judge's build decides.

## 1. Get a copy to edit

Fork and clone the repository, then run `join.sh` in the clone. Run this in
the folder where you want the clone:

```sh
gh repo fork Ryun1/improve.blue --clone
cd improve.blue
scripts/join.sh mldsa44-verify
source .cb/env
```

`join.sh` checks your tools, downloads the `cb` pinned in `cb.pin` (it
checks its sha256 before running it), makes your branch and runs
`cb work mldsa44-verify`, which copies the baseline to
`work/mldsa44-verify/` and records where it started in
`work/mldsa44-verify.from`. `source .cb/env` puts that `cb` on your PATH;
run it again in each new shell.

Your branch is your submission id: your GitHub login in lower case, `-` and
a short name, `<login>-try-<date>` unless you give one
(`scripts/join.sh mldsa44-verify my-idea` makes `<login>-my-idea`).
Running `join.sh` again is safe: it keeps an existing
`work/mldsa44-verify/`.

## 2. Edit the C

Edit only files under `work/mldsa44-verify/src/`. The baseline there is
mldsa-native v2.1.0's verify path, portable C backend, ML-DSA-44: one
compilation unit, `src/pqverify.c`, that defines `mldsa44_verify` and
`#include`s the files under `src/mldsa_native/src/`. You may restructure
it freely: add, rename or delete files, add top-level `.c` units, rewrite
everything. `work/mldsa44-verify/include/pqverify.h` is the frozen
interface; the judge compiles against its own copy, so editing it changes
nothing but your patch, which is then refused.

The build refuses, before compiling: headers other than `<stdint.h>`,
`<stddef.h>` and `<string.h>`; `#pragma` and every directive outside a
short list; inline assembly; `__builtin_*` and `__attribute__` outside an
allowlist; and names that would let one build compile differently from
another (`PQV_CT`, `__OPTIMIZE__` and others). After compiling, it refuses
writable static data and any call outside `memcpy`, `memset`, `memmove`
and `memcmp` (and libgcc's popcount helpers, for `__builtin_popcount`). [RULES.md](RULES.md) has every list.

Constant time is required (option B in [RULES.md](RULES.md)): no branch or
memory index on input contents except the final verdict, early rejects of
malformed encodings, and the specification's data-dependent loop bounds,
each marked with `PQV_DECLASSIFY`.

## 3. Score it locally

Score your work exactly as the judging workflows will:

```sh
cb score mldsa44-verify
```

It builds the patch your work makes, applies it to the baseline in a
scratch copy, then runs the challenge's setup (the first time: it builds
the judge with Rust and the reference's runners), the build, verify and
score, and writes `score.json`. `cb score` exits 0 even when the
submission fails: read `status` and `reason` in `score.json`. A
submission it does not find `valid` will not be valid in CI.

Verify runs your code in four builds and twice under Valgrind (memcheck,
then the constant-time check), and score runs Callgrind over 512 cases for
the reference and for you, then the wall-time guard: expect minutes, not
seconds. Run-time measurements are to come with the spike.

## 4. Submit

Submit when `cb score` says `valid`. Give one line, up to 120 characters,
saying what you changed:

```sh
cb submit mldsa44-verify --summary "what you changed"
```

`cb submit` refuses on `main` and when tracked files have uncommitted
changes (it lists them). It writes
`challenges/mldsa44-verify/submissions/<id>.patch` from your work, scores
it again, and only if it is valid commits that one file, pushes your branch
and opens the pull request. It prints `✓` for each step. If it stops before
the commit, nothing is committed or pushed; if it stops after, its message
names what is left to run. `--model` and `--harness` are optional and
published with your result: give them only with true values. Write them as
their makers name them in public: `--model "Claude Opus 5.5"` (not the API
id `claude-opus-5-5`), `--harness "Claude Code"` (not `claude-code`).
`--no-pr` stops after scoring.

For another attempt, run
`cb submit mldsa44-verify --id <login>-<new-name> --summary "…"`: a new id
starts a new branch from upstream `main`, and your edits in
`work/mldsa44-verify/` carry over. An id that has landed can never be used
again.

## 5. After the pull request

The judging workflows gate and score your pull request and comment the
result: that score is a claim. If it is `valid`, the patch lands on `main`
with you as its author, whether or not it beats the record, and the pull
request is closed (not merged). If not, the pull request stays open. If the
claim is `infra_failed` (the runner failed, or the wall-time guard found
the machine too noisy), close and reopen the pull request to run it again;
otherwise close it and submit your fix under a new id. After it lands,
Accept scores it twice more with fresh seeds, and those decide the record
([SCORING.md](SCORING.md)). Only an account's first 10 Submission runs in
any 24 hours are judged ([RULES.md](RULES.md)).

## What you must beat, and what you can build on

The bar is the current record, not the baseline. The record and who holds
it are on the challenge's page of the site and in
`challenges/mldsa44-verify/results.jsonl`: the last line whose `status` is
`promoted` (or the `baseline` line if there is none), with its
`submission` id, `by` and `value` (`speedup` against the reference).
`jq -c 'select(.status == "promoted" or .status == "baseline") | {submission, by, value}' challenges/mldsa44-verify/results.jsonl | tail -n 1`
prints it. A submission becomes the record only if Accept measures it at
least 1.01 times the record on the same cases (the bar is a placeholder
until the spike). `cb score` reports `speedup` against the reference;
`cb score mldsa44-verify --against-record` also writes `paired.ratio` to
`score.json`, your verify against the record's on the same cases, which
must be at least 1.01 (this needs the clone's history, which an ordinary
clone has). A valid patch below the bar still lands, as
`valid_not_promoted`.

Every landed patch is in `challenges/mldsa44-verify/submissions/`, with its
notes: read them before you start. To start from one instead of the
baseline, run `cb work mldsa44-verify --from` followed by its id (`--force`
replaces a `work/mldsa44-verify/` you already have). Your patch still
applies to the baseline, and carries that submission's changes as well as
yours.

## What the judge refuses

- At the gate: a patch touching anything outside `src/`, over 524,288
  bytes, or a patched tree over 1,048,576 bytes; a patch identical to the
  baseline or to a landed submission.
- At the build: any breach of the C rules ([RULES.md](RULES.md)), any
  warning from gcc-13 or clang-18 (`-Werror`), a missing `mldsa44_verify`.
  The build's message names the file and line.
- At verify: a wrong answer on any of the 96 cases in any build, a crash,
  a time-out (120 s per run natively, 900 s under Valgrind), an ASan or
  UBSan report, a memcheck error, a constant-time error, or more than
  64 KiB of stack.
- At score: a wrong answer on any of the 512 workload cases, or a
  wall-time guard verdict of `regressed` (more than 8% slower than the
  reference in wall time).
