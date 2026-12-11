/*
 * The C verify kit's frozen driver: linked with the candidate's objects (or
 * the reference's), it calls the verify entry on cases read from stdin.
 * It is judge code: the include rule binds the candidate's src/, not this,
 * and it is compiled without the candidate's ISA flags.
 *
 *   run entries                    "native <symbol>" or "native none"
 *   run <path> check     < cases   one line per case: the return value;
 *                                  then "stack <bytes>": the deepest stack use
 *   run <path> time <warmup> <passes> <cpu>   < cases
 *                                  pinned to CPU <cpu>: <warmup> untimed
 *                                  passes, then per timed pass one line of
 *                                  the nanoseconds of each call
 *
 * <path> is "portable" (mldsa44_verify) or "native": the host's native
 * entry, mldsa44_verify_x86_64 or mldsa44_verify_aarch64, when the object
 * defines it (a weak reference; the build keeps it global) and the CPU has
 * its ISA (x86_64: AVX2, POPCNT, BMI1, BMI2 and ADX, by cpuid and xgetbv;
 * aarch64: nothing to check). Without a native entry, "native" is the
 * portable path. A CPU without the ISA is the runner's own failure.
 *
 * A case on stdin: pk[1312] || sig[2420] || msg[32], 3,764 bytes, no
 * length prefix. Each input is copied into its own buffer of exactly its
 * length, so a read past the end is a sanitizer or memcheck error.
 *
 * In check mode every call runs on one thread whose 1 MiB stack is painted
 * with a pattern before the first call; the distance from a local of the
 * calling frame down to the deepest byte that no longer holds the pattern is
 * the stack use (an upper bound on the verify's own: the two judge frames
 * below it, pqv_measured and the call, are included).
 *
 * Built with -DPQV_STACK_LIMIT=<bytes> (the scored gcc build): the limit is
 * also enforced, not only measured. Every page of the thread's stack wholly
 * more than PQV_STACK_LIMIT bytes below that local is made inaccessible
 * before the first call, so a frame that reaches below the limit without
 * writing there (a large array touched only at its top, which stack-clash
 * probes such as x86_64's `orq $0,(%rsp)` step through without changing a
 * painted byte) faults on the guard; the runner then prints "stack over
 * <limit> bytes" and exits STACK_OVER. The painted figure is still the one
 * reported.
 *
 * Exit codes: 0 done; RUNNER_FAILED (70) the runner itself failed (memory,
 * threads, stdin or stdout, usage, the CPU lacks the native ISA, pinning),
 * which the judge counts as its own failure, not the candidate's;
 * STACK_OVER (3) the guard was hit.
 *
 * Built with -DPQV_CT (the constant-time build): before each call the inputs
 * are marked undefined for Valgrind memcheck, and the return value is marked
 * defined after it, so any other branch or index on input contents is a
 * memcheck error unless the candidate declassified it (PQV_DECLASSIFY).
 *
 * SPDX-License-Identifier: Apache-2.0
 */
#define _POSIX_C_SOURCE 200809L
#define _DEFAULT_SOURCE /* MAP_ANONYMOUS */
#define _GNU_SOURCE     /* sched_setaffinity, CLOCK_MONOTONIC_RAW */
#include <errno.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

#include "pqverify.h"
#if defined(__x86_64__)
#include <cpuid.h>
#endif

/* Valgrind's client requests: no-ops natively, in every build. */
#include <valgrind/callgrind.h>
#include <valgrind/memcheck.h>

#if defined(PQV_CT)
void pqv_declassify(const void *ptr, size_t len)
{
  (void)VALGRIND_MAKE_MEM_DEFINED(ptr, len);
}
#endif

#if defined(__SANITIZE_ADDRESS__)
/* The sanitizer build: no leak check. The tree cannot allocate (the object
 * checks refuse any call but memcpy, memset, memmove and memcmp), and the
 * runner keeps its cases until it exits; LeakSanitizer also needs ptrace,
 * which the judge's sandbox may refuse. */
