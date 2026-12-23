/* What calls.* call. All four languages use the same library. */
#include <stdarg.h>
#include <stdint.h>
int64_t add(int64_t a, int64_t b) { return a + b; }
int64_t sum(int32_t count, ...) {
  va_list rest;
  va_start(rest, count);
  int64_t total = 0;
  for (int32_t i = 0; i < count; i++) total += va_arg(rest, int64_t) + (int64_t)va_arg(rest, double);
  va_end(rest);
  return total;
}
/* For languages that cannot call `sum`, and for a fair comparison in the others. */
int64_t sum_fixed(int64_t a, double b, int64_t c, double d) { return sum(2, a, b, c, d); }
void visit(int64_t count, void (*f)(int64_t, int64_t *), int64_t *data) { for (int64_t i = 0; i < count; i++) f(i, data); }
/* For ends.amy. `bumped` starts over. */
static int64_t count;
void bump(void) { count++; }
int64_t bumped(void) { int64_t was = count; count = 0; return was; }
