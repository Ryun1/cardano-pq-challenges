/*
 * pqverify.h: the frozen interface of mldsa44-verify (C verify kit).
 * Participants may not edit this file; the build compiles the top-level .c files of src/ against it.
 * SPDX-License-Identifier: Apache-2.0
 */
#ifndef PQVERIFY_H
#define PQVERIFY_H

#include <stddef.h>
#include <stdint.h>

/*
 * Pure ML-DSA-44 verify: FIPS 204 Algorithm 3 with ctx = "", that is
 * M' = 0x00 || 0x00 || msg. pk and sig are the raw FIPS 204 encodings (the
 * CIP-0206 version header is parsed in Haskell before the call).
 *
 * Returns 1 if the signature is valid and 0 if not. Never reads outside
 * pk[0..1312), msg[0..msglen) and sig[0..2420), never writes through them,
 * and never fails on any input. msg may be NULL when msglen is 0.
 */
int mldsa44_verify(const uint8_t pk[1312], const uint8_t *msg, size_t msglen,
                   const uint8_t sig[2420]);

/*
 * Constant-time rule (RULES.md, option B): no branch or memory index may
 * depend on the contents of an input, except (1) the final accept/reject,
 * (2) documented early rejects on malformed encodings, and (3) loop bounds
 * the scheme's specification makes data-dependent.
 *
 * Mark each exemption by passing the value a branch or index depends on to
 * PQV_DECLASSIFY just before the branch, with a comment saying which of
 * (1)-(3) it is. In the scored build it does nothing. In the constant-time
 * build (PQV_CT) it tells Valgrind the bytes are public; every use is listed
 * in the build's report for review.
 */
#if defined(PQV_CT)
void pqv_declassify(const void *ptr, size_t len);
#define PQV_DECLASSIFY(ptr, len) pqv_declassify((ptr), (len))
#else
#define PQV_DECLASSIFY(ptr, len) ((void)(ptr), (void)(len))
#endif

#endif /* PQVERIFY_H */
