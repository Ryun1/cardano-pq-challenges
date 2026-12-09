# The baseline's source

`lib/mldsa.ak` is the baseline program: a plain FIPS 204 ML-DSA-44
verifier (pure mode, empty context, M′ = 0x00 ‖ 0x00 ‖ msg), written for
clarity, from the maker's unpublished prototype (the spike).
`verify(pk, msg, sig)` returns `True` when the signature is valid for the
message under the 1,312-byte key, and `False` otherwise, including for a
key that is not 1,312 bytes or a signature that is not 2,420 bytes.

- `lib/keccak.ak`: Keccak-f[1600] and the SHAKE128/SHAKE256 sponge.
- `lib/ntt.ak`: the NTT and its inverse (Algorithms 41 and 42) and the
  arithmetic in T_q.
- `lib/encode.ak`: the bit packing and decoders (Algorithms 9 to 12, 16,
  18, 19, 21, 23, 27 and 28).
- `lib/mldsa.ak`: ExpandA, SampleInBall, Decompose and UseHint,
  ML-DSA.Verify_internal (Algorithm 8) and ML-DSA.Verify (Algorithm 3).
- `lib/util.ak`: list and byte string helpers (no stdlib).
- `lib/keccak_tests.ak` (80 SHAKE vectors) and `lib/ntt_tests.ak` (4 NTT
  tests): 84 Aiken tests in all (`aiken check`).

The judge never reads this directory, and CI never builds it: it scores
`../program.flat.hex`. The source is kept so that the program can be
reviewed and rebuilt. With Aiken v1.1.21 and the judge built
(`cd challenges/plutus-ml-dsa-44 && ./setup.sh`), from the repository root:

```sh
scripts/dev/build-program.sh challenges/plutus-ml-dsa-44/baseline/src out.hex \
    plutus-ml-dsa-44 mldsa verify
```

`out.hex` is then byte-identical to `../program.flat.hex`: 9,824 bytes of
flat, sha256 `024c04491f0bc74163a6b3d8824b6fced061d2c7ce671fbb2d57606c3a1a6dd4`.
`../../reference/program.flat.hex` is the same program. Delete what the
build leaves behind (`build/`, `aiken.lock`) before committing.
