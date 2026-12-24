"""Compares a program that prints a folder as a tree in Amy, Rust, Go and Bun: `benchmarks/tree/run.py folder...`.

Runs each with one worker, with 4 and with 16. `WORKERS=1,2,8` measures other numbers, `RUNS` sets how often. Workers are threads.
Every program has to print the same before anything is timed. They take turns, so that whatever else the computer does slows all
of them down alike."""
import json
import os
import re
import statistics
import subprocess
import sys
import time
from pathlib import Path

ROUNDS = int(os.environ.get("RUNS", "20"))
WORKERS = os.environ.get("WORKERS", "1,4,16").split(",")
root = Path(__file__).resolve().parents[2]
out = root / "target/bench/tree"
out.mkdir(parents=True, exist_ok=True)
source = str(root / "benchmarks/tree/tree")
amy = os.environ.get("AMY", str(root / "target/release/amy"))

subprocess.run([amy, "build", source + ".amy", "-o", str(out / "amy")], check=True)
subprocess.run(["rustc", "-C", "opt-level=3", "-C", "panic=abort", source + ".rs", "-o", str(out / "rust")], check=True)
subprocess.run(["go", "build", "-o", str(out / "go"), source + ".go"], check=True)
programs = {"Amy": [str(out / "amy")], "Rust": [str(out / "rust")], "Go": [str(out / "go")], "Bun": ["bun", source + ".js"]}


def workers_of(command):
    """All programs get the number of workers as their last argument, and `parallelMap` from the environment."""
    return {**os.environ, "AMY_WORKERS": command[-1]}


def run(command):
    """Milliseconds from start to end, and those that all processors worked, also for the processes it started."""
    before = time.perf_counter()
    process = subprocess.Popen(command, stdout=subprocess.DEVNULL, env=workers_of(command))
    _, status, usage = os.wait4(process.pid, 0)
    process.returncode = os.waitstatus_to_exitcode(status)
    assert process.returncode == 0, command
    return (time.perf_counter() - before) * 1000, (usage.ru_utime + usage.ru_stime) * 1000


def counters(command):
    """Millions of cycles and MB of memory. Only macOS shows them, and only for the first process of a program."""
    text = subprocess.run(["/usr/bin/time", "-l", *command], stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, env=workers_of(command)).stderr
    return [int(re.search(rf"(\d+)\s+{name}", text)[1]) / 1e6 for name in ("cycles elapsed", "peak memory footprint")]


results = {}
for folder in sys.argv[1:]:
    versions = {(name, workers): [*command, folder, workers] for workers in WORKERS for name, command in programs.items()}
    printed = {version: subprocess.run(command, capture_output=True, env=workers_of(command)).stdout for version, command in versions.items()}
    expected = printed["Rust", WORKERS[0]]
    for version, text in printed.items():
        assert text == expected, f"{version} prints something else"
    runs = {version: [] for version in versions}
    order = list(versions)
    for i in range(ROUNDS):
        for version in order[i % len(order):] + order[:i % len(order)]:
            runs[version].append(run(versions[version]))
    print(f"\n{folder}: {expected.decode().splitlines()[-1]}, load {os.getloadavg()[0]:.0f}")
    results[folder] = {f"{name} {workers}": list(zip(*runs[name, workers])) for name, workers in versions}
    for workers in WORKERS:
        alone = workers == "1" and sys.platform == "darwin"
        print(f"\n| {workers} worker{'s' * (workers != '1')} | Median | Fastest | CPU time |" + " Cycles, millions | Memory |" * alone)
        print("| --- | ---: | ---: | ---: |" + " ---: | ---: |" * alone)
        for name in sorted(programs, key=lambda name: statistics.median(r[0] for r in runs[name, workers])):
            wall, cpu = zip(*runs[name, workers])
            row = f"| {name} | {statistics.median(wall):.1f} ms | {min(wall):.1f} ms | {statistics.median(cpu):.0f} ms |"
            if alone:
                cycles, memory = (min(column) for column in zip(*(counters(versions[name, workers]) for _ in range(5))))
                row += f" {cycles:.0f} | {memory:.1f} MB |"
            print(row)
(out / "results.json").write_text(json.dumps(results) + "\n")
