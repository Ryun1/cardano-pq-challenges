/*
 * emubox: the judge's launcher for the emulated aarch64 run (ckit::emulate).
 * Judge code, never linked with a tree. x86_64 Linux only.
 *
 *   emubox <emulator> <args...>     < cases
 *
 * Under qemu-aarch64 user-mode emulation a guest `svc` becomes a host
 * system call, and the static checks cannot rule out instructions hidden
 * behind computed jumps. So the emulator runs under a seccomp allowlist
 * that lets it do this one job (load a static guest, run its threads,
 * read the cases, write the answers) and nothing a hostile guest could use
 * to outlive the run or reach the judge: no new processes, no signals to
 * anyone else, no writes but to stdout and stderr, no files opened for
 * writing, no sockets, no ptrace, no scheduling or priority changes.
 *
 * In order: PR_SET_NO_NEW_PRIVS; every descriptor above 2 closed; the
 * filter (architecture checked, x32 refused, default: kill the process);
 * execve of the emulator with an empty environment (qemu reads QEMU_*
 * variables: none reach it). The filter is inherited across that execve
 * and any later one, so whatever the emulator or the guest executes stays
 * under it.
 *
 * Exit status: the emulator's, or EMUBOX_FAILED (125) when the launcher
 * itself fails before the exec (the judge's failure, not the candidate's).
 * A process the filter kills dies of SIGSYS.
 *
 * Each entry, and why the emulator needs it, is in FIX-NOTES.md; the list
 * was taken from `strace -f` of qemu-aarch64-static 8.2 running the
 * baseline's static aarch64 runner on the verify cases and the
 * whole differential set, and of a crashing guest, on GitHub's
 * ubuntu-24.04 runner (plus ioctl TCGETS for a character-device stdout and
 * tgkill to itself, which those traces did not need).
 *
 * SPDX-License-Identifier: Apache-2.0
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/audit.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <sched.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/prctl.h>
#include <sys/resource.h>
#include <sys/syscall.h>
#include <sys/ioctl.h>
#include <unistd.h>

#define EMUBOX_FAILED 125

#define ARG_LO(i) (offsetof(struct seccomp_data, args) + 8 * (i))
#define ARG_HI(i) (offsetof(struct seccomp_data, args) + 8 * (i) + 4)
#define LOAD(off) BPF_STMT(BPF_LD | BPF_W | BPF_ABS, (off))
#define RET(v) BPF_STMT(BPF_RET | BPF_K, (v))
#define ALLOW RET(SECCOMP_RET_ALLOW)
#define KILL RET(SECCOMP_RET_KILL_PROCESS)
/* if nr == n: fall through to the next instruction, else skip `skip` */
#define IF_NR(n, skip) BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, (n), 0, (skip))
#define ALLOW_NR(n) IF_NR(n, 1), ALLOW

#ifndef __O_TMPFILE
#define __O_TMPFILE 020000000
#endif
/* An open that could create, truncate or write a file. */
#define WRITE_FLAGS (O_WRONLY | O_RDWR | O_CREAT | O_TRUNC | O_APPEND | __O_TMPFILE)
/* The flags every thread qemu creates (its own and the guest's) carries. */
#define THREAD_FLAGS (CLONE_VM | CLONE_THREAD | CLONE_SIGHAND)

static void fail(const char *what)
{
  perror(what);
  _exit(EMUBOX_FAILED);
}

