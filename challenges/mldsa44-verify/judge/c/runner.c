/*
 * The C verify kit's frozen driver: linked with the candidate's objects (or
 * the reference's), it calls the verify entry on cases read from stdin.
 * It is judge code: the include rule binds the candidate's src/, not this,
 * and it is compiled without the candidate's ISA flags.
 *
 *   run entries                    "native <symbol>" or "native none"
 *   run <path> check       < cases "sandbox" (natively) or "ready" (under
 *                                  Valgrind, or the sanitizer build), then one
 *                                  line per case: the return value; then
 *                                  "stack <bytes>": the deepest stack use
 *   run <path> check-plain < cases the same in one process, never sandboxed
 *                                  ("ready" first): for emulated runs only,
 *                                  never for a verdict that counts
 *   run <path> time <children> <cpu> < cases
 *                                  "sandbox", then per child (one after
 *                                  another, each a fresh sandboxed process
 *                                  pinned to CPU <cpu>, each calling every
 *                                  case exactly once, in order) one line:
 *                                  "run <cpu_ns> <wall_ns> <answer>..."
 *
 * <path> is "portable" (mldsa44_verify) or "native": the host's native
 * entry, mldsa44_verify_x86_64 or mldsa44_verify_aarch64, when the object
 * defines it (a weak reference; the build keeps it global) and the CPU has
 * its ISA (x86_64: AVX2, POPCNT, BMI1, BMI2 and ADX, by cpuid and xgetbv;
 * aarch64: nothing to check). Without a native entry, "native" is the
 * portable path. A CPU without the ISA is the runner's own failure.
 *
 * A case on stdin: pk[1312] || sig[2420] || msg[32], 3,764 bytes, no
 * length prefix. All cases are copied into one arena, each field 64-byte
 * aligned with a gap of at least 16 bytes around it, and the arena is made
 * read-only (PROT_READ) before any call into the tree; the gaps are
 * unaddressable for the sanitizers and for memcheck, so a read past a
 * field's end is an error there, and a write to an input faults everywhere.
 *
 * The sandbox (natively, `check` and `time`). The process that reads the
 * cases, the supervisor, never calls the tree's code. It checks the ISA,
 * pins itself (`time`), and for each run creates a fresh shared results
 * area and forks a child. The child sets itself up (parent-death signal, no
 * core file, a verify thread on a judge-owned stack with the stack guard),
 * then installs seccomp filters before the first call into the tree's code:
 * the verify thread may make exactly exit_group, exit and rt_sigreturn, the
 * child's waiting main thread futex, exit_group, exit, rt_sigreturn and
 * restart_syscall; any other system call (or another syscall ABI) kills the
 * child. The verify thread writes each answer (and in `check` the stack use)
 * into the shared area and exits; the child prints nothing. The supervisor
 * reaps it with wait4 and takes ru_utime + ru_stime as the run's CPU time
 * (`time`), and prints everything itself. Over a pipe the child says "R"
 * just before its verify thread locks itself down, and "F" if that failed,
 * so a child that fails before the tree's code could have run is the
 * runner's own failure; after "R", a child that dies by a signal (SIGSYS:
 * the filter), exits non-zero or leaves its answers unwritten is the
 * candidate's failure (exit CHILD_FAILED, or STACK_OVER for the guard).
 *
 * Under Valgrind (RUNNING_ON_VALGRIND: memcheck, the constant-time check,
 * Callgrind), in `check-plain` and in the sanitizer build (whose runtime
 * needs system calls to report), the calls run in this process, unsandboxed,
 * on the same thread and stack; "ready" is printed and flushed before the
 * first call, so an exit RUNNER_FAILED after it is the candidate's doing.
 *
 * The stack: every call runs on a thread whose 1 MiB stack is painted
 * with a pattern before the first call; the distance from a local of the
 * calling frame down to the deepest byte that no longer holds the pattern is
 * the stack use (an upper bound on the verify's own: the two judge frames
 * below it, pqv_measured and the call, are included).
 *
 * Built with -DPQV_STACK_LIMIT=<bytes> (the scored gcc builds): the limit is
 * also enforced, not only measured. Every page of the thread's stack wholly
 * more than PQV_STACK_LIMIT bytes below that local is made inaccessible
 * before the first call, so a frame that reaches below the limit without
 * writing there (a large array touched only at its top, which stack-clash
 * probes such as x86_64's `orq $0,(%rsp)` step through without changing a
 * painted byte) faults on the guard; the run then fails with "stack over
 * <limit> bytes", exit STACK_OVER. The painted figure is still the one
 * reported.
 *
 * Exit codes: 0 done; RUNNER_FAILED (70) the runner itself failed (memory,
 * stdin or stdout, usage, the CPU lacks the native ISA, pinning, fork, a
 * sandbox that could not be set up), which the judge counts as its own
 * failure; STACK_OVER (3) the guard was hit; CHILD_FAILED (4) a sandboxed
 * child failed (stderr says how).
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
#define _GNU_SOURCE     /* sched_setaffinity, syscall */
#include <errno.h>
#include <linux/audit.h>
#include <linux/filter.h>
#include <linux/futex.h>
#include <linux/seccomp.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <sys/resource.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#include "pqverify.h"
#if defined(__x86_64__)
#include <cpuid.h>
#endif

