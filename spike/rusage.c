/* Does wait4's ru_utime + ru_stime of a child agree with the child's own
 * CLOCK_PROCESS_CPUTIME_ID read just before it exits? */
#define _GNU_SOURCE
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
static uint64_t ns(clockid_t c) { struct timespec t; clock_gettime(c, &t); return (uint64_t)t.tv_sec * 1000000000u + (uint64_t)t.tv_nsec; }
int main(int argc, char **argv)
{
  long iters = argc > 1 ? atol(argv[1]) : 30000000;
  int reps = argc > 2 ? atoi(argv[2]) : 10;
  volatile uint64_t *shm = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
  for (int r = 0; r < reps; r++)
  {
    pid_t p = fork();
    if (p == 0)
    {
      volatile uint64_t x = 0;
      for (long i = 0; i < iters; i++) x += (uint64_t)i * 2654435761u;
      shm[0] = ns(CLOCK_PROCESS_CPUTIME_ID);
      _exit(0);
    }
    struct rusage ru; int st;
    wait4(p, &st, 0, &ru);
    uint64_t ru_ns = ((uint64_t)ru.ru_utime.tv_sec + (uint64_t)ru.ru_stime.tv_sec) * 1000000000u + ((uint64_t)ru.ru_utime.tv_usec + (uint64_t)ru.ru_stime.tv_usec) * 1000u;
    printf("clock %llu ns  wait4 %llu ns  diff %+lld ns  (utime %ld us stime %ld us)\n", (unsigned long long)shm[0], (unsigned long long)ru_ns, (long long)ru_ns - (long long)shm[0], (long)(ru.ru_utime.tv_sec*1000000+ru.ru_utime.tv_usec), (long)(ru.ru_stime.tv_sec*1000000+ru.ru_stime.tv_usec));
  }
  return 0;
}
