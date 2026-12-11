#!/usr/bin/env python3
"""Make baseline/src/ from an mldsa-native v2.1.0 checkout (provenance record).

    python3 -I judge/vendor/trim-mldsa-native.py <mldsa-native checkout> <out: baseline/src>

mldsa-native v2.1.0 is commit c9999d77599a9f0f0281ad745ad59a83f177b22c of
https://github.com/pq-code-package/mldsa-native. <out> must not exist; the
script writes the whole tree, and two runs give byte-identical trees.

The tree it writes (RULES.md, "the source tree"):

  pqverify.c          the portable unit: mldsa44_verify
  mldsa_native/       mldsa/src/ without debug.c, ct.c and the native backends,
                      edited as below; shared by all three units. It also
                      holds the two architecture-independent backend interface
                      headers, native/api.h and fips202/native/api.h.
  x86_64/             mldsa44_verify_x86_64: verify.c (the C unit), backend.h,
                      one .S unit per AVX2 routine verify calls, and the C side
                      of the AVX2 backend under native/ and fips202/
  aarch64/            mldsa44_verify_aarch64: the same for the AArch64 backend
                      (Neon arithmetic; scalar x1 and the v8a scalar/Neon
                      hybrid x4 Keccak, never the SHA3-extension code)

The portable part (everything outside x86_64/ and aarch64/) passes the kit's C
policy: no inline asm, pragmas, computed includes, __declspec, headers other
than <stdint.h> <stddef.h> <string.h>, or mutable globals. Every edit below
must match exactly once; each removes a platform branch, a test hook, a
compiler barrier or code verify never runs, or adds a declassify site, and
leaves verify's behaviour unchanged. The architecture directories obey the
same rules for their .c and .h files (they need no intrinsics header: the C
side only declares and calls the assembly); their .S files are upstream's,
with only the include line changed.

One configuration file serves all three units: mldsa_native_config.h picks
the namespace prefix from PQV_NATIVE_X86_64 / PQV_NATIVE_AARCH64, which an
architecture directory's backend.h defines before it includes common.h, so
the portable and native symbols link side by side in one object.
"""
import pathlib
import posixpath
import shutil
import sys

src, out = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
up = src / "mldsa" / "src"
dst = out / "mldsa_native" / "src"
if out.exists():
    sys.exit(f"{out} exists")

PQV = "/* pqverify: trimmed for the C verify kit (judge/vendor/trim-mldsa-native.py). */"
PQV_LINE = PQV[3:-3].strip()

# ---------------------------------------------------------------------------
# The portable part: mldsa_native/src/
# ---------------------------------------------------------------------------

skip = {"debug.c", "ct.c"}
SHARED_NATIVE = {"native/api.h", "fips202/native/api.h"}
for f in sorted(up.rglob("*")):
    rel = f.relative_to(up)
    if f.is_dir() or rel.name in skip:
        continue
    if "native" in rel.parts and rel.as_posix() not in SHARED_NATIVE:
        continue
    (dst / rel).parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(f, dst / rel)
shutil.copyfile(src / "LICENSE", out / "mldsa_native" / "LICENSE")


def edit(name, old, new, root=None):
    p = (root or dst) / name
    t = p.read_text()
    n = t.count(old)
    if n != 1:
        sys.exit(f"{name}: expected one match, found {n}: {old[:60]!r}")
    p.write_text(t.replace(old, new))


def cut(name, start, end, new, root=None):
    """Replace the whole line `start` through the next whole line `end`."""
    p = (root or dst) / name
    lines = p.read_text().split("\n")
    i = [k for k, l in enumerate(lines) if l.rstrip() == start]
    if len(i) != 1:
        sys.exit(f"{name}: start {start!r} matched {len(i)} times")
    j = [k for k, l in enumerate(lines) if k > i[0] and l.rstrip() == end]
    if not j:
        sys.exit(f"{name}: no end {end!r}")
    lines[i[0] : j[0] + 1] = new.split("\n")
    p.write_text("\n".join(lines))