/* Valgrind's client requests: no-ops natively, in every build. */
#include <valgrind/callgrind.h>
#include <valgrind/memcheck.h>

#if defined(__SANITIZE_ADDRESS__)
#include <sanitizer/asan_interface.h>
#endif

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

#if defined(__x86_64__)
#define PQV_AUDIT_ARCH AUDIT_ARCH_X86_64
#elif defined(__aarch64__)
#define PQV_AUDIT_ARCH AUDIT_ARCH_AARCH64
#else
#error "the driver's sandbox knows x86_64 and aarch64"
#endif
#if !defined(SECCOMP_RET_KILL_PROCESS)
#define SECCOMP_RET_KILL_PROCESS 0x80000000U
#endif

#define PK_LEN 1312
#define SIG_LEN 2420
#define MSG_LEN 32
#define CASE_LEN (PK_LEN + SIG_LEN + MSG_LEN)
#define STACK_SIZE (1u << 20)
#define ALT_STACK_SIZE (64u * 1024u)
#define PAINT 0xA5
#define RUNNER_FAILED 70
#define STACK_OVER 3
#define CHILD_FAILED 4
/* The child's own exit codes, before the tree's code can have run. */
#define CHILD_SETUP 71
/* A write to the read-only inputs (from the SIGSEGV handler). */
#define INPUT_WRITE 72
#define DONE 0x444f4e4521212121ull /* "DONE!!!!" */
#define UNWRITTEN INT32_MIN
#define MAX_CHILDREN 100
#define STR_(x) #x
#define STR(x) STR_(x)

struct pqv_case
{
  const uint8_t *pk;
  const uint8_t *sig;
  const uint8_t *msg;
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
  if (errno != 0)
  {
    fprintf(stderr, "runner: %s (%s)\n", what, strerror(errno));
  }
  else
  {
    fprintf(stderr, "runner: %s\n", what);
  }
  exit(RUNNER_FAILED);
}

/* The candidate's failure in a sandboxed child: CHILD_FAILED (or `code`). */
static void child_failed(int code, const char *what)
{
  fprintf(stderr, "runner: %s\n", what);
  exit(code);
}

/* ---------------------------------------------------------------- cases */

/* Offsets in the arena: each field 64-byte aligned, at least 16 bytes of
 * gap after it. */
#define GAP 16u
#define ALIGN 64u
#define UP(x) (((x) + GAP + ALIGN - 1) & ~(size_t)(ALIGN - 1))
#define OFF_SIG UP(PK_LEN)
#define OFF_MSG (OFF_SIG + UP(SIG_LEN))
#define STRIDE (OFF_MSG + UP(MSG_LEN))

static uint8_t *arena;
static size_t arena_len;

