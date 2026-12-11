/*
 * mldsa44_verify_x86_64 (pqverify.h) over mldsa-native v2.1.0 with
 * the x86_64 AVX2 backend (arithmetic and the 4-way Keccak-f1600;
 * the 1-way Keccak stays C: upstream's x86_64 one is AVX-512): one C unit (this file,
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
#include "native/src/consts.c"
#include "native/src/rej_uniform_table.c"
#include "fips202/src/keccakf1600_constants.c"

int mldsa44_verify_x86_64(const uint8_t pk[1312], const uint8_t msg[32],
                         const uint8_t sig[2420])
{
  /* FIPS 204 Algorithm 3, ctx = "": mldsa-native builds M' = 0 || 0 || msg. */
  return mld_sign_verify(sig, msg, 32, NULL, 0, pk, NULL) == 0;
}
