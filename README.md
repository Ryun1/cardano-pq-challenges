# Cardano post-quantum challenges

Open optimisation challenges for post-quantum signature checks on Cardano.
Each challenge fixes a task, a judge and a baseline program. You improve
the program in a fork and send the change as one patch file in a pull
request; GitHub Actions checks and scores it on fresh random inputs, and
every scored attempt is logged in public (unless a change on `main` made
it inadmissible before it was logged), in the challenge's `results.jsonl`
and on the site,
<https://ryun1.github.io/cardano-pq-challenges>. You can work by hand or
with a coding agent.

## The challenges

| Challenge | State | The task |
|---|---|---|
| [`aiken-lms`](challenges/aiken-lms/) | open ([site page](https://ryun1.github.io/cardano-pq-challenges/aiken-lms/)) | Make a Plutus V3 program that verifies one LMS signature (RFC 8554) cheaper to run on mainnet. The score is `fee_ratio`: the baseline's fee over yours (higher is better). |
| [`plutus-slh-dsa`](challenges/plutus-slh-dsa/) | draft: opens after its launch checks | Make a Plutus V3 program that verifies one SLH-DSA-SHA2-128s signature (FIPS 205) cheaper to run on mainnet. The score is `fee_ratio`: the baseline's fee over yours (higher is better). |
| `zkposp-guest-cycles` | upcoming, later | Cheaper key-ownership proofs in OpenVM, CIP-0197 ([builder issue #123](https://github.com/Ryun1/auto-research-challenge-builder/issues/123)). |

## Enter aiken-lms

You need git, with your name and e-mail address set (`git commit` needs
them); the GitHub CLI (`gh`, logged in); and Rust installed with rustup:
`cb score` builds the challenge's judge once with Rust, and later runs
reuse the build.

You must beat the current record, not the baseline. The record and who
holds it are on the site and in `challenges/aiken-lms/results.jsonl`, and
every landed patch, with its notes and source, is in
`challenges/aiken-lms/submissions/`: you can start from one instead of the
baseline. SUBMITTING.md ("What you must beat, and what you can build on")
says how to read the record, how to start from a landed patch, and how to
compare your score with the record locally.

Your submission id is your GitHub login in lower case, a hyphen and a short
name of your own, for example `alice-prefix-once`. Put it on the first line
of each block below, in place of `yourlogin-short-name`. Run the first block
in the directory where you want the clone. It forks and clones this
repository, puts the pinned `cb` on your PATH, makes a branch named after
your id and copies the baseline to `work/aiken-lms/`:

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

Edit `work/aiken-lms/program.flat.hex` (the program, flat-encoded, as hex
text) and, if you like, `work/aiken-lms/src/` (your source, kept for
review). Then run the second block from the clone's root, in the same
terminal (in a new terminal, first run `export PATH="$PWD/.cb/bin:$PATH"`
there). It writes your patch, scores it locally the way the judging
workflows will, and only if the result is valid commits that one file,
pushes your branch and opens the pull request. Change the summary to one
line saying what you changed:

```sh
ID=yourlogin-short-name
[ "$ID" != yourlogin-short-name ] && cb patch aiken-lms --id "$ID" --summary "what changed, in one line" && cb score aiken-lms --patch "challenges/aiken-lms/submissions/$ID.patch" && grep -q '^  "status": "valid"' score.json && git add "challenges/aiken-lms/submissions/$ID.patch" && git commit -m "aiken-lms: $ID" && git push -u origin "$ID" && gh pr create --fill --base main
```

If it stops before the commit, read `score.json` (its `reason`), delete
the patch file it wrote (`rm "challenges/aiken-lms/submissions/$ID.patch"`;
`cb patch` will not overwrite it), keep the same id and paste the block
again. If it stopped at `git push` or `gh pr create`, the commit is already
made: run only `git push -u origin "$ID" && gh pr create --fill --base main`.
If nothing happens when you paste this block, its first line still says
`yourlogin-short-name`.

[`challenges/aiken-lms/SUBMITTING.md`](challenges/aiken-lms/SUBMITTING.md)
explains each step, what the judge refuses and how the fee is computed.
[`PROMPT.md`](challenges/aiken-lms/PROMPT.md) says the same to a coding
agent: hand it that file. [`README.md`](challenges/aiken-lms/README.md)
states the full contract and how the judge works.

The same steps enter `plutus-slh-dsa` once it is open: put
`plutus-slh-dsa` in place of `aiken-lms` everywhere in both blocks. Its
[`SUBMITTING.md`](challenges/plutus-slh-dsa/SUBMITTING.md) gives them
written out, and its [`README.md`](challenges/plutus-slh-dsa/README.md)
states its contract. Until then the gate refuses a submission to it.

### Where there is no prebuilt cb

`scripts/get-cb.sh` downloads the `cb` release pinned in `cb.pin` for macOS
on Apple silicon and for Linux on x86_64 with glibc 2.39 or later, and
checks its sha256 before it runs it. On macOS on Intel, Linux on arm64 or
an older glibc it exits 3 and prints the command that builds the same
version from source with Rust 1.97.1,
`cargo install --locked --git https://github.com/Ryun1/auto-research-challenge-builder --tag cb-v0.2.0 cb`.
It also suggests setting `CB_BIN`; for the blocks above, have
`~/.cargo/bin` on your PATH instead (rustup puts it there), and the rest of
the first block works unchanged. On Windows, use WSL (Ubuntu 24.04 or
later), which gets the Linux binary.

## How judging works

A few words first. A patch **lands** when it is committed to `main`. The
**record** is the best accepted result so far, which a submission must
beat by at least 1%; a landed patch is **promoted** when it becomes the
record. Every attempt that is scored, and every verdict, is logged as an
**entry** in the challenge's `results.jsonl`.

The judging workflows are Submission, Comment and Accept (with their
scripts in `scripts/ci/`); Site publishes the results. They run `main`'s
copy of the workflows and of `cb`, and nothing from your pull request is
executed. The Submission jobs, which hold no secret, write out your patched
files as data for the judge; only the job that lands a patch writes your
patch file into a checkout that can push. The CI workflow, which tests
changes to the repository itself, runs a pull request's own copy with a
read-only token and no secrets, and skips pull requests that only add a
submission.

1. **Gate.** Each push to your pull request starts the Submission
   workflow. On a checkout of `main`'s current tip, `cb gate` checks that
   the pull request adds exactly one file,
   `challenges/<slug>/submissions/<id>.patch`, to an open challenge; that
   the id starts with your login and `-` and has not been used; that the
   patch changes only the editable files, applies exactly to the baseline
   and stays within the size limits; and that the patched files differ from
   the baseline and from every landed submission's. Anything else is
   refused. Only an account's first 10 Submission runs in any 24 hours are
   judged; later ones are refused and still count, as do cancelled ones.
   The repository owner is exempt.
2. **Score.** The same workflow builds the judge from `main` and runs
   verify and score on the patched program with a fresh seed, as an
   unprivileged user with no network. The result, `score.json`, is a claim.
3. **Comment.** The Comment workflow posts the gate's refusal or the score
   on your pull request, and logs a scored attempt as an entry (unless
   the gate it runs again at landing refuses it, as in step 4).
4. **Land.** If the claim is valid, Comment gates the patch again against
   `main` as it is at that moment, commits the patch file to `main` with you
   as its author, and closes the pull request (it is not merged). Every
   valid patch lands, whether or not it beats the record. If two pull
   requests carry the same patched files, only the first lands. If the
   claim is not valid, the pull request stays open: push a fix to it to
   retry. If the claim was `infra_failed` (the runner failed, not your
   program) and there is nothing to change, close the pull request and
   reopen it: that starts a new Submission run, which counts toward the
   daily limit.
5. **Accept.** Each landing starts the Accept workflow, which takes the
   landed patches one at a time, oldest first. It scores the patch twice
   more against the current record, each time with a fresh seed, and runs
   the Haskell differential (the node's own evaluator, Haskell `uplc`
   1.65.0.0) on the program.
6. **Verdict.** `cb record` logs one of four verdicts, checked in this
   order. `infra_failed` takes precedence: a run failed for infrastructure
   reasons, or the differential ran and disagreed with the judge (which
   turns each valid run into an infrastructure failure), or the two runs
   disagree on clearing the bar. The patch stays on `main`, Accept tries
   again, and after three such verdicts it is left for the maintainer. A
   differential that could not run at all (its Haskell executable could
   not be fetched) logs nothing: the patch stays pending until the daily
   scheduled Accept run or the next landing tries again. `rejected`: a run rejects the patch (for example, it fails
   verify on a new seed) and nothing failed for infrastructure reasons; its
   patch file is deleted from `main` in the same commit, and its id cannot
   be used again. `promoted`: both runs beat the record by at least 1%, and
   the patch is the new record. `valid_not_promoted`: valid, but not past
   the record. Large jumps are promoted automatically, with no human review
   first.

The site is rebuilt after each Comment and Accept run.

## More

- [`CONTRIBUTING.md`](CONTRIBUTING.md): the rules for a submission, and
  for other changes.
- [`SECURITY.md`](SECURITY.md): how to report a vulnerability privately,
  and the trust model.
- [`MAINTAINING.md`](MAINTAINING.md): the maintainer's runbook (launching
  a challenge, a stuck patch, re-runs, judge changes, bumping `cb`).
- The status site: <https://ryun1.github.io/cardano-pq-challenges>.
- The builder, where `cb`, the judge kits and the pipeline's design come
  from: <https://github.com/Ryun1/auto-research-challenge-builder>. Its
  [`docs/pipeline.md`, "Patch submissions"](https://github.com/Ryun1/auto-research-challenge-builder/blob/main/docs/pipeline.md#patch-submissions)
  describes this pipeline's design; only that section applies here, and
  the rest of the file is about the builder's own repository.

Licensed under Apache-2.0 ([`LICENSE`](LICENSE)); a submission is
contributed under the same licence.