# common.h: a literal config include; the kit's PQV_DECLASSIFY for the
# constant-time check instead of <valgrind/memcheck.h> (C only: the .S units
# include common.h too); the native backends are not configured through
# common.h (a computed include): an architecture directory's backend.h
# includes its own backend after common.h; literal FIPS 202 headers.
edit("common.h", "#if defined(MLD_CONFIG_FILE)\n#include MLD_CONFIG_FILE\n#else\n"
     "#include \"mldsa_native_config.h\"\n#endif", PQV + "\n#include \"mldsa_native_config.h\"")
cut("common.h", "#if defined(MLD_CONFIG_CT_TESTING_ENABLED) && !defined(__ASSEMBLER__)",
    "#endif /* !(MLD_CONFIG_CT_TESTING_ENABLED && !__ASSEMBLER__) */",
    PQV + "\n#if !defined(__ASSEMBLER__)\n#include \"pqverify.h\"\n#endif\n"
    "#define MLD_CT_TESTING_SECRET(ptr, len) \\\n  do                                    \\\n"
    "  {                                     \\\n  } while (0)\n"
    "#define MLD_CT_TESTING_DECLASSIFY(ptr, len) PQV_DECLASSIFY((ptr), (len))")
cut("common.h", "#if defined(MLD_CONFIG_USE_NATIVE_BACKEND_ARITH)",
    "#endif /* MLD_CONFIG_USE_NATIVE_BACKEND_FIPS202 */",
    PQV + "\n/* The native backends are included by src/x86_64/backend.h and\n"
    " * src/aarch64/backend.h, after this file, not configured here. */\n"
    "#if defined(MLD_CONFIG_USE_NATIVE_BACKEND_ARITH) || \\\n"
    "    defined(MLD_CONFIG_USE_NATIVE_BACKEND_FIPS202)\n"
    "#error \"native backends come from src/<arch>/backend.h\"\n#endif")
edit("symmetric.h", "#include MLD_FIPS202_HEADER_FILE\n#if !defined(MLD_CONFIG_SERIAL_FIPS202_ONLY)\n"
     "#include MLD_FIPS202X4_HEADER_FILE\n#endif",
     "#include \"fips202/fips202.h\"\n#if !defined(MLD_CONFIG_SERIAL_FIPS202_ONLY)\n"
     "#include \"fips202/fips202x4.h\"\n#endif")

# sys.h: no MSVC branches (__forceinline, __declspec), no CET header. The
# sysv_abi attribute on the x86_64 assembly's declarations stays: it is only
# defined on Windows (the assembly follows the SysV calling convention, and
# Windows x64 C code calls with the Microsoft one), so no Linux build of the
# kit sees it, and only the x86_64 directory's declarations use it.
edit("sys.h", "#if defined(_MSC_VER)\n#define MLD_INLINE __inline\n#elif defined(inline)",
     "#if defined(inline)")
edit("sys.h", "#if defined(_MSC_VER)\n#define MLD_ALWAYS_INLINE __forceinline\n#elif (defined(__GNUC__)",
     "#if (defined(__GNUC__)")
edit("sys.h", "#if defined(_MSC_VER)\n#define MLD_NOINLINE __declspec(noinline)\n#elif defined(__GNUC__)",
     "#if defined(__GNUC__)")
