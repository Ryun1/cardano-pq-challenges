# Where the pinned cost model comes from

The judge scores with Cardano mainnet's Plutus V3 execution costs at protocol
version 11. These files pin what "mainnet" means; `kit/src/costs.rs` compiles
them in and refuses to load anything else.

| File | What it is |
|---|---|
| `plutusv3-costs.json` | The 350 PlutusV3 cost-model parameters, in ledger order (first `100788`, last `21`). |
| `mainnet.json` | Protocol major 11, the parameter count and canonical hash, the execution-unit prices, the per-transaction limits, the script cap, and the source. |
| `check-koios.sh` | Compares mainnet today with `mainnet.json` (needs `curl` and `jq`). |

## The query

```sh
curl -s https://api.koios.rest/api/v1/cli_protocol_params
```

fetched 2026-12-04 23:23:15 UTC, epoch 671. `plutusv3-costs.json` is that
response's `.costModels.PlutusV3`, byte for byte as saved then (no trailing
newline). From the same response:
`protocolVersion.major` 11; `executionUnitPrices` `priceMemory` 0.0577 and
`priceSteps` 0.0000721 (pinned as the exact fractions 577/10000 and
721/10000000 lovelace per unit); `maxTxExecutionUnits` 10,000,000,000 steps
and 16,500,000 memory; `maxTxSize` 16,384 bytes; `minFeeRefScriptCostPerByte` 15 (lovelace per
byte of reference script, pinned as `min_fee_ref_script_cost_per_byte`).
`max_script_bytes` (16,384) is the challenge's cap on the flat script, not a
ledger parameter.

## The fee of one run

The judge prices one run of a program as a transaction that holds it as a
reference script pays: the execution fee, `mem × 0.0577 + cpu × 0.0000721`
lovelace, plus the reference-script fee, `ref_bytes × 15` lovelace, where
`ref_bytes` is the flat program wrapped once as a CBOR bytestring (flat length
plus a 1-, 2- or 3-byte header for lengths below 24, 256 and 65,536). The
ledger's reference-script fee grows by 1.2× per further 25,600 bytes of a
transaction's reference scripts; the 16,384-byte cap keeps a program below
that first boundary, so the judge prices bytes linearly and its loader refuses
a cap that would cross it. All of it is exact integer arithmetic in 1e-7
lovelace (`kit/src/costs.rs`: `fee_e7`, `ref_script_fee_e7`, `total_fee_e7`).

## Hashes

- File: `shasum -a 256 plutusv3-costs.json` =
  `95a5ec28211977c9de7e66264b33871867618a501283ea67145239e63268123d`.
  This depends on the file's layout.
- Canonical (`plutus_v3_sha256` in `mainnet.json`): the sha256 of the compact
  list `[100788,420,…,21]`, no whitespace, no newline, i.e.
  `jq -cj .costModels.PlutusV3 | shasum -a 256` on a Koios response =
  `6b74a19b00bcca178a4c723c0ce871d41fc5c5a417d738798faea60930961b4e`.
  This is the hash the loader and `check-koios.sh` compare; it does not depend
  on layout.

## How long it has been true

From Koios `epoch_params` history: the
PlutusV3 model went from 297 to 350 entries at epoch 638 and has been
unchanged since; protocol major 10 → 11 at epoch 644.

## Why the count is asserted

The `uplc` crate (=1.1.24) fills missing parameters with a 30,000,000,000
placeholder and ignores extra ones, silently. So the loader refuses any list
whose length is not exactly 350, and any edited value (canonical hash
mismatch). The judge evaluates with
`eval_as_with_protocol(&Language::PlutusV3, 11, &costs, Some(&budget))`;
`costs::tests::pv11_costs_are_in_effect` checks probe budgets that differ at
protocol 10 (and `protocol_10_or_fewer_parameters_give_other_budgets` checks
that they do).

## Re-pinning

`check-koios.sh` exits 1 when mainnet differs from the pin. Its tests
(`kit/tests/check_koios.rs`) build their Koios response from
`plutusv3-costs.json` and `mainnet.json`, so re-pinning needs no fixture
update.

When it exits 1, freeze ranking and re-pin:

1. Replace both files: `plutusv3-costs.json` with the new
   `.costModels.PlutusV3`, and `mainnet.json` with the new protocol major,
   count, prices, limits and `source` (url, `fetched_at`, epoch).
2. Update both hashes: the canonical one in `mainnet.json`, and the file hash
   in this document (and the query date above).
3. Re-run the kit tests (`cargo test --manifest-path judge/Cargo.toml`); the
   pinned values in `kit/src/costs.rs` and the probe budgets must be
   re-measured and re-justified, never edited just to pass. A new protocol
   major also needs the judge's evaluator (and `uplc` crate) to support it.
4. Record the change in the challenge's `THREAT_MODEL.md`: old and new hashes,
   the epoch, and which scores it affects.
