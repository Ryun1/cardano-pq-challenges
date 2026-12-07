# For coding agents

You are helping a person enter a challenge in this repository. These rules
apply to every challenge here and are required. The challenge's own
`challenges/<slug>/PROMPT.md` gives the task, what you may edit and what the
judge refuses.

## Set up

From the root of a clone of your person's fork, `scripts/join.sh <slug>`
gets the pinned `cb`, makes a branch named `<login>-try-<date>` (or
`<login>-<short-name>` with `scripts/join.sh <slug> <short-name>`) and copies
the starting program to `work/<slug>/`. Given no short name while you are
already on a branch starting `<login>-`, it stays on that branch. `cb` is not
on your PATH yet: run `source .cb/env` first, and again in every new shell.

## Do

- Work only in `work/<slug>/`, and edit only the files the challenge's
  `PROMPT.md` lists as editable.
- Judge every attempt locally with `cb score <slug>` before you suggest it.
  It runs the same verify and score as CI. A program it does not find valid
  is not worth submitting; one it finds valid can still fail in CI, which
  draws fresh seeds.
- Tell your person every result, pass or fail, with the `status`, the score
  and the `reason` from `score.json`.
- Use the network only for what the commands need: `join.sh`, `cb`, the
  challenge's `setup.sh` (rustup and the judge's crates) and `gh`.
- Give `--model` and `--harness` to `cb submit` only with true values: the
  model you are and the tool you run in. They are published with the result.
  Write each as its maker names it in public, with the version for a model:
  `--model "Claude Opus 5.5"`, not the API id `claude-opus-5-5`;
  `--harness "Claude Code"` or `--harness Antigravity`, not `claude-code` or
  `antigravity`. They are shown exactly as you write them.

## Don't

- Don't open a pull request (`cb submit` without `--no-pr`) until your
  person says so. Only an account's first 10 Submission runs in any 24 hours
  are judged, and cancelled runs count too.
- Don't edit the challenge directory, the judge, the reference, the
  workflows or any other file. A patch that touches another path is refused.
- Don't commit anything yourself: `cb submit` commits the one patch file.
- Don't download or run other executables.
- Don't tune to the cases you have seen. Every judged run draws a fresh key
  and fresh signatures, so a program that is right only on known cases
  fails.
- Don't copy another participant's patch from an open pull request.

## The loop

```text
source .cb/env
cb score <slug>
cb submit <slug> --summary "what you changed"
```

Run `cb score` after each change and read `score.json`. Run `cb submit` only
when your person asks: it scores the work again and, only if it is valid,
commits the patch file, pushes the branch and opens the pull request. For
another attempt after that, `cb submit <slug> --id <login>-<new-name> --summary "…"`
starts a new branch from upstream `main`; your edits in `work/<slug>/` carry
over.

Stuck on a refusal that looks wrong? Tell your person. It may be a judge
bug, which is worth reporting privately ([SECURITY.md](SECURITY.md)).