edit("sys.h", "#elif defined(_MSC_VER)\n#define MLD_ALIGN __declspec(align(MLD_DEFAULT_ALIGN))\n", "")
edit("sys.h", "#if defined(__CET__)\n#include <cet.h>\n#define MLD_CET_ENDBR _CET_ENDBR\n#else\n"
     "#define MLD_CET_ENDBR\n#endif", "#define MLD_CET_ENDBR")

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
# already declassifies the final c~ comparison (exemption 1). These files are
# shared by the portable and the native units, so all three have the same
# five sites.
edit("sign.c", "  if (mld_polyvecl_chknorm(z, MLDSA_GAMMA1 - MLDSA_BETA))\n  {",
     "  /* " + PQV_LINE + "\n"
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
     "  /* " + PQV_LINE + "\n"
     "   * Exemption (3), spec-mandated data-dependent loops: ExpandA (FIPS 204\n"
     "   * Alg. 32, RejNTTPoly) samples A by rejection from SHAKE128(rho), so how\n"
     "   * many bytes it squeezes depends on rho = pk[0..32). */\n"
     "  MLD_CT_TESTING_DECLASSIFY(pk, MLDSA_SEEDBYTES);\n"
     "  mld_polyvec_matrix_expand(mat, pk);\n"
     "  /* " + PQV_LINE + "\n"
     "   * Exemption (3): SampleInBall (FIPS 204 Alg. 29) rejection-samples the\n"
     "   * positions of c from SHAKE256(c~), and writes c at those positions, so\n"
     "   * its loop bound and indices depend on c~ = sig[0..32). */\n"
     "  MLD_CT_TESTING_DECLASSIFY(c, MLDSA_CTILDEBYTES);\n"
     "  mld_poly_challenge(cp, c);\n")
edit("packing.c", "  const uint8_t *packed_hints = sig + MLDSA_SIG_H_OFFSET;\n",
     "  /* " + PQV_LINE + "\n"
     "   * The hint encoding h = sig[2336..2420) is declassified. Exemption (2),\n"
     "   * early rejects on a malformed encoding: counts that decrease or exceed\n"
     "   * omega, indices not strictly increasing, non-zero padding (FIPS 204\n"
     "   * Alg. 21, HintBitUnpack). Exemption (3): HintBitUnpack loops over the\n"
     "   * encoded counts and sets h at the encoded positions. */\n"
     "  MLD_CT_TESTING_DECLASSIFY(sig + MLDSA_SIG_H_OFFSET, MLDSA_OMEGA + MLDSA_K);\n"
     "  const uint8_t *packed_hints = sig + MLDSA_SIG_H_OFFSET;\n")

# poly.c, the native chknorm path (compiled by the architecture units only):
# upstream declassifies whether the backend fell back to C, a flag memcheck
# sees as computed from the inputs (the assembly's result), which would be a
# sixth site that is none of the exemptions. Here the backends never fall
# back (mld_sys_check_capability is constant 1: no runtime CPU detection), so
# the 0/1 result is used directly; a fallback (-1) would read as out of range
# (fail closed). The portable unit keeps calling mld_poly_chknorm_c.
edit("poly.c", "  int ret;\n  int success;\n  mld_assert_bound(a->coeffs, MLDSA_N, -MLD_REDUCE32_RANGE_MAX,",
     "  int ret;\n  mld_assert_bound(a->coeffs, MLDSA_N, -MLD_REDUCE32_RANGE_MAX,")
cut("poly.c", "  success = (ret != MLD_NATIVE_FUNC_FALLBACK);",
    "#endif /* MLD_USE_NATIVE_POLY_CHKNORM */",
    "  /* " + PQV_LINE + "\n"
    "   * The backends never fall back (no runtime capability check), so no\n"
    "   * branch on ret and nothing to declassify: 0 / 1 becomes 0 / 0xFFFFFFFF,\n"
    "   * and a fallback (-1) would read as out of range (fail closed). */\n"
    "  return mld_ct_cmask_nonzero_u32((uint32_t)ret);\n"
    "#endif /* MLD_USE_NATIVE_POLY_CHKNORM */")

