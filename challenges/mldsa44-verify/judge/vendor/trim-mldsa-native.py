#!/usr/bin/env python3
"""Make baseline/src/ from an mldsa-native v2.1.0 checkout (provenance record).

    python3 -I judge/vendor/trim-mldsa-native.py <mldsa-native checkout> <out: baseline/src>

Copies mldsa/src/ (no native/ backends, no debug.c, no ct.c) to
<out>/mldsa_native/src/ and applies the edits below, each of which must match
exactly once: the kit's C policy (RULES.md) refuses inline asm, pragmas,
computed includes, __declspec, headers other than <stdint.h> <stddef.h>
<string.h>, and mutable globals. Behaviour of verify is unchanged: every edit
removes a platform branch, a test hook or a compiler barrier.
"""
import pathlib
import shutil
import sys

src, out = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
dst = out / "mldsa_native" / "src"
if dst.exists():
    sys.exit(f"{dst} exists")
skip = {"debug.c", "ct.c"}
for f in sorted((src / "mldsa" / "src").rglob("*")):
    rel = f.relative_to(src / "mldsa" / "src")
    if f.is_dir() or "native" in rel.parts or rel.name in skip:
        continue
    (dst / rel).parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(f, dst / rel)
shutil.copyfile(src / "LICENSE", out / "mldsa_native" / "LICENSE")


def edit(name, old, new):
    p = dst / name
    t = p.read_text()
    n = t.count(old)
    if n != 1:
        sys.exit(f"{name}: expected one match, found {n}: {old[:60]!r}")
    p.write_text(t.replace(old, new))


def cut(name, start, end, new):
    """Replace the whole line `start` through the next whole line `end`."""
    p = dst / name
    lines = p.read_text().split("\n")
    i = [k for k, l in enumerate(lines) if l.rstrip() == start]
    if len(i) != 1:
        sys.exit(f"{name}: start {start!r} matched {len(i)} times")
    j = [k for k, l in enumerate(lines) if k > i[0] and l.rstrip() == end]
    if not j:
        sys.exit(f"{name}: no end {end!r}")
    lines[i[0] : j[0] + 1] = new.split("\n")
    p.write_text("\n".join(lines))


PQV = "/* pqverify: trimmed for the C verify kit (judge/vendor/trim-mldsa-native.py). */"

# common.h: a literal config include; the kit's PQV_DECLASSIFY for the
# constant-time check instead of <valgrind/memcheck.h>; no native backends;
# literal FIPS 202 headers.
edit("common.h", "#if defined(MLD_CONFIG_FILE)\n#include MLD_CONFIG_FILE\n#else\n"
     "#include \"mldsa_native_config.h\"\n#endif", PQV + "\n#include \"mldsa_native_config.h\"")
cut("common.h", "#if defined(MLD_CONFIG_CT_TESTING_ENABLED) && !defined(__ASSEMBLER__)",
    "#endif /* !(MLD_CONFIG_CT_TESTING_ENABLED && !__ASSEMBLER__) */",
    PQV + "\n#include \"pqverify.h\"\n#define MLD_CT_TESTING_SECRET(ptr, len) \\\n  do                                    \\\n"
    "  {                                     \\\n  } while (0)\n"
    "#define MLD_CT_TESTING_DECLASSIFY(ptr, len) PQV_DECLASSIFY((ptr), (len))")
cut("common.h", "#if defined(MLD_CONFIG_USE_NATIVE_BACKEND_ARITH)",
    "#endif /* MLD_CONFIG_USE_NATIVE_BACKEND_FIPS202 */",
    PQV + "\n#if defined(MLD_CONFIG_USE_NATIVE_BACKEND_ARITH) || \\\n"
    "    defined(MLD_CONFIG_USE_NATIVE_BACKEND_FIPS202)\n#error \"portable C only\"\n#endif")
edit("symmetric.h", "#include MLD_FIPS202_HEADER_FILE\n#if !defined(MLD_CONFIG_SERIAL_FIPS202_ONLY)\n"
     "#include MLD_FIPS202X4_HEADER_FILE\n#endif",
     "#include \"fips202/fips202.h\"\n#if !defined(MLD_CONFIG_SERIAL_FIPS202_ONLY)\n"
     "#include \"fips202/fips202x4.h\"\n#endif")

# sys.h: no MSVC branches (__forceinline, __declspec), no CET header, no sysv_abi.
edit("sys.h", "#if defined(_MSC_VER)\n#define MLD_INLINE __inline\n#elif defined(inline)",
     "#if defined(inline)")
edit("sys.h", "#if defined(_MSC_VER)\n#define MLD_ALWAYS_INLINE __forceinline\n#elif (defined(__GNUC__)",
     "#if (defined(__GNUC__)")
edit("sys.h", "#if defined(_MSC_VER)\n#define MLD_NOINLINE __declspec(noinline)\n#elif defined(__GNUC__)",
     "#if defined(__GNUC__)")