/* Reads every case from stdin into the read-only arena. */
static struct pqv_case *read_cases(size_t *count)
{
  size_t len = 0, cap = 1u << 20, n, i;
  uint8_t *buf = malloc(cap);
  struct pqv_case *cases;
  if (buf == NULL)
  {
    die("out of memory");
  }
  for (;;)
  {
    size_t got;
    if (len == cap)
    {
      cap *= 2;
      buf = realloc(buf, cap);
      if (buf == NULL)
      {
        die("out of memory");
      }
    }
    got = fread(buf + len, 1, cap - len, stdin);
    len += got;
    if (got == 0)
    {
      if (ferror(stdin))
      {
        die("cannot read stdin");
      }
      break;
    }
  }
  if (len % CASE_LEN != 0)
  {
    errno = 0;
    die("truncated case (a case is pk[1312] || sig[2420] || msg[32])");
  }
  n = len / CASE_LEN;
  arena_len = ALIGN + n * STRIDE;
  arena = mmap(NULL, arena_len, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
  cases = calloc(n ? n : 1, sizeof *cases);
  if (arena == MAP_FAILED || cases == NULL)
  {
    die("out of memory");
  }
  for (i = 0; i < n; i++)
  {
    uint8_t *c = arena + ALIGN + i * STRIDE;
    const uint8_t *in = buf + i * CASE_LEN;
    memcpy(c, in, PK_LEN);
    memcpy(c + OFF_SIG, in + PK_LEN, SIG_LEN);
    memcpy(c + OFF_MSG, in + PK_LEN + SIG_LEN, MSG_LEN);
    cases[i].pk = c;
    cases[i].sig = c + OFF_SIG;
    cases[i].msg = c + OFF_MSG;
  }
  free(buf);
  if (mprotect(arena, arena_len, PROT_READ) != 0)
  {
    die("cannot make the inputs read-only");
  }
  /* Only the fields are addressable for memcheck and ASan. */
  (void)VALGRIND_MAKE_MEM_NOACCESS(arena, arena_len);
#if defined(__SANITIZE_ADDRESS__)
  ASAN_POISON_MEMORY_REGION(arena, arena_len);
#endif
  for (i = 0; i < n; i++)
  {
    (void)VALGRIND_MAKE_MEM_DEFINED(cases[i].pk, PK_LEN);
    (void)VALGRIND_MAKE_MEM_DEFINED(cases[i].sig, SIG_LEN);
    (void)VALGRIND_MAKE_MEM_DEFINED(cases[i].msg, MSG_LEN);
#if defined(__SANITIZE_ADDRESS__)
    ASAN_UNPOISON_MEMORY_REGION(cases[i].pk, PK_LEN);
    ASAN_UNPOISON_MEMORY_REGION(cases[i].sig, SIG_LEN);
    ASAN_UNPOISON_MEMORY_REGION(cases[i].msg, MSG_LEN);
#endif
  }
  *count = n;
  return cases;
}

/* ---------------------------------------------------------------- paths */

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
  need7 = bit_AVX2 | bit_BMI | bit_BMI2 | (RUNNING_ON_VALGRIND ? 0u : (unsigned)bit_ADX);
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
    errno = EINVAL;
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

/* ---------------------------------------------------------------- the verify thread */

/* What a run writes: in the sandbox a fresh MAP_SHARED area per child. */
struct results
{
  uint64_t done;  /* DONE once every answer is written */
  uint64_t stack; /* the stack use (bytes) */
  int32_t answer[];
};

struct job
{
  const struct pqv_case *cases;
  size_t n;
  struct results *out;
};

/* Set before the child forks: the sandbox is armed (no stderr). */
static int sandboxed;
/* The child's pipe to the supervisor ("R", "F"). */
static int ready_fd = -1;
/* The worker waits for this before locking itself down. */
static uint32_t go;

static uint8_t *thread_stack;
static uint8_t *alt_stack;
/* The address of a local of the verify thread's start: the stack depth is
 * measured from here, so the thread's own start-up (glibc keeps its thread
 * control block at the top of a user-supplied stack) is not counted. */
static uintptr_t frame_top;
/* The guard: [guard_lo, guard_hi) of the verify thread's stack,
 * inaccessible while the cases run (guard_hi == guard_lo: no guard). */
static uintptr_t guard_lo, guard_hi;

static void on_segv(int sig, siginfo_t *si, void *ctx)
{
  static const char over[] =
      "runner: stack over " STR(PQV_STACK_LIMIT) " bytes: the verify reached "
      "the guard below the limit\n";
  static const char input[] = "runner: the verify wrote to its read-only inputs\n";
  uintptr_t a = (uintptr_t)si->si_addr;
  (void)sig;
  (void)ctx;
  if (a >= guard_lo && a < guard_hi)
  {
    if (!sandboxed)
    {
      ssize_t w = write(2, over, sizeof over - 1);
      (void)w;
    }
    _exit(STACK_OVER);
  }
  if (a >= (uintptr_t)arena && a < (uintptr_t)arena + arena_len && si->si_code == SEGV_ACCERR)
  {
    if (!sandboxed)
    {
      ssize_t w = write(2, input, sizeof input - 1);
      (void)w;
    }
    _exit(INPUT_WRITE);
  }
  /* Any other fault: SA_RESETHAND restored the default action, so the
   * faulting instruction faults again and the signal kills the runner. */
}

/* On the verify thread, before the first call: the fault handler on its
 * own stack, and (with PQV_STACK_LIMIT) from `top` (frame_top), every whole
 * page more than PQV_STACK_LIMIT bytes below it inaccessible. Returns 0, or
 * -1 when it cannot. */
static int arm_guard(uintptr_t top, uintptr_t stack_lo)
{
  struct sigaction sa;
  stack_t ss;
  guard_lo = guard_hi = stack_lo;
#if defined(PQV_STACK_LIMIT)
  {
    uintptr_t page = (uintptr_t)sysconf(_SC_PAGESIZE);
    guard_hi = (top - (uintptr_t)PQV_STACK_LIMIT) & ~(page - 1);
    if (guard_hi <= guard_lo + page)
    {
      return -1;
    }
  }
#else
  (void)top;
#endif
  ss.ss_sp = alt_stack;
  ss.ss_size = ALT_STACK_SIZE;
  ss.ss_flags = 0;
  memset(&sa, 0, sizeof sa);
  sa.sa_sigaction = on_segv;
  sa.sa_flags = SA_SIGINFO | SA_ONSTACK | SA_RESETHAND;
  sigemptyset(&sa.sa_mask);
  if (sigaltstack(&ss, NULL) != 0 || sigaction(SIGSEGV, &sa, NULL) != 0)
  {
    return -1;
  }
  if (guard_hi > guard_lo &&
      mprotect((void *)guard_lo, guard_hi - guard_lo, PROT_NONE) != 0)
  {
    return -1;
  }
  return 0;
}

/* The stack use: from the lowest accessible byte up to the first that no
 * longer holds the pattern, measured from frame_top. */
static uint64_t stack_used(void)
{
  uintptr_t p = guard_hi, end = (uintptr_t)thread_stack + STACK_SIZE;
  while (p < end && *(const uint8_t *)p == PAINT)
  {
    p++;
  }
  return frame_top > p ? (uint64_t)(frame_top - p) : 0;
}

/* A seccomp filter for the calling thread (and threads it creates later):
 * the system calls in `allowed`, of this architecture's ABI; anything else
 * kills the process. */
static int lock_thread(const long *allowed, size_t k)
{
  struct sock_filter f[16];
  struct sock_fprog prog;
  size_t i = 0, a;
  f[i++] = (struct sock_filter)BPF_STMT(BPF_LD | BPF_W | BPF_ABS,
                                        offsetof(struct seccomp_data, arch));
  f[i++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, PQV_AUDIT_ARCH, 1, 0);
  f[i++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_KILL_PROCESS);
  f[i++] = (struct sock_filter)BPF_STMT(BPF_LD | BPF_W | BPF_ABS,
                                        offsetof(struct seccomp_data, nr));
  for (a = 0; a < k; a++)
  {
    /* Equal: past the remaining tests and the kill, to the allow. */
    f[i++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, (uint32_t)allowed[a],
                                          (uint8_t)(k - a), 0);
  }
  f[i++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_KILL_PROCESS);
  f[i++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW);
  prog.len = (unsigned short)i;
  prog.filter = f;
  if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0)
  {
    return -1;
  }
  return (int)syscall(SYS_seccomp, SECCOMP_SET_MODE_FILTER, 0, &prog);
}

