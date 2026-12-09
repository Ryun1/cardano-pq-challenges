# plutus-ml-dsa-44 rules

## Entering

- Anyone with a GitHub account can enter, alone or with a coding agent.
  An agent follows [AGENT.md](../../AGENT.md).
- A submission is **one pull request that adds one file**,
  `challenges/plutus-ml-dsa-44/submissions/<id>.patch`, written by
  `cb submit`. A pull request that adds, changes or deletes any other file
  is refused.
- `<id>` is your GitHub login in lower case, `-` and a short name of your
  own (`alice-rows-keccak`): `[a-z0-9][a-z0-9-]{2,62}`. It is your
  branch's name. An id that has landed on `main` can never be used again,
  even after its patch is rejected and removed.
- The scored file is `program.flat.hex`. It may be hand-written UPLC;
  `src/` is kept for review and never built. The judge checks the
  program's answers, not how it was made: there is no source check here,
  unlike aiken-lms. Put the source you wrote, in whatever form, under
  `src/`, so that a reviewer can read it.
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
- Per case: 1,000,000,000,000 cpu and 1,650,000,000 mem (100 times one
  transaction, not the kit's 10, because the plain baseline needs at least
  87 times), and 90 s of wall time. A verify run:
  120 s + 9 s per case (966 s). Scoring: 120 s + 9 s per case for each
  program (408 s). The judge itself is
  capped at 4 GiB; going over it, or crashing the judge, fails the
  submission.
- The program may not use the array builtins (`lengthOfArray`,
  `listToArray`, `indexArray`, flat tags 89–91) or array constants: mainnet
  has them, but the judge's evaluator cannot run them, so it refuses them.
- Fitting one transaction (10,000,000,000 cpu and 16,500,000 mem for the
  costliest workload case) is the secondary goal: reported as `fits_tx`,
  never ranked and never required, because the baseline does not fit.

## What the judge refuses

The list in full, with its codes, is in [SUBMITTING.md](SUBMITTING.md),
"What the judge refuses"; the short version is in [PROMPT.md](PROMPT.md).

## What review checks

Three shortcuts no per-run case can catch are not allowed. The maintainer
reads every promotion, and a record that takes any of them is not a valid
record ([THREAT_MODEL.md](THREAT_MODEL.md)):

- comparing fewer than all 32 bytes of `c̃` with the recomputed `c̃′` (one-
  and two-byte prefixes are trapped every run; three bytes or more cannot
  be);
- squeezing a fixed amount of SHAKE output: ExpandA must keep squeezing
  SHAKE128 past 5 blocks for a polynomial that needs it, and SampleInBall
  SHAKE256 past 1 block;
- dropping HintBitUnpack's count-min check (a cumulative hint count that
  decreases must be rejected): without it, a signature with an empty hint
  polynomial has a second valid encoding.

## Records

- A record must beat the current one by at least
  2.5%, in both of two independent runs on
  `main`, and the Haskell differential must have run and agreed
  ([SCORING.md](SCORING.md)).
- Every valid patch lands on `main` with you as its author, record or not.

## Conduct

- Don't copy another participant's patch from an open pull request.
- Report judge bugs privately ([SECURITY.md](../../SECURITY.md)); don't
  exploit them.
- Submissions are contributed under Apache-2.0
  ([LICENSE](../../LICENSE)).