const char *__asan_default_options(void);
const char *__asan_default_options(void)
{
  return "detect_leaks=0";
}
#endif

#define PK_LEN 1312
#define SIG_LEN 2420
#define MSG_LEN 32
#define CASE_LEN (PK_LEN + SIG_LEN + MSG_LEN)
#define STACK_SIZE (1u << 20)
#define PAINT 0xA5
#define RUNNER_FAILED 70
#define STACK_OVER 3
#define STR_(x) #x
#define STR(x) STR_(x)

struct pqv_case
{
  uint8_t *pk;
  uint8_t *sig;
  uint8_t *msg;
};

typedef int (*pqv_entry_fn)(const uint8_t *, const uint8_t *, const uint8_t *);

/* The host's native entry: a weak reference, null when the object does not
 * define it. */
#if defined(__x86_64__)
#pragma weak mldsa44_verify_x86_64
#define PQV_NATIVE mldsa44_verify_x86_64
#define PQV_NATIVE_NAME "mldsa44_verify_x86_64"
#elif defined(__aarch64__)
#pragma weak mldsa44_verify_aarch64
#define PQV_NATIVE mldsa44_verify_aarch64
#define PQV_NATIVE_NAME "mldsa44_verify_aarch64"
#endif

/* The runner's own failure (not the candidate's): RUNNER_FAILED. */
static void die(const char *what)
{
  fprintf(stderr, "runner: %s\n", what);
  exit(RUNNER_FAILED);
}

static int read_exact(void *p, size_t n)
{
  size_t got = fread(p, 1, n, stdin);
  return got == n;
}

static uint8_t *copy_of(const uint8_t *src, size_t n)
{
  uint8_t *p = malloc(n);
  if (p == NULL)
  {
    die("out of memory");
  }
  memcpy(p, src, n);
  return p;
}

static struct pqv_case *read_cases(size_t *count)
{
  struct pqv_case *cases = NULL;
  size_t n = 0, cap = 0;
  static uint8_t buf[CASE_LEN];
  for (;;)
  {
    size_t got = fread(buf, 1, CASE_LEN, stdin);
    if (got == 0 && feof(stdin))
    {
      break;
    }
    if (got != CASE_LEN)
    {
      die("truncated case (a case is pk[1312] || sig[2420] || msg[32])");
    }
    if (n == cap)
    {
      cap = cap ? 2 * cap : 64;
      cases = realloc(cases, cap * sizeof *cases);
      if (cases == NULL)
      {
        die("out of memory");
      }
    }
    cases[n].pk = copy_of(buf, PK_LEN);
    cases[n].sig = copy_of(buf + PK_LEN, SIG_LEN);
    cases[n].msg = copy_of(buf + PK_LEN + SIG_LEN, MSG_LEN);
    n++;
  }
  *count = n;
  return cases;
}

#if defined(__x86_64__)
/* The native path's ISA on x86_64 (the Contract): AVX2 with the OS saving
 * the YMM state, POPCNT, BMI1, BMI2, ADX. Under Valgrind ADX is not
 * required: Valgrind 3.22's synthetic CPU does not advertise it (cpuid leaf
 * 7 EBX is 0x27aa, guest_amd64_helpers.c) though it executes ADCX and ADOX
 * (guest_amd64_toIR.c), and the native run before it has checked the real
 * CPU. Returns the missing features, or NULL. */
