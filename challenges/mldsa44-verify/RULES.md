# mldsa44-verify rules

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
  submission, and stay within 2,097,152 bytes (the patch) and 2,097,152
  bytes (the patched tree; the baseline's is 1,052,850 bytes in 81 files).
- The summary is one line of up to 120 characters. `--model` and
  `--harness` are optional; if you give them, they must be true. All three
  are published with your result.

## The interface

```c
int mldsa44_verify(const uint8_t pk[1312], const uint8_t msg[32],
                   const uint8_t sig[2420]);
int mldsa44_verify_x86_64(const uint8_t pk[1312], const uint8_t msg[32],
                          const uint8_t sig[2420]);
int mldsa44_verify_aarch64(const uint8_t pk[1312], const uint8_t msg[32],
                           const uint8_t sig[2420]);
```

Each returns 1 for a valid ML-DSA-44 signature of the 32-byte `msg`
(FIPS 204 Algorithm 3, pure mode, empty context: M′ =
`0x00 ‖ 0x00 ‖ msg`) and 0 for anything else. Each never reads outside
`pk[0..1312)`, `msg[0..32)` and `sig[0..2420)`, never writes through them,
and never fails on any input.

- `mldsa44_verify` is **required**, and is portable C: the **portable
  path**. It must be defined, with external linkage, by the portable part
  of the tree (below).
- `mldsa44_verify_x86_64` and `mldsa44_verify_aarch64` are **optional**:
  the **native path** of that architecture. Each may be defined only by the
  directory of its name, `src/x86_64/` or `src/aarch64/`, and must give
  exactly the portable path's answers. A caller uses one only on a CPU with
  its instruction set: on x86_64 AVX2, POPCNT, BMI1, BMI2 and ADX; on
  aarch64 ARMv8.0 AdvSIMD. When the tree defines no native entry for an
  architecture, the native path there is the portable one.

The messages are always 32 bytes (a transaction hash's size). Variable
length is a separate challenge, later.

## The C rules

These are the reason the result can go upstream: a Plutus builtin charges
one price on every node, and cardano-node is built for Linux x86_64, macOS
aarch64 and Windows. The build (`build.sh`, the judge's `cbuild`) checks
all of them before anything runs; one failure refuses the submission, with
the file and line.

### The two parts of the tree

- **The architecture directories**: `src/x86_64/` and `src/aarch64/`.
  Platform code lives there and nowhere else.
- **The portable part**: every other file of `src/`. It must build and
  verify on its own, on any platform: no file of it may include a file of
  either architecture directory, and its objects linked without them may
  call nothing outside the C functions listed below. The baseline's
  portable part is `src/pqverify.c` and `src/mldsa_native/`.

A build for an architecture compiles the portable units and that
architecture's directory, links them into one object, and leaves the other
directory out of the link. The other directory is still checked: see
"Cross-compiles".

### Files

- `.c`, `.h` and `.inc` files anywhere in `src/`; `.S` files (assembly
  run through the C preprocessor) only inside `src/x86_64/` and
  `src/aarch64/`; never `.s`. ASCII text, at most 512 files, no symlinks.
  A file named `LICENSE` is also allowed (a vendored library's licence);
  it is neither scanned nor includable.
- Nothing named `pqverify.h` anywhere in `src/`: `#include "pqverify.h"`
  looks in the including file's directory first, so it would stand in for
  the frozen interface header.
- **Units** (compiled on their own): the top-level `.c` files of `src/`
  (the portable units), and the top-level `.c` and `.S` files of each
  architecture directory (that architecture's units). Files in
  subdirectories are only `#include`d. There must be at least one
  top-level `.c` in `src/`. The baseline has one portable unit,
  `src/pqverify.c`, and in each architecture directory `verify.c` plus
  eleven `.S` units, one per routine.

### The preprocessor

Checked on the source of every file, `.S` included, after line splicing,
with comments removed:

- `#include <...>` only for `<stdint.h>`, `<stddef.h>` and `<string.h>`,
  and, in a file of `src/x86_64/` only, `<immintrin.h>`, in a file of
  `src/aarch64/` only, `<arm_neon.h>`.
- `#include "..."` only for a file that exists in `src/`, resolved from
  the including file's directory (no absolute path, no `..` above `src/`),
  or for `pqverify.h`. No computed include (`#include MACRO`). A file of
  the portable part may not include a file of either architecture
  directory; a file of one architecture directory may include the portable
  part's files but not the other directory's.
- Directives only: `include`, `define`, `undef`, `if`, `ifdef`, `ifndef`,
  `elif`, `else`, `endif`, `error` and the empty `#`. So no `#pragma`,
  `#line`, `#embed`, `#include_next`, `#import`, `#warning`, `#ident`,
  `#assert`, and no GNU line markers (`# 33 "file"`). In a `.S` file too: a
  line that starts with `#` must be one of these directives, so write
  comments as C comments; a `#` later in a line is the assembler's comment
  and is fine.
- No trigraphs (`??=` and the rest) and no `%:` digraph, anywhere outside
  comments and string or character literals.
- No `__has_include` or `__has_include_next`: they probe files at build
  time, inside `#if`, where the check on the preprocessed output below
  cannot see them.
- None of these names anywhere in the code, outside comments, so that every
  build compiles the same code: `PQV_CT`, `pqv_declassify`,
  `__SANITIZE_ADDRESS__`, `__SANITIZE_THREAD__`, `__has_feature`,
  `__has_extension`, `__OPTIMIZE__`, `__OPTIMIZE_SIZE__`, `__NO_INLINE__`.
  `__GNUC__`, `__clang__`, `__x86_64__`, `__aarch64__`, `__ELF__` and
  `__APPLE__` are allowed.

### Tokens

Checked again on the output of `cc -E` of each unit, under each build's
compiler and flags, counting only tokens that come from `src/` (so a macro
or token pasting cannot assemble a refused word, and the system headers'
own extensions do not count):

- No `asm`, `__asm`, `__asm__`, `_Pragma`, `#pragma`, `__declspec`,
  `__extension__`, `__thread`, `_Thread_local`, `__has_include`,
  `__has_include_next`, `__int128` or `__int128_t`. **Inline assembly is
  refused in every `.c` file, in the architecture directories too**:
  assembly goes in `.S` files.
- No identifier `pqv_measured` (in `.S` files too): it is the judge's
  measured frame, and Callgrind toggles counting on any function of that
  name.
- `__builtin_*` only from: `__builtin_expect`, `__builtin_unreachable`,
  `__builtin_memcpy`, `__builtin_memset`, `__builtin_memmove`,
  `__builtin_memcmp`, `__builtin_offsetof`, `__builtin_bswap16`,
  `__builtin_bswap32`, `__builtin_bswap64`, `__builtin_clz`,
  `__builtin_clzl`, `__builtin_clzll`, `__builtin_ctz`, `__builtin_ctzl`,
  `__builtin_ctzll`, `__builtin_popcount`, `__builtin_popcountll`.
- In the units of an architecture directory only, also what the
  intrinsics headers' macros expand to at the call site: `__builtin_ia32_*`,
  `__builtin_neon_*`, `__builtin_aarch64_*`, `__builtin_shufflevector`,
  `__builtin_convertvector`, `__builtin_constant_p` and `__extension__`.
  What they compile to is checked on the object (below).
- `__attribute__((...))` (or `__attribute`) only with these names, with or
  without surrounding underscores: `unused`, `always_inline`, `noinline`,
  `aligned`, `const`, `pure`, `warn_unused_result`, `noreturn`, `nonnull`.
  So no `target`, `vector_size`, `constructor`, `section` or
  `optimize`. Keep each attribute list on one line.

### Assembly (`.S`)

On top of the rules above, in a `.S` file, on the source and again on its
preprocessed output:

- no `.include` or `.incbin` (they read files at build time);
- none of GNU as's text macros: `.macro`, `.endm`, `.irp`, `.irpc`,
  `.altmacro`, `.purgem`, `.exitm` (they could assemble a directive's
  name below the preprocessor). Use C preprocessor macros instead.

Write position-independent code that follows the platform's C calling
convention (System V on x86_64 Linux and macOS, AAPCS64 on aarch64), and
mark the stack non-executable (the build passes `-Wa,--noexecstack`).
The baseline's `.S` files are mldsa-native's, whose layout follows blst's:
one routine per file, `MLD_ASM_NAMESPACE` for the Apple underscore,
`.type`/`.size` and `.note.GNU-stack` under `__ELF__`.

### The same code in every checked build

The tokens from `src/` in the `cc -E` output of the `gcc`, `asan` and `ct`
builds must be identical, string and character literals included, for
every host unit, `.S` included. The one difference allowed is
`PQV_DECLASSIFY`'s own expansion (`((void)(p), (void)(n))` in the scored
build, `pqv_declassify((p), (n))` in `ct`), which is compared in the
scored build's form. Anything else that would make a checked build compile
other code than the scored one (a stringified `PQV_DECLASSIFY`, a
predefined macro that differs between the builds) refuses the build,
naming the first file and line where they differ.

The `clang` build is not compared: clang's own `<stdint.h>` and predefined
macros (`__clang__`, `__GNUC__` is 4) expand differently from gcc's in
ordinary code, the baseline's included. That build checks answers from a
second compiler; it is neither scored nor used for the constant-time or
stack checks.

### Machine code

The source rules cannot see what a `.S` file assembles to, or what an
intrinsic compiles to, so every unit's object, in every build, is
disassembled (`objdump -d -z`, every executable section) and each
instruction checked against the architecture's allowlist
(`judge/ckit/src/machine.rs`). A refusal names the instruction, the unit,
the symbol and the offset.

- **x86_64**: general-purpose integer instructions, SSE to SSE4.2, AVX,
  AVX2, POPCNT, BMI1, BMI2, ADX, LZCNT and MOVBE, `ud2`, and the padding
  forms compilers emit. Refused by name: system calls and software
  interrupts (`syscall`, `int`, `int3`, ...), `cpuid`, `xgetbv` and every
  extended-state or MXCSR access, timer, counter and random-number reads
  (`rdtsc`, `rdtscp`, `rdpmc`, `rdpid`, `rdrand`, `rdseed`), segment-base
  access, `pushf`/`popf`, privileged, I/O and cache-control instructions,
  transactional memory, `emms`. Refused by operand or encoding: anything
  EVEX-encoded (all of AVX-512, its ymm and xmm forms included: `zmm`,
  `k0`-`k7`, `xmm16`-`31`, `{...}` decorations), MMX and x87, MPX and AMX
  registers, `fs:`/`gs:` operands, the `lock` prefix, and the CET and MPX
  prefixes (except `notrack` on a `jmp` or `call`, which Ubuntu's gcc emits
  for switch tables). A direct branch must land on an instruction
  boundary.
- **aarch64**: base A64 integer, load/store and branch instructions,
  scalar floating point and ARMv8.0 AdvSIMD. Refused by name: `svc`, `hvc`,
  `smc`, `mrs`/`msr` (no timer, counter or ID register reads), system,
  cache and TLB instructions, barriers and wait hints, debug traps,
  exclusive, acquire/release and LSE atomic accesses, the SHA3 (`eor3`,
  `rax1`, `xar`, `bcax`), SHA512, SHA1/SHA256, AES, SM3/SM4, CRC32,
  dot-product and RDM extensions, pointer authentication and BTI. SVE and
  SME are refused by their registers (`z0`-`31`, `p0`-`15`, `za`).
- Both: undecodable bytes (`(bad)`, `.inst`, a `.word` in a code section)
  are refused.

So the tree cannot detect the CPU, read a clock or a counter, call the
system, or use AVX-512 or the Arm SHA3 instructions (no current Plutus
builtin's C uses them; Valgrind 3.22 cannot run the SHA3 ones, and on the
arm runner they were slower). The driver, not the tree, decides whether the
native path may run.

### The objects

Every unit is compiled; the units are linked into one relocatable object
(`ld -r`) per build and checked:

- No writable data: no non-empty `.data`, `.bss` or other writable
  allocated section (`.data.rel.ro` excepted), no thread-local data, no
  constructors or destructors (`.init_array`, `.fini_array`, `.ctors`,
  `.dtors`), no common symbols. `static const` tables and `.rodata` in a
  `.S` are fine; a mutable `static` or global is not. Verify must be
  reentrant: the node is multi-threaded, and an FFI call may run on any
  capability.
- The only functions the object may call outside itself are `memcpy`,
  `memset`, `memmove` and `memcmp` (compilers emit some of these on their
  own for struct copies and zeroing), and libgcc's `__popcountdi2` and
  `__popcountsi2`, which gcc-13 calls for `__builtin_popcount` and
  `__builtin_popcountll` on x86_64 at `-march=x86-64` (no popcount
  instruction there; the driver links libgcc). So no allocation, no I/O, no
  other C library call. The portable part's objects, linked without the
  architecture directory, must pass the same check on their own.
- `mldsa44_verify` must be defined, by a portable unit. A native entry may
  be defined only by its own directory's units. Every build must agree on
  whether the native entry is defined. The entries are then the only
  global symbols left (`objcopy --keep-global-symbol`), so nothing in
  `src/` can stand in for a function the judge's driver calls.

### Cross-compiles

cardano-node is built for Linux x86_64, macOS aarch64 and Windows, so
each architecture directory's units are also compiled to objects (not
linked or run) with clang-18, `-ffreestanding` with the judge's stub
`<string.h>`, for its targets: `x86_64-linux-gnu`,
`x86_64-apple-darwin` and `x86_64-windows-gnu` for `src/x86_64/`;
`aarch64-linux-gnu` and `aarch64-apple-darwin` for `src/aarch64/`. A
directory that fails to compile for any of them refuses the build. The
directory of the architecture the judge is not running on is also
preprocessed for its Linux target and put through the token rules above,
so its rule breaches are caught on either machine. Its machine code is
checked only where it is built natively: the x86_64 judge never runs or
disassembles `src/aarch64/` (CI's unranked arm job does).

### The four builds

Each compiles the same `src/` with the frozen interface header and links
the judge's driver (`judge/c/runner.c`):

| Build | Compiler | Flags | Used for |
|---|---|---|---|
| `gcc` | gcc-13 | common | answers, the differential, memcheck, stack, Callgrind, wall time: the scored build |
| `clang` | clang-18 | common | answers, from a second compiler |
| `asan` | gcc-13 | `-std=c99 -pedantic -Wall -Wextra -Werror -O1 -g -fno-omit-frame-pointer -fno-stack-protector -fstack-clash-protection -D_FORTIFY_SOURCE=0 -fsanitize=address,undefined -fno-sanitize-recover=all` | answers under ASan and UBSan (leak detection off) |
| `ct` | gcc-13 | common, `-g -DPQV_CT` | the constant-time check |

Common flags: `-std=c99 -pedantic -Wall -Wextra -Werror -O2
-fno-stack-protector -fstack-clash-protection -D_FORTIFY_SOURCE=0`, and on
x86_64 `-march=x86-64 -mtune=generic -fcf-protection=none` (baseline SSE2).
The units of `src/x86_64/` get the same flags plus `-mavx2 -mpopcnt -mbmi
-mbmi2 -madx`; the units of `src/aarch64/` get nothing more (ARMv8.0
AdvSIMD is the aarch64 baseline). A `.S` unit goes through the same
compiler with the same flags and `-Wa,--noexecstack`. Ubuntu's gcc-13
turns stack-clash protection on by default; the flag pins it, for clang-18
too. Every warning is an error, under both compilers. The compilers are the
runner image's (`ubuntu-24.04`): the judge records their version lines with
each score.

The scored `gcc` runner is linked four times, with 0, 16, 32 and 48 bytes
of the judge's own padding code placed just before the tree's object:
`.bin/gcc`, `.bin/gcc-16`, `.bin/gcc-32`, `.bin/gcc-48`. The code is the
same; only where it falls against 64-byte boundaries differs, and the
score averages over the four ([SCORING.md](SCORING.md)).

### Both paths are judged

Verify runs every check on the portable path, and on the native path when
the tree defines the native entry for the machine it runs on: the answers
in every build, memcheck, the constant-time check and the stack limit. The
differential set (10,031 cases) runs on both paths of the `gcc` build,
whose answers must be identical and right. Bench ranks the native path and
times the portable path as a guard: more than 8% slower than the
reference's portable path rejects the submission ([SCORING.md](SCORING.md)).
On aarch64 the same is checked by CI's arm job on the baseline; submissions
are judged on x86_64 only.

The driver checks the CPU before it runs the native path: on x86_64 it
needs AVX2 (with the operating system saving the YMM state), POPCNT, BMI1,
BMI2 and ADX, by `cpuid` and `xgetbv`; a CPU without them is the judge's
failure (infrastructure, retried), never yours. Under Valgrind the ADX
check is skipped: Valgrind 3.22's synthetic CPUID does not advertise ADX,
though it executes ADCX and ADOX, so requiring it there would turn every
memcheck, constant-time and Callgrind run of the native path into an
infrastructure failure. Nothing is checked on aarch64.

### Stack

At most 64 KiB (65,536 bytes), on the scored (`gcc`) build, on each path,
measured and enforced. The driver runs every verify case on one thread
whose 1 MiB stack is painted with a pattern; the deepest byte that changed,
measured from the calling frame, is the figure reported, and must be within
the limit. The figure includes the driver's own two frames below the
verify. Every page of that stack lying wholly more than 65,536 bytes below
the calling frame is also made inaccessible while the cases run, so a frame
that reaches past the limit without writing there (a large array touched
only at its top, whose stack-clash probes leave the pattern unchanged)
faults, and verify fails with "stack over 65536 bytes". The guard is exact
to the page (4 KiB) on x86_64, where the compiler's probes touch every
page; on aarch64 gcc probes only every 64 KiB, so there a frame can pass up
to 64 KiB beyond the limit untouched. Assembly has no probes of its own:
any access below the limit faults. The baseline uses about 29 KB on either
path.

### Constant time (option B)

Every input to a verify builtin is public chain data, so constant time
protects no secret here. It is required for another reason: cost. If the
cost cannot depend on the data, a candidate cannot hide a slow path that
random inputs skip and chosen inputs take, which would underprice the
builtin. It applies to every entry point, assembly included.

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

Mark each exemption by passing the value the branch or index depends on to
`PQV_DECLASSIFY(ptr, len)` from `pqverify.h`, just before the branch, with
a comment saying which of (1) to (3) it is. In the scored build it does
nothing. In the `ct` build it tells Valgrind the bytes are public. Call it
from C: an assembly routine that needs an exemption returns to C code that
declassifies.

The check: the `ct` build runs every verify case under Valgrind memcheck,
on each path, with all of `pk`, `sig` and `msg` marked undefined before
each call and only the return value marked defined after it. Any other
branch or memory index on input contents is a memcheck error ("Conditional
jump or move depends on uninitialised value(s)", "Use of uninitialised
value") and fails verify. Memcheck follows the data through assembly and
vector instructions as through C: in the baseline, removing any one
declassify site makes the check fail inside the native rejection sampler.
Memcheck only sees the paths the cases take.

The build lists every place the `ct` build calls it, as `file:line` of
`src/` (`..` collapsed), found in the preprocessed `ct` build, so a use
through a macro of your own is listed at the line the macro is expanded
on; verify's detail repeats the list. The baseline's five sites,
`mldsa_native/src/packing.c:150` and `mldsa_native/src/sign.c:1308, 1338,
1344, 1395`, serve both paths. Declassifying more than an exemption needs
(all of ρ, say, to make ExpandA pass) is itself an exemption, and review
reads each one ("What review checks").

## Limits

- Only an account's first 10 Submission runs in any 24 hours are judged.
  Later runs are refused and still count, and cancelled runs count too.
- Each run of a build takes at most 120 s natively and 900 s under
  Valgrind; each compiler or tool step of the build at most 180 s.
- The portable-path guard rejects a candidate whose portable path is more
  than 8% slower than the reference's portable path in wall time, that is
  `portable_speedup` under 1 / 1.08 (about 0.926)
  ([SCORING.md](SCORING.md)).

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
- the assembly: no data-dependent branch or index the cases happened to
  miss, no computed jump into the middle of an instruction (the machine
  check reads the code linearly), the calling convention kept on every
  target the cross-compiles build for;
- no undefined behaviour the sanitizers happened to miss, and nothing in
  the portable part that only works on x86_64.

## Records

- A record must beat the current one by at least 1%
  (`min_improvement_bips = 100`) in wall time on the native path, in both
  of two independent runs on `main`, each timing your build against the
  record's on the same machine ([SCORING.md](SCORING.md)).
- Every valid patch lands on `main` with you as its author, record or not.

## Conduct

- Don't copy another participant's patch from an open pull request.
- Report judge bugs privately ([SECURITY.md](../../SECURITY.md)); don't
  exploit them.
- Submissions are contributed under Apache-2.0
  ([LICENSE](../../LICENSE)). The baseline is mldsa-native's code
  (Apache-2.0 OR ISC OR MIT, [NOTICE](NOTICE)); keep its notices in files
  you change.
