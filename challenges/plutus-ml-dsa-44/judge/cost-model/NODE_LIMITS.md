# What the node refuses that the `uplc` crate accepts

The judge evaluates with the `uplc` crate (1.1.24). Its flat decoder accepts
programs that a Cardano node at protocol version 11 refuses, so a program the
judge ranked might never run on mainnet. `kit/src/program.rs` adds the node's
checks. This file lists each rule, the plutus source it comes from, the refusal
code and the test that pins it.

The source is plutus at tag `1.65.0.0` (cardano-node 11.1.0–11.1.2). Node
11.1.3 uses plutus 1.70.0.0, and consensus requires it to agree at PV11. Every
file below is in the repository `IntersectMBO/plutus` at tag `1.65.0.0`, at
the path in the table, e.g.
`https://github.com/IntersectMBO/plutus/blob/1.65.0.0/plutus-core/plutus-core/src/PlutusCore/Default/Builtins.hs`,
or `gh api 'repos/IntersectMBO/plutus/contents/<path>?ref=1.65.0.0'`. Files
marked † were read only that way; the others were also read from local copies
named `<Module>_1.65.hs`.

Short names:

| Name | Path in the plutus repository |
|---|---|
| `Universe_Cardano` | `plutus-core/plutus-core/src/PlutusCore/Default/Universe/Cardano.hs` |
| `Universe` | `plutus-core/plutus-core/src/PlutusCore/Default/Universe.hs` |
| `Builtins` | `plutus-core/plutus-core/src/PlutusCore/Default/Builtins.hs` |
| `Versions` | `plutus-ledger-api/src/PlutusLedgerApi/Common/Versions.hs` |
| `SerialisedScript` † | `plutus-ledger-api/src/PlutusLedgerApi/Common/SerialisedScript.hs` (1.70 copy is local, same lines) |
| `UPLC Flat` † | `plutus-core/untyped-plutus-core/src/UntypedPlutusCore/Core/Instance/Flat.hs` |
| `Flat Run` † | `plutus-core/flat/src/PlutusCore/Flat/Decoder/Run.hs` |
| `Universe Core` † | `plutus-core/plutus-core/src/Universe/Core.hs` |
| `FlatInstances` † | `plutus-core/plutus-core/src/PlutusCore/FlatInstances.hs` |
| `Data` † | `plutus-core/plutus-core/src/PlutusCore/Data.hs` |
| `FlatViaSerialise` † | `plutus-core/plutus-core/src/Codec/Extras/FlatViaSerialise.hs` |
| `Eval` † | `plutus-ledger-api/src/PlutusLedgerApi/Common/Eval.hs` |
| `Scope` † | `plutus-core/untyped-plutus-core/src/UntypedPlutusCore/Check/Scope.hs` |
| `Value` † | `plutus-core/plutus-core/src/PlutusCore/Value.hs` |

## Rules the judge enforces before evaluation

The order is the order `read_program` applies them. Steps 1–4 come before
any decoding. Step 5, the "wire" reading, is a bounds-checked pass over the
flat bytes, run before the crate's decoder. Step 6 is the crate's decode.
Steps 7–8 follow it. Then `check_program` (step 9) walks the decoded term.