static const char *isa_missing(void)
{
  unsigned a, b, c, d, lo, hi, need7;
  static char missing[128];
  missing[0] = 0;
  if (!__get_cpuid(1, &a, &b, &c, &d))
  {
    return "cpuid";
  }
  if (!(c & bit_POPCNT))
  {
    strcat(missing, " POPCNT");
  }
  if (!(c & bit_OSXSAVE) || !(c & bit_AVX))
  {
    strcat(missing, " AVX");
  }
  else
  {
    __asm__ volatile("xgetbv" : "=a"(lo), "=d"(hi) : "c"(0));
    (void)hi;
    if ((lo & 6) != 6)
    {
      strcat(missing, " YMM-state");
    }
  }
  if (__get_cpuid_max(0, NULL) < 7)
  {
    strcat(missing, " leaf-7");
    return missing;
  }
  __cpuid_count(7, 0, a, b, c, d);
  /* PQV_TEST_NO_ADX=1: for testing on a machine without ADX (Rosetta);
   * the judge's wrappers never set it. */
  need7 = bit_AVX2 | bit_BMI | bit_BMI2 |
          (RUNNING_ON_VALGRIND || getenv("PQV_TEST_NO_ADX") != NULL ? 0u : (unsigned)bit_ADX);
  if (!(b & bit_AVX2))
  {
    strcat(missing, " AVX2");
  }
  if (!(b & bit_BMI))
  {
    strcat(missing, " BMI1");
  }
  if (!(b & bit_BMI2))
  {
    strcat(missing, " BMI2");
  }
  if ((need7 & bit_ADX) && !(b & bit_ADX))
  {
    strcat(missing, " ADX");
  }
  return missing[0] ? missing : NULL;
}
#endif

/* The entry `path` names (see the header comment). */
static pqv_entry_fn entry_for(const char *path)
{
  if (strcmp(path, "portable") == 0)
  {
    return mldsa44_verify;
  }
  if (strcmp(path, "native") != 0)
  {
    die("usage: the path is portable or native");
  }
#if defined(PQV_NATIVE)
  if (PQV_NATIVE != NULL)
  {
#if defined(__x86_64__)
    const char *m = isa_missing();
    if (m != NULL)
    {
      fprintf(stderr, "runner: this CPU lacks the native path's ISA:%s\n", m);
      exit(RUNNER_FAILED);
    }
#endif
    return PQV_NATIVE;
  }
#endif
  return mldsa44_verify;
}

static pqv_entry_fn pqv_entry;

/* The one frame Callgrind measures (bench: --toggle-collect=pqv_measured,
 * a dump after each call): a judge symbol, so nothing the candidate does
 * inside mldsa44_verify (calling it again, say) can switch collection off.
 * noipa (gcc): no inlining, cloning or other interprocedural change, so the
 * symbol keeps exactly this name (cbuild checks the scored runner's). */
#if defined(__clang__)
#define PQV_MEASURED_ATTR __attribute__((noinline))
#else
#define PQV_MEASURED_ATTR __attribute__((noinline, noipa))
#endif
PQV_MEASURED_ATTR int pqv_measured(const struct pqv_case *c);
PQV_MEASURED_ATTR int pqv_measured(const struct pqv_case *c)
{
  return pqv_entry(c->pk, c->msg, c->sig);
}

struct job
{
  struct pqv_case *cases;
  size_t n;
  int *results;
};

/* The address of a local of check_all: the stack depth is measured from here,
 * so the thread's own start-up (glibc keeps its thread control block at the
 * top of a user-supplied stack) is not counted. */
static uintptr_t frame_top;

#if defined(PQV_STACK_LIMIT)
/* The guard: [guard_lo, guard_hi) of the verify thread's stack, inaccessible
 * while the cases run. */
static uintptr_t guard_lo, guard_hi;
static uint8_t *alt_stack;
#define ALT_STACK_SIZE (64u * 1024u)

static void on_segv(int sig, siginfo_t *si, void *ctx)
{
  static const char msg[] =
      "runner: stack over " STR(PQV_STACK_LIMIT) " bytes: the verify reached "
      "the guard below the limit\n";
  uintptr_t a = (uintptr_t)si->si_addr;
  (void)sig;
  (void)ctx;
  if (a >= guard_lo && a < guard_hi)
  {
    ssize_t w = write(2, msg, sizeof msg - 1);
    (void)w;
    _exit(STACK_OVER);
  }
  /* Any other fault: SA_RESETHAND restored the default action, so the
   * faulting instruction faults again and the signal kills the runner. */
}

