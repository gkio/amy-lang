#!/usr/bin/env python3
"""Makes 1,000 files of 25 KB, about which show.amy and rust/ report 100,000 problems: files.py FOLDER"""
import pathlib
import random
import sys

random.seed(1)
folder = pathlib.Path(sys.argv[1])
folder.mkdir(parents=True, exist_ok=True)
WORDS = "const let value total items return function length import from export sum index".split()
for i in range(1000):
    lines, size = [], 0
    while size < 25000:
        lines.append(" " * random.choice([0, 2, 4, 6]) + " ".join(random.choice(WORDS) for _ in range(random.randint(0, 9))) + "\n")
        size += len(lines[-1])
    (folder / f"f{i}.ts").write_text("".join(lines))
