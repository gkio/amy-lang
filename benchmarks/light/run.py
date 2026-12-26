"""Compares light tasks and channels with goroutines, Tokio, and async functions of Bun and Node.js: `benchmarks/light/run.py`.

`WORKERS=1,4,8` sets the numbers of threads, `RUNS` how often everything runs, and `ONLY=ping,echo` which cases. In `apart`,
both tasks of `ping` begin on threads of their own. Programs take turns, and what each says has to be right. They measure themselves, from their first line on. Bun and Node.js run all
of this on one thread, whatever the number is, so they only appear once. The second table has the processor time that all
threads of a program needed together: other programs on the machine change it much less than the time on the clock."""
import json
import os
import shutil
import statistics
import subprocess
from pathlib import Path

root = Path(__file__).resolve().parents[2]
here, out = root / "benchmarks/light", root / "target/bench/light"
out.mkdir(parents=True, exist_ok=True)
RUNS = int(os.environ.get("RUNS", "7"))
WORKERS = os.environ.get("WORKERS", "1,4,8").split(",")
# What to run, how often, and what the time or the memory is divided by.
CASES = [("start", 300000, "ns each"), ("ping", 300000, "ns there and back"), ("apart", 300000, "ns there and back"), ("many", 1000000, "ns per value"), ("skynet", 1000000, "ms"),
         ("echo", 128000, "µs there and back, 64 at once"), ("wait", 10000, "KB each")]

amy = os.environ.get("AMY", str(root / "target/release/amy"))
subprocess.run([amy, "build", str(here / "light.amy"), "-o", str(out / "amy")], check=True)
subprocess.run(["cargo", "build", "--release", "--quiet", "--manifest-path", str(here / "rust/Cargo.toml"), "--target-dir", str(out / "rust")], check=True)
if shutil.which("go"):
    subprocess.run(["go", "build", "-o", str(out / "go"), str(here / "go/main.go")], check=True)
programs = {"Amy": [str(out / "amy")], "Tokio": [str(out / "rust/release/light")], "Go": [str(out / "go")], "Bun": ["bun", str(here / "light.mjs")],
            "Node.js": ["node", str(here / "light.mjs")]}
programs = {p: command for p, command in programs.items() if shutil.which(command[0])}


def run(program, what, n, workers):
    """Returns the nanoseconds, those all processors spent on it, and the most memory the program had, in KB."""
    child = subprocess.Popen([*programs[program], what, str(n)], env={**os.environ, "AMY_WORKERS": workers, "GOMAXPROCS": workers}, stdout=subprocess.PIPE, text=True)
    said = child.stdout.read().split()
    _, status, usage = os.wait4(child.pid, 0)
    child.returncode = status
    right = n // 64 * 64 * 64 if what == "echo" else n * (n - 1) // 2
    assert status == 0 and int(said[0]) == right, f"{program} is wrong about {what}: {said}"
    return int(said[1]), (usage.ru_utime + usage.ru_stime) * 1e9, usage.ru_maxrss / (1024 if os.uname().sysname == "Darwin" else 1)


def table(rows, title):
    print(f"\n| {title} | Threads | " + " | ".join(programs) + " |")
    print("| --- | ---: |" + " ---: |" * len(programs))
    for (what, n, unit, workers), runs in rows.items():
        show = [f"{statistics.median(runs[p]):.3g} ({min(runs[p]):.3g} to {max(runs[p]):.3g})" if p in runs else "-" for p in programs]
        print(f"| {what} {n}, {unit} | {workers} | " + " | ".join(show) + " |", flush=True)


clock, spent = {}, {}
for what, n, unit in CASES:
    if what not in os.environ.get("ONLY", what).split(","):
        continue
    for workers in WORKERS if what != "wait" else WORKERS[-1:]:
        taking = [p for p in programs if p not in ("Bun", "Node.js") or workers == WORKERS[0] or what == "wait"]
        case = (what, n, unit, workers)
        clock[case], spent[case] = {p: [] for p in taking}, {p: [] for p in taking}
        share = 1e6 if unit == "ms" else n * 1000 if unit.startswith("µs") else n
        for i in range(RUNS):
            for p in taking[i % len(taking):] + taking[:i % len(taking)]:
                ns, cpu, memory = run(p, what, n, workers)
                clock[case][p].append((memory - run(p, what, 1, workers)[2]) / n if what == "wait" else ns / share)
                spent[case][p].append(cpu / 1e3 / n if what == "wait" else cpu / share)
table(clock, "Time")
table({(what, n, "µs each" if what == "wait" else unit, workers): runs for (what, n, unit, workers), runs in spent.items()}, "Processor time")
results = {name: {" ".join(map(str, case)): runs for case, runs in rows.items()} for name, rows in (("clock", clock), ("processor", spent))}
(out / "results.json").write_text(json.dumps(results) + "\n")
print(f"\nload {os.getloadavg()[0]:.0f}")
