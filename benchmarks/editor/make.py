"""Writes `scene.amy`, what the editor shows, and `web/index.html`: the elements and the style sheet of `editor.amy`, with its loops
written out. So the page needs no script, and all programs show the same."""
import json, random, re
from pathlib import Path

here = Path(__file__).parent
clips = json.loads((here / "web/scene.json").read_text())["clips"]
random.seed(7)
scene = {
    "clips": [{"lane": c["lane"], "x": c["x"], "width": c["width"], "name": c["name"], "look": "chosen" if c["chosen"] else "", "order": i, "strip": c["strip"], "levels": c["levels"]} for i, c in enumerate(clips)],
    "folders": [{"name": n, "order": i} for i, n in enumerate(["A-Roll", "Audio", "B-Roll"])],
    "dots": [{"x": random.randint(280, 560), "y": random.randint(300, 430), "size": random.choice([2, 2, 3, 4]), "time": random.randint(1800, 4200), "late": -random.randint(0, 4000)} for _ in range(60)],
    "marks": [{"x": 14 + x * 28, "y": 9 + y * 21} for y in range(3) for x in range(3) if (x, y) != (1, 1)],
    "tools": ["l", "c", "r", "t", "m", "b", "v", "h"],
    "seconds": [str(n) for n in range(10)],
    "frames": [f"{n:02}" for n in range(24)],
    "lanes": [{"name": n, "at": i} for i, n in enumerate(["B-Roll", "A-Roll", "VO", "SFX", "Score 1", "Score 2"])],
    "ticks": [{"x": round(n * 15.18, 2), "look": "long" if n % 10 == 0 else "", "name": ("0" if n == 0 else f"00:{n // 2:02}") if n % 10 == 0 else ""} for n in range(70)],
    "channels": [{"name": n, "gain": g, "x": 8 + i * 94, "late": 250 + i * 80, "fader": f, "peak": p, "left": 900 + i * 170, "right": 1030 + i * 140,
        "steps": [{"y": 55 + k * 5.4, "look": "long" if k % 5 == 0 else "", "name": (str(12 - k // 5 * 6) if k < 45 else "dB") if k % 5 == 0 else ""} for k in range(46)]}
        for i, (n, g, f, p) in enumerate([("Score 1", "-10 dB", 150, 167), ("Score 2", "-18 dB", 186, 167), ("Master", "0 dB", 105, 120)])],
}
kinds = {
    "clips": "Clip", "folders": "Folder", "dots": "Dot", "marks": "Point", "lanes": "Lane", "ticks": "Tick", "channels": "Channel", "steps": "Step",
}
decimals = {"x", "y", "width", "size", "fader", "peak"}


def kind(name, value):
    if isinstance(value, list): return ("f64" if name == "levels" else "string" if isinstance(value[0], str) else kinds[name]) + "[]"
    return "string" if isinstance(value, str) else "f64" if name in decimals else "i64"


def text(name, value):
    if isinstance(value, dict): return "{ " + ", ".join(f"{k}: {text(k, v)}" for k, v in value.items()) + " }"
    if isinstance(value, list): return "[" + ", ".join(text(name, v) for v in value) + "]"
    return json.dumps(value) if isinstance(value, str) else str(float(value) if name in decimals | {"levels"} else value)


lines = ["//! Written by `make.py`."]
for name, one in [(n, scene[n][0]) for n in kinds if n != "steps"] + [("steps", scene["channels"][0]["steps"][0])]:
    lines.append(f"export struct {kinds[name]} {{ " + ", ".join(f"{k}: {kind(k, v)}" for k, v in one.items()) + " }")
for name, value in scene.items():
    lines.append(f"export const {name}: {kind(name, value)} = {text(name, value)}")
(here / "scene.amy").write_text("\n".join(lines) + "\n")

source = (here / "editor.amy").read_text()
style = re.search(r"<style>(.*?)</style>", source, re.S)[1]
source = source.replace(f"<style>{style}</style>", "")
parts = {}
for found in re.finditer(r"^function (\w+)\((.*?)\) \{(.*?)(?:^\}| \}$)", source, re.S | re.M):
    parts[found[1]] = found[3]


def closing(code, at):
    depth = 0
    for i in range(at, len(code)):
        depth += (code[i] == "{") - (code[i] == "}")
        if depth == 0: return i
    raise ValueError(code[at:at + 80])


class Thing(dict):
    __getattr__ = dict.__getitem__


def thing(value):
    return Thing({k: thing(v) for k, v in value.items()}) if isinstance(value, dict) else [thing(v) for v in value] if isinstance(value, list) else value


def value(code, names):
    out = eval(code, {}, names)
    return f"{out:g}" if isinstance(out, float) else out


def fill(code, names):
    out, i = [], 0
    while i < len(code):
        part = re.compile(r"<([A-Z]\w*)((?:\s+\w+=(?:\"[^\"]*\"|\{[^}]*\}))*)\s*/>").match(code, i)
        if part:
            given = {k: s if s or not e else eval(e, {}, names) for k, s, e in re.findall(r"(\w+)=(?:\"([^\"]*)\"|\{([^}]*)\})", part[2])}
            out.append(fill(parts[part[1]], names | given))
            i = part.end()
        elif code[i] == "{":
            end = closing(code, i)
            inner = code[i + 1:end]
            loop, asks = re.match(r"for \(const (\w+) of ([\w.]+)\)\s*", inner), re.match(r"if \((.*?)\)\s*(?=<)", inner)
            if loop: out += [fill(inner[loop.end():], names | {loop[1]: each}) for each in eval(loop[2], {}, names)]
            elif asks: out.append(fill(inner[asks.end():], names) if eval(asks[1], {}, names) else "")
            else:
                shown = str(value(inner, names))
                out.append(f'"{shown}"' if code[i - 1] == "=" else shown)
            i = end + 1
        else:
            out.append(code[i])
            i += 1
    return "".join(out)


body = fill(parts["App"], {k: thing(v) for k, v in scene.items()}).replace('src="web/', 'src="')
(here / "web/index.html").write_text(f'<!DOCTYPE html>\n<html lang="en"><head><meta charset="utf-8"><title>Tears of Steel</title><style>{style}</style></head><body>{body}</body></html>\n')
print(len(re.findall(r"<[a-z]", body)), "elements")
