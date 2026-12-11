# How mldsa44-verify is scored

One number decides: how many fewer instructions your verify executes than
the reference (mldsa-native v2.1.0, portable C), on signatures nobody has
seen before, counting the slowest one as much as the average.

## The workload

Each scoring run draws a fresh seed and makes 512 cases from it:

- 384 valid signatures of 32-byte messages (a transaction hash's size),
  under 8 fresh keys (case i under key i mod 8), signed in hedged mode;
- 128 invalid twins: valid cases 0 to 127, each with one bit flipped in a
  random one of the signature's 13 regions (`c̃`, each of the four `z`
  polynomials, each hint polynomial's index bytes, each of the four count
  bytes). A hint polynomial with no index bytes (no hint in it) has none
  to flip: its index region is its count byte instead, which then has two
  of the 13 regions.

The reference must answer every one of the 512 as expected, or the run is
an infrastructure failure; then your verify must answer every one
correctly, or it is not scored. Before that, it must pass all 96 verify cases of the same seed
([SAFETY.md](SAFETY.md)).

## The count

The scored build (`gcc`, [RULES.md](RULES.md)) runs the 512 cases once
under Valgrind's Callgrind, collecting only inside `pqv_measured`, the
judge's one-line frame around each call of `mldsa44_verify`, and dumping
after each call. That gives the instructions of each verification, yours
and the reference's, on the same cases. The frame is the judge's, so
nothing your code does can switch collection off.

For each side:

```text
cost    = 0.5 × mean + 0.5 × max      instructions per verify, over the 512
speedup = cost(reference) ÷ cost(yours)                     (higher wins)
```

The max is there because the cost model charges one constant, so the
slowest input an attacker can pick sets the price. Under the constant-time
rule the max is close to the mean for an honest verify: ExpandA rejects
about 0.1% of 23-bit samples, SampleInBall needs one SHAKE256 block, and an
invalid signature costs no more than a valid one.

The baseline scores 1.0 by definition. Instruction counts are
deterministic for a given binary and input, so the score does not depend
on the machine's load; it does depend on the compiler, which is the
runner image's gcc-13.

## The bar

A new record must beat the current one by at least 1%
(`min_improvement_bips = 100`): on `main`, your verify is scored against
the record's on the same cases, and that ratio must be at least 1.01.  The bar comes from the runner: instruction counts are deterministic for a given input, Preflight's three no-change runs all scored exactly 1.0, and the baseline's two Accept runs on fresh seeds differ by 0.04%, so 1% is far above the noise.

## The wall-time guard

Instructions rank; wall time guards. On the same 512 cases, the reference
(B) and your build (C) run in four mirrored blocks, BCCB, CBBC, CBBC,
BCCB, after one warm-up run each. Each run is a fresh process that times
21 passes over the 512 cases and keeps the median. From these:

- `wall_speedup`: the reference's time over yours (geometric mean of the
  blocks' ratios);
- `wall_rel_mad_candidate`, `wall_rel_mad_reference`: each side's spread,
  median(|x − median|) ÷ median;
- `wall_cross_block`: the largest deviation of a block's ratio from the
  mean ratio.

`guard` is `unstable` if any of the three spreads is over 0.08
(`max_dispersion`): the machine was too noisy to judge, an infrastructure
failure, retried. Otherwise it is `regressed` if your build is more than
8% slower, that is `wall_speedup` under 1 / 1.08 (about 0.926), which
rejects the submission: fewer instructions that run slower are
not an improvement. Otherwise `pass`.

## From pull request to record

| Step | Where | What happens | Called |
|---|---|---|---|
| 1 | your pull request | The Submission workflow gates it (one patch file, editable paths, an unused id, within the limits), then builds, verifies and scores it once | a **claim** |
| 2 | your pull request | The Comment workflow posts the refusal or the score | |
| 3 | `main` | A valid claim is gated again against `main` and committed with you as its author; the pull request is closed, not merged | **landed** |
| 4 | `main` | The Accept workflow scores it twice more with fresh seeds | |
| 5 | `main` | Both runs clear the bar: **promoted** | the **record** |

Every valid patch lands, whether or not it beats the record. A claim that
barely clears the bar on the pull request can miss it on `main`, because the
cases differ: aim comfortably past it. The build runs in CI in a sandbox:
no network, the home directory and the checkout read-only, only the four
runners writable.

## Verdicts

Checked in this order:

- `infra_failed`: a run failed for infrastructure reasons (the reference
  disagreed with the cases or failed, a tool was missing, the judge or its
  driver failed on its own, `CB_SEED` was not a number, the wall-time guard
  was `unstable`), or the two runs split on the bar. The patch stays on
  `main`, Accept tries again, and after three such verdicts the maintainer
  looks.
- `rejected`: a run rejected the patch (it failed verify on a new seed, or
  the guard said `regressed`). Its patch file is deleted from `main`, and
  its id can't be used again.
- `promoted`: both runs beat the record by at least 1%. It is the record.
- `valid_not_promoted`: valid, not past the record. It stays on `main`,
  credited.

## Shown, never ranked

- `cost_instr`, `mean_instr`, `max_instr`: your cost, mean and max
  instructions per verify; `reference_cost_instr`,
  `reference_mean_instr`, `reference_max_instr`: the reference's.
- `slope_instr_per_byte`: your instructions per extra message byte, from
  16 valid signatures of 32-byte messages and 16 of 4,128-byte messages
  under one fresh key: (mean of the long − mean of the short) ÷ 4,096. The
  cost model has the same shape as Ed25519's, a constant plus a slope in
  message length.
- `wall_us_per_verify`, `reference_wall_us_per_verify`: median wall time
  per verify on the runner, yours and the reference's, from the guard's
  runs.
- `implied_cpu_units`: Ed25519's CPU intercept, 53,384,111 units, times
  your wall time per verify (`wall_us_per_verify`) over libsodium's
  `crypto_sign_ed25519_verify_detached` wall time
  (`ed25519_us_per_verify`), timed on the same machine in the same run by
  the judge's `ed25519-time` tool, which `setup.sh` builds against
  libsodium. Where that tool is missing or fails, both are `null` and
  `implied_cpu_units_note` says why; otherwise the note restates that the
  figure is a projection. Plutus CPU units are
  picoseconds on the Plutus benchmark machine, so this projects the
  builtin's intercept from the one verify builtin already calibrated. It
  is a projection, not a cost: the real constant comes from Plutus's
  `budgeting-bench` on that machine, with the FFI call and CIP-0206's
  header parsing included.
- `n` (512) and `tools`: the version lines of gcc-13, clang-18 and Valgrind
  that judged the run.
- The site's reference points (`[[targets]]` in `challenge.toml`), each in
  `speedup` units: mldsa-native with its AVX2 backend (not portable),
  OpenSSL's ML-DSA-44, libsodium's Ed25519 verify for scale, and
  CIP-0206's indicative 0.84 ms. The first comes from mldsa-native's
  published cycle counts, the second from a wall-time run on an Apple M2,
  and the last two from the baseline's Accept record on the runner (each
  target's note says how).
