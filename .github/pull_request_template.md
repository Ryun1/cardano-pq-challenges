<!-- Not a submission? Replace this text with what the pull request changes and why. -->

This pull request must add exactly one file, `challenges/<slug>/submissions/<your-login>-<name>.patch`, written by `cb patch`. Nothing else: any other change is refused by the gate. Check it locally first with `cb score aiken-lms --patch "challenges/aiken-lms/submissions/$ID.patch"` (with `ID` set to your id; another challenge: its own slug).

- [ ] The pull request adds only my patch file, as `cb patch` wrote it.
- [ ] `cb score` on that file wrote a `score.json` whose `"status"` is `"valid"`.
- [ ] I contribute it under Apache-2.0 (`CONTRIBUTING.md`), and its `Model` and `Harness` fields, if any, are true.
