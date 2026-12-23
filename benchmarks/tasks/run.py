"""Compares groups of tasks with Rayon, goroutines, and workers and promises of Bun and Node.js: `benchmarks/tasks/run.py`.
The cases with `-map` do the same with `parallelMap` and with Rayon's parallel iterators, which the others do not have.

`WORKERS=1,4,8` sets the numbers of threads and `RUNS` how often everything runs. Programs take turns and have to agree on
the result. Those that are not installed are left out. They measure themselves, from their first line on, so the start
of threads counts and that of the program not."""
import json
import os
import shutil
import statistics
import subprocess
from pathlib import Path

root = Path(__file__).resolve().parents[2]
here, out = root / "benchmarks/tasks", root / "target/bench/tasks"
out.mkdir(parents=True, exist_ok=True)
RUNS = int(os.environ.get("RUNS", "9"))
WORKERS = os.environ.get("WORKERS", "1,4,8").split(",")
# What to run, its size, a smaller size for JavaScript where only the time of one operation counts, and its unit.
CASES = [("run", 300000, 10000, "µs each"), ("thread", 5000, 30, "µs each"), ("fib", 27, None, "ms"), ("skynet", 1000000, 1000000, "ms"),
         ("skynet-map", 1000000, None, "ms"), ("nodes", 4, 4, "ms"), ("nodes-map", 4, None, "ms")]
FORKS = ("fib", "skynet", "skynet-map", "nodes", "nodes-map")  # what gets faster with more threads
NAMED = ("fib", "nodes", "nodes-map")  # where the size is not the number of operations

amy = os.environ.get("AMY", str(root / "target/release/amy"))
subprocess.run([amy, "build", str(here / "tasks.amy"), "-o", str(out / "amy")], check=True)
subprocess.run(["cargo", "build", "--release", "--quiet", "--manifest-path", str(here / "rust/Cargo.toml"), "--target-dir", str(out / "rust")], check=True)
subprocess.run(["go", "build", "-o", str(out / "go"), str(here / "go/main.go")], check=True)
programs = {"Amy": [str(out / "amy")], "Rust": [str(out / "rust/release/tasks")], "Go": [str(out / "go")], "Bun": ["bun", str(here / "tasks.js")],
            "Node.js": ["node", str(here / "tasks.js")]}
programs = {p: command for p, command in programs.items() if shutil.which(command[0])}


def run(program, what, size, workers):
    env = {**os.environ, "AMY_WORKERS": workers, "RAYON_NUM_THREADS": workers, "GOMAXPROCS": workers, "WORKERS": workers}
    said = subprocess.run([*programs[program], what, str(size)], env=env, capture_output=True, text=True, check=True).stdout
    return [int(n) for n in said.split()]


results = {}
print("| Work | Threads | " + " | ".join(programs) + " |")
print("| --- | ---: |" + " ---: |" * len(programs))
for what, size, small, unit in CASES:
    for workers in WORKERS if what in FORKS else WORKERS[-1:]:
        sizes = {p: small if p in ("Bun", "Node.js") else size for p in programs}
        taking = [p for p in programs if sizes[p] and ("-map" not in what or p in ("Amy", "Rust"))]
        runs, sums = {p: [] for p in taking}, set()
        for i in range(RUNS):
            for p in taking[i % len(taking):] + taking[:i % len(taking)]:
                total, ns = run(p, what, sizes[p], workers)
                assert total == sizes[p] * (sizes[p] - 1) // 2 or what in NAMED, f"{p} is wrong about {what}: {total}"
                sums.add(total if what in NAMED else 0)
                runs[p].append(ns / 1e6 if unit == "ms" else ns / 1e3 / sizes[p])
        assert len(sums) == 1, f"{what}: they do not agree: {sums}"
        results[f"{what} {size} {workers}"] = runs
        show = [f"{statistics.median(runs[p]):.3g} ({min(runs[p]):.3g} to {max(runs[p]):.3g})" if p in runs else "-" for p in programs]
        print(f"| {what} {size}, {unit} | {workers} | " + " | ".join(show) + " |", flush=True)
(out / "results.json").write_text(json.dumps(results) + "\n")
print(f"load {os.getloadavg()[0]:.0f}")
