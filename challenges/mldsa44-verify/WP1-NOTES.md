# WP1 notes (baseline with native backends) — for the integrator; delete after integration

## What changed

- `judge/c/include/pqverify.h` (= `baseline/include/`, `reference/include/`, byte-identical):
  `mldsa44_verify(pk[1312], msg[32], sig[2420])`, plus optional `mldsa44_verify_x86_64` and
  `mldsa44_verify_aarch64` with the same signature. `PQV_DECLASSIFY` unchanged.
- `judge/vendor/trim-mldsa-native.py <mldsa-native v2.1.0 checkout> <out>` now writes the whole
  `src/` (pqverify.c too). `<out>` must not exist. Two runs give byte-identical trees, equal to `baseline/src` (checked; sha256 of
  `find . -type f | LC_ALL=C sort | xargs shasum -a 256` is c8cddd63...6013). `reference/` is a byte copy of `baseline/`.

## Layout (81 files, 1,052,850 bytes)

```
src/pqverify.c              portable unit: mldsa44_verify (mld_sign_verify(sig, msg, 32, ...))
src/mldsa_native/           shared C (today's portable trim) + native/api.h, fips202/native/api.h
src/x86_64/verify.c         C unit: mldsa44_verify_x86_64 (includes ../mldsa_native/src/*.c)
src/x86_64/backend.h        defines PQV_NATIVE_X86_64, includes common.h, then the backend headers
src/x86_64/*.S              11 units: one per AVX2 routine verify calls (upstream text, include changed)
src/x86_64/native/, fips202/  the backend's C side (meta.h, decls, constant tables)
src/aarch64/...             the same for aarch64: 11 .S units
```

Portable part 36 files / 493 KB; x86_64 22 files / 377 KB (.S 326 KB); aarch64 23 files / 182 KB.

## Design

- **Shared C, not copies.** Each arch `verify.c` includes the same `mldsa_native/src/*.c` as
  `pqverify.c`, so the declassify sites are literally the same lines. Config is one file:
  `mldsa_native_config.h` picks the namespace prefix from `PQV_NATIVE_X86_64` / `PQV_NATIVE_AARCH64`
  (defined by `backend.h` before `common.h`): `pqv_mldsa_`, `pqv_mldsa_x86_64_`, `pqv_mldsa_aarch64_`.
  The three units link into one `ld -r` object (checked).
- **Backend wiring outside common.h.** Upstream includes the backend via a computed include in
  `common.h`; the trim keeps that block an `#error` and the arch `backend.h` includes
  `native/meta.h` and `fips202/auto.h` literally after `common.h`. Arch dirs are self-contained:
  no portable file includes an arch file. Only the two arch-independent `api.h` live in the shared tree.
- **Each .S is a top-level unit** (no aggregator, no .S in subdirectories). Each includes
  `backend.h` instead of `../../../common.h`. Upstream's `MLD_ASM_NAMESPACE` (Apple underscore),
  `.type/.size` and `.note.GNU-stack` under `__ELF__` survive untouched.
- `backend.h` `#error`s unless built for x86_64 with `-mavx2` (resp. AArch64 Neon), so a
  cross-assembly without the ISA flags fails loudly instead of producing an empty object.