edit("sys.h", "#elif defined(_MSC_VER)\n#define MLD_ALIGN __declspec(align(MLD_DEFAULT_ALIGN))\n", "")
edit("sys.h", "#if defined(__CET__)\n#include <cet.h>\n#define MLD_CET_ENDBR _CET_ENDBR\n#else\n"
     "#define MLD_CET_ENDBR\n#endif", "#define MLD_CET_ENDBR")
edit("sys.h", "#define MLD_SYSV_ABI __attribute__((sysv_abi))\n#else\n", "")
edit("sys.h", "#if defined(MLD_SYS_WINDOWS) && defined(MLD_SYSV_ABI_SUPPORTED)\n#define MLD_SYSV_ABI\n#endif",
     "#define MLD_SYSV_ABI")

# ct.h: value barriers as plain identities (no inline asm, no volatile global;
# every input to verify is public), no CBMC pragmas, zeroize without asm.
cut("ct.h", "#if defined(MLD_HAVE_INLINE_ASM) && !defined(MLD_CONFIG_NO_ASM_VALUE_BARRIER)",
    "#endif /* MLD_USE_ASM_VALUE_BARRIER */",
    PQV + "\n/* Value barriers are identities: verify handles public data only. */\n"
    "MLD_MUST_CHECK_RETURN_VALUE\nstatic MLD_INLINE int64_t mld_value_barrier_i64(int64_t b)\n"
    "__contract__(ensures(return_value == b)) { return b; }\n\n"
    "MLD_MUST_CHECK_RETURN_VALUE\nstatic MLD_INLINE uint32_t mld_value_barrier_u32(uint32_t b)\n"
    "__contract__(ensures(return_value == b)) { return b; }\n\n"
    "MLD_MUST_CHECK_RETURN_VALUE\nstatic MLD_INLINE uint8_t mld_value_barrier_u8(uint8_t b)\n"
    "__contract__(ensures(return_value == b)) { return b; }")
edit("ct.h", "#ifdef CBMC\n#pragma CPROVER check push\n#pragma CPROVER check disable \"conversion\"\n#endif\n", "")
edit("ct.h", "#ifdef CBMC\n#pragma CPROVER check pop\n#endif\n", "")
cut("ct.h", "#if !defined(MLD_CONFIG_CUSTOM_ZEROIZE)", "#endif /* !MLD_CONFIG_CUSTOM_ZEROIZE */",
    "#if !defined(MLD_CONFIG_CUSTOM_ZEROIZE)\n" + PQV + "\n"
    "static MLD_INLINE void mld_zeroize(void *ptr, size_t len)\n__contract__(\n"
    "  requires(len <= UINT32_MAX)\n  requires(memory_no_alias(ptr, len))\n"
    "  assigns(memory_slice(ptr, len))\n  ensures(array_zeroized_u8((uint8_t *)ptr, len)))\n"
    "{\n  mld_memset(ptr, 0, len);\n}\n#endif /* !MLD_CONFIG_CUSTOM_ZEROIZE */")

# sign.h: the API consistency check includes the public header, which is not
# vendored (the kit refuses an include of a file outside src/, even unused).
cut("sign.h", "#if defined(MLD_CHECK_APIS)", "#endif /* MLD_CHECK_APIS */", PQV)

# Constant time, RULES.md option B: the verify path declassifies (through
# MLD_CT_TESTING_DECLASSIFY, i.e. PQV_DECLASSIFY) only where a branch, loop
# bound or index on input contents is one of the rule's exemptions. Upstream
# already declassifies the final c~ comparison (exemption 1).
edit("sign.c", "  if (mld_polyvecl_chknorm(z, MLDSA_GAMMA1 - MLDSA_BETA))\n  {",
     "  /* " + PQV[3:-3].strip() + "\n"
     "   * Exemption (2), an early reject: z out of range, ||z||_inf >= gamma1 -\n"
     "   * beta (FIPS 204 Alg. 8 line 13, a conjunct of the verdict). Only the\n"
     "   * one-bit result of the constant-time norm check is declassified. */\n"
     "  z_invalid = mld_polyvecl_chknorm(z, MLDSA_GAMMA1 - MLDSA_BETA);\n"
     "  MLD_CT_TESTING_DECLASSIFY(&z_invalid, sizeof(z_invalid));\n"
     "  if (z_invalid)\n  {")
edit("sign.c", "  int ret, cmp;\n  unsigned int i;\n\n  MLD_ALLOC(buf,",
     "  int ret, cmp;\n  unsigned int i;\n  uint32_t z_invalid;\n\n  MLD_ALLOC(buf,")
