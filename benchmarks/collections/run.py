"""Compares maps, `map`, `filter` and `sort` in Amy, Rust, Go and Bun: `benchmarks/collections/run.py`.

All programs do the same with the same data, and have to agree before a time counts. They take turns. Each does everything seven
times and says the least time, and the least of `ROUNDS` such programs is in the tables, in ns for an item.
Needs rustc, go and bun. `AMY` names another compiler."""
import json
import os
import platform
import subprocess
from datetime import date
from pathlib import Path

root = Path(__file__).resolve().parents[2]
here, out = root / "benchmarks/collections", root / "target/bench/collections"
ROUNDS = int(os.environ.get("ROUNDS", "3"))
SIZES = {"numbers": [10, 10_000, 1_000_000], "texts": [10, 10_000, 1_000_000], "arrays": [1000, 100_000]}
TITLES = {"number": "Maps with numbers as keys", "text": "Maps with texts as keys", "array": "Arrays"}
amy = os.environ.get("AMY", str(root / "target/release/amy"))

out.mkdir(parents=True, exist_ok=True)
subprocess.run([amy, "build", here / "collections.amy", "-o", out / "amy"], check=True)
subprocess.run(["rustc", "-C", "opt-level=3", "-C", "panic=abort", "-o", out / "rust", here / "collections.rs"], check=True)
subprocess.run(["go", "build", "-o", out / "go", here / "collections.go"], check=True)
programs = {"Amy": [out / "amy"], "Rust": [out / "rust"], "Go": [out / "go"], "Bun": ["bun", here / "collections.js"]}

best, checks = {}, {}
for turn in range(ROUNDS):
    order = list(programs)[turn % 4:] + list(programs)[:turn % 4]
    for what, sizes in SIZES.items():
        for size in sizes:
            for language in order:
                said = subprocess.run([*programs[language], what, str(size)], check=True, capture_output=True, text=True).stdout
                for line in said.splitlines():
                    *name, check, time = line.split()
                    name = " ".join(name)
                    if checks.setdefault(name, check) != check:
                        raise SystemExit(f"{language} has {check} for {name}, and not {checks[name]}")
                    times = best.setdefault(name, {})
                    times[language] = min(times.get(language, float("inf")), float(time))

number = lambda time: f"{time:.2f}" if time < 10 else f"{time:.1f}"
for kind, title in TITLES.items():
    print(f"\n### {title}\n\n| ns for an item | Items | {' | '.join(programs)} |\n| --- | ---: |{' ---: |' * len(programs)}")
    rows = [name for name in best if (name.split()[0] if name.split()[0] in TITLES else "array") == kind]
    for name in sorted(rows, key=lambda name: [n.rsplit(" ", 1)[0] for n in rows].index(name.rsplit(" ", 1)[0])):
        what, size = name.rsplit(" ", 1)
        least = min(best[name].values())
        cells = [f"**{number(best[name][language])}**" if best[name][language] == least else number(best[name][language]) for language in programs]
        print(f"| {what.removeprefix(kind + ' ')} | {int(size):,} | {' | '.join(cells)} |")
version = lambda *command: subprocess.run(command, capture_output=True, text=True).stdout.strip().splitlines()[0]
report = {"date": str(date.today()), "machine": platform.platform(), "load": os.getloadavg(), "rounds": ROUNDS, "ns": best,
          "versions": {"Rust": version("rustc", "--version"), "Go": version("go", "version"), "Bun": version("bun", "--version")}}
(root / "benchmarks/results/collections.json").write_text(json.dumps(report, indent=1) + "\n")