# rounding.h: UseHint (FIPS 204 Alg. 40) branched on a0 > 0 and on a1, the
# decomposition of w'_approx = A z - c t1 2^d: values computed from the
# inputs that no exemption covers (upstream's constant-time tests do not run
# verify). Made branch-free with upstream's own ct.h selectors; the same
# function. The branch on the hint bit stays: h is declassified (packing.c).
# (The native backends replace UseHint with branch-free assembly.)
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
  /* """ + PQV_LINE + """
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

(dst / "mldsa_native_config.h").write_text("""\
/*
 * pqverify: mldsa-native's configuration for the C verify kit.
 * ML-DSA-44, verify only, one compilation unit per entry point:
 *   pqverify.c          mldsa44_verify          portable C
 *   x86_64/verify.c     mldsa44_verify_x86_64   AVX2 backend, with x86_64's .S
 *   aarch64/verify.c    mldsa44_verify_aarch64  AArch64 backend, with aarch64's .S
 * An architecture directory's backend.h defines PQV_NATIVE_<arch> before it
 * includes common.h, and includes that backend after it. Each unit has its
 * own namespace prefix, so all of them link into one object.
 * SPDX-License-Identifier: Apache-2.0 OR ISC OR MIT
 */
#ifndef MLD_CONFIG_H
#define MLD_CONFIG_H

#define MLD_CONFIG_PARAMETER_SET 44
#define MLD_CONFIG_INTERNAL_API_QUALIFIER static
#define MLD_CONFIG_NO_KEYPAIR_API
#define MLD_CONFIG_NO_SIGN_API
#define MLD_CONFIG_NO_RANDOMIZED_API
#define MLD_CONFIG_NO_ASM_VALUE_BARRIER

#if defined(PQV_NATIVE_X86_64)
#define MLD_CONFIG_NAMESPACE_PREFIX pqv_mldsa_x86_64
#elif defined(PQV_NATIVE_AARCH64)
#define MLD_CONFIG_NAMESPACE_PREFIX pqv_mldsa_aarch64
#else
#define MLD_CONFIG_NAMESPACE_PREFIX pqv_mldsa
#define MLD_CONFIG_NO_ASM
#endif

#endif /* !MLD_CONFIG_H */
""")

(out / "pqverify.c").write_text("""\
/*
 * mldsa44_verify (pqverify.h) over mldsa-native v2.1.0, portable C backend,
 * built as one compilation unit: this file is the only top-level .c of the
 * portable part; the files under mldsa_native/ are included from here (and,
 * with their native backends, from x86_64/verify.c and aarch64/verify.c).
 * SPDX-License-Identifier: Apache-2.0 OR ISC OR MIT
 */
#include "pqverify.h"

#include "mldsa_native/src/common.h"
#include "mldsa_native/src/packing.c"
#include "mldsa_native/src/poly.c"
#include "mldsa_native/src/poly_kl.c"
#include "mldsa_native/src/polyvec.c"
#include "mldsa_native/src/polyvec_lazy.c"
#include "mldsa_native/src/sign.c"
#include "mldsa_native/src/fips202/fips202.c"
#include "mldsa_native/src/fips202/fips202x4.c"
#include "mldsa_native/src/fips202/keccakf1600.c"