/* On the verify thread, before the first call: from `top` (frame_top), every
 * whole page more than PQV_STACK_LIMIT bytes below it becomes the guard. */
static void arm_guard(uintptr_t top, uintptr_t stack_lo)
{
  struct sigaction sa;
  stack_t ss;
  uintptr_t page = (uintptr_t)sysconf(_SC_PAGESIZE);
  guard_lo = stack_lo;
  guard_hi = (top - (uintptr_t)PQV_STACK_LIMIT) & ~(page - 1);
  if (guard_hi <= guard_lo + page)
  {
    die("the verify thread's stack leaves no room for the guard");
  }
  ss.ss_sp = alt_stack;
  ss.ss_size = ALT_STACK_SIZE;
  ss.ss_flags = 0;
  memset(&sa, 0, sizeof sa);
  sa.sa_sigaction = on_segv;
  sa.sa_flags = SA_SIGINFO | SA_ONSTACK | SA_RESETHAND;
  sigemptyset(&sa.sa_mask);
  if (sigaltstack(&ss, NULL) != 0 || sigaction(SIGSEGV, &sa, NULL) != 0 ||
      mprotect((void *)guard_lo, guard_hi - guard_lo, PROT_NONE) != 0)
  {
    die("cannot set up the stack guard");
  }
}

/* After the thread has finished: the guard readable again, for the scan. */
static void disarm_guard(void)
{
  if (mprotect((void *)guard_lo, guard_hi - guard_lo, PROT_READ | PROT_WRITE) != 0)
  {
    die("cannot lift the stack guard");
  }
}
#endif

static uint8_t *thread_stack;

static void *check_all(void *arg)
{
  struct job *j = arg;
  size_t i;
  volatile unsigned char marker = 0;
  frame_top = (uintptr_t)&marker;
#if defined(PQV_STACK_LIMIT)
  arm_guard(frame_top, (uintptr_t)thread_stack);
#endif
  for (i = 0; i < j->n; i++)
  {
    struct pqv_case *c = &j->cases[i];
    int r;
#if defined(PQV_CT)
    (void)VALGRIND_MAKE_MEM_UNDEFINED(c->pk, PK_LEN);
    (void)VALGRIND_MAKE_MEM_UNDEFINED(c->sig, SIG_LEN);
    (void)VALGRIND_MAKE_MEM_UNDEFINED(c->msg, MSG_LEN);
#endif
    r = pqv_measured(c);
    /* Under Callgrind (bench: --toggle-collect=pqv_measured), one dump per
     * call: what pqv_measured cost. (--dump-after=pqv_measured dumps only
     * once in Valgrind 3.22.) Natively a few no-op instructions. */
    CALLGRIND_DUMP_STATS;
#if defined(PQV_CT)
    /* Exemption (1): the verdict itself is public. */
    (void)VALGRIND_MAKE_MEM_DEFINED(&r, sizeof r);
#endif
    j->results[i] = r;
  }
  return NULL;
}

