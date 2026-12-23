"""Turns the results of `run.sh` into Markdown tables, with a column for each benchmark."""
import json
import math
from pathlib import Path

NAMES = {"amy": "**Amy**", "rust": "Rust", "cpp": "C++", "zig": "Zig, unchecked", "zig-safe": "Zig, checked", "go": "Go",
         "swift": "Swift", "mojo": "Mojo", "java": "Java", "bun": "JavaScript, Bun", "node": "JavaScript, Node"}
BENCHMARKS = ["fib", "collatz", "sieve", "sort", "matrix", "strings", "text", "wc"]

results = {}
for name in BENCHMARKS:
    path = Path(__file__).parent / f"results/{name}.json"
    results[name] = {result["name"]: result["measurements"] for result in json.loads(path.read_text())["results"]}


def table(title, best, value, show):
    """One row for each language, the lowest number of each column in bold."""
    print(f"\n{title}\n\n| | {' | '.join(BENCHMARKS)} |\n| --- |{' ---: |' * len(BENCHMARKS)}")
    for language, shown in NAMES.items():
        if not any(language in versions for versions in results.values()):
            continue
        cells = []
        for versions in results.values():
            if language not in versions:
                cells.append("–")
                continue
            text = show(best(value(run) for run in versions[language]))
            lowest = min(best(value(run) for run in runs) for runs in versions.values())
            cells.append(f"**{text}**" if text == show(lowest) else text)
        print(f"| {shown} | {' | '.join(cells)} |")


table("Processor cycles, in millions:", min, lambda run: run["cpu_cycles"]["value"] / 1e6, lambda n: f"{n:.0f}")
table("Fastest time, in milliseconds:", min, lambda run: run["time_wall_clock"]["value"] * 1e3, lambda n: f"{n:.0f}")
table("Peak memory, in MiB:", max, lambda run: run["memory_peak_resident"]["value"] / 2**20, lambda n: f"{n:.1f}")


def cycles(runs):
    return min(run["cpu_cycles"]["value"] for run in runs)


print("\nCycles compared with Amy, as the geometric mean of the benchmarks a language has:\n")
for language, shown in NAMES.items():
    ratios = [cycles(versions[language]) / cycles(versions["amy"]) for versions in results.values() if language in versions]
    if ratios:
        print(f"- {shown}: {math.exp(sum(map(math.log, ratios)) / len(ratios)):.2f}")