static const long verify_calls[] = {SYS_exit_group, SYS_exit, SYS_rt_sigreturn};
static const long waiting_calls[] = {SYS_futex, SYS_exit_group, SYS_exit, SYS_rt_sigreturn,
                                     SYS_restart_syscall};

static void *verify_all(void *arg)
{
  struct job *j = arg;
  size_t i;
  volatile unsigned char marker = 0;
  frame_top = (uintptr_t)&marker;
  if (arm_guard(frame_top, (uintptr_t)thread_stack) != 0)
  {
    if (sandboxed)
    {
      _exit(CHILD_SETUP);
    }
    die("cannot set up the stack guard");
  }
  if (sandboxed)
  {
    /* The main thread locks itself down first: from the first call into
     * the tree's code on, no thread of this process may make more than
     * its filter allows. */
    while (__atomic_load_n(&go, __ATOMIC_ACQUIRE) == 0)
    {
      syscall(SYS_futex, &go, FUTEX_WAIT_PRIVATE, 0, NULL, NULL, 0);
    }
    if (write(ready_fd, "R", 1) != 1)
    {
      _exit(CHILD_SETUP);
    }
    if (lock_thread(verify_calls, sizeof verify_calls / sizeof verify_calls[0]) != 0)
    {
      /* Still unfiltered: say so, the tree's code never ran. */
      if (write(ready_fd, "F", 1) != 1)
      {
        _exit(CHILD_SETUP);
      }
      _exit(CHILD_SETUP);
    }
  }
  for (i = 0; i < j->n; i++)
  {
    const struct pqv_case *c = &j->cases[i];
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
    j->out->answer[i] = (int32_t)r;
  }
  if (sandboxed)
  {
    j->out->stack = stack_used();
    __atomic_store_n(&j->out->done, DONE, __ATOMIC_RELEASE);
    _exit(0);
  }
  j->out->done = DONE;
  return NULL;
}

