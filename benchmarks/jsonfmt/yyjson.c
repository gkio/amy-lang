// Formats a file again and again: `yyjson <samples> <rounds> <file> <out>`. See bench.amy. yyjson reads the text into a
// tree, with numbers and strings as they were written only for numbers (YYJSON_READ_NUMBER_AS_RAW).
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
#include "yyjson.h"

static long long worked(void) {
  struct timespec time;
  clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &time);
  return time.tv_sec * 1000000000LL + time.tv_nsec;
}

int main(int count, char **words) {
  FILE *file = fopen(words[3], "rb");
  fseek(file, 0, SEEK_END);
  size_t size = ftell(file), length = 0;
  rewind(file);
  char *text = malloc(size);
  if (fread(text, 1, size, file) != size) return 1;
  char *out = NULL;
  for (int sample = atoi(words[1]); sample > 0; sample--) {
    long long start = worked();
    for (int round = atoi(words[2]); round > 0; round--) {
      free(out);
      yyjson_doc *doc = yyjson_read(text, size, YYJSON_READ_NUMBER_AS_RAW);
      if (!doc) return 1;
      out = yyjson_write(doc, YYJSON_WRITE_PRETTY_TWO_SPACES | YYJSON_WRITE_NEWLINE_AT_END, &length);
      yyjson_doc_free(doc);
    }
    printf("%lld\n", worked() - start);
  }
  file = fopen(words[4], "wb");
  return fwrite(out, 1, length, file) != length || fclose(file) != 0;
}
