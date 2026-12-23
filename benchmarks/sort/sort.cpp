#include <cstdint>
#include <cstdio>
#include <utility>
#include <vector>
static void quicksort(std::vector<int64_t>& xs, int64_t low, int64_t high) {
  if (low >= high) return;
  const int64_t pivot = xs[(low + high) / 2];
  int64_t i = low, j = high;
  while (i <= j) {
    while (xs[i] < pivot) i++;
    while (xs[j] > pivot) j--;
    if (i <= j) { std::swap(xs[i], xs[j]); i++; j--; }
  }
  quicksort(xs, low, j);
  quicksort(xs, i, high);
}
int main() {
  std::vector<int64_t> xs;
  int64_t seed = 42;
  for (int i = 0; i < 5000000; i++) { seed = seed * 16807 % 2147483647; xs.push_back(seed); }
  quicksort(xs, 0, (int64_t)xs.size() - 1);
  int64_t check = 0;
  for (size_t i = 0; i < xs.size(); i += 1000) check = (check * 31 + xs[i]) % 1000000007;
  printf("%lld\n", (long long)check);
}
