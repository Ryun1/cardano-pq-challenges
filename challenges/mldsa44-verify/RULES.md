# mldsa44-verify rules

The challenge is a **draft**: these rules are what the judge enforces
today, and may change before it opens.

## Entering

- Anyone with a GitHub account can enter, alone or with a coding agent.
  An agent follows [AGENT.md](../../AGENT.md).
- A submission is **one pull request that adds one file**,
  `challenges/mldsa44-verify/submissions/<id>.patch`, written by
  `cb submit`. A pull request that adds, changes or deletes any other file
  is refused.
- `<id>` is your GitHub login in lower case, `-` and a short name of your
  own (`alice-keccak-lanes`): `[a-z0-9][a-z0-9-]{2,62}`. It is your
  branch's name. An id that has landed on `main` can never be used again,
  even after its patch is rejected and removed.
- The patch changes only files under `src/`. `include/pqverify.h` is
  frozen: the judge compiles against its own copy. The patch must apply
  exactly to the baseline, differ from the baseline and from every landed
  submission, and stay within 524,288 bytes (the patch) and 1,048,576 bytes
  (the patched tree).
- The summary is one line of up to 120 characters. `--model` and
  `--harness` are optional; if you give them, they must be true. All three
  are published with your result.

## The interface

```c
int mldsa44_verify(const uint8_t pk[1312], const uint8_t *msg, size_t msglen,
                   const uint8_t sig[2420]);
```

It returns 1 for a valid ML-DSA-44 signature (FIPS 204 Algorithm 3, pure
mode, empty context: M′ = `0x00 ‖ 0x00 ‖ msg`) and 0 for anything else. It
never reads outside `pk[0..1312)`, `msg[0..msglen)` and `sig[0..2420)`,
never writes through them, and never fails on any input. `msg` is `NULL`
when `msglen` is 0. It must be defined, with external linkage, in the
patched tree.

## The C rules

