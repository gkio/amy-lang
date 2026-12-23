"""Draws the pictures of README.md into `docs/images`, each for a light and a dark page. `report.py` calls this."""
from pathlib import Path

FONT = "-apple-system, BlinkMacSystemFont, 'Segoe UI', 'Noto Sans', Helvetica, Arial, sans-serif"
# The backgrounds are those of GitHub.
THEMES = {
    "light": {"ink": "#1f2328", "quiet": "#59636e", "amy": "#d6336c", "other": "#afb8c1", "line": "#d1d9e0", "box": "#f6f8fa"},
    "dark": {"ink": "#f0f6fc", "quiet": "#9198a1", "amy": "#f0679e", "other": "#484f58", "line": "#3d444d", "box": "#151b23"},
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


def panel(colors, x, y, title, rows, show, names, pitch=20):
    """Bars that start at the same line, with the value at the end of each. `rows` is a list of names and values."""
    yield text(x, y + 12, title, colors["ink"], 13, 600)
    thick, start = pitch - 6, x + names + 8
    longest = max(value for _, value in rows)
    for i, (name, value) in enumerate(rows):
        top = y + 24 + i * pitch
        amy = name == "Amy"
        length = max(value / longest * (PANEL - names - 8 - 62), 3)
        round_ = min(4, length / 2)
        weight = 600 if amy else 400
        yield text(start - 8, top + thick - 3, name, colors["ink" if amy else "quiet"], 12, weight, "end")
        yield (f'<path fill="{colors["amy" if amy else "other"]}" d="M{start:g} {top}h{length - round_:.1f}a{round_:.1f} {round_:.1f} 0 0 1 {round_:.1f} {round_:.1f}'
               f'v{thick - 2 * round_:.1f}a{round_:.1f} {round_:.1f} 0 0 1 -{round_:.1f} {round_:.1f}H{start:g}z"/>')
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
