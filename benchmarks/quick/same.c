// Maps begin with a random number. Here it is always the same, so that a program needs the same number of instructions each time.
#include <stddef.h>
static int same(unsigned char *to, size_t size) {
  for (size_t i = 0; i < size; i++) to[i] = i * 151 + 43;
  return 0;
}
int getentropy(void *to, size_t size);
__attribute__((used, section("__DATA,__interpose"))) static struct { const void *ours, *theirs; } instead = { same, getentropy };
