# WP3 notes: cases and vectors for the 32-byte interface

Branch `mldsa44-asm-wp3`. For the integrator; delete once merged.

## Verify classes (`cases::CLASSES`, 102 cases, was 96)

| Class | n | Purpose |
|---|---|---|
| `official` | 15 | Wycheproof tcId 15-19 (invalid hint encodings) and 56-63, 79, 80 (valid, signer-side boundaries) |
| `salted` | 16 | valid, four fresh keys, 32-byte messages, deterministic and hedged |
| `edge` | 5 | valid: z = ±(γ1−β−1), hint weight ω, lightest hint, Decompose wrap |
| `foreign` | 9 | context `0x01`, HashML-DSA, M′ = msg, **M′ = 00‖msg**, **M′ = msg‖00 00**, **μ from tr[..32]**, **μ without tr**, **c̃ over μ[..32]**, wrong key |
| `norm` | 4 | norm-check-only rejections (exact ±(γ1−β), far) |
| `hint` | 6 | five mauls a lax decoder reads as the same hint, count ω+1 |
| `ctilde` | 2 | c̃′ agrees in exactly 1 / 2 prefix bytes |
| `mutation` | 38 | 32 one-bit signature twins (13 regions, then random), 6 message flips: byte 0, one in each Keccak lane μ's absorption puts the message in (msg[6..14], [14..22], [22..30]), byte 31, any byte |
| `trap` | 7 | one key byte: ρ at 0, 31, inside; each t1 polynomial |

Removed: `length` (3), `long` (8), `mutation`'s `msg_extend` (1). Replacement (bold above): with M′ a fixed 34 bytes and μ's input a fixed 98, an optimised verify will hard-code the buffer layout, so the new `foreign` cases trap the plausible layout mistakes (a dropped or moved domain byte, a Dilithium-round-3-style 32-byte tr, a missing tr, a truncated μ); each is accepted by the wrong verifier it targets (tested). The extra message flips cover each Keccak lane the message touches. Valid cases go from 33 to 31 (10 of the 15 official ones are valid).

## Differential (`cases::differential(seed)`, `cases::DIFFERENTIAL`, 10,031 cases)

official 15; valid 1,024 (8 keys, half hedged); sig_flip 5,120 (5 per valid signature, regions (5j+t) mod 13, about 394 a region); pk_flip 1,024 (ρ, t1_0..t1_3 in turn); msg_flip 1,024 (each byte 32 times); hint 1,024 (seven malformations in turn: the five lax-readable mauls, a count going backwards, a count in 81..=255; about 146 each); foreign 288 (the nine kinds × 32, drawn contexts); norm 384 (‖z‖∞ in γ1−β−16..γ1−β−1 valid, γ1−β..γ1−β+15 invalid, γ1−8..γ1 invalid; 128 each); edge 64 (Decompose wrap); ctilde 64 (1-byte prefix). 1,226 valid, 8,805 invalid. Every case checked by the crate when made.

Generation, release, one core (Apple M2): differential 2.9-4.9 s; verify set 0.3-4.5 s (seeds 1-20; the 2-byte c̃ grind's tail, unchanged); workload 0.2 s.

## API changes callers must follow

- **Removed**: `cases::slope_cases`, `SLOPE_SHORT`, `SLOPE_LONG`, `SLOPE_CASES` (no message-length slope). `bench.rs` used them: I removed the slope block and the `slope_instr_per_byte` metric there (mechanical; take WP2's `bench.rs`). `cases slope` mode removed from `bin/cases.rs`.
- **Added**: `cases::differential(seed)`, `DIFFERENTIAL`, `DIFF_KEYS`, `DIFF_SIGS`, `DIFF_SIG_FLIPS`, `MSG_FLIPS`, `pk_regions()`; `regions` is now `pub`. `bin/cases.rs` has `differential <seed>` (also with `--raw`). `mldsa::MSG_LEN`, `Key::sign_mu`, `Vector::comment`, `fips::sign_mu`, `fips::verify_mu`, `Sk::search_z_band`.
- Unchanged: `verify_cases(seed)`, `workload(seed)` (still 384 + 128, 32-byte messages: confirmed and tested), `MlDsaCase` and its fields, `input()`, `name()`, `CONTRACT` (text now says "the 32-byte msg").
- `MlDsaCase::new` now asserts `msg.len() == 32`.
- `bin/cases.rs --raw` encodes through `ckit::runner::encode`, so WP2's new encoding (`pk ‖ sig ‖ msg`, 3,764 B) flows through with no change here.
- `verify.rs` doc comment still says "96 cases" (WP2's file).

## Vectors

- `vectors/official.json` (sha256 `3b960abe…b363`): the 15 Wycheproof cases, existing shape plus `comment` and `flags`. `vectors/wycheproof-mldsa-44-verify.json` (sha256 `5a6d941f…dabc`, 88 KB): the upstream file (1.08 MB, sha256 `f70759c9…9d0e`, pinned in `extract.py`) trimmed to those 15 cases and their two groups. `python3 -I extract.py` re-extracts offline byte-identically; `extract.py trim UPSTREAM` reproduces the trimmed file byte-identically (checked).
- **Removed** `acvp-sigver-ml-dsa-44.json` and `cip0206-ml-dsa-44.json`: no case in them has a 32-byte message; byte-identical copies are in `challenges/plutus-ml-dsa-44/vectors/` (checked), for the variable-length challenge.
- `NOTICE`'s `vectors/` entry rewritten for Wycheproof (Apache-2.0, modified by trimming). Outside my files, but the licence asks for it.

## Third oracle

OpenSSL 3.6.3 (`/opt/homebrew/opt/openssl@3.5`, `judge/crosscheck/openssl-verify.c` unchanged): 0 disagreements on the 15 official vectors, verify seeds 1-8 (816 cases) and differential seeds 1-3 (30,093 cases).

## For WP2 / WP4

- `judge/crosscheck/openssl-check.sh`: header counts (96 → 102 verify; 608 → 614 a seed; 100,320 → 101,310 for seeds 1-165); `--kinds` accepts only verify/workload: add `differential` (10,031 a seed, about 4 s to generate). `openssl-verify.c` needs no change.
- Docs naming `length`, `long`, `msg_extend`, 96 cases, the five ACVP/CIP vectors, `acvp2` (THREAT_MODEL's `constant` row: the first case expecting 0 is now `official` `wycheproof.15`), `slope_instr_per_byte` / `cases slope`: THREAT_MODEL.md, SAFETY.md, SCORING.md, README.md, PROMPT.md, context.toml (`slope_instr_per_byte` key).
- THREAT_MODEL "dropping HintBitUnpack's count-min check is not trapped" stays as it is: the differential's `count_backwards` cases are not built as traps for it (a decoder without the check reads a different hint, so it most likely rejects them anyway; not tested).

## Open

- Wycheproof's repository NOTICE file (if any) was not checked (no network use); if it has one, its text belongs in our NOTICE.
- Wycheproof tcId 54/55 (SampleInBall squeeze lengths) are 32-byte but not traps for "fixed-length squeezing" (they need few bytes); that review item stays open.