- **Dropped:** rej_uniform_eta2/eta4 (and their `MLD_USE_NATIVE_*` and the keygen wrappers in
  meta.h, which held upstream's only native declassify calls), decompose_32/88, use_hint_32,
  polyz_unpack_19, pointwise_acc l5/l7, AVX-512 Keccak, all aarch64 v84a/SHA3 Keccak (auto.h always
  picks x1_scalar + x4_v8a_scalar, whatever `__ARM_FEATURE_SHA3`/`__APPLE__` say). All 11 kept
  routines per arch are called by verify (nm -u of verify.c = exactly the 11).
- **New shared edits (portable behaviour unchanged):** `common.h` includes `pqverify.h` only when
  `!__ASSEMBLER__`; `poly.c` native chknorm path no longer declassifies "did the backend fall
  back" (would have been a 6th ct site, not one of the exemptions): the 0/1 result is used directly,
  a fallback would read as out of range (fail closed); `sys.h` keeps upstream's
  `MLD_SYSV_ABI = __attribute__((sysv_abi))` on Windows only (see open issues).

## Verification 

4,720 cases with 32-byte messages (`cases verify 1..40` + `cases workload 7..11`, filtered; 2,440
valid; classes ctilde, edge, foreign, hint, mutation, norm, salted, trap, workload).

Own test main (`pk||sig||msg`, both entry points per case, compares to `expect`):

| | aarch64 (pqv-dev) | x86_64 (linux/amd64 ubuntu:24.04, Rosetta, AVX2+BMI1/2+POPCNT, no ADX) |
|---|---|---|
| gcc-13 / clang-18 / asan builds | 0 wrong, 0 portable/native differences | same |
| memcheck (gcc) | 0 errors | 0 errors |
| ct (inputs undefined, both paths) | 0 errors | 0 errors |
| ct sites (preprocessed ct build) | packing.c:150, sign.c:1308, 1338, 1344, 1395 for both units | same |
| same code gcc = asan = ct | portable and native units | same |
| policy source pass | portable part OK; whole tree: only the 22 `.S` refused by extension | (scanned on arm) |
| policy preprocessed pass | 0 problems, all 4 builds, both units | 0 problems |
| object | undefined: memcpy, memset; .data/.bss 0; no common; no ctors; no cpuid/mrs/svc | undefined: memcpy |

Sensitivity: removing any one of the declassify sites (rho, c~, hints, z) makes the ct run fail
(errors inside the native rej_uniform for rho), so memcheck sees through the assembly.
Extra: Apple clang 21 on an M2 built both units for arm64-apple-macos and x86_64-apple-macos,
`ld -r` + test main ran natively (arm64) and under Rosetta (x86_64): 0 wrong, 0 differences. On
Darwin the object also needs `___chkstk_darwin` and `_bzero` (Apple clang emits them).

Cross-assembly (clang-18, `-c`, object only; x86 with `-mavx2 -mpopcnt -mbmi -mbmi2 -madx`): all 11
.S assemble for x86_64-linux-gnu, x86_64-apple-darwin (`_pqv_...` symbols), x86_64-windows-gnu
and x86_64-w64-windows-gnu (COFF), aarch64-linux-gnu, aarch64-apple-darwin; each object has
exactly one global, non-empty .text. gcc-13 assembles them natively on both arches.
x86_64-windows-gnu also compiles `x86_64/verify.c` (freestanding stubs) with sysv_abi active.

## Mnemonics seen (allowlist seed)

- aarch64 .S: abs add and b b.cc b.cs b.eq b.hi b.le b.ne bic cbnz cbz cmge cmgt cmhi cmle cmp cnt dup
  eor fmov ld1 ld1r ldp ldr ldrb ldur mla mls mov movi movk mul orr ret ror shl smlal smlal2 smlsl
  smlsl2 smull smull2 sqdmulh sqrdmulh sri srshr st1 stp str stur sub subs tbl trn1 trn2 uaddlv ubfx
  umaxv umin ushl ushr uzp1 uzp2
- aarch64 native union (.S + verify.c gcc/clang/ct) adds: adds adr adrp asr bfi bl br ccmp cmn csel
  cset ext ld4 ldrh ldurb lsl lsr madd neg nop shrn shrn2 sshr st3 st4 strb strh tbnz tst ubfiz
  umaddl umov uxtl
- x86_64 .S: add and cmp ja jae jb jmp jne mov movabs movzbl movzwl or popcnt ret setne shl sub
  vextracti128 vinserti128 vmovd vmovdqa vmovdqu vmovhpd vmovmskps vmovq vmovshdup vmovsldup vpabsd
  vpaddd vpaddq vpand vpandn vpblendd vpblendvb vpbroadcastd vpbroadcastq vpcmpgtd vperm2i128 vpermd
  vpermq vpinsrq vpmovzxbd vpmuldq vpmulhrsw vpmulhuw vpor vpshufb vpslld vpsllq vpsrld vpsrlq
  vpsrlvd vpsubd vpsubq vptest vpunpckhqdq vpunpcklqdq vpxor vzeroupper xor
- x86_64 native union adds (C under -mavx2 -mbmi -mbmi2): addb addl addq andn call cmovae cmove cmpb
  cmpl cs data16 dec inc jbe je lea movb movl movq movslq movw neg nop nopl nopw orq pop push rep
  rorx sar setb setbe sete shlx shr test testb vbroadcastss vmovaps vmovups vpackusdw vpackuswb
  vpaddb vpbroadcastb vpbroadcastw vpextrb vpextrw vpinsrb vpinsrd vpmulld vpshufd vpsrad vpsraw
  vpsrldq vpsrlw vpunpckhdq vpunpckldq vxorps xchg xorb (`cs`, `data16`, `xchg`, `rep` are
  padding/prefix artefacts of nops)

## Open issues for the integrator

1. **Tree size 1,052,850 bytes > `max_tree_bytes = 1048576`** (challenge.toml, WP4). Raise it (say
   2 MiB). The x86 NTT/INTT .S are 116 + 129 KB; their trailing `# ymm...` comments are ~80 KB of
   the 326 KB x86 .S if anyone wants to strip them instead.
2. **ct site paths of arch units are unnormalised**: `x86_64/../mldsa_native/src/sign.c:1308`.
   WP2 should normalise (`..`) before listing/comparing sites.
3. `.S` files pass today's C source pass (directives, includes, ASCII, trigraphs) apart from the
   extension: WP2 can reuse `scan_source` on them. x86 .S use mid-line `#` comments (fine for GNU as
   and clang on all three object formats).
4. **Windows x86_64**: the assembly is SysV; `sys.h` keeps upstream's Windows-only
   `__attribute__((sysv_abi))` on the asm declarations. Invisible to every Linux build (so today's
   attribute allowlist passes), but a policy run for Windows would refuse `sysv_abi`: allow it in
   `src/x86_64/` if that ever matters. Without it a Windows build would call the asm with the wrong ABI.
5. The `-mbmi -mbmi2` flags make gcc/clang emit `andn`, `rorx`, `shlx` in the native C unit; ADX
   is not used by anything (the Rosetta container has no ADX and everything ran).
6. NOTICE facts (WP4): the tree now also carries mldsa-native's x86_64 AVX2 backend (several .S
   "derived from the public domain AVX2 Dilithium implementation", per their headers) and aarch64
   backend, same licence Apache-2.0 OR ISC OR MIT, same commit
   c9999d77599a9f0f0281ad745ad59a83f177b22c. Copyright lines beyond "The mldsa-native / mlkem-native
   project authors", all in aarch64 .S: Arm Limited (2021-2022, 2022), Hanno Becker (2022),
   Matthias Kannwischer (2022), Amin Abdulrahman and Matthias Kannwischer (2023). File headers kept
   verbatim.
7. RULES.md, challenge.toml's comment "baseline/src is 458,915 bytes in 34 files", runner.c and
   cases still describe the variable-length interface (WP2/3/4).