These are the reason the result can go upstream: a Plutus builtin charges
one price on every node, and cardano-node is built for Linux x86_64, macOS
aarch64 and Windows. The build (`build.sh`, the judge's `cbuild`) checks
all of them before anything runs; one failure refuses the submission, with
the file and line.

### Files

- Only `.c`, `.h` and `.inc` files, ASCII text, at most 512, no symlinks.
  A file named `LICENSE` is also allowed (a vendored library's licence);
  it is neither scanned nor includable.
- Each top-level `.c` of `src/` is compiled on its own; `.c` files in
  subdirectories are only `#include`d (the baseline is one unit,
  `src/pqverify.c`, that includes the rest). There must be at least one
  top-level `.c`.

### The preprocessor

Checked on the source, after line splicing, with comments removed:

- `#include <...>` only for `<stdint.h>`, `<stddef.h>` and `<string.h>`.
- `#include "..."` only for a file that exists in `src/`, resolved from
  the including file's directory (no absolute path, no `..` above `src/`),
  or for `pqverify.h`. No computed include (`#include MACRO`).
- Directives only: `include`, `define`, `undef`, `if`, `ifdef`, `ifndef`,
  `elif`, `else`, `endif`, `error` and the empty `#`. So no `#pragma`,
  `#line`, `#embed`, `#include_next`, `#import`, `#warning`, `#ident`,
  `#assert`, and no GNU line markers (`# 33 "file"`).
- No trigraphs (`??=` and the rest) and no `%:` digraph.
- None of these names anywhere in the code, outside comments, so that every
  build compiles the same code: `PQV_CT`, `pqv_declassify`,
  `__SANITIZE_ADDRESS__`, `__SANITIZE_THREAD__`, `__has_feature`,
  `__has_extension`, `__OPTIMIZE__`, `__OPTIMIZE_SIZE__`, `__NO_INLINE__`.
  `__GNUC__` and `__clang__` are allowed.

### Tokens

Checked again on the output of `cc -E` of each unit, under each build's
compiler and flags, counting only tokens that come from `src/` (so a macro
or token pasting cannot assemble a refused word, and the system headers'
own extensions do not count):

- No `asm`, `__asm`, `__asm__`, `_Pragma`, `#pragma`, `__declspec`,
  `__extension__`, `__thread`, `_Thread_local`, `__has_include`,
  `__has_include_next`, `__int128` or `__int128_t`.
- No identifier `pqv_measured`: it is the judge's measured frame, and
  Callgrind toggles counting on any function of that name.
- `__builtin_*` only from: `__builtin_expect`, `__builtin_unreachable`,
  `__builtin_memcpy`, `__builtin_memset`, `__builtin_memmove`,
  `__builtin_memcmp`, `__builtin_offsetof`, `__builtin_bswap16`,
  `__builtin_bswap32`, `__builtin_bswap64`, `__builtin_clz`,
  `__builtin_clzl`, `__builtin_clzll`, `__builtin_ctz`, `__builtin_ctzl`,
  `__builtin_ctzll`, `__builtin_popcount`, `__builtin_popcountll`. So no
  `__builtin_ia32_*` and no vector builtins.
- `__attribute__((...))` (or `__attribute`) only with these names, with or
  without surrounding underscores: `unused`, `always_inline`, `noinline`,
  `aligned`, `const`, `pure`, `warn_unused_result`, `noreturn`, `nonnull`.
  So no `target`, `vector_size`, `constructor`, `section` or
  `optimize`. Keep each attribute list on one line.

Intrinsics headers are already out (the include rule), so the only SIMD is
what the compiler auto-vectorises at the frozen flags: that is fair;
hand-written SIMD is not.

### The objects

The units are linked into one relocatable object (`ld -r`) per build and
checked:

- No writable data: no non-empty `.data`, `.bss` or other writable
  allocated section (`.data.rel.ro` excepted), no thread-local data, no
  constructors or destructors (`.init_array`, `.fini_array`, `.ctors`,
  `.dtors`), no common symbols. `static const` tables are fine; a mutable
  `static` or global is not. Verify must be reentrant: the node is
  multi-threaded, and an FFI call may run on any capability.
- The only functions it may call outside itself are `memcpy`, `memset`,
  `memmove` and `memcmp` (compilers emit some of these on their own for
  struct copies and zeroing). So no allocation, no I/O, no other C library
  call.
- `mldsa44_verify` must be defined. It is then the only global symbol left
  (`objcopy --keep-global-symbol`), so nothing in `src/` can stand in for a
  function the judge's driver calls.

### The four builds

Each compiles the same `src/` with the frozen interface header and links
the judge's driver (`judge/c/runner.c`):

| Build | Compiler | Flags | Used for |
|---|---|---|---|
| `gcc` | gcc-13 | common | answers, memcheck, stack, Callgrind, wall time: the scored build |
| `clang` | clang-18 | common | answers, from a second compiler |
| `asan` | gcc-13 | `-std=c99 -pedantic -Wall -Wextra -Werror -O1 -g -fno-omit-frame-pointer -fno-stack-protector -D_FORTIFY_SOURCE=0 -fsanitize=address,undefined -fno-sanitize-recover=all` | answers under ASan and UBSan (leak detection off) |
| `ct` | gcc-13 | common, `-g -DPQV_CT` | the constant-time check |

Common flags: `-std=c99 -pedantic -Wall -Wextra -Werror -O2
-fno-stack-protector -D_FORTIFY_SOURCE=0`, and on x86_64 `-march=x86-64
-mtune=generic -fcf-protection=none` (baseline SSE2). Every warning is an
error, under both compilers. The compilers are the runner image's
(`ubuntu-24.04`): the judge records their version lines with each score.

### Stack

At most 64 KiB (65,536 bytes), measured: the driver runs every verify case
on one thread whose 1 MiB stack is painted with a pattern, and the deepest
byte that changed, measured from the calling frame, must be within the
limit. The figure includes the driver's own two frames below the verify.

### Constant time (option B)

Every input to a verify builtin is public chain data, so constant time
protects no secret here. It is required for another reason: cost. If the
cost cannot depend on the data, a candidate cannot hide a slow path that
random inputs skip and chosen inputs take, which would underprice the
builtin.

**No branch or memory index may depend on the contents of an input**
(`pk`, `msg` or `sig`, or anything computed from them), except:

1. the final accept or reject;
2. documented early rejects on conditions the specification makes part of
   the verdict: a malformed encoding, or a value out of range (for
   ML-DSA-44: a hint encoding that FIPS 204's HintBitUnpack rejects, and
   `‖z‖∞ ≥ γ1 − β`). An early reject only makes an invalid input cheaper,
   so it cannot lower the worst case the builtin is priced on;
3. loops that the scheme's specification makes data-dependent, with bounds
   the parameters fix, including writes at positions the encoding gives
   (for ML-DSA-44: the rejection sampling of ExpandA and SampleInBall,
   whose SHAKE output length depends on ρ and `c̃`, and HintBitUnpack,
   which writes `h` at the encoded positions, at most ω = 80 of them).

`msglen` is not contents: loops over the message length are fine.

Mark each exemption by passing the value the branch or index depends on to
`PQV_DECLASSIFY(ptr, len)` from `pqverify.h`, just before the branch, with
a comment saying which of (1) to (3) it is. In the scored build it does
nothing. In the `ct` build it tells Valgrind the bytes are public.

The check: the `ct` build runs every verify case under Valgrind memcheck,
with all of `pk`, `sig` and `msg` marked undefined before each call and
only the return value marked defined after it. Any other branch or memory
index on input contents is a memcheck error ("Conditional jump or move
depends on uninitialised value(s)", "Use of uninitialised value") and fails
verify. Memcheck only sees the paths the cases take.

The build lists every place the `ct` build calls it, as `file:line` of
`src/`, found in the preprocessed `ct` build, so a use through a macro of
your own is listed at the line the macro is expanded on; verify's detail
repeats the list. Declassifying
more than an exemption needs (all of ρ, say, to make ExpandA pass) is
itself an exemption, and review reads each one ("What review checks").

## Limits

- Only an account's first 10 Submission runs in any 24 hours are judged.
  Later runs are refused and still count, and cancelled runs count too.
- Each run of a build takes at most 120 s natively and 900 s under
  Valgrind; each compiler or tool step of the build at most 180 s.
- The paired wall-time guard rejects a candidate more than 8% slower than
  the reference in wall time ([SCORING.md](SCORING.md)).

## What review checks

The maintainer reads every promotion. A record that breaks any of these is
not a valid record ([THREAT_MODEL.md](THREAT_MODEL.md)):

- every `PQV_DECLASSIFY` is one of the three exemptions, documented where it
  is used, and declassifies no more than it needs;
- the final comparison covers all 32 bytes of `c̃` (one- and two-byte
  prefixes are trapped every run; longer ones cannot be);
- ExpandA and SampleInBall squeeze as long as FIPS 204 says, not a fixed
  number of blocks;
- the hint decoder keeps every check of HintBitUnpack (order, count bounds,
  zero tail);
- no undefined behaviour the sanitizers happened to miss, and nothing that
  only works on x86_64.

## Records

- A record must beat the current one by at least 1%
  (`min_improvement_bips = 100`, a placeholder until the spike settles
  it), in both of two independent runs on `main`
  ([SCORING.md](SCORING.md)).
- Every valid patch lands on `main` with you as its author, record or not.

## Conduct

- Don't copy another participant's patch from an open pull request.
- Report judge bugs privately ([SECURITY.md](../../SECURITY.md)); don't
  exploit them.
- Submissions are contributed under Apache-2.0
  ([LICENSE](../../LICENSE)). The baseline is mldsa-native's code
  (Apache-2.0 OR ISC OR MIT, [NOTICE](NOTICE)); keep its notices in files
  you change.
