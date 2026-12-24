"""Draws the pictures of README.md into `docs/images`, each for a light and a dark page. `report.py` and `compare.py` call this."""
from pathlib import Path

FONT = "-apple-system, BlinkMacSystemFont, 'Segoe UI', 'Noto Sans', Helvetica, Arial, sans-serif"
# The backgrounds are those of GitHub.
THEMES = {
    "light": {"ink": "#1f2328", "quiet": "#59636e", "amy": "#d6336c", "other": "#afb8c1", "line": "#d1d9e0", "box": "#f6f8fa"},
    "dark": {"ink": "#f0f6fc", "quiet": "#9198a1", "amy": "#f0679e", "other": "#484f58", "line": "#3d444d", "box": "#151b23"},
}
BENCHMARKS = {
    "fib": "Calling functions",
    "collatz": "Arithmetic",
    "sieve": "Finding primes",
    "sort": "Sorting numbers",
    "matrix": "Multiplying matrices",
    "strings": "Building 3 million texts",
    "lines": "Printing 2 million lines",
    "text": "Searching and replacing",
    "wc": "Counting words",
}
WIDTH = 830
PANEL, GAP = 256, 31
images = Path(__file__).resolve().parents[1] / "docs/images"


def write(name, height, draw, width=WIDTH):
    for theme, colors in THEMES.items():
        (images / f"{name}-{theme}.svg").write_text(
            f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}" font-family="{FONT}">\n'
            + "\n".join(draw(colors)) + "\n</svg>\n")


def text(x, y, words, color, size=12, weight=400, anchor="start"):
    return f'<text x="{x:g}" y="{y:g}" fill="{color}" font-size="{size}" font-weight="{weight}" text-anchor="{anchor}">{words}</text>'


def bar(x, top, length, thick, color):
    """Starts at a line on the left, so only its right end is round."""
    round_ = min(4, length / 2)
    return (f'<path fill="{color}" d="M{x:g} {top}h{length - round_:.1f}a{round_:.1f} {round_:.1f} 0 0 1 {round_:.1f} {round_:.1f}'
            f'v{thick - 2 * round_:.1f}a{round_:.1f} {round_:.1f} 0 0 1 -{round_:.1f} {round_:.1f}H{x:g}z"/>')


def panel(colors, x, y, title, rows, show, names, pitch=20, wide=PANEL):
    """Bars that start at the same line, with the value at the end of each. `rows` is a list of names and values."""
    yield text(x, y + 12, title, colors["ink"], 13, 600)
    thick, start = pitch - 6, x + names + 8
    longest = max(value for _, value in rows)
    for i, (name, value) in enumerate(rows):
        top = y + 24 + i * pitch
        amy = name == "Amy"
        length = max(value / longest * (wide - names - 8 - 62), 3)
        weight = 600 if amy else 400
        yield text(start - 8, top + thick - 3, name, colors["ink" if amy else "quiet"], 12, weight, "end")
        yield bar(start, top, length, thick, colors["amy" if amy else "other"])
        yield text(start + length + 6, top + thick - 3, show(value), colors["ink" if amy else "quiet"], 12, weight)