static int check(void)
{
  size_t n, i, used;
  struct pqv_case *cases = read_cases(&n);
  struct job j;
  pthread_attr_t attr;
  pthread_t t;
  uint8_t *stack;
  int err;

  j.cases = cases;
  j.n = n;
  j.results = calloc(n ? n : 1, sizeof(int));
  /* Page-aligned (mmap), so the guard's pages are the stack's own. */
  stack = mmap(NULL, STACK_SIZE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
  if (j.results == NULL || stack == MAP_FAILED)
  {
    die("out of memory");
  }
  thread_stack = stack;
#if defined(PQV_STACK_LIMIT)
  alt_stack = malloc(ALT_STACK_SIZE);
  if (alt_stack == NULL)
  {
    die("out of memory");
  }
#endif
  memset(stack, PAINT, STACK_SIZE);
  if (pthread_attr_init(&attr) != 0 ||
      pthread_attr_setstack(&attr, stack, STACK_SIZE) != 0)
  {
    die("cannot set the thread's stack");
  }
  err = pthread_create(&t, &attr, check_all, &j);
  if (err != 0)
  {
    errno = err;
    die("cannot start the verify thread");
  }
  if (pthread_join(t, NULL) != 0)
  {
    die("cannot join the verify thread");
  }
#if defined(PQV_STACK_LIMIT)
  disarm_guard();
#endif
  /* Under memcheck the dead thread's stack is no longer addressable (and
   * what lies below its deepest frame is undefined): the scan reads it as
   * plain bytes. Natively this does nothing. */
  (void)VALGRIND_MAKE_MEM_DEFINED(stack, STACK_SIZE);
  /* The stack grows down: the lowest byte not holding the pattern. */
  for (i = 0; i < STACK_SIZE && stack[i] == PAINT; i++)
  {
  }
  used = frame_top > (uintptr_t)(stack + i) ? frame_top - (uintptr_t)(stack + i) : 0;
  for (i = 0; i < n; i++)
  {
    printf("%d\n", j.results[i]);
  }
  printf("stack %zu\n", used);
  if (fflush(stdout) != 0)
  {
    die("cannot write stdout");
  }
  return 0;
}

static uint64_t now_ns(void)
{
  struct timespec ts;
  clock_gettime(CLOCK_MONOTONIC_RAW, &ts);
  return (uint64_t)ts.tv_sec * 1000000000u + (uint64_t)ts.tv_nsec;
}

/* Pinned to `cpu`: `warmup` untimed passes, then per timed pass one line of
 * each call's nanoseconds. */
static int timing(long warmup, long passes, long cpu)
{
  size_t n, i;
  long r;
  struct pqv_case *cases = read_cases(&n);
  volatile int sink = 0;
  uint64_t *ns = malloc((n ? n : 1) * sizeof *ns);
  cpu_set_t set;
  if (ns == NULL)
  {
    die("out of memory");
  }
  CPU_ZERO(&set);
  CPU_SET((int)cpu, &set);
  if (sched_setaffinity(0, sizeof set, &set) != 0)
  {
    die("cannot pin to the CPU");
  }
  for (r = 0; r < warmup + passes; r++)
  {
    for (i = 0; i < n; i++)
    {
      uint64_t t0 = now_ns();
      sink += pqv_measured(&cases[i]);
      ns[i] = now_ns() - t0;
    }
    if (r < warmup)
    {
      continue;
    }
    for (i = 0; i < n; i++)
    {
      printf(i + 1 < n ? "%llu " : "%llu", (unsigned long long)ns[i]);
    }
    printf("\n");
  }
  (void)sink;
  if (fflush(stdout) != 0)
  {
    die("cannot write stdout");
  }
  return 0;
}

static long number(const char *s, long lo, long hi)
{
  char *end;
  long v = strtol(s, &end, 10);
  if (*s == 0 || *end != 0 || v < lo || v > hi)
  {
    die("usage: a number out of range");
  }
  return v;
}

int main(int argc, char **argv)
{
  if (argc == 2 && strcmp(argv[1], "entries") == 0)
  {
#if defined(PQV_NATIVE)
    printf("native %s\n", PQV_NATIVE != NULL ? PQV_NATIVE_NAME : "none");
#else
    printf("native none\n");
#endif
    return fflush(stdout) == 0 ? 0 : RUNNER_FAILED;
  }
  if (argc >= 3)
  {
    pqv_entry = entry_for(argv[1]);
    if (argc == 3 && strcmp(argv[2], "check") == 0)
    {
      return check();
    }
    if (argc == 6 && strcmp(argv[2], "time") == 0)
    {
      return timing(number(argv[3], 0, 1000), number(argv[4], 1, 100000),
                    number(argv[5], 0, CPU_SETSIZE - 1));
    }
  }
  die("usage: run entries | run <portable|native> check | "
      "run <portable|native> time <warmup> <passes> <cpu>  (cases on stdin)");
  return RUNNER_FAILED;
}
