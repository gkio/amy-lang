/* What `program.amy` calls, and what calls it back. */
#include <stdarg.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <pthread.h>
/* Adds up what `kinds` says: i int, u unsigned, l long long, d double, p pointer to an int64_t, n null. */
double sum(const char *kinds, ...) {
  va_list rest; double total = 0; va_start(rest, kinds);
  for (; *kinds; kinds++) switch (*kinds) {
    case 'i': total += va_arg(rest, int); break;
    case 'u': total += va_arg(rest, unsigned); break;
    case 'l': total += (double)va_arg(rest, long long); break;
    case 'd': total += va_arg(rest, double); break;
    case 'p': total += (double)*va_arg(rest, int64_t *); break;
    case 'n': total += va_arg(rest, void *) == NULL ? 1000 : -1000; break;
  }
  va_end(rest); return total;
}
/* Structs in front of what is not named: in registers, by their address or on the stack, and one that comes back in memory. */
struct point { double x, y; }; struct pair { int64_t a; int32_t b; }; struct wide { int64_t a, b, c; };
double weigh(struct point p, struct pair q, struct wide w, int count, ...) {
  va_list rest; double total = p.x + 2 * p.y + 4 * (double)q.a + 8 * q.b + (double)(w.a + w.b + w.c); va_start(rest, count);
  while (count--) total += va_arg(rest, double);
  va_end(rest); return total;
}
struct wide three(int count, ...) {
  va_list rest; struct wide w = {0, 0, 0}; va_start(rest, count);
  w.a = va_arg(rest, long long); w.b = va_arg(rest, long long); w.c = count;
  va_end(rest); return w;
}
typedef void (*Visit)(int64_t number, void *data);
static Visit visit; static void *user;
void set_visit(Visit v, void *data) { visit = v; user = data; }
bool has_visit(void) { return visit != NULL; }
void run_visits(int64_t count) { for (int64_t i = 0; i < count; i++) if (visit) visit(i, user); }
static void *thread(void *count) { run_visits((intptr_t)count); return NULL; }
/* With a stack of its own: glibc keeps those that it makes, which looks like a leak. */
void run_apart(int64_t count) {
  pthread_t t; pthread_attr_t own; void *stack; size_t size = 1 << 20;
  if (posix_memalign(&stack, 1 << 16, size)) abort();
  pthread_attr_init(&own); pthread_attr_setstack(&own, stack, size);
  pthread_create(&t, &own, thread, (void *)(intptr_t)count); pthread_join(t, NULL);
  pthread_attr_destroy(&own); free(stack);
}
int8_t small(int8_t (*f)(int8_t, uint8_t, bool), int a, int b, int c) { return f((int8_t)a, (uint8_t)b, (bool)c); }
int widened(int8_t (*f)(int8_t, uint8_t, bool), int a, int b, int c) { return f((int8_t)a, (uint8_t)b, (bool)c) * 2; }
bool flag(bool (*f)(uint16_t), int a) { return f((uint16_t)a); }
float many(float (*f)(float, double, int64_t, uint8_t *, int32_t, int32_t, int32_t, int32_t, int32_t, int32_t, int16_t, int16_t), uint8_t *p) { return f(0.5f, 0.25, 1, p, 2, 3, 4, 5, 6, 7, -8, 9); }
/* The same call as in `program.amy`, made by C. */
double sum_from_c(int64_t *cell) {
  return sum("idlidlidlidlidlidlpnu", 1, 0.5f, 1LL << 40, 2, 0.25, 2LL, true, 0.125, 3LL, false, 0.5f, 4LL, 5, 0.5f, 5LL, 6, 0.5f, 6LL, cell, NULL, 7u);
}
int version(void) { return VERSION; }
