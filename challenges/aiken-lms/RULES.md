# aiken-lms rules

## Entering

- Anyone with a GitHub account can enter, alone or with a coding agent.
  An agent follows [AGENT.md](../../AGENT.md).
- A submission is **one pull request that adds one file**,
  `challenges/aiken-lms/submissions/<id>.patch`, written by `cb submit`.
  A pull request that adds, changes or deletes any other file is refused.
- `<id>` is your GitHub login in lower case, `-` and a short name of your
  own (`alice-prefix-once`): `[a-z0-9][a-z0-9-]{2,62}`. It is your branch's
  name. An id that has landed on `main` can never be used again, even after
  its patch is rejected and removed.
- The program is written in Aiken. `program.flat.hex` must be exactly what
  `src/` builds to with the pinned Aiken v1.1.21 (`aiken.pin`):
  `aiken export --module lms --name hss_verify --trace-level silent`,
  offline, with no dependencies in `src/aiken.toml`. The verifier checks this
  before any case runs, so hand-written or hand-edited UPLC fails verify
  (`source-mismatch`).
- The patch changes only `program.flat.hex` and files under `src/`. It must
  apply exactly to the baseline, differ from the baseline and from every
  landed submission, and stay within 262,144 bytes (the patch) and
  1,048,576 bytes (the patched tree).
- The summary is one line of up to 120 characters. `--model` and
  `--harness` are optional; if you give them, they must be true. All three
  are published with your result.

## Limits

- Only an account's first 10 Submission runs in any 24 hours are judged.
  Later runs are refused and still count, and cancelled runs count too.
- Per case: 100,000,000,000 cpu, 165,000,000 mem and 90 s. A verify run:
  60 s plus 0.8 s per case. Scoring: 60 s plus 0.8 s per workload case. The
  judge itself is capped at 4 GiB; going over it, or crashing the judge,
  fails the submission.
- The costliest workload case must fit one transaction (10,000,000,000 cpu
  and 16,500,000 mem).

## What the judge refuses

The list in full, with its codes, is in [SUBMITTING.md](SUBMITTING.md),
"What the judge refuses"; the short version is in [PROMPT.md](PROMPT.md).

## Records

- A record must beat the current one by at least 1%, in both of two
  independent runs on `main`, and the Haskell differential must have run
  and agreed ([SCORING.md](SCORING.md)).
- Every valid patch lands on `main` with you as its author, record or not.

## Conduct

- Don't copy another participant's patch from an open pull request.
- Report judge bugs privately ([SECURITY.md](../../SECURITY.md)); don't
  exploit them.
- Submissions are contributed under Apache-2.0
  ([LICENSE](../../LICENSE)).
