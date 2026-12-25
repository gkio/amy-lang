#!/usr/bin/env python3
"""Draws the pictures of README.md into `images`, each for a light and a dark page.

    draw.py screens.json       what `screens.py --save` has kept of `search`, `install` and `uninstall`
"""
import html, json, re, sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "benchmarks"))
import pictures

pictures.images = Path(__file__).resolve().parent / "images"
MONO = "ui-monospace, SFMono-Regular, 'SF Mono', Menlo, Consolas, 'Liberation Mono', monospace"
# Of a letter, of a line, and around everything.
WIDE, HIGH, EDGE = 7.8, 20, 20
COLUMNS = 72
# Seconds: for a letter that is typed, before a command runs, before `y` is pressed, and to read what is there at the end.
TYPED, BEFORE, ANSWER, READ = .05, .45, 1.1, 2.8
# Medians in seconds of Homebrew 7.0.22 and AmyBrew, in turns, on an M1 Max with macOS 27, with all downloads in the cache: `bench.py`.
SPEED = [
    ("Searching for wget", .501, .011),
    ("Installing jq", 4.840, .080),
    ("Installing an app, Sloth", 2.089, .081),
]


def styled(line, colors):
    """The pieces of a line that have one colour, each at its column, so that it fits with every font."""
    red, green, yellow = ("#cf222e", "#1a7f37", "#9a6700") if colors is pictures.THEMES["light"] else ("#ff7b72", "#3fb950", "#d29922")
    ways = {"": (colors["ink"], 400), "1": (colors["ink"], 700), "31": (red, 400), "32": (green, 400), "33": (yellow, 400), "38;5;245": (colors["quiet"], 400),
            "38;2;227;77;135": (colors["amy"], 400), "1;38;2;227;77;135": (colors["amy"], 700)}
    pieces, column = [], 0
    for code, letters in re.findall(r"(?:\x1b\[([\d;]*)m)?([^\x1b])(?:\x1b\[0m)?", line):
        if pieces and pieces[-1][1] == code:
            pieces[-1][2] += letters
        else:
            pieces.append([column, code, letters])
        column += 1
    out = ""
    for column, code, letters in pieces:
        column += len(letters) - len(letters.lstrip())
        letters = letters.strip()
        if letters:
            color, weight = ways[code]
            out += (f'<tspan x="{EDGE + column * WIDE:g}" textLength="{len(letters) * WIDE:g}" fill="{color}"'
                    f'{" font-weight=" + chr(34) + "700" + chr(34) if weight == 700 else ""}>{html.escape(letters)}</tspan>')
    return out


def grey(words):
    return "".join(f"\x1b[38;5;245m{letter}\x1b[0m" for letter in words)


def window(name, height, body):
    """`body` gets the colours, and gives what is in the terminal."""
    wide = 2 * EDGE + COLUMNS * WIDE
    pictures.write(name, height, lambda colors: [
        f'<rect x=".5" y=".5" width="{wide - 1:g}" height="{height - 1}" rx="10" fill="{colors["box"]}" stroke="{colors["line"]}"/>',
        f'<g font-family="{MONO}" font-size="13" xml:space="preserve">', *body(colors), "</g>"], f"{wide:g}")


def baseline(row):
    return EDGE + row * HIGH + 13


def still(name, scene):
    lines = [grey("$ ") + f"amybrew {scene['command']}", *scene["frames"][-1][1].split("\n")]
    window(name, 2 * EDGE + len(lines) * HIGH, lambda colors: [f'<text y="{baseline(i)}">{styled(line, colors)}</text>' for i, line in enumerate(lines) if line])


def moving(name, scenes):
    """Each line is there as long as it stays the same. Who wants no motion sees the end of the first command."""
    states, now = [], 0
    for scene in scenes:
        states.append((now, [grey("$ ")]))
        now += .5
        command = f"amybrew {scene['command']}"
        for i in range(len(command)):
            now += TYPED
            states.append((now, [grey("$ ") + command[:i + 1]]))
        now += BEFORE
        waited = 0
        for at, frame in scene["frames"]:
            states.append((now + at + waited, [grey("$ ") + command, *frame.split("\n")]))
            # A question waits for somebody. What is on the screen before is only the start of the program.
            if "[y/n]" in re.sub(r"\x1b\[[\d;]*m", "", frame):
                waited = ANSWER
        now += scene["frames"][-1][0] + waited + READ
        if scene is scenes[0]:
            quiet = now - .01
    rows = max(len(lines) for _, lines in states)
    pieces = []
    for row in range(rows):
        begin, shown = 0, ""
        for at, lines in states + [(now, [])]:
            line = lines[row] if row < len(lines) else ""
            if line != shown or at == now:
                if shown:
                    pieces.append((row, begin, at, shown))
                begin, shown = at, line

    def body(colors):
        rules, texts = [], []
        for i, (row, begin, end, line) in enumerate(pieces):
            a, b = 100 * begin / now, 100 * end / now
            first = "0%{opacity:1}" if a == 0 else f"0%{{opacity:0}}{a:.2f}%{{opacity:1}}"
            rules.append(f"@keyframes k{i}{{{first}{'' if b >= 100 else f'{b:.2f}%{{opacity:0}}100%{{opacity:0}}'}}}#t{i}{{animation-name:k{i}}}")
            texts.append(f'<text id="t{i}"{" class=" + chr(34) + "q" + chr(34) if begin <= quiet < end else ""} y="{baseline(row)}">{styled(line, colors)}</text>')
        return ["<style>text{opacity:0}.q{opacity:1}@media (prefers-reduced-motion:no-preference){text{animation:" + f"{now:.2f}s step-end infinite}}" + "".join(rules) + "}</style>", *texts]
    window(name, 2 * EDGE + rows * HIGH, body)


def main():
    pictures.images.mkdir(exist_ok=True)
    pictures.write("speed", 66, pictures.columns([
        (title, [("AmyBrew", ours), ("Homebrew", theirs)], lambda s: f"{s * 1000:.0f} ms" if s < 1 else f"{s:.1f} s", 62) for title, theirs, ours in SPEED], 66))
    scenes = {scene["command"].split()[0]: scene for scene in json.load(open(sys.argv[1]))}
    if "search" in scenes:
        still("search", scenes["search"])
    moving("demo", [scenes["install"], scenes["uninstall"]])


main()
