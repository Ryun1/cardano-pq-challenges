# How plutus-ml-dsa-44 is scored

One number decides: how much cheaper your verifier is to run on mainnet than
the starting program (the baseline), on signatures nobody has seen before.

## The fee

For each signature, your program costs what a transaction pays to run it
once from a reference script, at protocol version 11, with the mainnet cost
model and prices fetched at epoch 671 (`judge/cost-model/`):

```text
fee = mem × 0.0577 + cpu × 0.0000721 + ref_bytes × 15     lovelace
```

`ref_bytes` is the flat size plus 1 to 3 bytes of CBOR header.

```text
fee_ratio = the baseline's total fee ÷ your total fee     (higher wins)
```

The baseline costs about 114 ₳ per signature on the workload of seed 1000:
114,225,658.83 lovelace per run, of which 114,078,253.83 is execution and
147,405 is for its 9,827 charged bytes (9,824 of flat).
Memory is about 71% of that and steps about 29%. The site shows the cost
now as about the baseline's fee divided by the record's `fee_ratio`.

## The workload

Each scoring run draws a fresh seed, a fresh key, and 32 valid signatures
on random messages (32 bytes, or 0 to 1,024 bytes), signed in hedged mode.
Your fee and the baseline's are totalled over the same 32. Before it is
scored, the program must pass all 94 correctness cases of the same seed
([SAFETY.md](SAFETY.md)).

The workload is 32 signatures, not 64 as in plutus-slh-dsa, because each
case is expensive to evaluate: about 3.2 s for one baseline case on a laptop.

## The evaluation budget

Each case runs with 1,000,000,000,000 cpu and 1,650,000,000 mem: 100 times
one transaction, where the kit's default is 10 times. The plain baseline
needs at least 87 times (its costliest signature uses about 86.5 times one
transaction's memory), so under the default the reference itself could not
be scored. Running out of the budget fails the case.

## The bar

A new record must beat the current one by at least
2.5% (`min_improvement_bips =
250`): on `main`, your program is scored against
the record's on the same signatures, and that ratio must be at least
1.025.
An optimised variant's `fee_ratio` varied by 17.5 bips over ten seeds;
five times that is 88, so the bar is the 250-bip floor.

## From pull request to record

| Step | Where | What happens | Called |
|---|---|---|---|
| 1 | your pull request | The Submission workflow gates it (one patch file, editable paths, an unused id, within the limits), then verifies and scores it once | a **claim** |
| 2 | your pull request | The Comment workflow posts the refusal or the score | |
| 3 | `main` | A valid claim is gated again against `main` and committed with you as its author; the pull request is closed, not merged | **landed** |
| 4 | `main` | The Accept workflow scores it twice more with fresh seeds, and runs the Haskell differential (the node's own evaluator) on it | |
| 5 | `main` | Both runs clear the bar and the differential agreed: **promoted** | the **record** |

Every valid patch lands, whether or not it beats the record. A claim that
barely clears the bar on the pull request can miss it on `main`, because the
signatures differ: aim comfortably past it.

## Verdicts

Checked in this order:

- `infra_failed`: a run failed for infrastructure reasons, the differential
  ran and disagreed with the judge, or the two runs split on the bar. The
  patch stays on `main`, Accept tries again, and after three such verdicts
  the maintainer looks. A differential that could not run at all logs
  nothing: the patch waits for the next Accept run.
- `rejected`: a run rejected the patch (for example, it failed verify on a
  new seed). Its patch file is deleted from `main`, and its id can't be used
  again.
- `promoted`: both runs beat the record by at least
  2.5%. It is the record.
- `valid_not_promoted`: valid, not past the record. It stays on `main`,
  credited.

## Shown, never ranked

- `exec_fee_ratio`: the ratio without the size term.
- `fits_tx`: whether the costliest signature fits one transaction. It is
  the challenge's secondary goal: the baseline does not fit, so a program
  that does not fit is still scored and can hold the record.
- `fidelity_wrapper_fee`: the cost inside an example stateless spending
  validator. Context only.
- The site's reference points: `fits-one-tx` at
  62.75 (the most a program that fits one transaction can cost, against the
  reference's fee; necessary, not sufficient), `keccak-floor` at 4.53 (the
  Keccak permutations alone at the baseline's cost per permutation) and
  `cip-0206-builtin` at 1886.0 (CIP-0206's quoted native time as steps).
- The size fee of the transaction that carries the signature (2,420 bytes,
  about 0.11 ₳ at 44 lovelace a byte) and, if it carries it, the key (1,312
  bytes, about 0.06 ₳) is in no metric.
