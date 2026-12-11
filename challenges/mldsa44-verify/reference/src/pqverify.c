/*
 * mldsa44_verify (pqverify.h) over mldsa-native v2.1.0, portable C backend,
 * built as one compilation unit: this file is the only top-level .c the build
 * compiles; the files under mldsa_native/ are included from here.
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

int mldsa44_verify(const uint8_t pk[1312], const uint8_t *msg, size_t msglen,
                   const uint8_t sig[2420])
{
  static const uint8_t empty[1] = {0};
  /* FIPS 204 Algorithm 3, ctx = "": mldsa-native builds M' = 0 || 0 || msg. */
  return mld_sign_verify(sig, msg != NULL ? msg : empty, msglen, NULL, 0, pk,
                         NULL) == 0;
}
