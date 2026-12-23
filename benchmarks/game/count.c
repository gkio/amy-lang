/* Counts what a program asks the system for, on macOS: put it into DYLD_INSERT_LIBRARIES. The program must not be
   signed against that, as Bun is. When the program ends, the numbers go to the file in COUNT. */
#include <fcntl.h>
#include <malloc/malloc.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/uio.h>
#include <unistd.h>
static atomic_long allocations, bytes, writes;
static void *count_malloc(size_t n) { allocations++; bytes += (long)n; return malloc(n); }
static void *count_calloc(size_t a, size_t b) { allocations++; bytes += (long)(a * b); return calloc(a, b); }
static void *count_realloc(void *p, size_t n) { allocations++; bytes += (long)n; return realloc(p, n); }
static ssize_t count_write(int f, const void *p, size_t n) { writes++; return write(f, p, n); }
static ssize_t count_writev(int f, const struct iovec *v, int n) { writes++; return writev(f, v, n); }
#define REPLACE(new, old) \
  __attribute__((used, section("__DATA,__interpose"))) static struct { const void *a, *b; } instead_##old = { (const void *)new, (const void *)old };
REPLACE(count_malloc, malloc) REPLACE(count_calloc, calloc) REPLACE(count_realloc, realloc)
REPLACE(count_write, write) REPLACE(count_writev, writev)
__attribute__((destructor)) static void end(void) {
  int file = open(getenv("COUNT"), O_WRONLY | O_CREAT | O_TRUNC, 0644);
  if (file < 0) return;
  dprintf(file, "%ld %ld %ld\n", atomic_load(&allocations), atomic_load(&bytes), atomic_load(&writes));
  close(file);
}
