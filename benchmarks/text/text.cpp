#include <cstdio>
#include <string>
#include <string_view>
#include <vector>
static std::string readFile(const char* path) {
  FILE* file = fopen(path, "rb");
  fseek(file, 0, SEEK_END);
  std::string text(ftell(file), '\0');
  rewind(file);
  text.resize(fread(text.data(), 1, text.size(), file));
  fclose(file);
  return text;
}
int main(int, char** args) {
  const std::string text = readFile(args[1]);
  long found = 0;
  for (size_t at = text.find("the"); at != std::string::npos; at = text.find("the", at + 1)) found++;
  printf("%ld\n", found);
  std::string replaced;
  size_t from = 0;
  for (size_t at; (at = text.find("an", from)) != std::string::npos; from = at + 2) replaced.append(text, from, at - from).append("the");
  replaced.append(text, from);
  printf("%zu\n", replaced.size());
  const std::string_view part = std::string_view(text).substr(0, 20000000);
  std::vector<std::string> words;
  from = 0;
  for (size_t at; (at = part.find(' ', from)) != std::string_view::npos; from = at + 1) words.emplace_back(part.substr(from, at - from));
  words.emplace_back(part.substr(from));
  size_t longest = 0;
  for (const auto& word : words) if (word.size() > longest) longest = word.size();
  printf("%zu\n%zu\n", words.size(), longest);
}
