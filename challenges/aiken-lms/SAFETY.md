# Why aiken-lms is safe

Two promises: **a wrong verifier can't take the record**, and **nothing from
your pull request runs in a job that holds a secret or can push.** This page
is the plain-language front of [THREAT_MODEL.md](THREAT_MODEL.md), which has
the evidence, and of [SECURITY.md](../../SECURITY.md), which has the trust
model.

## Can a wrong verifier win?

Not by being right only on cases it has seen. Every run draws a fresh seed
and a fresh key, so there is no fixed test set. Each of the 217 cases
belongs to a class that exists to catch one kind of shortcut:

| Class | Cases | Expects | Catches |
|---|---|---|---|
| `salted` | 16 | q | constants, tables, wrong hashing or a wrong tree |
| `index` | 7 | q | edge leaves 0, 1, 1022 and 1023; empty and 4,096-byte messages |
| `header` | 21 | −1 | reading a field by its low byte, or not at all |
| `range` | 30 | −1 | trusting the signature's parameters; key and signature changed together |
| `shape` | 8 | −1 or an error | accepting truncated, extended or empty inputs |
| `mutation` | 87 | −1 | skipping any part of the check (one bit flipped per region) |
| `trap` | 48 | −1 | a partial comparison of the key's root or identifier |

Every expectation is checked against an independent Python reference. As
evidence that the classes bite, six real broken programs (the baseline with
one shortcut each) must each fail verify, and of 38 shortcut verifiers
modelled in Python, every one that changes an answer fails a case on every
seed tried (one of the 38 is listed as not wrong: it still returns −1
exactly where the contract does).

## Can a pull request attack CI?

The gate reads your pull request only as stored files and runs nothing from
it. Your patched files are data for the judge on `main`, built from `main`.
Your Aiken source is compiled, never run, by the Aiken that `main` pins
(`aiken.pin`, checked against its sha256), offline, with dependencies
refused and under a time and memory limit; Aiken has no build scripts or
macros, and the module constants it evaluates while compiling are pure code
with no I/O. Verify (the compile included) and score run as an unprivileged user with no network, in a copy
they cannot write, with the tokens removed, in jobs that hold no secret.
Only two jobs can push to `main`, and neither runs your program: the one
that lands a valid patch, which gates it again against `main` first, and
the one that records Accept's verdicts.

## Where the judge differs from the node

The judge evaluates with the Rust `uplc` crate (1.1.24), not the Haskell
node, plus guards where the two were found to differ. In the divergences
found so far, both fail, or the judge refuses what the node would run; none
lets the judge accept what the node rejects. The list is not complete:
[THREAT_MODEL.md](THREAT_MODEL.md), "Known divergences from the node", has
it. Keep away from those inputs.

Two gaps run the other way. The node's run-time limits on oversized
integers and bytestrings passed to builtins are not checked by the judge,
only by the Haskell differential, which runs after a patch lands, on every
landed patch, before any promotion. And the judge's own memory and time
limits can reject a program the node would run.

## Known open issues

- **No human review before promotion.** Large jumps are promoted
  automatically; the maintainer reads every promotion afterwards.
- **The differential is not sandboxed.** Accept's differential job runs the
  landed program as the runner's own user, with network access. It holds no
  secret, has a read-only token and cannot push, but the verdict trusts its
  result: a program that escaped an evaluator there could forge a record,
  which the maintainer can correct. Such an escape is in scope for a
  private report.
- **A rejected program can come back** under a new id; only the id is
  blocked.

## Before you use a result

Records are not audited: the judge checks a program's answers on its cases,
not its design. LMS is stateful: signing twice at one leaf leaks the
one-time key. The example wrapper validator is a measurement tool, not a
recommended design. Treat a record as a fast starting point for a proper
review.

## Report a problem

If you find a wrong verifier that passes, or a judge bug that could change a
verdict, report it privately ([SECURITY.md](../../SECURITY.md)). For
anything else, open an issue.
