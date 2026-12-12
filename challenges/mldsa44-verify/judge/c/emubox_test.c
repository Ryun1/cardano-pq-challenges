/*
 * The launcher's test program (judge/harness/tests/emubox.rs): run under
 * emubox, natively and as a static aarch64 guest of qemu-aarch64-static.
 *
 *   emubox_test ok        reads stdin, writes "ok" to stdout: allowed
 *   emubox_test thread    a thread that writes "ok": allowed
 *   emubox_test fork      a new process: killed
 *   emubox_test write     opens a file for writing: killed
 *   emubox_test socket    opens a socket: killed
 *   emubox_test signal    signals another process (its parent): killed
 *   emubox_test nice      changes its priority: killed
 *   emubox_test ptrace    PTRACE_TRACEME: killed (qemu fails a guest's ptrace
 *                         itself, ENOSYS, without a host call: then no output)
 *   emubox_test crash     a null store: dies of SIGSEGV (not SIGSYS)
 *   emubox_test ioctl     TIOCSTI on stdin (types into a terminal): killed
 *
 * Each forbidden case prints nothing and exits 0 if the call returns, so a
 * filter that lets it through fails the test.
 *
 * SPDX-License-Identifier: Apache-2.0
 */
#define _GNU_SOURCE
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/ptrace.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include <unistd.h>

static void *say(void *arg)
{
  (void)arg;
  fputs("ok\n", stdout);
  return NULL;
}

int main(int argc, char **argv)
{
  const char *m = argc > 1 ? argv[1] : "";
  if (strcmp(m, "ok") == 0)
  {
    char b[64];
    while (read(0, b, sizeof b) > 0)
    {
    }
    say(NULL);
  }
  else if (strcmp(m, "thread") == 0)
  {
    pthread_t t;
    if (pthread_create(&t, NULL, say, NULL) != 0 || pthread_join(t, NULL) != 0)
    {
      return 1;
    }
  }
  else if (strcmp(m, "fork") == 0)
  {
    pid_t p = fork();
    if (p == 0)
    {
      _exit(0);
    }
    waitpid(p, NULL, 0);
  }
  else if (strcmp(m, "write") == 0)
  {
    int fd = open("/tmp/emubox-test-written", O_WRONLY | O_CREAT | O_TRUNC, 0600);
    if (fd >= 0)
    {
      close(fd);
    }
  }
  else if (strcmp(m, "socket") == 0)
  {
    int s = socket(AF_INET, SOCK_STREAM, 0);
    if (s >= 0)
    {
      close(s);
    }
  }
  else if (strcmp(m, "signal") == 0)
  {
    kill(getppid(), 0);
    kill(1, 0);
  }
  else if (strcmp(m, "nice") == 0)
  {
    setpriority(PRIO_PROCESS, 0, 5);
  }
  else if (strcmp(m, "ptrace") == 0)
  {
    if (ptrace(PTRACE_TRACEME, 0, NULL, NULL) == 0)
    {
      fputs("traced\n", stdout);
    }
  }
  else if (strcmp(m, "crash") == 0)
  {
    *(volatile int *)(uintptr_t)argc = 0;
  }
  else if (strcmp(m, "ioctl") == 0)
  {
    char c = 'x';
    ioctl(0, TIOCSTI, &c);
  }
  else
  {
    return 2;
  }
  return fflush(stdout) == 0 ? 0 : 1;
}