int main(int argc, char **argv)
{
  if (argc < 2 || argv[1][0] != '/')
  {
    fprintf(stderr, "usage: emubox /path/to/emulator [args...]\n");
    return EMUBOX_FAILED;
  }
  if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0)
  {
    fail("emubox: PR_SET_NO_NEW_PRIVS");
  }
  if (syscall(SYS_close_range, 3, ~0U, 0) != 0)
  {
    for (int fd = 3; fd < 65536; fd++)
    {
      close(fd);
    }
  }
  /* No core files: a process the filter kills would otherwise leave one
   * (written by the kernel, in the working directory). */
  struct rlimit nocore = {0, 0};
  if (setrlimit(RLIMIT_CORE, &nocore) != 0)
  {
    fail("emubox: RLIMIT_CORE");
  }
  /* The launcher's pid is the emulator's (execve keeps it): signals may go
   * to its own threads only. */
  const unsigned pid = (unsigned)getpid();
  struct sock_filter f[] = {
      LOAD(offsetof(struct seccomp_data, arch)),
      BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, AUDIT_ARCH_X86_64, 1, 0),
      KILL,
      LOAD(offsetof(struct seccomp_data, nr)),
      BPF_JUMP(BPF_JMP | BPF_JGE | BPF_K, 0x40000000, 0, 1), /* x32 */
      KILL,
      /* Memory, signals among its own threads, time, identity. */
      ALLOW_NR(__NR_read),
      ALLOW_NR(__NR_pread64),
      ALLOW_NR(__NR_mmap),
      ALLOW_NR(__NR_mprotect),
      ALLOW_NR(__NR_munmap),
      ALLOW_NR(__NR_mremap),
      ALLOW_NR(__NR_madvise),
      ALLOW_NR(__NR_brk),
      ALLOW_NR(__NR_rt_sigaction),
      ALLOW_NR(__NR_rt_sigprocmask),
      ALLOW_NR(__NR_rt_sigreturn),
      ALLOW_NR(__NR_rt_sigsuspend), /* qemu waits there for its re-raised signal */
      ALLOW_NR(__NR_futex),
      ALLOW_NR(__NR_set_robust_list),
      ALLOW_NR(__NR_set_tid_address),
      ALLOW_NR(__NR_rseq),
      ALLOW_NR(__NR_arch_prctl),
      ALLOW_NR(__NR_exit),
      ALLOW_NR(__NR_exit_group),
      ALLOW_NR(__NR_getpid),
      ALLOW_NR(__NR_gettid),
      ALLOW_NR(__NR_getuid),
      ALLOW_NR(__NR_geteuid),
      ALLOW_NR(__NR_getgid),
      ALLOW_NR(__NR_getegid),
      ALLOW_NR(__NR_uname),
      ALLOW_NR(__NR_getrandom),
      ALLOW_NR(__NR_clock_gettime),
      ALLOW_NR(__NR_clock_nanosleep),
      ALLOW_NR(__NR_sysinfo),
      /* Reading files (the emulator's /proc/self lookups). */
      ALLOW_NR(__NR_fstat),
      ALLOW_NR(__NR_newfstatat),
      ALLOW_NR(__NR_readlink),
      ALLOW_NR(__NR_readlinkat),
      ALLOW_NR(__NR_lseek),
      ALLOW_NR(__NR_close),
      ALLOW_NR(__NR_getcwd),
      /* The emulator's own exec (the filter stays on whatever it runs). */
      ALLOW_NR(__NR_execve),
      /* write: stdout and stderr only. */
      IF_NR(__NR_write, 5),
      LOAD(ARG_LO(0)),
      BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, 1, 2, 0),
      BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, 2, 1, 0),
      KILL,
      ALLOW,
      /* openat: read-only (no write, create, truncate, append, tmpfile). */
      IF_NR(__NR_openat, 4),
      LOAD(ARG_LO(2)),
      BPF_JUMP(BPF_JMP | BPF_JSET | BPF_K, WRITE_FLAGS, 0, 1),
      KILL,
      ALLOW,
      /* ioctl: TCGETS only (glibc's isatty on a stdout that is a character
       * device, /dev/null say; it only reads the terminal's settings). */
      IF_NR(__NR_ioctl, 4),
      LOAD(ARG_LO(1)),
      BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, TCGETS, 1, 0),
      KILL,
      ALLOW,
      /* clone: threads only (a new process would outlive the run). */
      IF_NR(__NR_clone, 5),
      LOAD(ARG_LO(0)),
      BPF_STMT(BPF_ALU | BPF_AND | BPF_K, THREAD_FLAGS),
      BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, THREAD_FLAGS, 1, 0),
      KILL,
      ALLOW,
      /* clone3 cannot be inspected (its flags are in memory): libc falls
       * back to clone on ENOSYS. */
      IF_NR(__NR_clone3, 1),
      RET(SECCOMP_RET_ERRNO | ENOSYS),
      /* kill: this process only (qemu re-raises a guest's fatal signal on
       * itself to die of it). */
      IF_NR(__NR_kill, 4),
      LOAD(ARG_LO(0)),
      BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, pid, 1, 0),
      KILL,
      ALLOW,
      /* tgkill: this process's own threads only. */
      IF_NR(__NR_tgkill, 4),
      LOAD(ARG_LO(0)),
      BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, pid, 1, 0),
      KILL,
      ALLOW,
      /* prlimit64: reading any limit of this process; setting only its
       * core-file limit (qemu zeroes it before it re-raises a guest's fatal
       * signal), whose hard limit the launcher has made 0, so it can only
       * stay 0. */
      IF_NR(__NR_prlimit64, 11),
      LOAD(ARG_LO(0)), /* pid 0: this process */
      BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, 0, 0, 9),
      LOAD(ARG_HI(0)),
      BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, 0, 0, 7),
      LOAD(ARG_LO(2)), /* no new limit */
      BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, 0, 0, 2),
      LOAD(ARG_HI(2)),
      BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, 0, 2, 0),
      LOAD(ARG_LO(1)), /* a new limit: RLIMIT_CORE only */
      BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, RLIMIT_CORE, 0, 1),
      ALLOW,
      KILL, /* also the default: anything not named above */
  };
  struct sock_fprog prog = {.len = sizeof f / sizeof f[0], .filter = f};
  if (syscall(SYS_seccomp, SECCOMP_SET_MODE_FILTER, 0, &prog) != 0)
  {
    fail("emubox: seccomp");
  }
  char *env[] = {NULL};
  execve(argv[1], argv + 1, env);
  fail("emubox: execve");
  return EMUBOX_FAILED;
}
