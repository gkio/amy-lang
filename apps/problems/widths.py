#!/usr/bin/env python3
"""Writes `widths.amy`: how many columns of a terminal a character takes. Needs the network.

python3 apps/problems/widths.py > apps/problems/widths.amy
"""
import urllib.request

BASE = "https://www.unicode.org/Public/18.0.0/ucd/"
LAST = 0x110000


def ranges(path, wanted):
    for line in urllib.request.urlopen(BASE + path).read().decode().splitlines():
        fields = [field.strip() for field in line.split("#")[0].split(";")]
        if len(fields) < 2 or fields[1] not in wanted:
            continue
        first, _, last = fields[0].partition("..")
        yield int(first, 16), int(last or first, 16)


widths = bytearray([1]) * LAST
for first, last in ranges("EastAsianWidth.txt", {"W", "F"}):
    for c in range(first, last + 1):
        widths[c] = 2
# Marks that sit on the letter before them, what only formats, and the later parts of a Hangul syllable.
for first, last in ranges("extracted/DerivedGeneralCategory.txt", {"Mn", "Me", "Cf"}):
    for c in range(first, last + 1):
        widths[c] = 0
for first, last in [(0x1160, 0x11FF), (0xD7B0, 0xD7FF)]:
    for c in range(first, last + 1):
        widths[c] = 0
# These format, and can be seen all the same.
for c in [0xAD, *range(0x600, 0x605), 0x6DD, 0x110BD, 0x110CD]:
    widths[c] = 1

starts = [c << 2 | widths[c] for c in range(LAST) if c == 0 or widths[c] != widths[c - 1]]
print("//! Made by `widths.py` from Unicode 18. Do not change it by hand.\n")
print("/// Where another width begins: the character times 4, plus its width of 0, 1 or 2.")
print("export const WIDTHS: u32[] = [")
row = "  "
for start in starts:
    if len(row) + len(str(start)) + 2 > 160:
        print(row.rstrip())
        row = "  "
    row += f"{start}, "
print(row.rstrip(", "))
print("]")
