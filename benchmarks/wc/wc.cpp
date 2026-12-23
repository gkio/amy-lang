#include <cstdio>
#include <string>
static std::string readFile(const char* path) {
  FILE* file = fopen(path, "rb");
  fseek(file, 0, SEEK_END);
  std::string text(ftell(file), '\0');
  rewind(file);
  text.resize(fread(text.data(), 1, text.size(), file));
  fclose(file);
  return text;
}
struct Counts { long lines, words, bytes; };
static Counts count(const std::string& text) {
  Counts counts{0, 0, (long)text.size()};
  bool inWord = false;
  for (unsigned char byte : text) {
    if (byte == '\n') counts.lines++;
    const bool space = byte == ' ' || (byte >= 9 && byte <= 13);
    if (inWord && space) counts.words++;
    inWord = !space;
  }
  if (inWord) counts.words++;
  return counts;
}
int main(int, char** args) {
  const Counts counts = count(readFile(args[1]));
  printf("%ld %ld %ld %s\n", counts.lines, counts.words, counts.bytes, args[1]);
}
