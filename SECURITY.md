# Security

## Reporting a vulnerability

Report it privately, through GitHub's private vulnerability reporting:
the repository's **Security** tab, then **Report a vulnerability**
(<https://github.com/Ryun1/improve.blue/security/advisories/new>).
Do not open a public issue or pull request for it: a pull request is
public as soon as it is opened, and the workflows run on it.

Report privately anything that could:

- give a pull request a token with write access or a secret, or run its
  code in a job that holds one, or in the Submission, Comment, Accept or
  Site workflow;
- write to `main` other than through the pipeline described below, or
  forge or change an entry in a challenge's `results.jsonl`;
- make a judge accept a wrong program (one that does not do what the
  challenge's contract says) or score a program higher than it should,
  including an input on which the judge's evaluator accepts what a Cardano
  node would reject;
- let a program escape an evaluator, in particular in Accept's
  differential job (below);
- make `scripts/get-cb.sh` run a `cb` other than the pinned one.

A problem in `cb` itself can be reported here too; it comes from the
builder, <https://github.com/Ryun1/auto-research-challenge-builder>, and
will be followed up there.

## The trust model, in short

The workflows are in `.github/workflows/` and their scripts in
`scripts/ci/`. Submission, Comment, Accept and Site run `main`'s copy.
CI runs a pull request's own copy of the workflows and scripts, with a
read-only token and no secrets, and skips pull requests that only add a
submission.

- **The untrusted side has no secrets.** The Submission workflow
  (`pull_request_target`) gates and scores a pull request with a read-only
  token (`contents: read`, and `actions: read` in the gate job for the
  daily cap), no secrets and no environment. It fetches the pull request's
  head as git objects and never checks it out; nothing from the pull
  request is executed. The gate writes the patched files out as data; the
  Aiken compiler pinned on `main` (`challenges/aiken-lms/aiken.pin`,
  installed by `setup.sh` after a sha256 check) compiles the submission's
  `src/` to check that it builds to the submitted program (Aiken has no
  build scripts or macros; it evaluates module constants, pure code with
  no I/O, under a time and memory limit; dependencies are refused), and the judge,
  built from `main` by the challenge's `setup.sh`, evaluates the program;
  on Linux both run as `nobody` with no network.
- **Only two jobs push to `main`:** the Comment workflow's `comment` job,
  which logs each scored attempt and lands a valid patch, and the Accept
  workflow's `record` job, which logs verdicts and deletes rejected
  patches. Both run in the `results` environment, and push with a deploy
  key that is a secret of that environment only (`RESULTS_DEPLOY_KEY`), not
  of the repository; the environment is restricted to `main`. Comment takes
  the pull request's number and author from the event and the API; Accept
  takes them from the landing commit's trailers, which only Comment writes;
  neither takes them from an artifact. Commit messages carry only checked
  ids, logins and numbers, and the only file either job writes from a pull
  request is its patch file.
- **Landing re-gates.** Comment gates the patch again against `main` as
  just fetched, immediately before each push attempt, so of two pull
  requests with the same patched files only one lands. Nothing gates a
  landed patch again.
- **The differential runs before recording.** Accept scores each landed
  patch twice with fresh seeds (sandboxed, as above) and runs the Haskell
  differential (the node's own evaluator) on its program before
  `cb record`. A differential that ran and disagreed turns every valid
  claim into `infra_failed`; one that could not run logs nothing, and the
  patch waits for the next Accept run. Either way the patch cannot be
  promoted without a differential that ran and agreed.
- **The differential job is not sandboxed.** Accept's `differential` job
  evaluates the landed program with both evaluators (the judge's and
  Haskell `uplc`) as the runner's own user (which has passwordless sudo on
  GitHub's runners), with network access, outside
  the sandbox the scoring uses. It holds no secret and a read-only token,
  and cannot push; but the `record` job trusts the `differential.json` it
  uploads. A program that escaped an evaluator there could forge that
  result, and might also upload or replace the `score-*` artifacts that
  the `record` job reads by name in the same run, so the sandboxed scores
  do not bound it. It still holds no secret and cannot push: the worst
  case is a false entry in `results.jsonl` (a false record), which a
  maintainer can correct. Such an escape is in scope for a report.
- **Pinned tools.** Every action is pinned by commit SHA. In the
  workflows that run `main`'s copy, `cb` comes only from
  `scripts/get-cb.sh`, which checks the sha256 in `main`'s `cb.pin` before
  it makes the download executable. Any other change to `main` needs a
  pull request approved by the code owner; repository admins and deploy
  keys can bypass that rule
  ([`.github/rulesets/main.json`](.github/rulesets/main.json)).

What this does not cover: no human reviews a submission before it lands or
is promoted; a score comment on a pull request is a claim, and only
Accept's verdict can make a submission the record; and anyone can copy an
open pull request's public patch and land it first under their own id.

Each challenge's threat model says what its judge defends against and
what it does not:

- aiken-lms: [`challenges/aiken-lms/THREAT_MODEL.md`](challenges/aiken-lms/THREAT_MODEL.md)
- plutus-ml-dsa-44: [`challenges/plutus-ml-dsa-44/THREAT_MODEL.md`](challenges/plutus-ml-dsa-44/THREAT_MODEL.md)
- plutus-slh-dsa: [`challenges/plutus-slh-dsa/THREAT_MODEL.md`](challenges/plutus-slh-dsa/THREAT_MODEL.md)
