// How much room each array has in the end. `amy profile without growth` puts this next to a program twice: with AMY_NOTE it
// writes that down, in the order in which the arrays first ask for memory. Without it, the program looks there before they
// grow. The second half stays zero, for the program that is to know nothing.
#include <fcntl.h>
#include <stdint.h>
#include <sys/mman.h>
#include <unistd.h>

enum { MOST = 1 << 26 };

int64_t *amy_rooms, amy_known;

__attribute__((constructor)) static void begin(void) {
  int file = open(AMY_ROOMS, O_RDWR | O_CREAT, 0600);
  if (file < 0 || ftruncate(file, 2 * MOST * sizeof *amy_rooms)) _exit(98);
  amy_rooms = mmap(0, 2 * MOST * sizeof *amy_rooms, PROT_READ | PROT_WRITE, MAP_SHARED, file, 0);
  if (amy_rooms == MAP_FAILED) _exit(98);
  close(file);
}

#ifdef AMY_NOTE
static struct { uint64_t items; int64_t number; } places[MOST];
static int64_t filled;

void amy_grown(uint64_t old, int64_t had, uint64_t new, int64_t room) {
  // The place of an array is never taken out, only taken over by the next one there.
  int64_t number = had > 0 ? -1 : amy_known++;
  for (uint64_t at = old * 0x9E3779B97F4A7C15 >> 38; number < 0; at = (at + 1) % MOST) {
    // Memory that did not come from here.
    if (!places[at].items) return;
    if (places[at].items == old) number = places[at].number;
  }
  if (number >= MOST || filled > MOST / 2) return;
  uint64_t at = new * 0x9E3779B97F4A7C15 >> 38;
  while (places[at].items && places[at].items != new) at = (at + 1) % MOST;
  filled += !places[at].items;
  places[at].items = new, places[at].number = number;
  amy_rooms[number] = room;
}
#endif
