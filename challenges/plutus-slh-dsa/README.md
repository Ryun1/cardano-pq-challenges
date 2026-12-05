# UPLC kit

This directory is a challenge template: `cb new <slug> --family resource --kit uplc`
copies it to `challenges/<slug>/`, replacing the slug token (the word SLUG
between two at-signs) with the slug in every text file. A
submission is a Plutus V3 program, flat-encoded, as hex text in
`program.flat.hex`. The judge checks that it is a program a Cardano node at
protocol version 11 would accept, runs it on Data arguments, checks every
result and prices each run as mainnet would.

This README is for the challenge maker. Participants read `SUBMITTING.md`;
their coding agent is handed `PROMPT.md`.

The kit ships a toy: the program takes two Data integers and returns their
sum. In `README.md`, `SUBMITTING.md`, `PROMPT.md`, `THREAT_MODEL.md` and
`context.toml`, every paragraph a real challenge must rewrite ends with the
marker KIT-TOY in square brackets; so do the toy's wrapper
(`judge/wrapper/wrapper.uplc`), the toy's expected results in
`judge/differential/run-ci.sh` and the toy's sample programs in
`judge/differential/sample/`. `cb preflight` (from `cb` 0.2.0) goes by that
marker alone: it lists every one of those files that still carries it, as a
warning while the challenge's `status` is `draft` and as a failure once it
is `open`. The kit's own tests do not use the marker: `judge/harness/tests/toy.rs`
pins the toy program by its bytes (`baseline/` and `reference/` must hold
BASE), and is replaced with the adapter; the differential's test checks
`programs/` and `toy-cases.json` against the toy only while they keep the
toy's six program names and case ids `a` to `e`.
[KIT-TOY]

## Layout