def columns(panels, height):
    """Three panels next to each other in rows of this height, each given as the arguments of `panel` after its place."""
    def draw(colors):
        for i, arguments in enumerate(panels):
            yield from panel(colors, i % 3 * (PANEL + GAP), i // 3 * height, *arguments)
    return draw


def overview(page):
    languages = ["Amy", "Rust", "Go", "Bun", "Node"]
    sort = next(program for program in page["programs"] if program["name"] == "sort")["languages"]
    write("overview", 126, columns([
        ("Starting a program", [(name, page["start"][name]["p50"]) for name in languages], lambda n: f"{n:.1f} ms", 32),
        ("Sorting 5 million numbers", [(name, sort[name.lower()]["p50"]) for name in languages], lambda n: f"{n:.0f} ms", 32),
        ("Memory of a web server", [(name, page["http"]["Rust, hyper" if name == "Rust" else name]["memory"] / 2**20) for name in languages], lambda n: f"{n:.1f} MiB", 32),
    ], 126))


def programs(page):
    shown = {"amy": "Amy", "rust": "Rust", "rust-tuned": "Rust, tuned", "cpp": "C++", "go": "Go", "bun": "Bun", "node": "Node"}
    # Those with a tuned version last, so that panels in a row have as many bars.
    ordered = sorted(page["programs"], key=lambda program: "rust-tuned" in program["languages"])
    panels = []
    for program in ordered:
        cycles = {language: run["cycles"] for language, run in program["languages"].items()}
        rows = [(name, cycles[language] / cycles["amy"]) for language, name in shown.items() if language in cycles]
        panels.append((program["title"], rows, lambda n: f"{n:.2f}×" if n < 9.995 else f"{n:.1f}×", 68, 18))
    write("programs", (len(panels) + 2) // 3 * 174 - 24, columns(panels, 174))


def reading_json(page):
    shown = {"Amy": "Amy", "simdjson (C++)": "simdjson, C++", "sonic-rs (Rust)": "sonic-rs, Rust", "serde_json (Rust)": "serde, Rust", "Bun": "Bun", "Node": "Node"}
    titles = {"twitter": "Texts: twitter", "citm_catalog": "Objects: citm_catalog", "canada": "Numbers: canada"}
    write("json", 146, columns([
        (title, [(name, page["json"]["read"][file][program]["cost"]) for program, name in shown.items()], lambda n: f"{n:.2f}", 84)
        for file, title in titles.items()
    ], 146))


def compared(rows, averages, show):
    """Two versions of Amy, from what became much faster to what became slower, and then next to other languages."""
    def versions(colors):
        start, long = 184, 350
        for x, color, name in [(start, "amy", "Now"), (start + 58, "other", "Before")]:
            yield f'<rect x="{x}" y="1" width="12" height="12" rx="3" fill="{colors[color]}"/>'
            yield text(x + 18, 11, name, colors["quiet"])
        scale = long / max(1, *(row["ratio"] for row in rows))
        for i, row in enumerate(rows):
            top, weight = 28 + i * 30, 600 if row["changed"] else 400
            line = top + 11
            yield text(0, line, row["title"], colors["ink"], 13, weight)
            both = [bar(start, top, scale, 14, colors["other"]), bar(start, top, max(row["ratio"] * scale, 3), 14, colors["amy"])]
            # What became slower is behind, so that the time before can be seen.
            yield from reversed(both) if row["changed"] and row["ratio"] > 1 else both
            yield text(start + long + 66, line, show(row["times"]["before"]), colors["quiet"], 13, 400, "end")
            yield text(start + long + 82, line, "→", colors["quiet"], 13, 400, "middle")
            yield text(start + long + 148, line, show(row["times"]["now"]), colors["ink"], 13, 600, "end")
            yield text(WIDTH, line, row["verdict"], colors["ink" if row["changed"] else "quiet"], 13, weight, "end")

    write("compare", 14 + len(rows) * 30, versions)
    ratios = [("Amy", 1), *((language.title(), ratio) for language, ratio in averages.items())]
    write("compare-average", 36 + 20 * len(ratios), lambda colors: panel(
        colors, 0, 0, "Time compared with Amy, on average", ratios, lambda n: f"{n:.2f}×", 44, wide=WIDTH))
    shown = {"now": "Amy", "before": "Before", **{language: language.title() for language in averages}}
    panels = [(row["title"], [(name, row["times"][who]) for who, name in shown.items() if who in row["times"]], show, 44, 18) for row in rows]
    height = 44 + 18 * max(len(bars) for _, bars, *_ in panels)
    write("compare-languages", (len(panels) + 2) // 3 * height - 14, columns(panels, height))


def logo(colors):
    yield f'<g fill="none" stroke="{colors["ink"]}" stroke-width="12" stroke-linecap="round" stroke-linejoin="round">'
    yield '<path d="M46 26v36M46 44a19 19 0 1 1-38 0a19 19 0 1 1 38 0"/>'
    yield '<path d="M70 62V26M70 40a14 14 0 0 1 28 0v22M98 40a14 14 0 0 1 28 0v22"/>'
    yield '<path d="M150 26v18a16 16 0 0 0 32 0V26"/></g>'
    yield f'<path fill="none" stroke="{colors["amy"]}" stroke-width="12" stroke-linecap="round" d="M182 62a16 16 0 0 1-28 11"/>'


def steps(colors):
    """What happens between the source and the program."""
    boxes = [("hello.amy", "source"), ("Types", "worked out"), ("Ownership", "memory checked"), ("LLVM IR", "with every free"), ("clang -O3", "optimized"), ("hello", "machine code")]
    wide, high, gap = 118, 54, 24.4
    for i, (title, note) in enumerate(boxes):
        x, last = 1 + i * (wide + gap), i in (0, len(boxes) - 1)
        yield f'<rect x="{x:g}" y="1" width="{wide - 2}" height="{high}" rx="8" fill="{colors["box"]}" stroke="{colors["amy" if last else "line"]}"/>'
        yield text(x + wide / 2 - 1, 24, title, colors["ink"], 13, 600, "middle")
        yield text(x + wide / 2 - 1, 42, note, colors["quiet"], 11, 400, "middle")
        if i:
            yield f'<path d="M{x - gap + 3:g} 28h{gap - 9:g}m-5-4l5 4l-5 4" fill="none" stroke="{colors["quiet"]}" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>'


def draw(page):
    images.mkdir(exist_ok=True)
    overview(page)
    programs(page)
    reading_json(page)
    write("logo", 88, logo, 192)
    write("steps", 56, steps)
