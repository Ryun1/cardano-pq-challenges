# Official SLH-DSA-SHA2-128s vectors

`official.json` holds six published SLH-DSA-SHA2-128s cases (FIPS 205, pure mode, empty context) as `{"vectors": [{"name", "source", "pk", "sk", "msg", "sig", "valid"}, ...]}`, lowercase hex. `sk` is the 64-byte FIPS 205 secret key (`SK.seed ‖ SK.prf ‖ PK.seed ‖ PK.root`) where the source publishes one, else `null`.

- `official.json` sha256 `d25671efca89c268f7868e93a743d04c72813bd55bd5182000f09fbbaade13e3` (the harness test `official_vectors_are_the_vendored_six` checks it).
- To re-extract: download the three files below, and run `python3 -I extract.py SIGGEN SIGVER CIP`. It refuses a file whose sha256 is not the one listed here, and rewrites `official.json`, which must come out byte-identical. The source files are not kept in the repository.

## Sources

**NIST ACVP-Server**, commit `c719d09ba78c58c8a2083f0967c23fafb2e088bc` (`https://github.com/usnistgov/ACVP-Server`):

- `SIGGEN`: `gen-val/json-files/SLH-DSA-sigGen-FIPS205/internalProjection.json`, sha256 `88ebee9d9aa95a38cd4ecf6c0bb63668782c3af9a931acbcd6364f86e6693347`.
- `SIGVER`: `gen-val/json-files/SLH-DSA-sigVer-FIPS205/internalProjection.json`, sha256 `fc63f0985992bad1e68d24a74b3eec2b82199b4a94b06ba7195b61c44ec092d0`.

**CIP-0206**, `cardano-foundation/CIPs` PR #1300 at head `5e7cbd7e8adeb9435bd584040b93a4905fd9acaf`:

- `CIP`: `CIP-0206/test-vectors.json`, sha256 `3239cfef5469e1c8420dcaf8a2e383ae54215c02b776ed4ce4a3093999ce629d`.

## The six cases

| Name | Source | Message | Valid |
|---|---|---|---|
| `acvp-siggen-159` | sigGen tgId 19, tcId 159: SLH-DSA-SHA2-128s, external interface, pure, `deterministic: true` (no `additionalRandomness`), empty context | 1,143 B | yes |
| `acvp-siggen-471` | sigGen tgId 55, tcId 471: external, pure, `deterministic: false` (hedged, `additionalRandomness` given), empty context | 6,704 B | yes |
| `acvp-sigver-266` | sigVer tgId 19, tcId 266: external, pure, empty context, `testPassed: false`, reason `modified signature - SIGFORS` | 2,176 B | no |
| `cip0206-0` | `verification[9]`: `verifySlhDsaSignature`, expected `true` | 47 B | yes |
| `cip0206-1` | `verification[10]`: `verifySlhDsaSignature`, expected `false` | 47 B | no |
| `cip0206-2` | `verification[11]`: `verifySlhDsaSignature`, expected `false` | 47 B | no |

CIP-0206 encodes keys and signatures as versioned objects. `extract.py` checks that the key starts `01000401` and the signature `01000402` and strips those 4 bytes, leaving the 32-byte key and the 7,856-byte signature FIPS 205 defines.

`acvp-siggen-159` is deterministic signing with an empty context, the mode the judge's generator (`judge/harness/src/slh.rs`) signs in; the harness test `tc159_is_reproduced_from_its_secret_key` reproduces its signature byte for byte from its secret key.

## Why these and no others

Counted over ACVP-Server at the commit above: the SLH-DSA-SHA2-128s `sigVer` groups of `SLH-DSA-sigVer-FIPS205` and `SLH-DSA-sigVer-FIPS205-tr1` hold 84 cases in six groups. `tc266` is the only one that is external, pure and has an empty context, which is the only kind this challenge's contract (`λpk. λmsg. λsig. b`, pure mode, empty context) can take. The `-tr1` files have no such case. Wycheproof has no SLH-DSA files.

## Use

These are self-tests of the judge: the generator and the Python reference (`judge/crosscheck/slh_ref.py`) are checked against them by `cargo test` (`judge/harness/tests/slh_gen.rs`). They are not verify cases: a fixed input adds nothing against a program that can memorise it.
