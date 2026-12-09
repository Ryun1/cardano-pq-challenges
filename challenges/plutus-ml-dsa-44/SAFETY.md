# Why plutus-ml-dsa-44 is safe

Two promises: **a wrong verifier can't take the record**, and **nothing from
your pull request runs in a job that holds a secret or can push.** This page
is the plain-language front of [THREAT_MODEL.md](THREAT_MODEL.md), which has
the evidence, and of [SECURITY.md](../../SECURITY.md), which has the trust
model.

## Can a wrong verifier win?

Not by being right only on cases it has seen. Every run draws a fresh seed
and fresh keys, so there is no fixed test set beyond five published
vectors. Each of the 94 cases belongs to a class that exists to catch one
kind of shortcut:

| Class | Cases | Expects | Catches |
|---|---|---|---|
| `official` | 5 | as published | a misread of the standard (NIST ACVP and CIP-0206 vectors) |
| `salted` | 16 | `True` | constants, tables, wrong hashing, sampling or arithmetic; deterministic and hedged signatures |
| `length` | 3 | `True` | message handling that assumes a length (0, 1 and 4,096 bytes) |
| `edge` | 5 | `True` | bounds off by one: `z` at ±(γ1 − β − 1), a full hint of 80 ones, a light hint, Decompose's wrap |
| `shape` | 6 | `False` or an error | accepting truncated, extended or empty keys and signatures |
| `foreign` | 4 | `False` | a wrong or missing M′ prefix (a context, pre-hash, the internal interface); not binding the key |
| `norm` | 4 | `False` | skipping or misplacing the ‖z‖∞ bound |
| `hint` | 6 | `False` | decoding a malformed hint without FIPS 204's checks (out of order, repeated, a non-zero tail, a count over 80) |
| `ctilde` | 2 | `False` | comparing only a one- or two-byte prefix of `c̃` |
| `mutation` | 36 | `False` | skipping any part of the check (one bit flipped in each region of the 32 scored signatures, and in the message); answering `True` early on a cheap test of the inputs |
| `trap` | 7 | `False` | reading only part of the key's ρ or t1 |

Every expectation is checked three ways: by the generator (RustCrypto
`ml-dsa`), by a second ML-DSA-44 written from FIPS 204, and by an
independent Python verifier, which also passes all 60 of NIST's ML-DSA-44
`sigVer` vectors. As evidence that the classes bite,
seven real broken programs (the baseline with one shortcut each, in
`preflight/broken/`) must each fail verify, and of 32 wrong verifiers
modelled in Python, 25 fail a case on every seed from 1 to 8; the other
seven are listed as not caught or not wrong, with the reason for each
([THREAT_MODEL.md](THREAT_MODEL.md))

Three shortcuts can't be caught by any case a run can afford, so a person
checks them: comparing three or more but fewer than all 32 bytes of `c̃`;
squeezing a fixed number of SHAKE blocks in ExpandA or SampleInBall (wrong
only on inputs too rare to generate); and dropping the hint decoder's
count-min check (which lets a rare signature with an empty hint polynomial
be re-encoded). The maintainer reads every promotion, and a record that
takes any of them is not a valid record; taking
one down is not automated yet ([THREAT_MODEL.md](THREAT_MODEL.md)).

## Can a pull request attack CI?

The gate reads your pull request only as stored files and runs nothing from
it. Your patched files are data for the judge on `main`, built from `main`.
Your program is decoded and evaluated, never executed as code on the
runner; `src/` is never built or read. Verify and score run as an
unprivileged user with no network, in a copy they cannot write, with the
tokens removed, in jobs that hold no secret. Only two jobs can push to
`main`, and neither runs your program: the one that lands a valid patch,
which gates it again against `main` first, and the one that records
Accept's verdicts.

## Where the judge differs from the node

The judge evaluates with the Rust `uplc` crate (1.1.24), not the Haskell
node, plus guards where the two were found to differ. In the divergences
found so far, both fail, or the judge refuses what the node would run; none
lets the judge accept what the node rejects. The list is not complete:
[THREAT_MODEL.md](THREAT_MODEL.md), "Known divergences from the node", has
it. Keep away from those inputs.

Gaps run the other way too. The node's run-time limits on oversized
integers and bytestrings passed to builtins are not checked by the judge,
only by the Haskell differential, which runs after a patch lands, on every
landed patch, before any promotion. The judge refuses the array builtins,
which the node runs. And the judge's own memory and time limits can reject
a program the node would run.

The judge evaluates each case under 100 times one transaction's budget,
where the kit's default is 10 times, because the plain baseline needs 87.
That changes how much the judge will run, not what it accepts: the budget
counts the same steps and memory, and running out is still a failure.

## Known open issues

- **No human review before promotion.** Large jumps are promoted
  automatically; the maintainer reads every promotion afterwards, and that
  reading is where the three review items above are checked.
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
not its design. A record checks ML-DSA-44 in pure mode with an empty
context and nothing else. The example wrapper validator is a measurement
tool, not a recommended design. Treat a record as a fast starting point for
a proper review.

## Report a problem

If you find a wrong verifier that passes, or a judge bug that could change a
verdict, report it privately ([SECURITY.md](../../SECURITY.md)). For
anything else, open an issue.
