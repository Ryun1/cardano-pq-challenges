# How mldsa44-verify is scored

One number decides: how much less wall time your verify takes than the
reference (mldsa-native v2.1.0 with its native backends) on one core of the
runner, on signatures nobody has seen before. The native path is ranked;
the portable path is guarded.

## The workload

Each scoring run draws a fresh seed and makes 512 cases from it, every
message 32 bytes (a transaction hash's size):

- 384 valid signatures under 8 fresh keys (case i under key i mod 8),
  signed in hedged mode;
- 128 invalid twins: valid cases 0 to 127, each with one bit flipped in a
  random one of the signature's 13 regions (`c̃`, each of the four `z`
  polynomials, each hint polynomial's index bytes, each of the four count
  bytes). A hint polynomial with no index bytes (no hint in it) has none
  to flip: its index region is its count byte instead, which then has two
  of the 13 regions.

The reference must answer every one of the 512 as expected on both of its
paths, or the run is an infrastructure failure; then your verify must
answer every one correctly on both paths, or it is not scored. Before that,
it must pass verify: the 102 cases and the 10,031 differential cases of the
same seed ([SAFETY.md](SAFETY.md)).

## The paths

- **native**: `mldsa44_verify_x86_64` when your tree defines it (and the
  CPU has AVX2, POPCNT, BMI1, BMI2 and ADX: every GitHub x86_64 runner
  does), else `mldsa44_verify`. This is the ranked path.
- **portable**: `mldsa44_verify`, always. This is the guarded path.

The reference has both (its native entry is mldsa-native's AVX2 backend),
so a tree without a native entry is timed portable against the
reference's AVX2: legal, and slow.

## The timing

Everything below runs with nothing else of the judge running, on one CPU:
the first in the process's `Cpus_allowed_list`. Each run is a fresh
process of the driver, `run <path> time 2 10 <cpu>`, pinned to that CPU
(`sched_setaffinity`). It makes 2 untimed warm-up passes over the 512
cases, then 10 timed passes, timing every call with `CLOCK_MONOTONIC_RAW`.

```text
run value  = mean over the 512 cases of (median over the 10 passes of that call's ns)
block k    = four runs at layout phase k mod 4: BCCB when k is even, CBBC when odd
             (B the reference, C yours; the same phase on both sides)
ratio(k)   = median(B's run values in block k) / median(C's run values in block k)
speedup    = geometric mean of ratio(k) over the 12 blocks            (higher wins)
```

Per case the median throws away a call the machine interrupted; the mean
over cases weighs every case alike. There is no max term: on the runners
the slowest case was only 1.03 to 1.04 times the mean, and a max term made
the score 2 to 3 times noisier. Mirrored blocks put the reference and the
candidate on the same footing against slow drift (a block starts and ends
with the same side).

The baseline scores about 1.0 by definition (an A/A comparison).

### Layout phases

The scored runner is linked four times (`.bin/gcc`, `gcc-16`, `gcc-32`,
`gcc-48`): the same object, after 0, 16, 32 or 48 bytes of the judge's
padding, so all of your code moves by that much against 64-byte
boundaries. Block k uses phase k mod 4, three blocks each. On the runners,
code placement alone moved the same code by up to 3.5% on the portable
path and 9% on the AVX2 path, by an amount that depended on the CPU model.
Averaging the four placements keeps a submission from winning or losing on
where its code happened to fall. `layout_shifts` reports how far your entry
symbol moved in each phase's runner (`0,16,32,48` when the link is as
intended), and `phase_speedups` the geometric mean of each phase's blocks.

### Why a ratio, and not µs

Runner CPUs differ: the baseline's native path takes about 20.5 to 31.8 µs
a verify on GitHub's x86_64 runners, depending on the CPU model (AMD EPYC
9V45 20.8, Intel Xeon 6975P-C 23.2, AMD EPYC 9V74 24.0, Intel Xeon 8573C
26 to 32, AMD EPYC 7763 29.2), and about 31 on the arm runner (Neoverse-N2,
gcc). That is up to 1.6x between machines, more than any optimisation
worth a record. A ratio against the reference timed on the same CPU in the
same run does not depend on which machine a job lands on. So
`us_per_verify` is shown and never ranked.

### Noise

A paired A/A comparison of 12 blocks on the runners (240 comparisons, 5
CPU models, 2026-12-11) had a standard deviation of 12 to 17 bips; the
worst was 117 bips. A busy SMT sibling (another process on the other
hyperthread of the same core) slows a verify by 1.6 to 1.9 times; the
judge cannot control the runner's other tenants, but both sides share the
same moments, and a run that sees disturbance within a phase is refused
as `unstable` (below) and run again.

## The guard

The portable path is timed the same way, in 4 blocks (one per layout
phase): `portable_speedup` is the reference's portable time over yours.

`guard` is, checked in this order:

