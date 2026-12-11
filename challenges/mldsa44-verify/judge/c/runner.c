/*
 * The C verify kit's frozen driver: linked with the candidate's objects (or
 * the reference's), it calls mldsa44_verify on cases read from stdin.
 * It is judge code: the include rule binds the candidate's src/, not this.
 *
 *   run check        < cases   one line per case: the return value;
 *                              then "stack <bytes>": the deepest stack use
 *   run time <reps>  < cases   one line per rep: nanoseconds for one pass
 *
 * A case on stdin: u32 msglen (little endian) || pk[1312] || sig[2420] || msg.
 * Each input is copied into its own buffer of exactly its length, so a read
 * past the end is a sanitizer or memcheck error. A zero-length msg is NULL.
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
 * threads, stdin or stdout, usage), which the judge counts as its own
 * failure, not the candidate's; STACK_OVER (3) the guard was hit.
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
#include <errno.h>
#include <pthread.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

#include "pqverify.h"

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
#define MAX_MSG (1u << 20)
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
  uint8_t *msg; /* NULL when msglen is 0 */
  size_t msglen;
};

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
  uint8_t *p;
  if (n == 0)
  {
    return NULL;
  }
  p = malloc(n);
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
  static uint8_t buf[PK_LEN + SIG_LEN];
  uint8_t *msg = malloc(MAX_MSG);
  if (msg == NULL)
  {
    die("out of memory");
  }
  for (;;)
  {
    uint8_t lenb[4];
    size_t got = fread(lenb, 1, 4, stdin);
    uint32_t len;
    if (got == 0 && feof(stdin))
    {
      break;
    }
    if (got != 4)
    {
      die("truncated case header");
    }
    len = (uint32_t)lenb[0] | (uint32_t)lenb[1] << 8 | (uint32_t)lenb[2] << 16 |
          (uint32_t)lenb[3] << 24;
    if (len > MAX_MSG)
    {
      die("message too long");
    }
    if (!read_exact(buf, sizeof buf) || !read_exact(msg, len))
    {
      die("truncated case");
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
    cases[n].msg = copy_of(msg, len);
    cases[n].msglen = len;
    n++;
  }
  free(msg);
  *count = n;
  return cases;
}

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
  return mldsa44_verify(c->pk, c->msg, c->msglen, c->sig);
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
    if (c->msglen)
    {
      (void)VALGRIND_MAKE_MEM_UNDEFINED(c->msg, c->msglen);
    }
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
  clock_gettime(CLOCK_MONOTONIC, &ts);
  return (uint64_t)ts.tv_sec * 1000000000u + (uint64_t)ts.tv_nsec;
}

static int timing(long reps)
{
  size_t n, i;
  long r;
  struct pqv_case *cases = read_cases(&n);
  volatile int sink = 0;
  for (r = 0; r < reps; r++)
  {
    uint64_t t0 = now_ns();
    for (i = 0; i < n; i++)
    {
      sink += pqv_measured(&cases[i]);
    }
    printf("%llu\n", (unsigned long long)(now_ns() - t0));
  }
  (void)sink;
  if (fflush(stdout) != 0)
  {
    die("cannot write stdout");
  }
  return 0;
}

int main(int argc, char **argv)
{
  if (argc == 2 && strcmp(argv[1], "check") == 0)
  {
    return check();
  }
  if (argc == 3 && strcmp(argv[1], "time") == 0)
  {
    long reps = strtol(argv[2], NULL, 10);
    if (reps < 1 || reps > 100000)
    {
      die("time: reps out of range");
    }
    return timing(reps);
  }
  die("usage: run check | run time <reps>  (cases on stdin)");
  return RUNNER_FAILED;
}
