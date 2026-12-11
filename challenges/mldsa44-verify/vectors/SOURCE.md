# Official ML-DSA-44 vectors

`official.json` holds fifteen published ML-DSA-44 verify cases (FIPS 204, pure mode, empty context, 32-byte messages) as `{"vectors": [{"name", "source", "comment", "flags", "pk", "msg", "sig", "valid"}, ...]}`, lowercase hex, in this order: `wycheproof.15` to `wycheproof.19` (`valid` false), then `wycheproof.56` to `wycheproof.63`, `wycheproof.79`, `wycheproof.80` (`valid` true). Keys are 1,312 B (ρ ‖ t1), messages 32 B, signatures 2,420 B (c̃ ‖ z ‖ h). `comment` and `flags` are upstream's.

- `official.json` sha256 `3b960abeeed73a81cf6b48e26365dbb7711237313a5dcaf8724725fb8fc0b363`.
- `wycheproof-mldsa-44-verify.json` sha256 `5a6d941f84eb55948dd0a6530227804da84cb67c1349c1f6fcb58a4988c4dabc`: the upstream file trimmed to the fifteen cases (the two test groups they belong to, each with its `publicKey`, `publicKeyDer` and `source`; the `notes` of the flags they carry; `numberOfTests` set to 15). The upstream file is 1,082,507 bytes, almost all of it cases this interface cannot take, so the repository keeps only the trimmed copy, with the upstream sha256 pinned in `extract.py`.
- `python3 -I extract.py` checks the trimmed file's sha256 and rewrites `official.json` from it, offline, byte-identically. `python3 -I extract.py trim UPSTREAM` takes the upstream file (fetched from the URL below), checks its sha256, writes the trimmed file deterministically (it must come out with the sha256 above) and then re-extracts. `judge/harness/tests/vectors.rs` (`official_vectors`) pins both sha256s.

## Source

**C2SP/wycheproof**, commit `c0cfeee0654850a5f407628a00381e6e685227cd`, `testvectors_v1/mldsa_44_verify_test.json`, sha256 `f70759c95146ff3057ae9708438f6e8d25ba822e3af11d2e87bb20d9a9c39d0e` (1,082,507 bytes, 180 cases): `https://raw.githubusercontent.com/C2SP/wycheproof/c0cfeee0654850a5f407628a00381e6e685227cd/testvectors_v1/mldsa_44_verify_test.json`. The cases chosen come from two test groups whose `source` is `github/gendx` version 0.1.

