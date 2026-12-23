// `json read|show <times> <file>` with simdjson On-Demand, straight into structs. `show` is only there to compare the result.
#include "simdjson.h"
#include <cstdio>
#include <cstdlib>
#include <optional>
#include <string>
#include <unordered_map>
#include <vector>

using value = simdjson::ondemand::value;
inline void read(value v, bool& to) { to = v.get_bool(); }
inline void read(value v, int64_t& to) { to = v.get_int64(); }
inline void read(value v, double& to) { to = v.get_double(); }
inline void read(value v, std::string& to) { std::string_view text = v.get_string(); to = text; }
template <class T> void read(value v, std::optional<T>& to);
template <class T> void read(value v, std::vector<T>& to);
template <class T> void read(value v, std::unordered_map<std::string, T>& to);
inline void show(bool v) { printf(v ? "true" : "false"); }
inline void show(int64_t v) { printf("%lld", (long long)v); }
inline void show(double v) { printf("%.17g", v); }
inline void show(const std::string& v) {
  putchar('"');
  for (unsigned char c : v) if (c < ' ' || c == '"' || c == '\\') printf("\\u%04x", c); else putchar(c);
  putchar('"');
}
template <class T> void show(const std::optional<T>& v);
template <class T> void show(const std::vector<T>& v);
template <class T> void show(const std::unordered_map<std::string, T>& v);
#include TYPES
template <class T> void read(value v, std::optional<T>& to) {
  if (v.is_null()) to.reset(); else read(v, to.emplace());
}
template <class T> void read(value v, std::vector<T>& to) {
  for (auto item : v.get_array()) read(item.value(), to.emplace_back());
}
template <class T> void read(value v, std::unordered_map<std::string, T>& to) {
  for (auto field : v.get_object()) { std::string_view key = field.unescaped_key(); read(field.value(), to[std::string(key)]); }
}
template <class T> void show(const std::optional<T>& v) { if (v) show(*v); else printf("null"); }
template <class T> void show(const std::vector<T>& v) {
  const char* before = "[";
  for (const auto& item : v) { printf("%s", before); show(item); before = ","; }
  printf(v.empty() ? "[]" : "]");
}
template <class T> void show(const std::unordered_map<std::string, T>& v) {
  const char* before = "{";
  for (const auto& [key, item] : v) { printf("%s", before); show(key); putchar(':'); show(item); before = ","; }
  printf(v.empty() ? "{}" : "}");
}

int main(int, char** args) {
  simdjson::ondemand::parser parser;
  auto text = simdjson::padded_string::load(args[3]).value();
  for (int i = atoi(args[2]); i >= 0; i--) {
    Root root;
    auto document = parser.iterate(text);
    read(document.get_value(), root);
    asm volatile("" : : "r"(&root) : "memory");
    if (i == 0 && args[1][0] == 's') show(root);
  }
}
