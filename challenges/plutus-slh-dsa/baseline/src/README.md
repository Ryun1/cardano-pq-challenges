# The baseline's source

`lib/slh.ak` is the baseline program: a plain FIPS 205 SLH-DSA-SHA2-128s
verifier (pure mode, empty context), written for clarity, from the
maker's unpublished prototype (the spike). `slh_verify(pk, msg, sig)` returns `True` when the
signature is valid for the message under the 32-byte key, and `False`
otherwise. `lib/slh_tests.ak` holds its six Aiken tests: two generated
signatures, each valid, with an altered message and with an altered
signature (`aiken check`).

The judge never reads this directory, and CI never builds it: it scores
`../program.flat.hex`. The source is kept so that the program can be
reviewed and rebuilt. With Aiken v1.1.21 and the judge built
(`cd challenges/plutus-slh-dsa && ./setup.sh`), from the repository root:

```sh
scripts/dev/build-program.sh challenges/plutus-slh-dsa/baseline/src out.hex \
    plutus-slh-dsa slh slh_verify
```

`out.hex` is then byte-identical to `../program.flat.hex`: 2,074 bytes of
flat, sha256 `26f3adb60381285993d2ae4cc3e69d6e38b79332c32808c81fc35f7b53ed7eed`.
`../../reference/program.flat.hex` is the same program. Delete what the
build leaves behind (`build/`, `aiken.lock`) before committing.