edit("sign.c", "  mld_polyvecl_ntt(z);\n  mld_polyvec_matrix_expand(mat, pk);\n  mld_poly_challenge(cp, c);\n",
     "  mld_polyvecl_ntt(z);\n"
     "  /* " + PQV[3:-3].strip() + "\n"
     "   * Exemption (3), spec-mandated data-dependent loops: ExpandA (FIPS 204\n"
     "   * Alg. 32, RejNTTPoly) samples A by rejection from SHAKE128(rho), so how\n"
     "   * many bytes it squeezes depends on rho = pk[0..32). */\n"
     "  MLD_CT_TESTING_DECLASSIFY(pk, MLDSA_SEEDBYTES);\n"
     "  mld_polyvec_matrix_expand(mat, pk);\n"
     "  /* " + PQV[3:-3].strip() + "\n"
     "   * Exemption (3): SampleInBall (FIPS 204 Alg. 29) rejection-samples the\n"
     "   * positions of c from SHAKE256(c~), and writes c at those positions, so\n"
     "   * its loop bound and indices depend on c~ = sig[0..32). */\n"
     "  MLD_CT_TESTING_DECLASSIFY(c, MLDSA_CTILDEBYTES);\n"
     "  mld_poly_challenge(cp, c);\n")
edit("packing.c", "  const uint8_t *packed_hints = sig + MLDSA_SIG_H_OFFSET;\n",
     "  /* " + PQV[3:-3].strip() + "\n"
     "   * The hint encoding h = sig[2336..2420) is declassified. Exemption (2),\n"
     "   * early rejects on a malformed encoding: counts that decrease or exceed\n"
     "   * omega, indices not strictly increasing, non-zero padding (FIPS 204\n"
     "   * Alg. 21, HintBitUnpack). Exemption (3): HintBitUnpack loops over the\n"
     "   * encoded counts and sets h at the encoded positions. */\n"
     "  MLD_CT_TESTING_DECLASSIFY(sig + MLDSA_SIG_H_OFFSET, MLDSA_OMEGA + MLDSA_K);\n"
     "  const uint8_t *packed_hints = sig + MLDSA_SIG_H_OFFSET;\n")

# rounding.h: UseHint (FIPS 204 Alg. 40) branched on a0 > 0 and on a1, the
# decomposition of w'_approx = A z - c t1 2^d: values computed from the
# inputs that no exemption covers (upstream's constant-time tests do not run
# verify). Made branch-free with upstream's own ct.h selectors; the same
# function. The branch on the hint bit stays: h is declassified (packing.c).
edit("rounding.h", """#if MLD_CONFIG_PARAMETER_SET == 44
  if (a0 > 0)
  {
    return (a1 == 43) ? 0 : a1 + 1;
  }
  else
  {
    return (a1 == 0) ? 43 : a1 - 1;
  }
#else""", """#if MLD_CONFIG_PARAMETER_SET == 44
  /* """ + PQV[3:-3].strip() + """
   * Branch-free: a0 and a1 depend on the inputs (RULES.md option B).
   *   a0 > 0:  a1 == 43 ? 0 : a1 + 1;   else:  a1 == 0 ? 43 : a1 - 1. */
  {
    const uint32_t a0_pos = mld_ct_cmask_neg_i32(-a0);
    const int32_t up = mld_ct_sel_int32(
        a1 + 1, 0, mld_ct_cmask_nonzero_u32((uint32_t)(a1 ^ 43)));
    const int32_t down =
        mld_ct_sel_int32(a1 - 1, 43, mld_ct_cmask_nonzero_u32((uint32_t)a1));
    return mld_ct_sel_int32(up, down, a0_pos);
  }
#else""")

# The kit accepts ASCII sources only: transliterate the few non-ASCII
# characters of mldsa-native's comments.
ASCII = {"é": "e", "±": "+-", "≈": "~="}
for f in sorted(dst.rglob("*")):
    if f.is_file() and f.suffix in (".c", ".h", ".inc"):
        t = f.read_text()
        u = "".join(ASCII.get(c, c) for c in t)
        if not u.isascii():
            sys.exit(f"{f}: a non-ASCII character the trim does not map")
        if u != t:
            f.write_text(u)

(dst / "mldsa_native_config.h").write_text("""\
/*
 * pqverify: mldsa-native's configuration for the C verify kit.
 * ML-DSA-44, verify only, portable C, one compilation unit (pqverify.c).
 * SPDX-License-Identifier: Apache-2.0 OR ISC OR MIT
 */
#ifndef MLD_CONFIG_H
#define MLD_CONFIG_H

#define MLD_CONFIG_PARAMETER_SET 44
#define MLD_CONFIG_NAMESPACE_PREFIX pqv_mldsa
#define MLD_CONFIG_INTERNAL_API_QUALIFIER static
#define MLD_CONFIG_NO_KEYPAIR_API
#define MLD_CONFIG_NO_SIGN_API
#define MLD_CONFIG_NO_RANDOMIZED_API
#define MLD_CONFIG_NO_ASM
#define MLD_CONFIG_NO_ASM_VALUE_BARRIER

#endif /* !MLD_CONFIG_H */
""")
