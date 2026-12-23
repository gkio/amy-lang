"""Measures how long a program that prints one line takes from start to end: `benchmarks/start/run.py`.

Measures the languages whose compilers it finds. `MOJO` can name a Mojo compiler outside the path."""
import json
import os
import shutil
import statistics
import subprocess
import time
from pathlib import Path

# A P99 needs at least a hundred.
STARTS = 200
root = Path(__file__).resolve().parents[2]
out = root / "target/bench/start"
out.mkdir(parents=True, exist_ok=True)
source = str(root / "benchmarks/start/hello")
mojo = os.environ.get("MOJO", "mojo")

subprocess.run(["cargo", "build", "--release", "--quiet"], cwd=root, check=True)
compilers = {
    "Amy": [str(root / "target/release/amy"), "build", source + ".amy", "-o"],
    "Rust": ["rustc", "-C", "opt-level=3", "-C", "panic=abort", source + ".rs", "-o"],
    "C++": ["clang++", "-O3", source + ".cpp", "-o"],
    "Zig": ["zig", "build-exe", "-O", "ReleaseFast", source + ".zig", "-femit-bin="],
    "Go": ["go", "build", "-o"],
    "Swift": ["swiftc", "-O", source + ".swift", "-o"],
    "Mojo": [mojo, "build", source + ".mojo", "-o"],
}
# Built by the first start and kept by `amy run`; the other starts only check that nothing changed.
programs = {"Amy, `amy run`": [str(root / "target/release/amy"), "run", source + ".amy"]}
for name, command in compilers.items():
    if shutil.which(command[0]):
        program = str(out / name)
        # Zig wants the output in the same argument, Go before the source.
        last = [command[-1] + program] if name == "Zig" else [command[-1], program] + ([source + ".go"] if name == "Go" else [])
        subprocess.run(command[:-1] + last, check=True, cwd=out, capture_output=True)
        programs[name] = [program]
if shutil.which("javac"):
    subprocess.run(["javac", "-d", str(out), source + ".java"], check=True)
    programs["Java"] = ["java", "-cp", str(out), "hello"]
for name in ["Bun", "Deno", "Node"]:
    if shutil.which(name.lower()):
        programs[name] = [name.lower(), source + ".js"]


def start(command):
    before = time.perf_counter()
    printed = subprocess.run(command, capture_output=True, check=True).stdout
    assert printed == b"Hello, World!\n", (command, printed)
    return (time.perf_counter() - before) * 1000


times = {name: [] for name in programs}
for _ in range(STARTS):
    for name, command in programs.items():
        times[name].append(start(command))

(root / "benchmarks/results/start.json").write_text(json.dumps(times, indent=2) + "\n")
print("| Language | Median | Fastest | Program |\n| --- | ---: | ---: | ---: |")
for name, runs in sorted(times.items(), key=lambda item: min(item[1])):
    program = Path(programs[name][0])
    size = f"{program.stat().st_size / 1024:,.0f} KiB" if program.parent == out else "–"
    print(f"| {name} | {statistics.median(runs):.1f} ms | {min(runs):.1f} ms | {size} |")
subprocess.run(["python3", str(root / "benchmarks/report.py")], stdout=subprocess.DEVNULL, check=True)
