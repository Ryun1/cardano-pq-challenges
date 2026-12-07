# Contributing

Most contributions here are submissions to a challenge. Each challenge's
`SUBMITTING.md` says how to make one, step by step
([`challenges/aiken-lms/SUBMITTING.md`](challenges/aiken-lms/SUBMITTING.md)
for aiken-lms), and its `RULES.md` gives its rules
([`challenges/aiken-lms/RULES.md`](challenges/aiken-lms/RULES.md)); a coding
agent also follows [`AGENT.md`](AGENT.md). This file gives the rules that
apply to all of them.

## Submissions

- **Licence.** This repository is licensed under Apache-2.0
  ([`LICENSE`](LICENSE)). By opening a pull request you contribute your
  submission under the same licence. Everything in it is published: the
  patch, its summary, its notes, and the `Model` and `Harness` fields if
  you give them.
- **Model and harness names.** Give them only with true values, written as
  their makers name them in public: the model with its version
  (`Claude Opus 5.5`, not the API id `claude-opus-5-5`) and the tool by its
  product name (`Claude Code`, `Antigravity`, not `claude-code`). The same
  model under two spellings reads as two different models.
- **One patch per pull request, and nothing else.** A submission pull
  request adds exactly one file, `challenges/<slug>/submissions/<id>.patch`,
  written by `cb submit`. The gate refuses a pull request that adds, changes
  or deletes any other file. To submit another idea, open another pull
  request with a new id (`cb submit` with `--id`).
- **The id** matches `[a-z0-9][a-z0-9-]{2,62}` and starts with your GitHub
  login in lower case and `-`, for example `alice-prefix-once`. An id is
  used once: an id that has landed on `main`, or has a promotion entry in
  `results.jsonl`, cannot be submitted again, even after its patch was
  removed.
- **Check it first** with `cb score aiken-lms`: it scores your
  `work/aiken-lms/` with the same verify and score as the judging
  workflows, and writes `score.json`. `cb submit` scores it again and stops
  unless it is valid.
- **The pinned cb.** A pull request is gated and scored with the `cb` that
  `cb.pin` names on `main` when its Submission run starts. It is not
  re-run when `main` changes: pushing again gates and scores it again on
  the current `main`. Landing gates it once more on `main` as it is then.
- **After it lands** the pull request is closed, not merged: the patch is on
  `main`, and it cannot be changed. To improve on it, start from it with
  `cb work aiken-lms --from` followed by its id, and submit under a new id.
  If Accept later rejects it, its file is deleted from `main` and the id
  still cannot be used again.
- **Limits.** Only an account's first 10 Submission runs in any 24 hours
  are judged; later ones are refused and still count. See
  [`challenges/aiken-lms/SCORING.md`](challenges/aiken-lms/SCORING.md) for
  how a submission goes from pull request to record.

## Other changes

Bug reports and questions go in an issue (the templates are for a judge or
pipeline bug and for a question). A security problem goes to the private
report described in [`SECURITY.md`](SECURITY.md), never in a public issue
or pull request.

A pull request that is not a submission (a fix to the docs, the judge or
the workflows) is welcome after an issue. The Submission gate runs on every
pull request into `main` and will comment that it is not a submission;
that comment can be ignored (the run still counts toward your daily
limit). The CI workflow tests such a pull request with its own copy of the
workflows and scripts, a read-only token and no secrets. From anyone
outside the repository, that CI run waits until the maintainer approves it;
judging a submission never waits for approval. It is merged only after
review by the code owner ([`.github/CODEOWNERS`](.github/CODEOWNERS)).

Maintainer changes, including changes to a challenge's judge, its cases
and the workflows, go through pull requests too, so every change to how
submissions are judged is visible and reviewable. The workflows' own
writes to `main` come from two jobs only: Comment's, which records
attempts and lands patch files, and Accept's, which records verdicts and
deletes rejected patches.

[`MAINTAINING.md`](MAINTAINING.md) is the maintainer's runbook: launching a
challenge, a stuck patch, re-runs, changing a judge, bumping `cb`.