- `unstable` if the scored comparison's `cross_block` is over 0.02
  (`max_dispersion`) or its speedup is not a number. `cross_block` is the
  largest deviation of a block's ratio from the geometric mean of its own
  phase's blocks: the differences between phases are layout, not noise, and
  are reported (`cross_block_all`) but not counted. The machine was too
  noisy to judge: an infrastructure failure, retried.
- `regressed` if your portable path is more than 8% slower than the
  reference's, that is `portable_speedup` under 1 / 1.08 (about 0.926). It
  rejects the submission, however fast its native path: the portable C is
  what every other platform runs, and a builtin's fallback cannot be
  traded away for one CPU.
- `pass` otherwise.

## The bar

A new record must beat the current one by at least 1%
(`min_improvement_bips = 100`): on `main`, Accept scores your verify, then
builds the record's tree and scores it, in the same job on the same
machine with the same seed, and your speedup over the record's must be at
least 1.01, in both of its two runs. The two speedups are each against the
reference timed in their own run, so their ratio has an A/A spread of
about 17 to 24 bips; 100 is about five of those, and both runs must clear
it.

## From pull request to record

| Step | Where | What happens | Called |
|---|---|---|---|
| 1 | your pull request | The Submission workflow gates it (one patch file, editable paths, an unused id, within the limits), then builds, verifies and scores it once | a **claim** |
| 2 | your pull request | The Comment workflow posts the refusal or the score | |
| 3 | `main` | A valid claim is gated again against `main` and committed with you as its author; the pull request is closed, not merged | **landed** |
| 4 | `main` | The Accept workflow scores it twice more with fresh seeds, each time against the record on the same machine | |
| 5 | `main` | Both runs clear the bar: **promoted** | the **record** |

Every valid patch lands, whether or not it beats the record. A claim that
barely clears the bar on the pull request can miss it on `main`, because
the cases and the machine differ: aim comfortably past it. The build runs
in CI in a sandbox: no network, the home directory and the checkout
read-only, only the seven runners writable.

## Verdicts

Checked in this order:

- `infra_failed`: a run failed for infrastructure reasons (the reference
  disagreed with the cases or failed, a tool was missing, the CPU lacked
  the native instruction set, the judge or its driver failed on its own,
  `CB_SEED` was not a number, the guard was `unstable`), or the two runs
  split on the bar. The patch stays on `main`, Accept tries again, and
  after three such verdicts the maintainer looks.
- `rejected`: a run rejected the patch (it failed verify on a new seed, or
  the guard said `regressed`). Its patch file is deleted from `main`, and
  its id can't be used again.
- `promoted`: both runs beat the record by at least 1%. It is the record.
- `valid_not_promoted`: valid, not past the record. It stays on `main`,
  credited.

## Shown, never ranked

- `wall_speedup`: the same number as `speedup` (the key the pull-request
  comment prints).
- `us_per_verify`, `reference_us_per_verify`: µs per verify on the native
  path, yours and the reference's: the median of each side's run values
  over all scored blocks. `portable_us_per_verify`,
  `reference_portable_us_per_verify`: the same on the portable path.
  `portable_speedup`: the guard's ratio.
- `cross_block`, `cross_block_all`, `portable_cross_block` (the portable
  comparison's spread across all its blocks), `rel_mad_candidate`,
  `rel_mad_reference` (each side's run values, median(|x − median|) ÷
  median), `phase_speedups`, `layout_shifts`, `blocks` (12), `cpu` (the
  CPU the runs were pinned to).
- `instr`, `reference_instr`: Callgrind's mean instructions per verify on
  the native path, at layout phase 0, yours and the reference's: what the
  first round of this challenge ranked, now only for comparison.
- `native_entry`: the native symbol your tree defines, or `null`.
- `implied_cpu_units`: Ed25519's CPU intercept, 53,384,111 units, times
  your native-path wall time per verify (`us_per_verify`) over libsodium's
  `crypto_sign_ed25519_verify_detached` wall time
  (`ed25519_us_per_verify`), timed on the same machine in the same run by
  the judge's `ed25519-time` tool, which `setup.sh` builds against
  libsodium. Where that tool is missing or fails, both are `null` and
  `implied_cpu_units_note` says why; otherwise the note restates that the
  figure is a projection. Plutus CPU units are picoseconds on the Plutus
  benchmark machine, so this projects the builtin's intercept from the one
  verify builtin already calibrated. It is a projection, not a cost: the
  real constant comes from Plutus's `budgeting-bench` on that machine, with
  the FFI call and CIP-0206's header parsing included.
- `cpu_model`, `n` (512) and `tools`: the CPU's model name, and the version
  lines of gcc-13, clang-18 and Valgrind that judged the run.
- The site's reference points (`[[targets]]` in `challenge.toml`), each in
  `speedup` units: libsodium's Ed25519 verify for scale, and CIP-0206's
  indicative 0.84 ms, both from the baseline's Accept record on the runner
  (each target's note says how).
