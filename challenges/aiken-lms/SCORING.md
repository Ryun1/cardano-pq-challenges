# How aiken-lms is scored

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

The baseline costs 643,118 lovelace (about 0.643 ₳) per signature on the
workload of seed 1000: 615,293 to execute and 27,825 for its 1,855 charged
bytes (1,852 of flat). The site shows the cost now as about the baseline's
fee divided by the record's `fee_ratio`.

## The workload

Each scoring run draws a fresh seed, a fresh key, and 64 valid signatures at
random leaves on random messages. Your fee and the baseline's are totalled
over the same 64. Before it is scored, the program must pass all 217
correctness cases of the same seed ([SAFETY.md](SAFETY.md)).

## The bar

A new record must beat the current one by at least 1%
(`min_improvement_bips = 100`): on `main`, your program is scored against
the record's on the same signatures, and that ratio must be at least 1.01.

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
- `promoted`: both runs beat the record by at least 1%. It is the record.
- `valid_not_promoted`: valid, not past the record. It stays on `main`,
  credited.

## Shown, never ranked

- `exec_fee_ratio`: the ratio without the size term.
- `fits_tx`: whether the costliest signature fits one transaction (a
  program that does not, when the baseline does, is refused).
- `fidelity_wrapper_fee`: the cost inside an example stateful spending
  validator (a 210-byte lock). Context only.
