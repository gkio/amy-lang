// A program that uses `shapes.amy`: linked with it, or with -DLATE loading it while it runs.
#include <dlfcn.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct { int32_t x, y; } Point;
typedef struct { uint8_t small; double wide; int16_t middle; } Mixed;

#define FUNCTIONS(F) \
  F(void, greet, (int32_t)) \
  F(Point, turned, (Point)) \
  F(Mixed, grown, (Mixed, double)) \
  F(int32_t, limited, (int32_t)) \
  F(int64_t, total, (int64_t *, int64_t)) \
  F(int64_t, arguments, (void)) \
  F(int64_t, item, (int64_t))

#ifdef LATE
#define DECLARE(result, name, parameters) static result(*name) parameters;
#else
#define DECLARE(result, name, parameters) result name parameters;
#endif
FUNCTIONS(DECLARE)

static void *work(void *unused) {
  greet(1);
  return 0;
}

int main(int count, char **arguments_) {
#ifdef LATE
  void *library = dlopen(LATE, RTLD_NOW);
  if (!library) return puts(dlerror());
#define FIND(result, name, parameters) name = (result(*) parameters)dlsym(library, #name);
  FUNCTIONS(FIND)
#endif
  greet(2);
  pthread_t threads[4];
  for (int i = 0; i < 4; i++) pthread_create(&threads[i], 0, work, 0);
  for (int i = 0; i < 4; i++) pthread_join(threads[i], 0);
  Point p = turned((Point){3, 4});
  Mixed before = {1, 2.5, 7}, after = grown(before, 2);
  int64_t items[] = {1, 2, 3, 4};
  fprintf(stderr, "%d %d, %d %g %d, %d %g, %d %d, %d, %d\n", p.x, p.y, after.small, after.wide, after.middle, before.small, before.wide, limited(5), limited(50), (int)total(items, 4), (int)arguments());
  if (count > 2) item(atoi(arguments_[2]));
#ifdef LATE
  dlclose(library);
#endif
  return 0;
}
