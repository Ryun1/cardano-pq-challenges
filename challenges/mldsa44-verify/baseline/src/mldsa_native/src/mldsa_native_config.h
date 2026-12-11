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
