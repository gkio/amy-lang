#!/usr/bin/env python3
"""Draws the picture of README.md into `images`, for a light and a dark page."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "benchmarks"))
import pictures

pictures.images = Path(__file__).resolve().parent / "images"
EDITORS = ["Amy Edit", "Sublime Text", "Zed"]
# Medians of runs in turns on a busy M1 Max with macOS 27, see the README for how.
PANELS = [
    ("Until the window is there", [274, 444, 470], lambda n: f"{n} ms"),
    ("Memory after the start", [89, 222, 167], lambda n: f"{n} MB"),
    ("From a key to the screen", [16, 22, 26], lambda n: f"{n} ms"),
    ("10 MB: processor time to open", [0.18, 1.93, 5.01], lambda n: f"{n:.2f} s"),
    ("100 MB: until the window is there", [285, 456, 1297], lambda n: f"{n:,} ms"),
    ("Scrolling: instructions for a step", [3.3, 11.6, 32.8], lambda n: f"{n:.1f} M"),
]
HEIGHT = 108
pictures.write("speed", 2 * HEIGHT - 22, pictures.columns([(title, list(zip(EDITORS, values)), show, 74) for title, values, show in PANELS], HEIGHT))
