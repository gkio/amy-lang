// launch PROGRAM ARGS...: runs it and says on standard error how many microseconds of processor time and how many KiB at
// its peak it needed. On Linux, a process starts with the peak of the one that started it, so that one has to be small.
#include <stdio.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <unistd.h>

int main(int argc, char **argv) {
    (void)argc;
    pid_t child = vfork();
    if (child == 0) {
        execv(argv[1], argv + 1);
        _exit(127);
    }
    int status;
    struct rusage used;
    wait4(child, &status, 0, &used);
#ifdef __APPLE__
    used.ru_maxrss /= 1024;
#endif
    long us = (used.ru_utime.tv_sec + used.ru_stime.tv_sec) * 1000000L + used.ru_utime.tv_usec + used.ru_stime.tv_usec;
    fprintf(stderr, "%ld %ld\n", us, used.ru_maxrss);
    return WIFEXITED(status) ? WEXITSTATUS(status) : 1;
}
