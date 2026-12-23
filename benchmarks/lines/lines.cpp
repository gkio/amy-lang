#include <cstdint>
#include <iostream>
int main() {
  for (int64_t i = 0; i < 2000000; i++) std::cout << i << ' ' << i * i << '\n';
}
