/*
 * pqverify: mldsa-native v2.1.0 with the x86_64 AVX2 backend (arithmetic and the 4-way Keccak-f1600;
 * the 1-way Keccak stays C: upstream's x86_64 one is AVX-512),
 * for mldsa44_verify_x86_64. Every unit of src/x86_64/ (verify.c and each .S)
 * includes this first: it selects this unit's configuration and namespace,
 * includes common.h, then the backend's headers (in a .S file these only
 * define the macros that guard the assembly).
 * SPDX-License-Identifier: Apache-2.0 OR ISC OR MIT
 */
#ifndef PQV_X86_64_BACKEND_H
#define PQV_X86_64_BACKEND_H

#define PQV_NATIVE_X86_64
#include "../mldsa_native/src/common.h"
#if !defined(MLD_SYS_X86_64) || !defined(MLD_SYS_X86_64_AVX2)
#error "src/x86_64/ is built for x86_64 with -mavx2"
#endif
#include "native/meta.h"
#include "fips202/auto.h"

#endif /* !PQV_X86_64_BACKEND_H */
