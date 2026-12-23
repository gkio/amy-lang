"""Compares `parallelMap` with `map` and with Rayon: `benchmarks/parallel/run.py`.

`WORKERS=4,8` sets the numbers of threads and `RUNS` how often everything runs. Programs take turns, and have to agree."""
import json
import os
import statistics
import subprocess
from pathlib import Path

root = Path(__file__).resolve().parents[2]
here, out = root / "benchmarks/parallel", root / "target/bench/parallel"
out.mkdir(parents=True, exist_ok=True)
RUNS = int(os.environ.get("RUNS", "9"))
WORKERS = os.environ.get("WORKERS", "4,8").split(",")
# Work, items, and rounds. Every run starts its threads anew, so many rounds measure warm threads and one round cold ones.
CASES = [("cheap", 10, 200000), ("cheap", 1000, 20000), ("cheap", 100000, 1000), ("cheap", 10000000, 5), ("even", 10, 5000), ("even", 100, 1000),
         ("even", 10000, 10), ("rising", 10000, 10), ("tail", 10000, 5), ("even", 100, 1), ("even", 10000, 1)]

amy = os.environ.get("AMY", str(root / "target/release/amy"))
subprocess.run([amy, "build", str(here / "parallel.amy"), "-o", str(out / "amy")], check=True)
subprocess.run(["cargo", "build", "--release", "--quiet", "--manifest-path", str(here / "rust/Cargo.toml"), "--target-dir", str(out / "rust")], check=True)
programs = {"Amy": str(out / "amy"), "Rust": str(out / "rust/release/parallel")}


def run(program, case, way, workers):
    work, items, rounds = case
    said = subprocess.run([programs[program], work, str(items), str(rounds), way], env={**os.environ, "AMY_WORKERS": workers}, capture_output=True, text=True, check=True).stdout
    return [int(n) for n in said.split()]


def show(ns):
    return f"{ns / 1e6:.2f} ms" if ns >= 1e6 else f"{ns / 1e3:.2f} µs" if ns >= 1e3 else f"{ns:.0f} ns"


versions = [("Amy", "serial", "1"), ("Rust", "serial", "1")] + [(p, "parallel", w) for w in WORKERS for p in programs]
results = {}
print("| Work | Items | Rounds | " + " | ".join(f"{p} {'serial' if way == 'serial' else w}" for p, way, w in versions) + " |")
print("| --- | ---: | ---: |" + " ---: |" * len(versions))
for case in CASES:
    runs, sums = {v: [] for v in versions}, set()
    for i in range(RUNS):
        for v in versions[i % len(versions):] + versions[:i % len(versions)]:
            ns, total = run(v[0], case, *v[1:])
            runs[v].append(ns)
            sums.add(total)
    assert len(sums) == 1, f"{case}: they do not agree"
    results[" ".join(map(str, case))] = {" ".join(v): r for v, r in runs.items()}
    print(f"| {case[0]} | {case[1]} | {case[2]} | " + " | ".join(show(statistics.median(runs[v])) for v in versions) + " |", flush=True)
(out / "results.json").write_text(json.dumps(results) + "\n")
print(f"load {os.getloadavg()[0]:.0f}")