int mldsa44_verify(const uint8_t pk[1312], const uint8_t msg[32],
                   const uint8_t sig[2420])
{
  /* FIPS 204 Algorithm 3, ctx = "": mldsa-native builds M' = 0 || 0 || msg. */
  return mld_sign_verify(sig, msg, 32, NULL, 0, pk, NULL) == 0;
}
""")

# ---------------------------------------------------------------------------
# The architecture directories: x86_64/ and aarch64/
# ---------------------------------------------------------------------------
#
# Upstream path (under mldsa/src/) -> path under <out>:
#   native/<A>/<p>          -> <A>/native/<p>
#   fips202/native/<A>/<p>  -> <A>/fips202/<p>
#   any .S of those         -> <A>/<name>.S (a unit: the directory's top level)
#   anything else           -> mldsa_native/src/<p> (the shared tree above)
# Only the files listed are copied: the routines verify calls (checked by the
# build: every assembly routine kept is called by verify.c, and nothing is
# missing at link time). Dropped as dead for ML-DSA-44 verify: rej_uniform_eta2
# and eta4 (keygen), decompose_32/88 (sign), use_hint_32, polyz_unpack_19 and
# pointwise_acc l5/l7 (ML-DSA-65/87), the AVX-512 Keccak (x86_64) and every
# SHA3-extension (v84a) Keccak (aarch64).

ARCH = {
    "x86_64": {
        "native": ["meta.h", "src/arith_native_x86_64.h", "src/consts.h", "src/consts.c",
                   "src/rej_uniform_table.c",
                   "src/mldsa_intt_avx2_asm.S", "src/mldsa_ntt_avx2_asm.S",
                   "src/mldsa_nttunpack_avx2_asm.S", "src/mldsa_pointwise_acc_l4_avx2_asm.S",
                   "src/mldsa_pointwise_avx2_asm.S", "src/mldsa_poly_caddq_avx2_asm.S",
                   "src/mldsa_poly_chknorm_avx2_asm.S", "src/mldsa_poly_use_hint_88_avx2_asm.S",
                   "src/mldsa_polyz_unpack_17_avx2_asm.S", "src/mldsa_rej_uniform_avx2_asm.S"],
        "fips202": ["auto.h", "keccak_f1600_x4_avx2.h", "src/fips202_native_x86_64.h",
                    "src/keccakf1600_constants.c", "src/keccak_f1600_x4_avx2_asm.S"],
        "tables": ["native/src/consts.c", "native/src/rej_uniform_table.c",
                   "fips202/src/keccakf1600_constants.c"],
        "guard": "!defined(MLD_SYS_X86_64) || !defined(MLD_SYS_X86_64_AVX2)",
        "need": "x86_64 with -mavx2",
        "what": "the x86_64 AVX2 backend (arithmetic and the 4-way Keccak-f1600;\n"
                " * the 1-way Keccak stays C: upstream's x86_64 one is AVX-512)",
    },
    "aarch64": {
        "native": ["meta.h", "src/arith_native_aarch64.h", "src/aarch64_zetas.c",
                   "src/polyz_unpack_table.c", "src/rej_uniform_table.c",
                   "src/mldsa_intt_aarch64_asm.S", "src/mldsa_ntt_aarch64_asm.S",
                   "src/mldsa_pointwise_montgomery_aarch64_asm.S",
                   "src/mldsa_poly_caddq_aarch64_asm.S", "src/mldsa_poly_chknorm_aarch64_asm.S",
                   "src/mldsa_poly_use_hint_88_aarch64_asm.S",
                   "src/mldsa_polyvecl_pointwise_acc_montgomery_l4_aarch64_asm.S",
                   "src/mldsa_polyz_unpack_17_aarch64_asm.S", "src/mldsa_rej_uniform_aarch64_asm.S"],
        "fips202": ["auto.h", "x1_scalar.h", "x4_v8a_scalar.h", "src/fips202_native_aarch64.h",
                    "src/keccakf1600_round_constants.c",
                    "src/keccak_f1600_x1_scalar_aarch64_asm.S",
                    "src/keccak_f1600_x4_v8a_scalar_hybrid_aarch64_asm.S"],
        "tables": ["native/src/aarch64_zetas.c", "native/src/polyz_unpack_table.c",
                   "native/src/rej_uniform_table.c", "fips202/src/keccakf1600_round_constants.c"],
        "guard": "!defined(MLD_SYS_AARCH64) || !defined(MLD_SYS_AARCH64_NEON)",
        "need": "AArch64 with Neon",
        "what": "the AArch64 backend (Neon arithmetic; the scalar 1-way and the\n"
                " * v8a scalar/Neon hybrid 4-way Keccak-f1600, no SHA3 extension)",
    },
}
# Backend primitives whose assembly is dropped: their MLD_USE_NATIVE_* go, so
# any C that would reach them uses the portable C.
DROPPED_USE = ["REJ_UNIFORM_ETA2", "REJ_UNIFORM_ETA4", "POLY_DECOMPOSE_32", "POLY_DECOMPOSE_88",
               "POLY_USE_HINT_32", "POLYZ_UNPACK_19",
               "POLYVECL_POINTWISE_ACC_MONTGOMERY_L5", "POLYVECL_POINTWISE_ACC_MONTGOMERY_L7"]


def new_path(a, upath):
    """Where upstream mldsa/src/<upath> goes under <out>."""
    parts = upath.split("/")
    if parts[:2] == ["native", a]:
        rest, kind = parts[2:], "native"
    elif parts[:3] == ["fips202", "native", a]:
        rest, kind = parts[3:], "fips202"
    else:
        return "mldsa_native/src/" + upath
    if upath.endswith(".S"):
        return f"{a}/{rest[-1]}"
    return f"{a}/{kind}/" + "/".join(rest)


for a, spec in ARCH.items():
    copied = {}
    for kind, files in (("native", spec["native"]), ("fips202", spec["fips202"])):
        base = f"native/{a}" if kind == "native" else f"fips202/native/{a}"
        for f in files:
            copied[f"{base}/{f}"] = new_path(a, f"{base}/{f}")
    for upath, npath in sorted(copied.items()):
        p = out / npath
        p.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(up / upath, p)
    root = out / a

    # meta.h: no keygen rejection samplers (they declassify their buffer and
    # are never called by verify), and no MLD_USE_NATIVE_* for dropped
    # assembly.
    cut("native/meta.h", "#if !defined(MLD_CONFIG_NO_KEYPAIR_API)",
        "#endif /* !MLD_CONFIG_NO_KEYPAIR_API */",
        PQV + "\n/* rej_uniform_eta2/eta4 (keygen only) removed. */", root)
    for u in DROPPED_USE:
        edit("native/meta.h", f"#define MLD_USE_NATIVE_{u}\n", "", root)

    if a == "x86_64":
        # auto.h: the AVX2 4-way Keccak only (the AVX-512 ones are dropped).
        edit("fips202/auto.h", "#if defined(MLD_SYS_X86_64_AVX512)\n"
             "#include \"keccak_f1600_x1_avx512.h\"\n#endif",
             PQV + "\n/* The 1-way Keccak-f1600 stays C (upstream's is AVX-512). */", root)
        edit("fips202/auto.h", "#if defined(MLD_SYS_X86_64_AVX512)\n"
             "#include \"keccak_f1600_x4_avx512.h\"\n#elif defined(MLD_SYS_X86_64_AVX2)\n"
             "#include \"keccak_f1600_x4_avx2.h\"\n#endif",
             "#include \"keccak_f1600_x4_avx2.h\"", root)
    else:
        # auto.h: the scalar x1 and the v8a hybrid x4 always: never the SHA3
        # extension (Valgrind 3.22 cannot run it; slower on the arm runner),
        # whatever -march or __APPLE__ say.
        cut("fips202/auto.h", "#if defined(__ARM_FEATURE_SHA3) && \\",
            "#endif", PQV + "\n/* Never the SHA3 extension: the scalar x1 and the v8a scalar/Neon\n"
            " * hybrid x4 Keccak-f1600 on every AArch64 target. */\n#include \"x1_scalar.h\"", root)
        cut("fips202/auto.h", "#if defined(__ARM_FEATURE_SHA3)", "#endif /* !__ARM_FEATURE_SHA3 */",
            "#include \"x4_v8a_scalar.h\"", root)

    # Includes: rewritten to the files' new places (after the edits above,
    # which remove the includes of files not copied).
    for upath, npath in sorted(copied.items()):
        p = out / npath
        lines = p.read_text().split("\n")
        for k, l in enumerate(lines):
            s = l.strip()
            if not s.startswith("#include \""):
                continue
            inc = s[len("#include \""):-1]
            target = posixpath.normpath(posixpath.join(posixpath.dirname(upath), inc))
            if npath.endswith(".S"):
                # Each .S unit includes backend.h (the configuration and the
                # backend's guard macros) instead of common.h.
                if target != "common.h":
                    sys.exit(f"{upath}: unexpected include {inc}")
                lines[k] = l.replace(f'"{inc}"', '"backend.h"')
                continue
            if target in copied:
                tpath = copied[target]
            elif target in ("common.h", "cbmc.h") or target in SHARED_NATIVE:
                tpath = "mldsa_native/src/" + target
            else:
                sys.exit(f"{upath}: include {inc} -> {target}, not copied")
            rel = posixpath.relpath(tpath, posixpath.dirname(npath))
            lines[k] = l.replace(f'"{inc}"', f'"{rel}"')
        p.write_text("\n".join(lines))

    up_a = a.upper()
    (root / "backend.h").write_text(f"""\
