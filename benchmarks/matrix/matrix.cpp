// Multiplies arrays of arrays, with the loops as they are usually written.
#include <cstdint>
#include <cstdio>
#include <vector>
using Matrix = std::vector<std::vector<int32_t>>;
Matrix matrix(size_t n, int32_t seed) {
  Matrix rows; uint32_t x = seed;
  for (size_t i = 0; i < n; i++) { std::vector<int32_t> row; for (size_t j = 0; j < n; j++) { x = x * 1103515245u + 12345u; row.push_back((int32_t)x >> 16 & 1023); } rows.push_back(row); }
  return rows;
}
void multiply(const Matrix& a, const Matrix& b, Matrix& c, size_t n) {
  for (size_t i = 0; i < n; i++) for (size_t k = 0; k < n; k++) for (size_t j = 0; j < n; j++) c[i][j] += a[i][k] * b[k][j];
}
int main() {
  size_t n = 512; auto a = matrix(n, 1), b = matrix(n, 2); Matrix c(n, std::vector<int32_t>(n));
  for (int r = 0; r < 4; r++) multiply(a, b, c, n);
  int64_t sum = 0; for (auto& row : c) for (auto x : row) sum += x; printf("%lld\n", (long long)sum);
}
