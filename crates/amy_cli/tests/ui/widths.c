// Counts how often a program has Core Text find the glyphs of a text, and which of the results it frees. See `ui.rs`.
#include <CoreText/CoreText.h>
#include <stdio.h>

static const void *alive[10000];
static int made, freed, late;

static int placeOf(const void *typesetter) {
  int at = 0;
  while (at < made && alive[at] != typesetter) at++;
  return at;
}

static CTTypesetterRef create(CFAttributedStringRef text) {
  CTTypesetterRef typesetter = CTTypesetterCreateWithAttributedString(text);
  if (made < 10000) alive[made++] = typesetter;
  return typesetter;
}

static CFIndex breakAt(CTTypesetterRef typesetter, CFIndex start, double width) {
  if (placeOf(typesetter) == made) late++;
  return CTTypesetterSuggestLineBreak(typesetter, start, width);
}

static void release(CFTypeRef thing) {
  int at = thing ? placeOf(thing) : made;
  if (at < made) { alive[at] = 0; freed++; }
  CFRelease(thing);
}

__attribute__((destructor)) static void tell(void) { printf("made %d, freed %d, used after that %d\n", made, freed, late); }

__attribute__((used, section("__DATA,__interpose"))) static const struct { const void *mine, *theirs; } instead[] = {
  { create, CTTypesetterCreateWithAttributedString }, { breakAt, CTTypesetterSuggestLineBreak }, { release, CFRelease },
};
