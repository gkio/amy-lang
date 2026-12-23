#include <cstdint>
#include <cstdio>
static int64_t longest(int64_t limit) {
  int64_t best = 0, at = 0;
  for (int64_t i = 1; i < limit; i++) {
    int64_t n = i, steps = 0;
    while (n != 1) { n = n % 2 == 0 ? n / 2 : 3 * n + 1; steps++; }
    if (steps > best) { best = steps; at = i; }
  }
  return at;
}
int main() { printf("%lld", (long long)longest(1000000)); }