/*
 * pqverify: mldsa-native v2.1.0 with {spec['what']},
 * for mldsa44_verify_{a}. Every unit of src/{a}/ (verify.c and each .S)
 * includes this first: it selects this unit's configuration and namespace,
 * includes common.h, then the backend's headers (in a .S file these only
 * define the macros that guard the assembly).
 * SPDX-License-Identifier: Apache-2.0 OR ISC OR MIT
 */
#ifndef PQV_{up_a}_BACKEND_H
#define PQV_{up_a}_BACKEND_H

#define PQV_NATIVE_{up_a}
#include "../mldsa_native/src/common.h"
#if {spec['guard']}
#error "src/{a}/ is built for {spec['need']}"
#endif
#include "native/meta.h"
#include "fips202/auto.h"

#endif /* !PQV_{up_a}_BACKEND_H */
""")
    tables = "\n".join(f'#include "{t}"' for t in spec["tables"])
    (root / "verify.c").write_text(f"""\
/*
 * mldsa44_verify_{a} (pqverify.h) over mldsa-native v2.1.0 with
 * {spec['what']}: one C unit (this file,
 * which includes the shared C of ../mldsa_native/ and the backend's C), plus
 * the assembly units, the .S files of this directory. The constant-time
 * declassify sites are the shared C's, the same as the portable unit's.
 * SPDX-License-Identifier: Apache-2.0 OR ISC OR MIT
 */
