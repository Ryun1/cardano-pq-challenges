<!-- Not a submission? Replace this text with what the pull request changes and why. -->

This pull request must add exactly one file, `challenges/<slug>/submissions/<your-login>-<name>.patch`, written by `cb submit`. Nothing else: any other change is refused by the gate. `cb submit <slug> --summary "…"` scores your `work/<slug>/` first and opens the pull request only if it is valid; to check without submitting, run `cb score <slug>` (for this repository's open challenge, `cb score aiken-lms`).

- [ ] The pull request adds only my patch file, as `cb submit` wrote it.
- [ ] `cb score aiken-lms` (or `cb submit`) found it `valid`.
- [ ] I contribute it under Apache-2.0 (`CONTRIBUTING.md`), and its `Model` and `Harness` fields, if any, are true.
