#!/usr/bin/env python3
"""Draws the pictures of README.md into `images`, each for a light and a dark page."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "benchmarks"))
import pictures

pictures.images = Path(__file__).resolve().parent / "images"
TOOLS = ["AmyBuild", "Bun", "esbuild", "Rsbuild", "Vite"]
# 1,000 React components in TypeScript, medians of runs in turns on an M1 Max with macOS 27: `benchmarks/amybuild/compare.mjs --react`
# with 3 rounds of 12 edits, and 7 builds of each. esbuild has no server that changes a page in place.
DEV = [
    ("First page", [105, 166, None, 395, 1013], lambda n: f"{n:,} ms"),
    ("Edit to changed page", [1.4, 2.7, None, 74, 65], lambda n: f"{n:g} ms"),
    ("Memory of the server", [26, 115, None, 392, 345], lambda n: f"{n} MiB"),
]
BUILD = [
    ("Time of a build", [38, 42, 62, 273, 211], lambda n: f"{n} ms"),
    ("Memory of a build", [27, 73, 131, 244, 195], lambda n: f"{n} MiB"),
    ("Size of the result", [417, 405, 482, 498, 423], lambda n: f"{n} kB"),
]
# What happens, step by step: a title and two lines below it.
STEPS = [
    ("From saving a file to the page", [
        ("The system tells", "which file has changed,", "nobody looks for it"),
        ("Only that file", "is read again, and its", "types are taken out"),
        ("One message", "takes the module to the", "page, over a WebSocket"),
        ("React draws it again", "and the state of the", "component stays"),
    ]),
    ("From a folder to files for a server", [
        ("Many files at once", "are read, each as soon", "as somebody imports it"),
        ("Only what is used", "stays, the rest of its", "module goes away"),
        ("Short names", "and shorter ways to", "write the same"),
        ("Few files", "with a hash in the name,", "to be kept for ever"),
    ]),
]
BOX, GAP, HIGH, ROW = 188, 26, 76, 128


def bars(name, panels):
    count = sum(value is not None for value in panels[0][1])
    height = 24 + count * 20 + 2
    pictures.write(name, height, pictures.columns([
        (title, [(tool, value) for tool, value in zip(TOOLS, values) if value is not None], show, 62) for title, values, show in panels], height))


def steps(colors):
    for row, (title, boxes) in enumerate(STEPS):
        top = row * ROW
        yield pictures.text(0, top + 12, title, colors["ink"], 13, 600)
        for i, (head, *lines) in enumerate(boxes):
            x, y = i * (BOX + GAP), top + 24
            yield f'<rect x="{x + .5}" y="{y + .5}" width="{BOX - 1}" height="{HIGH - 1}" rx="8" fill="{colors["box"]}" stroke="{colors["line"]}"/>'
            yield pictures.text(x + 14, y + 24, head, colors["amy"], 13, 600)
            for k, line in enumerate(lines):
                yield pictures.text(x + 14, y + 43 + k * 17, line, colors["quiet"])
            if i > 0:
                middle = y + HIGH / 2
                yield (f'<path d="M{x - GAP + 6} {middle:g}h{GAP - 13}m-4 -4l4 4l-4 4" fill="none" stroke="{colors["quiet"]}" stroke-width="1.5"'
                       f' stroke-linecap="round" stroke-linejoin="round"/>')


pictures.images.mkdir(exist_ok=True)
bars("dev", DEV)
bars("build", BUILD)
pictures.write("steps", ROW + 24 + HIGH, steps)