#include "pqverify.h"

#include "backend.h"
#include "../mldsa_native/src/packing.c"
#include "../mldsa_native/src/poly.c"
#include "../mldsa_native/src/poly_kl.c"
#include "../mldsa_native/src/polyvec.c"
#include "../mldsa_native/src/polyvec_lazy.c"
#include "../mldsa_native/src/sign.c"
#include "../mldsa_native/src/fips202/fips202.c"
#include "../mldsa_native/src/fips202/fips202x4.c"
#include "../mldsa_native/src/fips202/keccakf1600.c"
{tables}

int mldsa44_verify_{a}(const uint8_t pk[1312], const uint8_t msg[32],
                   {' ' * len(a)}const uint8_t sig[2420])
{{
  /* FIPS 204 Algorithm 3, ctx = "": mldsa-native builds M' = 0 || 0 || msg. */
  return mld_sign_verify(sig, msg, 32, NULL, 0, pk, NULL) == 0;
}}
""")

# The kit accepts ASCII sources only: transliterate the few non-ASCII
# characters of mldsa-native's comments.
ASCII = {"é": "e", "±": "+-", "≈": "~=", "–": "-", "—": "-", "’": "'", "×": "x", "≤": "<=",
         "≥": ">=", "→": "->", "·": "*"}
for f in sorted(out.rglob("*")):
    if f.is_file() and f.suffix in (".c", ".h", ".inc", ".S"):
        t = f.read_text()
        u = "".join(ASCII.get(c, c) for c in t)
        if not u.isascii():
            bad = sorted({c for c in u if not c.isascii()})
            sys.exit(f"{f}: non-ASCII characters the trim does not map: {bad}")
        if u != t:
            f.write_text(u)
