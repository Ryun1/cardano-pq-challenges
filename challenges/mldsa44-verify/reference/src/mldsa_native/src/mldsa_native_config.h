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
