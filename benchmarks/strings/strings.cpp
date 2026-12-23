#include <cstdint>
#include <cstdio>
#include <string>
#include <string_view>
#include <vector>
int main() {
  std::vector<std::string> words;
  for (int64_t i = 0; i < 3000000; i++) words.push_back("user-" + std::to_string(i % 1000) + ":" + std::to_string(i));
  int64_t bytes = 0, matches = 0;
  for (const auto& word : words) {
    bytes += word.size();
    if (std::string_view(word).substr(0, 7) == "user-42") matches++;
  }
  printf("%lld %lld\n", (long long)bytes, (long long)matches);
}
