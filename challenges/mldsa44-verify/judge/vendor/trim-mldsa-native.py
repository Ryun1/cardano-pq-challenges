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
