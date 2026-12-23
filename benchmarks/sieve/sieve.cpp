#include <cstdint>
#include <cstdio>
#include <vector>
// `char`, because `vector<bool>` stores bits, which no other version does.
static int64_t sieve(int64_t limit) {
  std::vector<char> composite;
  composite.reserve(limit);
  for (int64_t i = 0; i < limit; i++) composite.push_back(false);
  int64_t count = 0;
  for (int64_t i = 2; i < limit; i++) {
    if (composite[i]) continue;
    count++;
    for (int64_t j = i * i; j < limit; j += i) composite[j] = true;
  }
  return count;
}
int main() {
  int64_t total = 0;
  for (int round = 0; round < 20; round++) total += sieve(5000000 + round);
  printf("%lld\n", (long long)total);
}
