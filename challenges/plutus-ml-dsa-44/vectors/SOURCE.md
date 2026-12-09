# Official ML-DSA-44 vectors

`official.json` holds five published ML-DSA-44 cases (FIPS 204, pure mode, empty context) as `{"vectors": [{"name", "source", "pk", "msg", "sig", "valid"}, ...]}`, lowercase hex, in this order: `acvp2`, `acvp6`, `cip0206.v0`, `cip0206.v1`, `cip0206.v2`, with `valid` `false, false, true, false, false`. Keys are 1,312 B (ρ ‖ t1), signatures 2,420 B (c̃ ‖ z ‖ h).

- `official.json` sha256 `9f348c2d60cf1169d37d324012ffabcd32cc627e4f3de822bf4761555d1340bc` (the harness test `official_vectors` checks it).
- The two upstream source files are kept next to it, byte for byte as published: `acvp-sigver-internalProjection.json` and `cip0206-test-vectors.json`. To re-extract, run `python3 -I extract.py` (it takes the two files, or their paths as arguments). It refuses a file whose sha256 is not the one listed here, and rewrites `official.json`, which must come out byte-identical.

## Sources

**NIST ACVP-Server**, commit `c719d09ba78c58c8a2083f0967c23fafb2e088bc` (2026-12-01, `RELEASE/v1.1.0.44`; `https://github.com/usnistgov/ACVP-Server`):

- `acvp-sigver-internalProjection.json` is `gen-val/json-files/ML-DSA-sigVer-FIPS204/internalProjection.json`, sha256 `4854f7925098fab1a5d934ad9d18c7173588257fded326749977630d5fe9173a`. The directory was last changed in `a7f283cdc87d2d6dd93c1bac59e5622c5f9f8324` (2026-07-31). `https://raw.githubusercontent.com/usnistgov/ACVP-Server/c719d09ba78c58c8a2083f0967c23fafb2e088bc/gen-val/json-files/ML-DSA-sigVer-FIPS204/internalProjection.json`.

**CIP-0206**, `cardano-foundation/CIPs` PR #1300 (merged 2026-12-08), head `5e7cbd7e8adeb9435bd584040b93a4905fd9acaf`, merge commit `09adeffd14c0d57c9fd6ce0944e9f24be421e634`:

- `cip0206-test-vectors.json` is `CIP-0206/test-vectors.json`, sha256 `3239cfef5469e1c8420dcaf8a2e383ae54215c02b776ed4ce4a3093999ce629d` (master's copy is byte-identical). `https://raw.githubusercontent.com/cardano-foundation/CIPs/5e7cbd7e8adeb9435bd584040b93a4905fd9acaf/CIP-0206/test-vectors.json`.

## The five cases

| Name | Source | Message | Valid |
|---|---|---|---|
| `acvp2` | sigVer tgId 1, tcId 2: external, pure, empty context, `modified signature - z` | see file | no |
| `acvp6` | sigVer tgId 1, tcId 6: external, pure, empty context, `modified signature - commitment` | see file | no |
| `cip0206.v0` | `verification[0]`: ML-DSA-44, expected `true` | see file | yes |
| `cip0206.v1` | `verification[1]`: message bit flip, expected `false` | see file | no |
| `cip0206.v2` | `verification[2]`: signature body bit flip, expected `false` | see file | no |

CIP-0206 encodes keys and signatures as versioned objects. `extract.py` checks that the key starts `01000101` (version 1, algorithm id `0x0001`, kind 1) and the signature `01000102` (kind 2) and strips those 4 bytes, leaving the 1,312-byte key and the 2,420-byte signature FIPS 204 defines. Its `verification[13]` (a 44 key with a 65 signature) and `[15]` (a signature object as the key) are wrong-length failures once stripped, so they are not used.

## Why these and no others

ML-DSA-44 has 60 `sigVer` cases in ACVP-Server at the commit above, in four groups: tg1 external/pure (tcId 1-15), tg2 external/preHash (16-30), tg7 internal with an external μ (91-105), tg8 internal (106-120). Exactly two fit this challenge's contract (`λpk. λmsg. λsig. b`, pure mode, empty context): **tcId 2 and tcId 6**, the only external pure cases with an empty context (the other 13 in tg1 carry a 46-255 B context). tg2 is HashML-DSA, no tg8 case has an M′ that starts `00 00`, and tg7 gives μ rather than a message. All 60 are still checked, each through its own interface, by the Python reference (`judge/crosscheck/mldsa_ref.py --acvp`): 60 of 60.

## Use

These are self-tests of the judge: the generator, the FIPS 204 module and the Python reference are checked against them by `cargo test` (`judge/harness/tests/mldsa_gen.rs`). They are not verify cases: a fixed input adds nothing against a program that can memorise it.