| # | Rule | Node source (1.65.0.0) | Code | Test (`kit/src/program.rs`) |
|---|---|---|---|---|
| 1 | The file is hex: digits in either case, with spaces, tabs, CR and LF anywhere. A BOM, any other byte, an odd digit count and no digits are refused. Not a node rule. Layout must not change the bytes scored. | n/a | `bom`, `hex`, `empty` | `hex_layout_does_not_matter_but_foreign_bytes_do` |
| 2 | Bare flat. A first byte of 0x40–0x5f is a CBOR bytestring header: the file must hold the flat itself (`uplc-judge import` unwraps it). | n/a | `cbor-wrapped` | `hex_layout_does_not_matter_but_foreign_bytes_do` |
| 3 | At most 16,384 bytes of flat (`max_script_bytes`, the challenge's cap). Checked before decoding. | n/a | `too-large` | `the_size_cap_comes_before_decoding_and_trailing_bytes_are_refused` |
| 4 | Builtin tags are 7 bits. The node decodes tags 0–100 and fails on any other. For PlutusV3, every builtin from batch 1 to batch 6 is available at PV11 (`vanRossemPV`). The judge also refuses 89–91 (`lengthOfArray`, `listToArray`, `indexArray`): mainnet has them, but the crate cannot decode or run them. So it allows 0–88 and 92–100. The crate's `DefaultFunction` numbering equals the node's. | `Builtins`:2503-2507 (width), :2513-2616 (encode), :2618-2721 (decode); `Versions`:288-303 (batch6), :311-330 (`builtinsIntroducedIn`, V3 at :325-330), :333; `SerialisedScript`:216-225 (`checkBuiltin`) | `builtin` | `builtins_outside_the_pv11_allowlist_are_refused`, `the_crates_builtin_numbering_is_the_nodes` |
| 5 | Every natural in the term (the version, de Bruijn indices, `constr` tags) fits 64 bits. The node reads unbounded naturals (the version) or refuses. The crate's 64-bit word drops high bits silently, so `2^64 + 1` would read as version 1. A natural also has at most ten 7-bit groups, even when the extra groups are zero: the crate would shift an eleventh group by 70 bits, which panics in a debug build. That part is **stricter than the node, pending the differential**: the node's flat decoder was not read for over-long zero groups. | `UPLC Flat`:246-249 (version, then term) | `decode` | `a_version_word_that_only_wraps_to_1_is_refused`, `an_eleventh_group_in_a_natural_is_refused_before_the_crate_sees_it` |
| 6 | A constant's type header has at most 32 tags from PV11. The node's check is `defaultUniSize uni <= 32`. `defaultUniSize` counts one per type constructor plus one per application. That is exactly the number of flat type tags: `list integer` is `[7,5,0]`, size 3, and `k` nested lists of integer have `2k + 1` tags. So 15 nested lists (31 tags) pass and 16 (33) are refused. | `Versions`:369-373 (`maxBoundsByPV`: header 32, constr 1024 for `pv >= vanRossemPV`); `Universe`:151-154 (`defaultUniSize`); `SerialisedScript`:207-214 (`checkConstant`), :202-205 | `type-header` | `constr_fields_and_type_headers`, `leftover_type_tags_are_refused` |
| 7 | No type tags are left over after a constant's type. The node decodes the type from the whole tag list and requires nothing to remain (`(x, []) <- …`). The crate parses a prefix and ignores the rest. | `Universe Core`:479-482; `FlatInstances`:128-134 | `type-header` | `leftover_type_tags_are_refused` |
| 8 | A constant's type is one the crate can read. Array (tag 12) and BLS12-381 (tags 9–11) constants are refused because the crate cannot decode them. The node accepts array constants, and the BLS `Flat` instances were not re-read here. Refusing is the safe direction either way. | `Universe`:994-1015 (`withDecodedUni`) | `decode` | `no_input_panics_the_reader` (covered by fuzzing) |
| 9 | A `Data` constant's CBOR is what the node's `decodeData` reads. Leaf bytestrings and bignum payloads are at most 64 bytes per definite chunk. Longer ones are indefinite with chunks of at most 64. Bignums are tags 2 and 3 in the initial byte, `0xc2`/`0xc3`: cborg classifies tokens by initial byte, so a longer tag 2 goes to `decodeConstr` and fails. Constructor tags are 121–127, 1280–1400, or 102 holding exactly `[uint index, fields]`. Fields are arrays. There is no text, float or simple value. Bytes after the single item are ignored, as `deserialiseOrFail` ignores them (`serialise`'s `supplyAllInput` returns on `Done` whatever remains). The crate's pallas decoder accepts over-long chunks, a non-minimal bignum tag and a malformed tag 102. | `Data`:209-230 (`decodeData`), :232-245 (bignums), :261-265 (64-byte limit), :271-275, :277-284, :286-307 (`decodeConstr`, two elements at :304-306); `FlatInstances`:126; `FlatViaSerialise`:32-39 | `decode` | `data_constants_are_read_as_the_node_reads_them` |
| 9a | A `Value` constant is what the node's `buildValueWith` builds. Keys (currency symbols and token names) are at most 32 bytes. Quantities lie in signed 128 bits. Currencies and tokens are strictly ascending. No inner map is empty and no quantity is zero. The wire reading follows a Value's structure only. The crate's decoder (`Value::from_canonical_entries`) refuses each of these, so the judge refuses at least what the node refuses. | `Value`:73-95 (keys), :123-145 (quantities), :209-218 (flat decoder), :549-606 (`buildValueWith`) | `decode` | `value_constants_are_refused_where_the_node_refuses_them` |
| 10 | The term decodes (the crate's decoder, inside `guarded`). The crate's error is never shown. The detail is a fixed classification plus a byte position, because the crate's error text can quote the program's constants. A panic is the judge's failure (`judge-fault`), never a crash. | — | `decode`, `judge-fault` | `no_input_panics_the_reader`, `refusal_details_are_short_and_printable`, `refusal_details_never_quote_the_submission` |
| 11 | Nothing follows the program's filler. The node's strict flat decoder requires the end pointer to be reached with no bits used (`ptr' /= endPtr \|\| o' /= 0` fails). For V3, nothing may follow the CBOR wrapper either. | `Flat Run`:20-24; `SerialisedScript`:261-264 (`RemainderError`, V3) | `trailing-bytes` | `the_size_cap_comes_before_decoding_and_trailing_bytes_are_refused` |
| 12 | The program version is 1.0.0 or 1.1.0. PlutusV3 introduces both at `changPV`. The node checks this when it evaluates (a phase-2 failure). | `Versions`:341-357, :361-362; `Eval`:113-122 | `version` | `versions_and_constr_in_1_0_0` |
| 13 | No `constr` or `case` in a 1.0.0 program. | `UPLC Flat`:167-171, :181-184 | `constr-case-in-1.0.0` | `versions_and_constr_in_1_0_0` |
| 14 | A `constr` has at most 1024 fields from PV11. `case` branches are not limited. | `Versions`:369-373; `SerialisedScript`:227-234 (`checkConstr`); `UPLC Flat`:175-180 | `constr-fields` | `constr_fields_and_type_headers` |
| 15 | No free variables. Every index is at least 1 and at most the number of enclosing lambdas. The node runs `checkScope` on the applied term before evaluating, a phase-2 failure. It does not look inside `constr` or `case` (`_ -> pure ()`), and neither does the judge. The crate checks nothing until a free variable is evaluated, so a free variable that is never reached would run in the judge and fail on chain. | `Eval`:124-125; `Scope`:28-55 | `free-variable` | `free_variables_are_refused` |
| 16 | Every integer constant lies in [−2^262143, 2^262143 − 1]. This includes integers inside lists, pairs and `Data` constants. Bit lengths are compared, never formatted numbers: a positive integer passes at ≤ 262,143 bits; a negative one passes at ≤ 262,143 bits, or exactly −2^262143. A `Data` bignum `n` (tag 2: `n`, tag 3: `−1 − n`) passes exactly when `n` has ≤ 262,143 bits. | `Universe_Cardano`:9-15 | `integer-bound` | `constants_in_a_program_are_bounded`, `argument_bounds` |
| 17 | Every bytestring constant is at most 65,536 bytes, including those inside `Data`. | `Universe_Cardano`:17-19 | `bytestring-bound` | `constants_in_a_program_are_bounded`, `argument_bounds` |

`check_data` applies rules 16 and 17 to each evaluation argument.

## Judge rules stricter than the node

These rules have no node source. The judge applies them so that it never
crashes and never publishes a submitter's text.

| Rule | Why | Code | Test |
|---|---|---|---|
| Terms nest at most `MAX_TERM_DEPTH` = 32,768 deep (the top term is depth 1). | The crate's decoder recurses once per level, and so do the drop and the evaluator's conversion. A stack overflow aborts the judge with no output, so a deep program could never be refused cleanly. | `too-deep` | `the_wire_refuses_programs_nested_past_the_limits` |
| A `Data` constant nests at most `MAX_DATA_DEPTH` = 16,384 arrays, maps and constructor field lists. | pallas decodes, drops and clones `Data` recursively. | `too-deep` | `the_wire_refuses_programs_nested_past_the_limits` |
| Naturals have at most ten 7-bit groups. | Rule 5. | `decode` | `an_eleventh_group_in_a_natural_is_refused_before_the_crate_sees_it` |
| A refusal's detail is fixed text, numbers and single bytes as hex. | Details are published next to the submission. | all | `refusal_details_never_quote_the_submission`, `refusal_details_are_short_and_printable` |

The 16,384-byte cap already implies both depth limits. A term level takes at
least four bits, so the cap allows at most 2 × 16,384 levels. A `Data` level
takes at least one byte. `the_depth_limits_are_implied_by_the_cap` asserts
both. The wire reading enforces the limits anyway, so they still hold if the
cap ever changes.

Each limit is at most a quarter of the depth at which the crate first
overflows the guarded thread's stack. That stack is 1 GiB, reserved lazily:
only the pages a deep program touches are ever committed. The overflow
depths were measured on an M2 (macOS, Rust 1.97.1). Each figure is the last
depth that passed and the first that failed, within about 5%.

| Operation, nested shape | Debug build | Release build |
|---|---|---|
| decode: `delay`, `lambda`, `apply` (either side), `case` | 192,000 / 200,000 | 3,328,000 / 3,456,000 (`delay`) |
| decode: `constr` (one field each) | **168,000 / 176,000** | 1,856,000 / 1,920,000 |
| drop: `delay` … `case` | 4,736,000 / 4,864,000 | — |
| drop: `constr` | 4,096,000 / 4,224,000 | 16,384,000 / 16,896,000 |
| drop: `force`ⁿ `delay`ⁿ (n pairs) | 2,368,000 / 2,432,000 | 16,384,000 / 16,896,000 |
| evaluate (convert, run, discharge): `delay`, `lambda` | 864,000 / 896,000 | 3,840,000 / 3,968,000 (`delay`) |
| evaluate: `constr` | 544,000 / 560,000 | 3,328,000 / 3,456,000 |
| evaluate: `force`ⁿ `delay`ⁿ (n pairs) | 608,000 / 624,000 | 2,944,000 / 3,072,000 |
| decode, drop or evaluate `Data`: nested maps | **104,000 / 108,000** | 624,000 / 640,000 |
| … nested constructors | 116,000 / 120,000 | 1,408,000 / 1,472,000 |
| … nested arrays | 144,000 / 148,000 | — |

The smallest debug figures are in bold. A quarter of them is 42,000 term
levels and 26,000 `Data` levels, both above the limits. In debug,
`the_crate_has_stack_to_spare_at_twice_the_limits` decodes, evaluates and
drops `delay`s and `constr`s nested 65,536 deep, and evaluates and drops
`Data` maps nested 32,768 deep, all on the guarded thread.

Rules 16 and 17 are stricter than the node. They are applied to constants and
arguments, not to builtin inputs (see the gap below), so they refuse even a
constant that is never passed to a builtin. Under the 16,384-byte cap a flat
integer constant holds at most about 114,000 bits and a bytestring at most
16,384 bytes, so these two rules only ever refuse arguments and programs built
in code.

## The node's run-time bounds, and the one known gap

`CInteger` and `CByteString` are the node's bounded input types. Unlifting a
builtin argument into one of them fails when an integer lies outside
[−2^262143, 2^262143 − 1] (`minBoundInteger = negate (shiftL 1 262143)`,
`maxBoundInteger = shiftL 1 262143 - 1`, `Universe_Cardano`:9-15) or when a
bytestring is longer than 65,536 bytes (`B.length s > maxBoundByteString`,
`Universe_Cardano`:17-19). See `Universe`:842-853 ("Integer out of bounds") and
:868-879 ("ByteString overflow"); `makeKnown` checks the same bounds at
:830-840 and :857-867. These types are used only by the `ensurable` semantics
variants D and E (`Builtins`:2725-2730). Plutus V3 runs E at PV11.

The builtins with a `CInteger` or `CByteString` argument in 1.65.0.0
(`Builtins`, line of the denotation's type):

| Builtin (tag) | Bounded arguments | Line |
|---|---|---|
| addInteger (0) | both `CInteger` | 1093 |
| subtractInteger (1) | both `CInteger` | 1108 |
| multiplyInteger (2) | both `CInteger` | 1123 |
| divideInteger (3) | both `CInteger` | 1138 |
| quotientInteger (4) | both `CInteger` | 1153 |
| remainderInteger (5) | both `CInteger` | 1168 |
| modInteger (6) | both `CInteger` | 1183 |
| lessThanInteger (8) | both `CInteger` | 1205 |
| lessThanEqualsInteger (9) | both `CInteger` | 1220 |
| appendByteString (10) | both `CByteString` | 1236 |
| consByteString (11) | the bytestring (variant E: `Word8 -> CByteString`) | 1282 (1261 in variants A, B, D) |
| sliceByteString (12) | the bytestring | 1303 |
| indexByteString (14) | the bytestring | 1325 |
| equalsByteString (15) | both | 1345 |
| lessThanByteString (16) | both | 1360 |
| lessThanEqualsByteString (17) | both | 1375 |
| sha2_256 (18) | the input | 1391 |
| sha3_256 (19) | the input | 1406 |
| blake2b_256 (20) | the input | 1421 |
| verifyEd25519Signature (21) | the message | 1437 |
| verifySchnorrSecp256k1Signature (53) | the message | 1482 |
| decodeUtf8 (25) | the input | 1582 |
| bls12_381_G1_hashToGroup (60) | the message | 1928 |
| bls12_381_G2_hashToGroup (67) | the message | 2002 |
| keccak_256 (71) | the input | 2053 |
| blake2b_224 (72) | the input | 2068 |
| byteStringToInteger (74) | the bytestring | 2097 |
| andByteString (75) | both bytestrings | 2113 |
| orByteString (76) | both bytestrings | 2129 |
| xorByteString (77) | both bytestrings | 2145 |
| complementByteString (78) | the input | 2161 |
| readBit (79) | the bytestring | 2178 |
| countSetBits (84) | the input | 2261 |
| findFirstSetBit (85) | the input | 2276 |
| ripemd_160 (86) | the input | 2291 |

The rest have no bounded argument. That includes equalsInteger (7), which
takes a plain `Integer`, and every result: results are plain `Integer` or
`ByteString`, so an out-of-bounds value can be built and only fails when it
reaches one of the inputs above.

**The gap.** The crate cannot be told to apply these bounds at run time:
`DefaultFunction::call` has no hook. A program can build an integer past
2^262143 (for example by repeated `multiplyInteger`) and pass it to
`addInteger`. On mainnet that fails ("Integer out of bounds"). The judge runs
it and scores it. The judge checks constants and arguments only (rules 16, 17
and `check_data`), and accepts this gap. The Haskell differential
(`differential/`, Linux x86_64 in GitHub Actions only) evaluates with the
node's own evaluator, so it would catch a run-time violation in what it runs.
It runs on the kit's fixed programs and probes in the builder's CI
(`Ryun1/auto-research-challenge-builder`) and, in a challenge, only if that
challenge's own workflows run it; it never sees a submission unless the
challenge runs it on candidates. Nothing in this kit does: unless a
challenge's workflows run it before promotion, such a program can become the
record.

## Not checked, and why

- `case` on `Data` (PLC 1.2.0) is not available at PV11. It is a run-time
  question for the crate's PV11 caser, not a decode rule.
- Program version 1.1.0 for V1/V2: not relevant, the judge is V3 only.
- Non-canonical flat: bytestring chunks shorter than 255 bytes, and extra zero
  groups in an integer constant, are accepted by the node and by the judge.
  Extra zero groups in a natural (the version, a de Bruijn index, a `constr`
  tag) are accepted up to ten 7-bit groups in all; an eleventh is refused
  (rule 5).
- Value constants (tag 13): see rule 9a. The crate refuses them; the wire
  reading only follows their structure.