| Path | What it is | Who edits it |
|---|---|---|
| `challenge.toml` | Patch mode, `family = "resource"`, `kit = "uplc"`, objective `fee_ratio` (maximise), `min_improvement_bips = 100` | the maker (slug, status) |
| `README.md` | This file | the maker |
| `SUBMITTING.md` | How to submit (patch mode) | the maker: rewrite the marked paragraphs |
| `PROMPT.md` | The prompt a participant's coding agent is given | the maker: rewrite the marked paragraphs |
| `THREAT_MODEL.md` | Answers `cb`'s threat-model questions; preflight checks every one is answered | the maker: rewrite the marked paragraphs |
| `context.toml` | Why the challenge matters, for the public site | the maker: rewrite all of it |
| `.gitignore` | `judge/bin/`, `judge/target/` | nobody |
| `setup.sh` | Builds `judge/` once per source hash into a cache and copies `uplc-judge`, `verify`, `bench` and `wrapper-cases` into `judge/bin/` | nobody |
| `verifier/run` | `cb`'s verify command: runs `judge/bin/verify` | nobody |
| `bench/run` | `cb`'s score command: runs `judge/bin/bench` | nobody |
| `baseline/program.flat.hex` | The tree every patch applies to: the program participants start from | the maker |
| `baseline/src/` | Its source, kept for review and never built (the toy's is `toy.uplc`) | the maker |
| `reference/program.flat.hex` | The program whose fee is the ratio's numerator; never edited by a submission | the maker |
| `preflight/broken/{off-by-one,partial,constant}.patch` | Three patches that must each fail verify | the maker |
| `judge/Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml` | The judge workspace (`kit`, `harness`), Rust 1.97.1, `uplc =1.1.24` | only to add a harness dependency |
| `judge/kit/` | `uplc-kit`, the generic judge, and the `uplc-judge` command | never |
| `judge/harness/src/lib.rs`, `src/bin/` | The generic `verify` and `bench` | never |
| `judge/harness/src/iface.rs` | The adapter: which cases run and what each must return, and the wrapper's cases (`wrapper_cases`) | the maker |
| `judge/wrapper/` | `wrapper.uplc` and `wrapper.flat.hex`: the spending validator `bench` runs the candidate inside, for `fidelity_wrapper_fee` (the toy's) | the maker: replace or delete |
| `judge/harness/tests/toy.rs` | The toy's tests | the maker: replace |
| `judge/harness/tests/time_limits.rs` | The time-limit measurements (ignored test) | never |
| `judge/cost-model/` | `plutusv3-costs.json` and `mainnet.json` (the pinned mainnet cost model and prices), `SOURCE.md`, `NODE_LIMITS.md`, `check-koios.sh` | only to re-pin (below) |
| `judge/differential/` | The Haskell differential: `uplc.pin`, `fetch-uplc.sh`, `run-ci.sh`, `report.pl`, `toy-cases.json`, `programs/`, `probes/`, `divergence/`, `divergence-probes.txt`, `sample/` | the maker: `toy-cases.json`, `programs/`, `sample/` and the toy's results in `run-ci.sh` |

## What to replace

1. `judge/harness/src/iface.rs`: `verify_cases(seed)` and `workload(seed)`,
   each returning `Vec<Case>`. A `Case` is a class name (used in messages and
   counts, reported in the order first seen), the Data arguments, and an
   `Expect`: `Int`, `Bool`, `Error`, `IntOrError` or `BoolOrError`.
   - Salt the verify cases from the seed, so a program that is right only on
     cases it could know in advance fails. The toy draws 32 of its 38 cases
     from `CB_SEED` (`ChaCha20Rng`). [KIT-TOY]
   - Every workload case must expect a value, not an error: `bench` requires
     the candidate and the reference to be right on every case.
   - An expected integer must be at most 4,096 bytes: a larger result comes
     back as a digest, which never matches an `Expect::Int`.
   - `Expect::Error` (and `IntOrError`, `BoolOrError`) is met only by an
     evaluation error whose fixed code is in `EVALUATION_ERROR_CODES`
     (`judge/kit/src/eval.rs`). Running out of budget (`out-of-budget`), a
     panic in the evaluator (`evaluator-panic`), an unknown kind of error
     (`evaluation-error`), `overflow` (raised at the pinned evaluator's
     own representation limits) and `node-rejects` (a call the node would
     reject, caught by the judge's guarded twin run) never count as the
     expected error. A code is
     accepted only if the evaluator raises it exactly where the node fails.
     `node-rejects` is never accepted even though the node does fail there:
     a program that, on a case expecting an error, fails by slicing with a
     start or length outside [−2^63, 2^63 − 1] fails that case here, where
     the node would count the error. The judge is stricter than the node on
     such a case, never laxer.
   - `TIME_LIMITS` (below) is also set here.
2. `judge/harness/tests/toy.rs`: replace it with tests of your adapter.
3. `judge/harness/Cargo.toml`: add the dependencies a case generator needs
   (for example a reference implementation that computes the expected
   values), then regenerate `judge/Cargo.lock` with `cargo` and commit it:
   `setup.sh` builds with `--locked --offline` after a `cargo fetch --locked`.
4. `baseline/program.flat.hex` and `baseline/src/`: the starting program and
   its source. `judge/bin/uplc-judge import <in> --out <file>` writes the hex
   from a textual program (`.uplc`), from a JSON object with a top-level
   `compiledCode` field, or from hex of the flat program wrapped in up to two
   CBOR bytestrings (for example the `compiledCode` string of a validator in
   Aiken's `plutus.json`, or the `cborHex` of a `cardano-cli` script file,
   saved alone in a file).
5. `reference/program.flat.hex`: usually the baseline; `fee_ratio` is the
   reference's fee divided by the candidate's.
6. `preflight/broken/*.patch`: three patches against the new baseline, each
   a wrong program that verify must refuse, named for what is wrong with it.
   Make each with `cb work <slug>` and `cb patch <slug> --id <id> --summary
   "broken: …"` (see `SUBMITTING.md`), which write its `Challenge:` line, then
   move it from `submissions/<id>.patch` to `preflight/broken/<name>.patch`.
7. `judge/differential/programs/`, `toy-cases.json` and `sample/`, and the
   toy's expected results in `run-ci.sh` (all carry the KIT-TOY marker,
   in square brackets): the
   programs and cases the Haskell differential runs. The differential runs
   on the kit's fixed programs and probes in the builder's CI
   (`Ryun1/auto-research-challenge-builder`) and, in a challenge, only if
   that challenge's own workflows run it. It never sees a submission unless
   the challenge runs it on candidates: nothing in this kit does.
8. The marked paragraphs in `THREAT_MODEL.md`, `SUBMITTING.md`,
   `PROMPT.md` and this file, and all of `context.toml`.
9. `judge/wrapper/` and `wrapper_cases(seed)` in `iface.rs` (see "The
   wrapper" below): a validator that calls your program the way a real one
   would, and the mock ScriptContexts it reads. Or delete `judge/wrapper/`:
   `bench` then still scores, and reports `fidelity_wrapper_fee: null` with
   `fidelity_wrapper_error` naming the missing file. `cb preflight` warns
   while `judge/wrapper/wrapper.uplc` still carries the toy's KIT-TOY
   marker (in square brackets).

### The wrapper

`bench` reports, and never ranks, what the candidate's script costs when a
spending validator calls it on a mock context: after the score is known it
evaluates
`[[wrapper candidate] context]` on each of `iface::wrapper_cases(seed)` and
adds to `metrics`:

- `fidelity_wrapper_fee`: the mean fee of one wrapped run in lovelace, the
  execution fee plus the reference-script fee of the candidate's bytes and
  the wrapper's, each wrapped once as a CBOR bytestring (as `uplc-judge eval
  --wrapper` charges);
- `fidelity_wrapper_exec_fee`: its execution part alone.

Every wrapped run must return unit, as a Plutus V3 validator must. A wrapper
that is missing, refused, fails on a case or passes its time limit gives
both `null` and `fidelity_wrapper_error` (`case <i>: …`, `cannot read
judge/wrapper/wrapper.flat.hex`, …), and the score is unchanged: a candidate
right on the workload that fails inside the wrapper still scores. Only the
judge's memory cap (`memory-limit`) or its death (`judge-died`) during the
wrapper's runs rejects the submission, as in any other phase: neither can
leave the score standing. The
contexts are the judge's own data, built from the seed with
`uplc_kit::context::SpendContext` (a V3 `ScriptContext` for spending: the
16-field `TxInfo`, the redeemer and `SpendingScript`); nothing in them comes
from the submission. `judge/bin/wrapper-cases --seed <n>` prints them as a
cases file for `uplc-judge eval --wrapper` and `differential --wrapper`.

What the metric leaves out: it is the script part of the fee for this
wrapper on this mock context, not a transaction's fee.
`SpendContext::minimal` spends `own_ref` (an all-zero `TxId`, index 0) while
`txInfoInputs` is empty (a node always lists the spent input there, with its
`TxOut` and datum), `txInfoRedeemers` is empty (a node holds `Spending
own_ref` → the redeemer there), the fee is 0 and the transaction id all
zeros; the toy wrapper reads only the datum and the redeemer and walks
nothing else, where a real validator would also read the inputs, outputs or
signatories; and the transaction's size-based minimum fee (the protocol's
`minFeeA` × size + `minFeeB`) is not counted.

The reference-script fee is priced on the two scripts' bytes together, as
the ledger prices a transaction's reference scripts: if they pass the first
tier (25,600 bytes, each script counted with its CBOR header), the metric is
`null` with "the candidate and the wrapper together are past the
reference-script fee's first tier". The ranked `fee_ratio` is unchanged: it
counts the candidate alone.

The toy wrapper (`judge/wrapper/wrapper.uplc`, 62 bytes of flat) reads the
datum `I a` and the redeemer `I b`, calls `f a b` and succeeds if the result
is above 0; its cases have a, b in [1, 2^62). `λa b. a + b` costs 2,783,127
cpu and 9,116 mem inside it, 726.6566567 lovelace to run plus (15 + 64) × 15
= 1,185 lovelace for the two scripts' bytes: `fidelity_wrapper_fee`
1911.6566567. [KIT-TOY]

### What a program should return

The Haskell differential compares results exactly only when they are an
integer, a bool, unit, a bytestring or Data. A string, list, pair or any other
result that it cannot compare in full is "not compared" (exit 2), never
agreement. So a challenge whose program returns a long string or list would
make every differential run fail as "not compared": return one of the five
checkable types. (A result over 4,096 bytes is reported as a digest, a kind,
a length and a sha256, by both the judge and the differential; equal results
still compare equal.)

### Never edit

`judge/kit/` (`uplc-kit`) and the generic harness (`harness/src/lib.rs`,
`src/bin/`) are the same in every challenge. Challenge-specific code lives
only in `harness/src/iface.rs`, in modules it adds, and in its tests.

### Time limits

The budget does not bound wall time, so a watchdog does. One case may take
at most 90 s. A `verify` run may take at most 60 s + 0.8 s per case. `bench`
gives each program its own limit of 60 s + 0.8 s per workload case: the
reference first, then the candidate. The per-case limit is never above the
total. Past a limit the run prints `time limit exceeded at <class>[i]`: while
the candidate runs that is the candidate's failure (exit 1), while the
reference runs it is infrastructure (exit 2). The wrapper's runs come
last, in a third phase with its own limit of 60 s + 0.8 s per wrapper case;
a trip there gives `fidelity_wrapper_fee: null` with `time limit exceeded at
wrapper case <i>`, still exit 0 with the score.

For the toy, verify's limit is 90.4 s (38 cases), each program's bench
limit 111.2 s (64 cases) and the wrapper's 63.2 s (4 cases). [KIT-TOY]

`cb` stops any verify or score run after 3,600 s and counts it as an
infrastructure failure. The judge's own message comes first only while the
run's limits add up to less than that: with the default limits, a verify of
at most 4,425 cases and a bench workload of at most 2,175 cases without a
wrapper (the candidate's limit starts when the reference ends, so it can
trip as late as 120 s + 1.6 s per workload case), or 2,135 with the toy's 4
wrapper cases (the wrapper's 63.2 s come after). Beyond that, or with
raised limits, a slow candidate is cut off by `cb`'s timeout as infra, not
failed by the judge.

These are `TimeLimits::DEFAULT` (`judge/kit/src/watchdog.rs`, with the
measurements behind them). A challenge whose honest cases are slower sets
its own `case` and `per_case` in its adapter:
`pub const TIME_LIMITS: TimeLimits = TimeLimits::DEFAULT;` in
`judge/harness/src/iface.rs` (trusted code). `uplc-judge eval` always uses
`TimeLimits::DEFAULT`, whatever the adapter sets (it is a maker's tool and
does not read the adapter): with raised limits, a case that verify and bench
allow can still trip `eval`.

## Scoring

Each case is run with an evaluation budget of 100,000,000,000 cpu and
165,000,000 mem (10 times the mainnet per-transaction limit). The fee of one
run is what a transaction that holds the program as a reference script pays
to run it once:

    fee = mem × 0.0577 + cpu × 0.0000721 + ref_bytes × 15   (lovelace)

`ref_bytes` is the flat program wrapped once as a CBOR bytestring: its length
plus 1 byte below 24 bytes, 2 below 256, 3 below 65,536. `fee_ratio` is the
reference's total fee over the workload divided by the candidate's, from
exact integer sums. A smaller program and a cheaper-to-run program both raise
it; trading size for steps is the game. `exec_fee_ratio` (execution fees
only) is reported beside it and does not rank.

For the toy, every workload case costs what (I 2, I 3) costs. The baseline
(18 bytes) pays 158.8346884 lovelace to run plus 19 × 15 = 285 lovelace for
its bytes, 443.8346884 in all; `λa b. a + b` (14 bytes,
`01010022337006eb4008dd680081`) pays 123.7277916 + 15 × 15 = 348.7277916.
So `fee_ratio` is 1.2727253149616768 and `exec_fee_ratio`
1.2837430163911534. [KIT-TOY]

`fits_tx` reports whether the costliest case fits one transaction (at most
10,000,000,000 cpu and 16,500,000 mem); it does not rank. When the
reference's costliest case fits and the candidate's does not, `bench`
rejects the candidate (exit 1, `exceeds-tx-limits: the candidate's largest
workload case (cpu C, mem M) does not fit in one mainnet transaction (cpu
10000000000, mem 16500000); the reference's does`): a script no transaction
can run is not a record. If the reference does not fit either, `fits_tx` is
only reported.

## Entry points and their JSON

Every entry point prints exactly one JSON object on stdout; diagnostics go to
stderr. `verifier/run` and `bench/run` run from the challenge directory, read
`candidate/program.flat.hex` (and `bench` `reference/program.flat.hex`) and
`CB_SEED`. They run the judge and wait for it: if it is killed by any
signal, they print the candidate's failure, `judge-died: the judge was
killed by signal N while running the program`, and exit 1. `verify`, `bench`
and `uplc-judge` also cap their live heap at 4 GiB
(`uplc_kit::memory::MEMORY_CAP`; `wrapper-cases` evaluates nothing and has
none); past the cap they print `memory-limit: the judge went over its memory
cap (4 GiB of live heap) running the program` (as verify's `detail`,
bench's `error`, or `uplc-judge`'s `"refusal": "memory-limit"`) and exit 1.
See `THREAT_MODEL.md`, "Memory and death".

Verify and bench name a case `<class>[i]`: the i-th case of that class in
the adapter's order, counted from 0 (`salted[3]` is the fourth salted
case). Where a case needs an id outside these messages, for example in a
challenge's own tests or notes, the same case may be written `<class>.i`
(`salted.3`); the two spellings name the same case.

`cb` reads the JSON. A verify passes only on exit 0 with `"ok": true`; a
failed verify with `"infra": true` is `infra_failed`, any other `rejected`.
For bench, an object with `error` and without `"infra": true` is `rejected`
(with the error as the reason); `"infra": true` or no parsable object is
`infra_failed`, which the promotion drain retries; the exit status is not
read.

| Entry point | Output |
|---|---|
| `setup.sh` | `{"ok": true, "judge": "<16-hex key>", "cached": bool, "secs": n}`, or `{"ok": false, "detail": …}` with exit 1 |
| `verifier/run` | Exit 0: `{"ok": true, "detail": "N cases passed: <class> n, …", "cases": N}` (the toy: `"38 cases passed: edge 5, salted 32, malformed 1"`, 38 [KIT-TOY]). Exit 1, the candidate failed: `{"ok": false, "detail": "<class>[i]: expected …, got …", "cases": N}`, `{"ok": false, "detail": "program refused (<code>): …"}`, `{"ok": false, "detail": "cannot read candidate/program.flat.hex"}` `{"ok": false, "detail": "time limit exceeded at <class>[i]"}`, `{"ok": false, "detail": "memory-limit: …"}` or `{"ok": false, "detail": "judge-died: …"}`. Exit 2, the judge or its environment: `{"ok": false, "infra": true, "detail": …}` (a missing or bad `CB_SEED`, the cost model, a case argument past a node limit, a time limit before the first case, a judge fault) |
| `bench/run` | Exit 0: `{"metrics": {"fee_ratio", "exec_fee_ratio", "ref_script_fee_lovelace", "cpu_mean", "mem_mean", "cpu_max", "mem_max", "script_bytes", "fits_tx", "fidelity_wrapper_fee", "fidelity_wrapper_exec_fee"[, "fidelity_wrapper_error"]}, "n", "reference": {"cpu_mean", "mem_mean", "cpu_max", "mem_max", "script_bytes", "ref_script_fee_lovelace"}}`. Exit 1: `{"error": "workload[i]: …" \| "program refused (<code>): …" \| "time limit exceeded at workload[i]" \| "exceeds-tx-limits: …" \| "memory-limit: …" \| "judge-died: …" \| …}`. Exit 2: `{"error": …, "infra": true}` (a missing or bad `CB_SEED`, the cost model, or a reference that is missing, refused, wrong or over its time limit). A missing candidate is exit 1, `cannot read candidate/program.flat.hex` |
| `judge/bin/uplc-judge version` | `{"kit": "uplc", "uplc_crate": "1.1.24", "protocol_major": 11, "plutus_v3_params": 350, "plutus_v3_sha256": …}` |
| `judge/bin/uplc-judge check F` | `{"ok": true, "script_bytes", "version"}`, or `{"ok": false, "refusal": <code>, "detail"}` with exit 1 |
| `judge/bin/uplc-judge eval --program F --cases C [--wrapper W]` | `{"ok", "script_bytes", "version", "cap", "cases": [{"id", "result", "cpu", "mem", "fee_lovelace"}], "summary": {"n", "errors", "cpu_mean", "cpu_max", "mem_mean", "mem_max", "fee_mean_lovelace", "ref_script_fee_lovelace", "total_fee_mean_lovelace", "fits_tx"}}`. Past a time limit: `{"ok": false, "refusal": "time-limit", "detail": "time limit exceeded at case <id>"}`, exit 1 |
| `judge/bin/uplc-judge import IN --out F` | `{"ok": true, "out", "script_bytes"}` |
| `judge/bin/wrapper-cases --seed N` | `{"cases": [{"id": "w0", "args": [{"cbor": "<context>"}]}, …]}`, the same for the same seed; a bad argument is `{"error": "usage: …"}` with exit 2 |
| `judge/bin/uplc-judge differential --program F --cases C --uplc EXE [--wrapper W] [--raw]` | `{"ran", "ok", "uplc", "cases": […], "detail"}`. Exit 0 agree, 1 disagree, 2 error or not compared, 3 not run (off Linux x86_64) |
| `judge/differential/fetch-uplc.sh DIR` | `{"ok", "path", "sha256"}`. Refuses (exit 3) unless Linux x86_64 with `GITHUB_ACTIONS=true` |
| `judge/cost-model/check-koios.sh` | `{"ok", "protocol_major", "plutus_v3_params", "plutus_v3_sha256", "prices_match", "max_tx_match", "ref_script_fee_match"}`. Exit 1 on drift, 2 if unreachable |

`uplc-judge` usage, I/O and judge errors are `{"ok": false, "error": …}` with
exit 2. Cases files are `{"cases": [{"id", "args": [{"int": "<decimal>"} |
{"bytes": "<hex>"} | {"cbor": "<hex>"}]}]}`. A result is `{"int"}`,
`{"bool"}`, `{"unit"}`, `{"bytes"}`, `{"cbor"}`, `{"digest": {"kind", "len",
"sha256"}}` (over 4,096 bytes), `{"term"}` (another type, at most 200
printable characters on one line) or `{"error", "code", "budget_exceeded"}`
(a fixed code and text per kind of error, never text from the program).

Refusal codes: `hex`, `bom`, `empty`, `cbor-wrapped`, `too-large`, `decode`,
`trailing-bytes`, `version`, `constr-case-in-1.0.0`, `builtin`,
`constr-fields`, `type-header`, `integer-bound`, `bytestring-bound`,
`free-variable`, `too-deep`, `judge-fault`. Each rule, its node source and
its test are in `judge/cost-model/NODE_LIMITS.md`.

## Re-pinning the cost model

`judge/cost-model/check-koios.sh` compares mainnet today with the pin (it
needs `curl` and `jq`) and exits 1 when they differ. The procedure is in
`judge/cost-model/SOURCE.md`, "Re-pinning": freeze ranking, replace
`plutusv3-costs.json` and `mainnet.json`, update both hashes, re-run the kit
tests (re-measuring, never editing values to pass), and record the change in
`THREAT_MODEL.md`.

## Tests

    cargo test --manifest-path judge/Cargo.toml

On macOS the differential's tests report "not run" (the Haskell executable is
fetched and run only on Linux x86_64 in GitHub Actions). The tests that depend
on the platform run under both of `UPLC_KIT_TEST_PLATFORM=other` and
`=linux-x86_64`, which `uplc-judge differential` honours for tests only:
`other` forces "not run" (never success), and off Linux the Linux path still
needs the pinned executable, which cannot run there. `run-ci.sh` reads no
platform; its log always ends with one JSON line.

## Setup cost (measured)

`setup.sh` builds the frozen judge (`judge/`, on `uplc =1.1.24` from the
committed `Cargo.lock`) once per judge source hash into
`${CB_UPLC_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/cb-uplc-judge}/<key>/bin/`
and copies `uplc-judge`, `verify`, `bench` and `wrapper-cases` (mode 755)
into `judge/bin/`.
The key is the first 16 hex characters of the sha256 of the sorted per-file
sha256 list of `judge/` (relative paths, excluding `target/` and `bin/`)
followed by one line `<uname -s> <uname -m>` (for example `Linux x86_64`),
so the same judge on the same kind of machine hits the same cache entry in
any directory, and a cache shared across operating systems or machines never
hands one the other's binaries. In a git checkout that tracks `judge/`, the
list holds only the files `git ls-files` lists, so an untracked or ignored
file (`.DS_Store`, an editor's swap file, a `.pyc`) does not change the key;
`git add` a new judge file before running `setup.sh` by hand. Anywhere else
(a copy, `cb`'s scoring workspace) every file counts; a clean checkout and a
copy of it get the same key. The build is
`cargo fetch --locked` followed by `cargo build --locked --offline --release`:
after the fetch, the build needs no network. Before it, `setup.sh` checks
that `rustc --version` and `cargo --version` are the version
`judge/rust-toolchain.toml` pins (1.97.1), with or without rustup, and
clears the variables that would change the build (`RUSTC`, `RUSTC_WRAPPER`,
`RUSTFLAGS`, `CARGO_ENCODED_RUSTFLAGS`, `CARGO_BUILD_RUSTFLAGS`, every
`CARGO_PROFILE_*`, and the like).

The cache is trusted on its key alone: a file planted at
`<cache>/<key>/bin/verify` is the judge from then on. In a challenge's
scoring workflows, set `CB_UPLC_CACHE` to a directory under `$RUNNER_TEMP`
and never restore it from `actions/cache`. `$RUNNER_TEMP` is emptied after
every job, so each scoring job builds its own judge from the checked-out
source; a cache restored from `actions/cache`, or one in a home directory
that a self-hosted or shared runner keeps between jobs, can be written by
any job that can write that cache, including one running a fork's pull
request, and its key is computable from public sources.

Measured on 2026-12-05 on an Apple M2 (8 cores, 16 GiB), macOS 26.6.2,
`rustc 1.97.1 (8bab26f4f 2026-07-14)`, `/bin/bash` 3.2.57, with
`/usr/bin/time -l` and an empty `CB_UPLC_CACHE`:

| Run | Wall | Peak RSS (largest child) | Output |
|---|---|---|---|
| Cold: empty cargo registry (fresh `CARGO_HOME`, 109 crates downloaded) and empty cache | 39.5 s | 595 MiB | `"cached": false, "secs": 39` |
| Cached: same directory, second run | 0.32 s | 37 MiB | `"cached": true, "secs": 0` |

A cold build with the crates already in the cargo registry (judge source
edited, so a new key) took 26 s; two such builds racing on the same key took
53 s each. These are numbers from one developer machine, not from a CI
runner; the `ubuntu-24.04` runner's time has not been measured.

Only the binaries are kept per key; the build's
`target/` directory is deleted after the copy.
