/*
 * The calibration point for implied_cpu_units (SCORING.md): libsodium's
 * crypto_sign_ed25519_verify_detached, the C behind Plutus's
 * verifyEd25519Signature, timed on this machine in the bench's session.
 *
 *   ed25519-time [passes [cpu]]
 *                           prints one line: the median, over the passes,
 *                           of nanoseconds of this process's CPU time per
 *                           verify (default 21 passes), pinned to CPU <cpu>
 *                           when given (bench pins it where it times the
 *                           runners)
 *
 * The signatures are fixed: 64 keys from fixed seeds, each signing a fixed
 * 32-byte message (a transaction hash's size). Every verify must return 0
 * (valid); anything else exits 2. Frozen judge code, built by setup.sh.
 *
 * SPDX-License-Identifier: Apache-2.0
 */
#define _GNU_SOURCE /* sched_setaffinity */
#include <sched.h>
#include <sodium.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#define N 64
#define MSG_LEN 32
#define REPS 16 /* passes over the N signatures per timed pass */
#define MAX_PASSES 1001

static unsigned char pk[N][crypto_sign_PUBLICKEYBYTES];
static unsigned char sig[N][crypto_sign_BYTES];
static unsigned char msg[N][MSG_LEN];

static uint64_t now_ns(void)
{
  struct timespec ts;
  clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &ts);
  return (uint64_t)ts.tv_sec * 1000000000u + (uint64_t)ts.tv_nsec;
}

static int cmp(const void *a, const void *b)
{
  double x = *(const double *)a, y = *(const double *)b;
  return (x > y) - (x < y);
}

int main(int argc, char **argv)
{
  static double per[MAX_PASSES];
  long passes = argc > 1 ? strtol(argv[1], NULL, 10) : 21;
  long cpu = argc > 2 ? strtol(argv[2], NULL, 10) : -1;
  long p;
  int i, r;
  if (argc > 3 || passes < 1 || passes > MAX_PASSES || (argc > 2 && (cpu < 0 || cpu >= CPU_SETSIZE)))
  {
    fprintf(stderr, "usage: ed25519-time [passes: 1..%d [cpu]]\n", MAX_PASSES);
    return 2;
  }
  if (cpu >= 0)
  {
    cpu_set_t set;
    CPU_ZERO(&set);
    CPU_SET((int)cpu, &set);
    if (sched_setaffinity(0, sizeof set, &set) != 0)
    {
      fprintf(stderr, "ed25519-time: cannot pin to CPU %ld\n", cpu);
      return 2;
    }
  }
  if (sodium_init() < 0)
  {
    fprintf(stderr, "ed25519-time: sodium_init failed\n");
    return 2;
  }
  for (i = 0; i < N; i++)
  {
    unsigned char seed[crypto_sign_SEEDBYTES], sk[crypto_sign_SECRETKEYBYTES];
    int k;
    for (k = 0; k < (int)sizeof seed; k++)
    {
      seed[k] = (unsigned char)(i * 31 + k * 7 + 1);
    }
    for (k = 0; k < MSG_LEN; k++)
    {
      msg[i][k] = (unsigned char)(i * 13 + k * 5 + 3);
    }
    if (crypto_sign_seed_keypair(pk[i], sk, seed) != 0 ||
        crypto_sign_detached(sig[i], NULL, msg[i], MSG_LEN, sk) != 0)
    {
      fprintf(stderr, "ed25519-time: cannot make the signatures\n");
      return 2;
    }
  }
  /* One warm-up pass, untimed. */
  for (p = -1; p < passes; p++)
  {
    uint64_t t0 = now_ns();
    int bad = 0;
    for (r = 0; r < REPS; r++)
    {
      for (i = 0; i < N; i++)
      {
        bad |= crypto_sign_ed25519_verify_detached(sig[i], msg[i], MSG_LEN, pk[i]);
      }
    }
    if (bad != 0)
    {
      fprintf(stderr, "ed25519-time: a fixed signature did not verify\n");
      return 2;
    }
    if (p >= 0)
    {
      per[p] = (double)(now_ns() - t0) / (double)(REPS * N);
    }
  }
  qsort(per, (size_t)passes, sizeof per[0], cmp);
  printf("%.1f\n", passes % 2 ? per[passes / 2] : (per[passes / 2 - 1] + per[passes / 2]) / 2);
  return fflush(stdout) == 0 ? 0 : 2;
}