static void start_thread(pthread_t *t, struct job *j)
{
  pthread_attr_t attr;
  int err;
  if (pthread_attr_init(&attr) != 0 ||
      pthread_attr_setstack(&attr, thread_stack, STACK_SIZE) != 0)
  {
    if (sandboxed)
    {
      _exit(CHILD_SETUP);
    }
    die("cannot set the thread's stack");
  }
  err = pthread_create(t, &attr, verify_all, j);
  if (err != 0)
  {
    if (sandboxed)
    {
      _exit(CHILD_SETUP);
    }
    errno = err;
    die("cannot start the verify thread");
  }
}

/* The verify thread's stack (painted) and its signal stack, made once by
 * the supervisor: a child changes only its own copy-on-write pages. */
static void make_stacks(void)
{
  thread_stack = mmap(NULL, STACK_SIZE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
  alt_stack = mmap(NULL, ALT_STACK_SIZE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
  if (thread_stack == MAP_FAILED || alt_stack == MAP_FAILED)
  {
    die("out of memory");
  }
  memset(thread_stack, PAINT, STACK_SIZE);
}

/* ---------------------------------------------------------------- the sandbox */

/* The child: never returns. */
static void child(struct job *j, pid_t parent, int fd)
{
  static uint32_t never;
  struct rlimit no_core = {0, 0};
  pthread_t t;
  sandboxed = 1;
  ready_fd = fd;
  if (prctl(PR_SET_PDEATHSIG, SIGKILL, 0, 0, 0) != 0 || getppid() != parent ||
      setrlimit(RLIMIT_CORE, &no_core) != 0)
  {
    _exit(CHILD_SETUP);
  }
  /* Nothing to read or print. */
  close(0);
  close(1);
  close(2);
  start_thread(&t, j);
  if (lock_thread(waiting_calls, sizeof waiting_calls / sizeof waiting_calls[0]) != 0)
  {
    _exit(CHILD_SETUP);
  }
  __atomic_store_n(&go, 1, __ATOMIC_RELEASE);
  syscall(SYS_futex, &go, FUTEX_WAKE_PRIVATE, 1, NULL, NULL, 0);
  /* The verify thread ends the process (exit_group). */
  for (;;)
  {
    syscall(SYS_futex, &never, FUTEX_WAIT_PRIVATE, 0, NULL, NULL, 0);
  }
}

static uint64_t now_ns(void)
{
  struct timespec ts;
  clock_gettime(CLOCK_MONOTONIC, &ts);
  return (uint64_t)ts.tv_sec * 1000000000u + (uint64_t)ts.tv_nsec;
}

static const char *signal_note(int sig)
{
  switch (sig)
  {
  case SIGSYS:
    return " (SIGSYS: a system call the sandbox forbids)";
  case SIGSEGV:
    return " (SIGSEGV)";
  case SIGBUS:
    return " (SIGBUS)";
  case SIGILL:
    return " (SIGILL)";
  case SIGKILL:
    return " (SIGKILL)";
  default:
    return "";
  }
}

/* One sandboxed run over the cases: the answers in `out` (n of them), its
 * CPU and wall time. Every failure exits: the child's after "R" with
 * CHILD_FAILED or STACK_OVER, any other with RUNNER_FAILED. */
static struct results *sandboxed_run(const struct pqv_case *cases, size_t n,
                                     uint64_t *cpu_ns, uint64_t *wall_ns)
{
  size_t size = sizeof(struct results) + (n ? n : 1) * sizeof(int32_t), i;
  struct results *out = mmap(NULL, size, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
  struct job j;
  struct rusage ru;
  int p[2], st = 0, ready = 0, setup_failed = 0;
  char buf[8];
  ssize_t got;
  pid_t pid, parent = getpid(), w;
  uint64_t t0;
  char what[160];
  if (out == MAP_FAILED)
  {
    die("out of memory");
  }
  out->done = 0;
  out->stack = 0;
  for (i = 0; i < n; i++)
  {
    out->answer[i] = UNWRITTEN;
  }
  j.cases = cases;
  j.n = n;
  j.out = out;
  if (pipe(p) != 0)
  {
    die("cannot make a pipe");
  }
  if (fflush(stdout) != 0 || fflush(stderr) != 0)
  {
    die("cannot write stdout");
  }
  t0 = now_ns();
  pid = fork();
  if (pid < 0)
  {
    die("cannot fork");
  }
  if (pid == 0)
  {
    close(p[0]);
    child(&j, parent, p[1]);
  }
  close(p[1]);
  do
  {
    w = wait4(pid, &st, 0, &ru);
  } while (w < 0 && errno == EINTR);
  *wall_ns = now_ns() - t0;
  if (w != pid)
  {
    die("cannot wait for the child");
  }
  while ((got = read(p[0], buf, sizeof buf)) > 0 || (got < 0 && errno == EINTR))
  {
    for (i = 0; got > 0 && i < (size_t)got; i++)
    {
      ready |= buf[i] == 'R';
      setup_failed |= buf[i] == 'F';
    }
  }
  close(p[0]);
  *cpu_ns = ((uint64_t)ru.ru_utime.tv_sec + (uint64_t)ru.ru_stime.tv_sec) * 1000000000u +
            ((uint64_t)ru.ru_utime.tv_usec + (uint64_t)ru.ru_stime.tv_usec) * 1000u;
  if (!ready || setup_failed)
  {
    errno = 0;
    snprintf(what, sizeof what, "the sandbox could not be set up (child %s %d)",
             WIFSIGNALED(st) ? "signal" : "exit",
             WIFSIGNALED(st) ? WTERMSIG(st) : WEXITSTATUS(st));
    die(what);
  }
  if (WIFSIGNALED(st))
  {
    snprintf(what, sizeof what, "the verify was killed by signal %d%s", WTERMSIG(st),
             signal_note(WTERMSIG(st)));
    child_failed(CHILD_FAILED, what);
  }
  if (!WIFEXITED(st))
  {
    child_failed(CHILD_FAILED, "the verify's process ended oddly");
  }
  switch (WEXITSTATUS(st))
  {
  case 0:
    break;
  case STACK_OVER:
    child_failed(STACK_OVER, "stack over " STR(PQV_STACK_LIMIT) " bytes: the verify reached "
                             "the guard below the limit");
    break;
  case INPUT_WRITE:
    child_failed(CHILD_FAILED, "the verify wrote to its read-only inputs (SIGSEGV)");
    break;
  default:
    snprintf(what, sizeof what, "the verify's process exited %d", WEXITSTATUS(st));
    child_failed(CHILD_FAILED, what);
  }
  if (__atomic_load_n(&out->done, __ATOMIC_ACQUIRE) != DONE)
  {
    child_failed(CHILD_FAILED, "the verify's process exited before every answer was written");
  }
  return out;
}

static void free_results(struct results *out, size_t n)
{
  munmap(out, sizeof(struct results) + (n ? n : 1) * sizeof(int32_t));
}

/* ---------------------------------------------------------------- modes */

static void print_check(const struct results *out, size_t n)
{
  size_t i;
  for (i = 0; i < n; i++)
  {
    printf("%d\n", (int)out->answer[i]);
  }
  printf("stack %llu\n", (unsigned long long)out->stack);
  if (fflush(stdout) != 0)
  {
    die("cannot write stdout");
  }
}

/* In this process (Valgrind, check-plain, the sanitizer build). */
static int check_plain(void)
{
  size_t n;
  const struct pqv_case *cases = read_cases(&n);
  struct results *out = calloc(1, sizeof(struct results) + (n ? n : 1) * sizeof(int32_t));
  struct job j;
  pthread_t t;
  if (out == NULL)
  {
    die("out of memory");
  }
  make_stacks();
  j.cases = cases;
  j.n = n;
  j.out = out;
  printf("ready\n");
  if (fflush(stdout) != 0)
  {
    die("cannot write stdout");
  }
  /* From here on, the tree's code runs in this process. */
  start_thread(&t, &j);
  if (pthread_join(t, NULL) != 0)
  {
    die("cannot join the verify thread");
  }
  if (guard_hi > guard_lo &&
      mprotect((void *)guard_lo, guard_hi - guard_lo, PROT_READ | PROT_WRITE) != 0)
  {
    die("cannot lift the stack guard");
  }
  /* Under memcheck the dead thread's stack is no longer addressable (and
   * what lies below its deepest frame is undefined): the scan reads it as
   * plain bytes. Natively this does nothing. */
  (void)VALGRIND_MAKE_MEM_DEFINED(thread_stack, STACK_SIZE);
  guard_hi = (uintptr_t)thread_stack;
  out->stack = stack_used();
  print_check(out, n);
  return 0;
}

static int check_sandboxed(void)
{
  size_t n;
  const struct pqv_case *cases = read_cases(&n);
  struct results *out;
  uint64_t cpu, wall;
  make_stacks();
  printf("sandbox\n");
  out = sandboxed_run(cases, n, &cpu, &wall);
  print_check(out, n);
  free_results(out, n);
  return 0;
}

/* Pinned to `cpu`: `children` sandboxed runs, one after another. */
static int timing(long children, long cpu)
{
  size_t n, i;
  long k;
  const struct pqv_case *cases = read_cases(&n);
  cpu_set_t set;
  make_stacks();
  CPU_ZERO(&set);
  CPU_SET((int)cpu, &set);
  if (sched_setaffinity(0, sizeof set, &set) != 0)
  {
    die("cannot pin to the CPU");
  }
  printf("sandbox\n");
  for (k = 0; k < children; k++)
  {
    uint64_t cpu_ns, wall_ns;
    struct results *out = sandboxed_run(cases, n, &cpu_ns, &wall_ns);
    printf("run %llu %llu", (unsigned long long)cpu_ns, (unsigned long long)wall_ns);
    for (i = 0; i < n; i++)
    {
      printf(" %d", (int)out->answer[i]);
    }
    printf("\n");
    free_results(out, n);
  }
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
    errno = EINVAL;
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
    if (argc == 3 && strcmp(argv[2], "check-plain") == 0)
    {
      return check_plain();
    }
    if (argc == 3 && strcmp(argv[2], "check") == 0)
    {
#if defined(__SANITIZE_ADDRESS__)
      return check_plain();
#else
      return RUNNING_ON_VALGRIND ? check_plain() : check_sandboxed();
#endif
    }
    if (argc == 5 && strcmp(argv[2], "time") == 0 && !RUNNING_ON_VALGRIND)
    {
      return timing(number(argv[3], 1, MAX_CHILDREN), number(argv[4], 0, CPU_SETSIZE - 1));
    }
  }
  errno = EINVAL;
  die("usage: run entries | run <portable|native> check | run <portable|native> check-plain | "
      "run <portable|native> time <children> <cpu>  (cases on stdin; time never under "
      "Valgrind)");
  return RUNNER_FAILED;
}
