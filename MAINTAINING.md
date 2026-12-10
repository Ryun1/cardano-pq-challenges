# Maintaining the challenges

The maintainer's runbook. Every change below goes through a pull request
into `main`, like any other maintainer change (`CONTRIBUTING.md`); the
commands use the GitHub CLI (`gh`) from a full clone of this repository.
How the workflows fit together is in the README ("How judging works") and
in the builder's
[pipeline documentation](https://github.com/Ryun1/auto-research-challenge-builder/blob/cb-v0.6.3/docs/pipeline.md).

## Launching a challenge

A new challenge is merged with `status = "draft"` in its `challenge.toml`.
The gate refuses every submission to a challenge that is not open.

1. Dispatch Preflight with the slug: `gh workflow run preflight.yml -f slug=aiken-lms`.
   It runs `cb preflight`, builds the judge, fetches Haskell `uplc` and runs
   the differential on the baseline (seed 1 and a fresh seed), and checks
   the cost model against Koios, every step whatever happened to the ones
   before. Read its summary and its `preflight` artifact; every step
   must pass.
2. Record the baseline: dispatch Accept with the slug as its `baseline`
   input, `gh workflow run accept.yml -f baseline=aiken-lms`. Accept scores
   the baseline twice and records a `baseline` line in
   `challenges/<slug>/results.jsonl` (it refuses if one is there already).
   Check that the line is on `main` before going on.
3. Open it: a pull request that sets `status = "open"` and, if `site.toml`
   lists the slug under `[[upcoming]]`, removes that entry (otherwise the
   site lists it once and warns on every build).

The baseline comes first because every attempt is recorded against the
record. Without a `baseline` line, `cb record` refuses the attempt ("no
baseline in results.jsonl"), so on an open challenge every Submission run
would end with a Comment job that records and lands nothing, and those
runs still count toward the participant's daily limit.

## A stuck patch

Accept decides one landed patch per run, oldest first. A patch whose
promotion entries in `results.jsonl` include three `infra_failed` and no
`promoted`, `valid_not_promoted` or `rejected` is stuck: Accept skips it
and goes on with the others. To see it:

- the plan job of every Accept run warns
  "three infra_failed promotion runs; left for the maintainer", with the
  slug and id;
- `cb pending aiken-lms` (full history needed) prints the ids still to
  decide under `pending` and the stuck ones under `stuck`.

Read the three entries' `reason` and the Accept runs' logs first: a
differential that ran and disagreed with the judge is a finding about the
judge or the program, not a flaky runner, and needs fixing before anything
is retried.

Nothing in the workflows clears a stuck id: whether an id is stuck is
computed from `results.jsonl` alone, by counting its `infra_failed`
promotion lines. To retry it, open a pull request that deletes that id's
`"stage":"promotion"` lines whose `"status"` is `"infra_failed"` from
`challenges/<slug>/results.jsonl`, each a whole line, and nothing else.
With fewer than three left the id is pending again (check with
`cb pending aiken-lms` on the branch). Merge it while no Accept run is in
progress (Accept and Comment push to the same file), then dispatch Accept
with the slug, `gh workflow run accept.yml -f slug=<slug>`: a change to `results.jsonl`
alone does not start it (Accept starts on a landing, on its daily
schedule at 05:23 UTC, or by dispatch). The deleted lines stay in the
history.

To decide a stuck patch by hand instead, delete its patch file from
`challenges/<slug>/submissions/` in a pull request: it is then no longer
landed, and its id stays blocked by its promotion entries.

## Re-running a failed Accept or Comment

**Accept.** A score or differential job that fails makes the record job
log `infra_failed` (one strike). A differential that could not run at all
(the Haskell executable could not be fetched) logs nothing: the record job
fails, Accept does not dispatch the next run, and the patch stays pending.
The same goes for a record job that fails to push. In every case the next
Accept run, on the daily schedule, at the next landing, or dispatched with
`gh workflow run accept.yml -f slug=<slug>`, plans from `main` as it is then and
picks that challenge's oldest pending patch again. Prefer that to re-running jobs of the failed
run, whose plan was made on an older `main`.

**Comment.** A Comment run that failed before landing (an API error, or
`main` kept moving while it tried to push) leaves the pull request open.
Re-run it with `gh run rerun` and the run's id: it reads the same
Submission run's artifacts, and does nothing if the pull request has been
closed or pushed to since that run. If the patch did land (it is in
`challenges/<slug>/submissions/` on `main`) but the pull request is still
open, close it by hand: a re-run would be refused by the landing gate,
since the id has landed. The participant can also close and reopen the
pull request, which starts a new Submission run and counts toward their
daily limit.

## Changing a judge file after results exist

Everything under `challenges/<slug>/judge/` (and the verifier, bench and
reference it runs) decides scores. A change:

- changes the judge's cache key (a hash of the judge's files), so every
  runner and every participant rebuilds the judge once;
- applies from the next run on: every Submission and Accept run uses
  `main`'s judge, including runs for pull requests opened before;
- leaves the values already in `results.jsonl` as they were measured. A
  promotion is decided on candidate/record, with the record's tree scored
  again by the current judge on the same samples, so the bar stays
  consistent, but values logged before and after the change are not
  comparable;
- re-judges nothing already decided. If the change makes verify stricter
  and the record (or another landed patch) would now fail, that is a wrong
  record: in the same pull request, delete its `promoted` line from
  `results.jsonl`. The record falls back to the previous `promoted` line,
  or the `baseline` line, and the id is pending again, so the next Accept
  run (dispatch it) judges it with the new judge.

Run `scripts/ci/check-challenges.sh` before the pull request (CI's
challenges job runs it with `--skip-preflight aiken-lms --skip-preflight
plutus-ml-dsa-44`: the rehearsal's R01 runs aiken-lms's `cb preflight` in
the same CI run, and plutus-ml-dsa-44's runs only in the Preflight
workflow), and dispatch Preflight after the merge. For plutus-ml-dsa-44,
dispatch Preflight (`gh workflow run preflight.yml -f slug=plutus-ml-dsa-44`) after any
change to its judge, before relying on it: no pull request runs its
`cb preflight`.

Never change `challenges/<slug>/baseline/`: every landed patch applies to
it, and `cb work --from`, `cb score --against-record` and the landing gate
rebuild trees from it.

## Bumping cb

`scripts/dev/bump-cb.sh 0.3.0` (with the new version) checks the release
read-only through `gh api` (each pinned asset's digest against the
release's `SHA256SUMS`, the uploader, that the release is immutable) and
only then rewrites `cb.pin`; review the printed commit and dates and the
diff. In the same pull request, update the `cargo install` line in the README:
`scripts/test/docs.test.sh` fails unless it names `cb.pin`'s version, and
checks every `cb` command in the docs against the pinned `cb`'s `--help`.
Read the release's changes for anything that moves a gate rule, the
`score.json` format or the record logic.

Submission, Comment, Accept and Site run `main`'s copy of `cb.pin`, so
from the merge on every run uses the new `cb`, including new runs for
pull requests opened before; an open pull request is judged by the new
gate when it is next pushed to or reopened, and a Comment run in progress
uses the `cb` it fetched. Participants with the old binary must fetch the
new one (`CONTRIBUTING.md`: use the pinned `cb`). Dispatch Preflight for
each open challenge after the merge.

## The site

The pages of improve.blue are built by `web/`, not by cb. `scripts/ci/site.sh`
runs `cb feed` for the feeds and the data, then `node web/build.ts`, which
writes the pages over them. A change to a page is a pull request here: edit
`web/`, run the tests with cb on `PATH`, and open it:

    scripts/get-cb.sh
    PATH="$PWD/.cb/bin:$PATH" node --test "web/test/*.test.*"

Without cb on `PATH` the golden and shape tests skip (they say so, and pass), so a
run without it checks nothing of the pages. CI sets `WEB_REQUIRE_CB=1`, which turns
that skip into a failure; set it locally too if you want the same.

The pages are checked by golden files, not by parity with cb. `web/test/golden.test.ts`
builds the repository and the three fixtures of `scripts/dev/web-fixture.sh` (hostile,
edge, private) from a pinned commit of this repository, so the goldens move only with
`web/` or the pinned cb and not with the results landing on `main`. For each it runs
the pinned `cb feed` (on `PATH`: `scripts/get-cb.sh`, then
`PATH="$PWD/.cb/bin:$PATH"`) and `node web/build.ts`, and compares the files `web/` owns
(of `assets/` only `accent.css` and `favicon.svg`, which are generated from
`site.toml`; the rest is in review as `web/assets/`) with `web/test/golden/<name>/`.
It also runs the link and structure checks of `web/test/links.ts` on every page, and
the hostile build's raw-markup check. CI runs it in the web-golden job.

A change to a page makes the golden test fail with a diff. When the change is the one
intended, rewrite the goldens with

    WEB_GOLDEN_UPDATE=1 PATH="$PWD/.cb/bin:$PATH" node --test web/test/golden.test.ts

and review the diff of `web/test/golden/` in the pull request: it is the visual
change. When you bump cb, `scripts/dev/bump-cb.sh` prints a reminder: run
`node --test "web/test/*.test.*"` (with cb on `PATH`). A cb that changes the data
`web/` reads shows up as golden diffs or as shape failures (`web/test/shape.test.ts`);
fix `web/` for those. Bump the pinned commit (`PIN` in `golden.test.ts`, a commit of
`main`) only when the fixtures should follow newer challenges or a change to
`site.toml`, and regenerate the goldens in the same pull request.

`scripts/test/web-parity.sh` (`--all`, or `--only GLOB`) still compares `web/`'s bytes
with the pinned cb's pages. It is a local tool now, for seeing what a change moves
against cb; nothing runs it, and it is expected to differ once the site diverges.

## More than one challenge

The repository has three challenges, aiken-lms, plutus-ml-dsa-44 and
plutus-slh-dsa, and every
workflow takes the slug from the pull request or the dispatch. What is
shared, or still written for one challenge:

- Accept runs one drain per challenge, side by side: `accept.yml -f
  slug=<slug>`, in concurrency group `accept-<slug>`, so one run at a time
  within a challenge and each run deciding that challenge's oldest pending
  patch. A landing, the daily run and a dispatch with no input are the
  fan-out: they start the drain of every challenge with a pending patch.
  Two challenges' verdicts can reach `main` at the same moment; each
  touches only its own `results.jsonl` and is rebuilt on the `main` it
  fetched, so neither is lost. A baseline record (`-f baseline=<slug>`)
  shares that challenge's group.
- CI's challenges job checks every challenge's judge in one job
  (`scripts/ci/check-challenges.sh --skip-preflight aiken-lms
  --skip-preflight plutus-ml-dsa-44`). It skips aiken-lms's `cb preflight`,
  which the rehearsal's R01 runs in the same CI run, and plutus-ml-dsa-44's,
  which takes about 37 minutes on a laptop: it runs only in the Preflight
  workflow, so dispatch Preflight for plutus-ml-dsa-44 after any change to
  its judge (a pull request that changes it passes CI without one).
  plutus-slh-dsa's preflight runs in the job. Run the script before any
  pull request that touches a judge.
- Job timeouts are sized for plutus-ml-dsa-44, the slowest judge, from
  runs on an idle Apple M2 laptop (2026-12-09), taking a runner as twice
  as slow plus the cold build, with each estimate at most 0.6 of its
  limit. CI's challenges job: the script with CI's flags took 29.2 min
  (judges warm-built; a cold build adds about a minute per judge), so
  about 68 min on a runner: 120 minutes. `cb preflight plutus-ml-dsa-44`
  took 37.0 min (verify 5.4 min, scoring 5.1 min, seven broken patches,
  determinism, hostable). Preflight adds the Haskell differential
  (`run-ci.sh` and two `differential.sh` runs), which cannot run on a
  laptop: estimated as the judge's own time on those cases, doubled for
  Haskell, then doubled for the runner (about 10 min for `run-ci.sh`, 28
  per differential), plus a 30-minute allowance: about 175 min, so 300
  minutes. Submission's score job: `cb score` is verify plus bench, 10.4
  min, about 24 on a runner: 45 minutes, unchanged. Accept's score job
  (a promotion also scores the record, so up to twice that): about 45 on
  a runner: 75 minutes. Accept's differential: one differential, 28, plus
  the 30-minute allowance: 105 minutes. After the first Preflight run of
  plutus-ml-dsa-44 on a runner, replace the estimates with its step times.
- `scripts/dev/rehearse.sh` rehearses aiken-lms only (its slug is fixed in
  the script). `scripts/test/docs.test.sh` checks every challenge's
  `SUBMITTING.md` and `PROMPT.md`, and `RULES.md`, `SCORING.md` and
  `SAFETY.md` where a challenge has them (aiken-lms must). The README's
  entry lines (`scripts/join.sh`, `cb score`, `cb submit`) are compared
  with aiken-lms's only. plutus-slh-dsa's docs still give the older
  paste-an-id blocks (`cb work`, `cb patch`), which the test checks
  instead of the `join.sh` lines; aiken-lms's agent-first docs
  (`join.sh`, `cb submit`, `RULES.md`, `SCORING.md`, `SAFETY.md`, the
  site's display fields in `context.toml`) have no plutus-slh-dsa
  counterpart yet; plutus-ml-dsa-44 now has `RULES.md`, `SCORING.md` and
  `SAFETY.md` in that style.
- The daily limit counts an account's Submission runs across all
  challenges.
