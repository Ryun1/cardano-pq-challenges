/*
 * pqverify: mldsa-native v2.1.0 with the AArch64 backend (Neon arithmetic; the scalar 1-way and the
 * v8a scalar/Neon hybrid 4-way Keccak-f1600, no SHA3 extension),
 * for mldsa44_verify_aarch64. Every unit of src/aarch64/ (verify.c and each .S)
 * includes this first: it selects this unit's configuration and namespace,
 * includes common.h, then the backend's headers (in a .S file these only
 * define the macros that guard the assembly).
 * SPDX-License-Identifier: Apache-2.0 OR ISC OR MIT
 */
#ifndef PQV_AARCH64_BACKEND_H
#define PQV_AARCH64_BACKEND_H

#define PQV_NATIVE_AARCH64
#include "../mldsa_native/src/common.h"
#if !defined(MLD_SYS_AARCH64) || !defined(MLD_SYS_AARCH64_NEON)
#error "src/aarch64/ is built for AArch64 with Neon"
#endif
#include "native/meta.h"
#include "fips202/auto.h"

#endif /* !PQV_AARCH64_BACKEND_H */
