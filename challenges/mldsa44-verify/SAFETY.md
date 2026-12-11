# Why mldsa44-verify is safe

Two promises: **a wrong verifier can't take the record**, and **nothing from
your pull request runs in a job that holds a secret or can push.** This page
is the plain-language front of [THREAT_MODEL.md](THREAT_MODEL.md), which has
the detail, and of [SECURITY.md](../../SECURITY.md), which has the trust
model. Unlike the other challenges here, a submission is C that the judge
compiles and runs: the second promise rests on the build sandbox and the
unprivileged judge, below.

The challenge is a **draft**: the evidence that the cases bite (the broken
patches, the OpenSSL cross-check) is planned and listed as such.

## Can a wrong verifier win?

Not by being right only on cases it has seen. Every run draws a fresh seed
and fresh keys, so there is no fixed test set beyond five published
vectors. Each of the 96 cases belongs to a class that exists to catch one
kind of shortcut:

| Class | Cases | Expects | Catches |
|---|---|---|---|
| `official` | 5 | as published | a misread of the standard (NIST ACVP and CIP-0206 vectors) |
| `salted` | 16 | 1 | constants, tables, wrong hashing, sampling or arithmetic; deterministic and hedged signatures, messages of 0 to 1,024 bytes |
| `length` | 3 | 1 | message handling that assumes a length (0, 1 and 4,096 bytes) |
| `long` | 8 | 1 | the same for messages of 1,025 to 16,384 bytes |
| `edge` | 5 | 1 | bounds off by one: `z` at ±(γ1 − β − 1), a full hint of 80 ones, a light hint, Decompose's wrap |
| `foreign` | 4 | 0 | a wrong or missing M′ prefix (a context, pre-hash, the internal interface); not binding the key |
| `norm` | 4 | 0 | skipping or misplacing the ‖z‖∞ bound |
| `hint` | 6 | 0 | decoding a malformed hint without FIPS 204's checks (out of order, repeated, a non-zero tail, a count over 80) |
| `ctilde` | 2 | 0 | comparing only a one- or two-byte prefix of `c̃` |
| `mutation` | 36 | 0 | skipping any part of the check (one bit flipped in each region of 32 signatures, and in the message); answering 1 early on a cheap test of the inputs |
| `trap` | 7 | 0 | reading only part of the key's ρ or t1 |

There are two oracles on every run. The generator checks each case against
RustCrypto's `ml-dsa` crate as it makes it, and the frozen reference C
must then give every expected answer, or the run stops as an
infrastructure failure before your code is judged. Your verify then has to
give every answer in four builds, under two compilers and under ASan and
UBSan, and pass Valgrind's memcheck, the constant-time check and the
64 KiB stack limit ([RULES.md](RULES.md)). The scored workload's 512
answers must be right too.

Planned before launch: five broken verifiers in `preflight/broken/` (a
lenient hint decoder, a partial `c̃` comparison, the norm bound off by
one, a constant 1, and one `__asm__`), each of which `cb preflight` must
see refused ([THREAT_MODEL.md](THREAT_MODEL.md) has which case refuses
each), and a 100,000-case cross-check of the reference against
OpenSSL 3.5.

Three shortcuts can't be caught by any case a run can afford, so a person
checks them: comparing three or more but fewer than all 32 bytes of `c̃`;
squeezing a fixed number of SHAKE blocks in ExpandA or SampleInBall (wrong
only on inputs too rare to generate); and dropping the hint decoder's
count-min check. The maintainer also reads every `PQV_DECLASSIFY`. The
maintainer reads every promotion, and a record that takes any of these is
not a valid record ([THREAT_MODEL.md](THREAT_MODEL.md)).

## Can a submission underprice the builtin?

That is the risk particular to this challenge: a verify that is fast on
random inputs and slow on inputs an attacker picks would make a builtin
priced from it too cheap. Two things stand against it. The constant-time
check refuses a branch or memory index on input contents outside three
documented exemptions, so the cost cannot follow the data. And the score
weighs the slowest of the 512 inputs as much as the mean.

## Can a pull request attack CI?

The gate reads your pull request only as stored files and runs nothing from
it. Your C is compiled only by the build step, after the source policy has
refused inline assembly, pragmas and headers outside the three allowed, by
the judge from `main`. In CI the build runs sandboxed: no network, no
`sudo`, its own process namespace, the home directory and the checkout
read-only, and only the four output files writable. Verify and score then
run your compiled code as an unprivileged user with no network, in a copy
they cannot write, with the tokens removed, in jobs that hold no secret.
Only two jobs can push to `main`, and neither runs your code: the one that
lands a valid patch, which gates it again against `main` first, and the one
that records Accept's verdicts.

## Known open issues

- **No human review before promotion.** Large jumps are promoted
  automatically; the maintainer reads every promotion afterwards, and that
  reading is where the review items above are checked.
- **The constant-time check sees only the cases' paths.** Memcheck flags a
  branch on input contents only where a case reaches it. A path no case
  takes is checked by review.
- **A rejected verify can come back** under a new id; only the id is
  blocked.
- **The workflows were written for Plutus programs.** Accept's Haskell
  differential does not apply to C; how Accept judges this challenge is
  settled before it opens.

## Before you use a result

Records are not audited: the judge checks a verify's answers on its cases
and the rules above, not its design. A record verifies ML-DSA-44 in pure
mode with an empty context and nothing else, and its speed was measured
on one x86_64 runner. Treat a record as a fast starting point for a
proper review before it goes into `cardano-crypto-class`.

## Report a problem

If you find a wrong verifier that passes, or a judge bug that could change a
verdict, report it privately ([SECURITY.md](../../SECURITY.md)). For
anything else, open an issue.