**Licence**: Apache-2.0 (Wycheproof's licence), the same as this repository's. What it asks of a redistribution, and where it is done: the licence text is the repository's `LICENSE`; the trimmed file is a modified copy, and this file and `extract.py` say what was changed (cases and groups dropped, `numberOfTests` rewritten, nothing else); the upstream JSON carries no copyright or attribution notice to keep; the challenge's `NOTICE` names Wycheproof as the source of `vectors/`.

## The fifteen cases

| Name | Upstream comment (flags) | Key | Valid |
|---|---|---|---|
| `wycheproof.15` | signature with hints in reverse order (InvalidHintsEncoding) | A | no |
| `wycheproof.16` | signature with too many hints (causing a buffer overflow) (InvalidHintsEncoding) | A | no |
| `wycheproof.17` | signature with non-zero padding in hints (InvalidHintsEncoding) | A | no |
| `wycheproof.18` | signature with a repeated hint (InvalidHintsEncoding) | A | no |
| `wycheproof.19` | signature with omega+1 hints (causing a buffer overflow) (InvalidHintsEncoding) | A | no |
| `wycheproof.56` | z_max below the limit (ValidSignature, BoundaryCondition) | A | yes |
| `wycheproof.57` | z_max above the limit (ValidSignature, BoundaryCondition) | A | yes |
| `wycheproof.58` | r0_max below the limit (ValidSignature, BoundaryCondition) | A | yes |
| `wycheproof.59` | r0_max above the limit (ValidSignature, BoundaryCondition) | A | yes |
| `wycheproof.60` | h_ones below the limit (ValidSignature, BoundaryCondition) | A | yes |
| `wycheproof.61` | h_ones above the limit (ValidSignature, BoundaryCondition) | A | yes |
| `wycheproof.62` | high_bits called on the edge case (ValidSignature, BoundaryCondition) | A | yes |
| `wycheproof.63` | low_bits called on the edge case (ValidSignature, BoundaryCondition) | A | yes |
| `wycheproof.79` | ct0_max below the limit (ValidSignature, BoundaryCondition) | B | yes |
| `wycheproof.80` | ct0_max above the limit (ValidSignature, BoundaryCondition) | B | yes |

Key A is the `publicKey` of upstream test group 0 (tcId 1-63), key B that of group 14 (tcId 79-80). "Above the limit" refers to the signer's rejection loop (a candidate the signer rejected was close to the bound): every one of the ten is a valid signature a verifier must accept.

## Why these and no others

The interface is `mldsa44_verify(pk[1312], msg[32], sig[2420])`, pure mode, empty context. Of upstream's 180 ML-DSA-44 cases, 51 have a 32-byte message, no context and the right lengths: tcId 15-19 (the five invalid hint encodings) and 46 valid ones, tcId 20-63, 79, 80. Of the valid ones, 20-55 are signer-side coverage (the signature took 1 to 39 iterations of the rejection loop; SampleInBall took 1 SHAKE block or 61 bytes): to a verifier they are ordinary valid signatures, which the salted classes already give fresh every run. The ten boundary cases (56-63, 79, 80) are signatures whose z, r0, hint weight or ct0 sit near the signer's bounds and whose HighBits/LowBits reach Decompose's edge case, which a verifier with an off-by-one in its own bounds or in Decompose would reject.

What they do not cover: no published 32-byte, empty-context vector has a flipped bit in c̃ or z, a wrong message, a wrong key or a norm violation (upstream's c̃ and z flips, tcId 8-14, and its infinity-norm cases, tcId 81-126, have 11- and 47-byte messages; its c̃-byte cases 149-180 have 11-byte messages). The generated classes (`cases.rs`: `mutation`, `trap`, `norm`, `ctilde`, `foreign`) make those, fresh every run.

The previous official vectors cannot be expressed under a 32-byte interface: NIST ACVP-Server `sigVer` tcId 2 and 6 (`usnistgov/ACVP-Server@c719d09ba78c58c8a2083f0967c23fafb2e088bc`) have 8,192- and 6,142-byte messages, and CIP-0206's three ML-DSA-44 verification vectors (`cardano-foundation/CIPs` PR #1300) a 47-byte message. Their trimmed upstream files (`acvp-sigver-ml-dsa-44.json`, `cip0206-ml-dsa-44.json`) and the old `official.json` are removed from this directory: byte-identical copies stay in `challenges/plutus-ml-dsa-44/vectors/` with their provenance, and git history keeps this directory's. The variable-length challenge planned next should take them from there.

## Use

`judge/harness/src/mldsa.rs` (`vectors()`) compiles `official.json` in with `include_str!`, and `judge/harness/src/cases.rs` makes the fifteen the `official` class: the first fifteen of the verify cases of every run (`verify_cases`) and of the differential set (`differential`), the same in every run. As verify cases they catch only a misread of the standard, since a fixed input adds nothing against a program that can memorise it; the salted classes carry the weight.

What checks them:

- **When the cases are made**, every run: `MlDsaCase::new` (`cases.rs`) asserts that the RustCrypto `ml-dsa` crate gives each one its `valid`, and panics otherwise.
- **Before the candidate is judged**, every run: the frozen reference C (`reference/`) must answer each as expected, or the run is an infrastructure failure.
- **Tests**: `judge/harness/tests/vectors.rs` (`official_vectors`) pins both sha256s, the names, order, comments and expected answers of the fifteen and their lengths, and checks the crate and the FIPS 204 module (`mldsa/fips.rs`) agree with each.
- **OpenSSL**: OpenSSL 3.6.3 agrees with all fifteen (2026-12-11, `judge/crosscheck/openssl-verify.c` on these lines).
- `python3 -I extract.py` rebuilds `official.json` from the trimmed file and checks it is byte-identical; it is not run by `cargo test` or CI.
